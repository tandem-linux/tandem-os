use crate::registry::Registration;
use aci_protocol::{AccessGrant, CallError, CallResult, Effect, Invocation, Scope, WriteOutcome};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, time::timeout};

type Key = (String, String);
#[derive(Default)]
pub struct Dispatcher {
    active: Mutex<HashMap<Key, Option<oneshot::Sender<()>>>>,
}

pub struct Pending {
    dispatcher: Arc<Dispatcher>,
    key: Key,
    cancelled: oneshot::Receiver<()>,
}

pub struct InvokeTrace {
    pub transport: &'static str,
    pub owner: String,
    pub started_at: Instant,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.dispatcher.active.lock().unwrap().remove(&self.key);
    }
}

impl Dispatcher {
    pub fn cancel(&self, caller: &str, id: &str) -> bool {
        self.active
            .lock()
            .unwrap()
            .get_mut(&(caller.to_owned(), id.to_owned()))
            .and_then(Option::take)
            .is_some()
    }
    pub fn disconnect(&self, caller: &str) {
        self.active
            .lock()
            .unwrap()
            .retain(|(owner, _), _| owner != caller);
    }
    // Reserve the ID before reading another frame so an immediately following
    // cancellation cannot race the first poll of the execution future.
    pub fn reserve(self: &Arc<Self>, caller: &str, id: &str) -> CallResult<Pending> {
        let (signal, cancelled) = oneshot::channel();
        let key = (caller.to_owned(), id.to_owned());
        let mut active = self.active.lock().unwrap();
        if active.len() >= 128 {
            return Err(
                CallError::new("Busy", "Too many requests are active. Try again later.").into(),
            );
        }
        if active.contains_key(&key) {
            return Err(
                CallError::new("DuplicateRequest", "This request ID is already active.").into(),
            );
        }
        active.insert(key.clone(), Some(signal));
        Ok(Pending {
            dispatcher: self.clone(),
            key,
            cancelled,
        })
    }
}

fn effect_name(effect: Effect) -> &'static str {
    match effect {
        Effect::Read => "read",
        Effect::Write => "write",
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Instance => "instance",
    }
}

pub fn outcome_name(outcome: Option<WriteOutcome>) -> &'static str {
    match outcome {
        Some(WriteOutcome::NotStarted) => "not_started",
        Some(WriteOutcome::Unknown) => "unknown",
        None => "",
    }
}

struct InvokeTiming {
    dispatch_id: String,
    scope: &'static str,
    effect: &'static str,
    t_gate_ms: u64,
    t_activate_ms: u64,
    t_exec_ms: u64,
}

impl Pending {
    pub async fn invoke(
        mut self,
        app: Registration,
        req: Invocation,
        grant: AccessGrant,
        trace: InvokeTrace,
    ) -> Result<Value> {
        let request_id = req.request_id.clone();
        let app_id = req.app.clone();
        let action_id = req.action.clone();
        let version = req.version;
        let backend = app.backend.kind();
        let client = grant.client.clone().unwrap_or_default();
        let auth_source = grant.source.clone();

        let (initial_scope, initial_effect) = app
            .record
            .manifest
            .actions
            .iter()
            .find(|a| a.id == action_id)
            .map_or(("", "read"), |a| {
                (scope_name(a.scope), effect_name(a.effect))
            });

        let mut timing = InvokeTiming {
            dispatch_id: String::new(),
            scope: initial_scope,
            effect: initial_effect,
            t_gate_ms: 0,
            t_activate_ms: 0,
            t_exec_ms: 0,
        };

        let outcome = self.run(&app, req, &grant, &trace, &mut timing).await;
        let t_total_ms = trace.started_at.elapsed().as_millis() as u64;
        if timing.t_gate_ms == 0 && timing.t_exec_ms == 0 {
            timing.t_gate_ms = t_total_ms;
        }

        match &outcome {
            Ok(_) => {
                tracing::info!(
                    event = "capability.invoke",
                    transport = trace.transport,
                    owner = %trace.owner,
                    client = %client,
                    auth_source = %auth_source,
                    request_id = %request_id,
                    dispatch_id = %timing.dispatch_id,
                    app = %app_id,
                    action = %action_id,
                    version = version,
                    scope = timing.scope,
                    effect = timing.effect,
                    backend = backend,
                    ok = true,
                    t_gate_ms = timing.t_gate_ms,
                    t_activate_ms = timing.t_activate_ms,
                    t_exec_ms = timing.t_exec_ms,
                    t_total_ms = t_total_ms
                );
            }
            Err(err) => {
                let (code, write_outcome) = err
                    .downcast_ref::<CallError>()
                    .map_or(("InternalError", ""), |ce| {
                        (ce.code.as_str(), outcome_name(ce.outcome))
                    });
                tracing::warn!(
                    event = "capability.invoke",
                    transport = trace.transport,
                    owner = %trace.owner,
                    client = %client,
                    auth_source = %auth_source,
                    request_id = %request_id,
                    dispatch_id = %timing.dispatch_id,
                    app = %app_id,
                    action = %action_id,
                    version = version,
                    scope = timing.scope,
                    effect = timing.effect,
                    backend = backend,
                    ok = false,
                    error_code = code,
                    outcome = write_outcome,
                    t_gate_ms = timing.t_gate_ms,
                    t_activate_ms = timing.t_activate_ms,
                    t_exec_ms = timing.t_exec_ms,
                    t_total_ms = t_total_ms
                );
            }
        }
        outcome
    }

    async fn run(
        &mut self,
        app: &Registration,
        req: Invocation,
        grant: &AccessGrant,
        trace: &InvokeTrace,
        timing: &mut InvokeTiming,
    ) -> Result<Value> {
        let r = &app.record;
        ensure!(
            r.allowed,
            CallError::new(
                "ProviderNotAllowed",
                "This provider is not allowed by the current policy."
            )
        );
        ensure!(
            r.available,
            CallError::new(
                "Unavailable",
                "The provider is unavailable. Refresh the application list."
            )
        );
        ensure!(
            req.generation == r.generation,
            CallError::new(
                "StaleProvider",
                "The provider changed. Refresh the application list."
            )
        );
        // Only the manager materializes optional defaults. Use an independent
        // dispatch ID even when two callers submit the same request ID.
        let dispatch_id = uuid::Uuid::new_v4().to_string();
        let (action, req) = r.manifest.prepare_dispatch(req, dispatch_id.clone())?;
        timing.dispatch_id = dispatch_id;
        timing.scope = scope_name(action.scope);
        timing.effect = effect_name(action.effect);
        let writes = action.effect == Effect::Write;
        ensure!(
            grant.permits(action.effect),
            CallError::new(
                "AccessDenied",
                "The client lacks the required permission for this action."
            )
        );
        timing.t_gate_ms = trace.started_at.elapsed().as_millis() as u64;
        let exec_start = Instant::now();
        let mut started = false;
        let mut activate_ms = 0u64;
        let work = app.backend.execute(r, &req, &mut started, &mut activate_ms);
        let result = tokio::select! {
            biased;
            _ = &mut self.cancelled => Err(CallError::new("Cancelled", "The request was cancelled.").into()),
            value = timeout(Duration::from_millis(req.timeout_ms), work) =>
                value.context(CallError::new("Timeout", "The provider did not respond before the deadline.")).and_then(|v| v)
        };
        let exec_wall_ms = exec_start.elapsed().as_millis() as u64;
        timing.t_activate_ms = activate_ms;
        timing.t_exec_ms = exec_wall_ms.saturating_sub(activate_ms);
        if started && result.is_err() {
            let _ = timeout(
                Duration::from_millis(250),
                app.backend.cancel(&req.request_id),
            )
            .await;
        }
        let value = result
            .and_then(|value| {
                r.manifest
                    .check_value(&action.output, &value)
                    .context(CallError::invalid_result())?;
                Ok(value)
            })
            .map_err(|e| {
                let err = e.downcast::<CallError>().unwrap_or_else(|_| {
                    if started {
                        CallError::new("TransportFailed", "Communication with the provider failed.")
                    } else {
                        CallError::new("ProviderUnavailable", "The provider could not be started.")
                    }
                });
                if writes { err.for_write(started) } else { err }
            })?;
        Ok(value)
    }
}
