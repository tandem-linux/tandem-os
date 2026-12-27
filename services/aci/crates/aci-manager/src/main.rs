//! A single registry and dispatcher serve both local transports. Only on-demand registrations persist.
mod backends;
mod bus;
mod config;
mod discovery;
mod dispatcher;
mod logging;
mod policy;
mod registry;
mod socket;
use aci_protocol::{AccessGrant, CallError, CallResult, Effect, Invocation, Manifest, Record};
use anyhow::{Result, ensure};
use backends::{Backend, Session};
use config::{ConfigStore, Token};
use dispatcher::{Dispatcher, InvokeTrace, outcome_name};
use registry::Registry;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, watch};

#[derive(Clone)]
struct Manager {
    state: Arc<Mutex<State>>,
    dispatcher: Arc<Dispatcher>,
    changes: watch::Sender<u64>,
}

struct State {
    registry: Registry,
    config: ConfigStore,
    sessions: HashMap<String, Token>,
}

type Executable = (PathBuf, std::fs::File, policy::Stamp);

impl State {
    fn access(&self, sender: &str, mut exe: Option<Executable>) -> AccessGrant {
        let path = exe.as_ref().map(|e| e.0.clone());
        self.config
            .current
            .resolve_access(self.sessions.get(sender), path.as_deref(), || {
                aci_protocol::file_sha256(&mut exe.as_mut()?.1).ok()
            })
    }
}

impl Manager {
    fn notify(&self) {
        self.changes.send_modify(|n| *n = n.wrapping_add(1));
    }

    async fn refresh(&self, force: bool) -> Result<bool> {
        let (changed, summary) = {
            let mut state = self.state.lock().await;
            let State {
                config, registry, ..
            } = &mut *state;
            let mut changed = if force {
                match config.force_reload() {
                    Ok(changed) => changed,
                    Err(err) => {
                        tracing::warn!(
                            event = "policy.reload",
                            force = true,
                            ok = false,
                            error = %err
                        );
                        return Err(err);
                    }
                }
            } else {
                config.reload_if_changed()
            };
            if changed || force {
                changed |= registry.apply_policy(&config.current);
            }
            (
                changed,
                (force || changed).then(|| config.current.summary()),
            )
        };
        if let Some((allow_all, default_access, providers_count, clients_count)) = summary {
            tracing::info!(
                event = "policy.reload",
                force = force,
                ok = true,
                changed = changed,
                allow_all = allow_all,
                default_access = default_access,
                providers_count = providers_count,
                clients_count = clients_count
            );
        }
        if changed {
            self.notify();
        }
        Ok(changed)
    }

    async fn caller_exe(&self, session: &Session) -> Option<Executable> {
        {
            let state = self.state.lock().await;
            if state.sessions.contains_key(&session.owner)
                || !state.config.current.has_native_clients()
            {
                return None;
            }
        }
        session.executable().await.ok()
    }

    async fn install(&self, manifest: Manifest, on_demand: bool, session: &Session) -> Result<()> {
        let app_id = manifest.id.clone();
        let actions_count = manifest.actions.len();
        let instances_count = manifest.instances.len();
        let result: Result<(bool, bool, String)> = async {
            manifest.validate()?;
            let (exe, file, stamp) = session.executable().await?;
            let source = policy::path_text(&exe)?;
            // Window selection changes are frequent. Reuse the verified digest only
            // for the same live connection, executable and static declaration.
            let cached = {
                let guard = self.state.lock().await;
                guard
                    .registry
                    .apps
                    .get(&manifest.id)
                    .filter(|e| {
                        e.backend.owner() == Some(&session.owner)
                            && e.stamp.as_ref() == Some(&stamp)
                            && e.record.source == source
                    })
                    .filter(|e| {
                        e.record.manifest.contract_bytes().ok() == manifest.contract_bytes().ok()
                    })
                    .map(|e| e.record.revision.clone())
            };
            let revision = match cached {
                Some(revision) => revision,
                None => policy::fingerprint(manifest.clone(), exe, file).await?,
            };
            let generation = uuid::Uuid::new_v4().to_string();
            let record = Record {
                manifest,
                revision,
                source,
                available: true,
                allowed: false,
                on_demand,
                generation: generation.clone(),
            };
            let mut state = self.state.lock().await;
            ensure!(session.connected().await?, "Disconnected");
            let State {
                config, registry, ..
            } = &mut *state;
            let backend = if on_demand {
                Backend::Command
            } else {
                Backend::Resident(session.clone())
            };
            let changed = registry.register(record, backend, stamp, &config.current)?;
            let allowed = registry
                .apps
                .get(&app_id)
                .is_some_and(|entry| entry.record.allowed);
            Ok((changed, allowed, generation))
        }
        .await;
        match result {
            Ok((changed, allowed, generation)) => {
                if changed {
                    self.notify();
                }
                tracing::info!(
                    event = "provider.register",
                    transport = session.transport_name(),
                    owner = %session.owner,
                    app = %app_id,
                    on_demand = on_demand,
                    allowed = allowed,
                    actions_count = actions_count,
                    instances_count = instances_count,
                    generation = %generation,
                    changed = changed,
                    ok = true
                );
                Ok(())
            }
            Err(err) => {
                tracing::warn!(
                    event = "provider.register",
                    transport = session.transport_name(),
                    owner = %session.owner,
                    app = %app_id,
                    on_demand = on_demand,
                    ok = false,
                    error = %err
                );
                Err(err)
            }
        }
    }

    async fn remove(&self, app: &str, owner: &str) -> Result<()> {
        let res = self.state.lock().await.registry.unregister(app, owner);
        match res {
            Ok(()) => {
                self.notify();
                tracing::info!(
                    event = "provider.unregister",
                    owner = %owner,
                    app = %app,
                    ok = true
                );
                Ok(())
            }
            Err(err) => {
                tracing::warn!(
                    event = "provider.unregister",
                    owner = %owner,
                    app = %app,
                    ok = false,
                    error = %err
                );
                Err(err)
            }
        }
    }

    fn cancel_request(&self, transport: &'static str, owner: &str, id: &str) -> bool {
        let matched = self.dispatcher.cancel(owner, id);
        tracing::info!(
            event = "capability.cancel",
            transport = transport,
            owner = %owner,
            request_id = %id,
            matched = matched
        );
        matched
    }

    async fn disconnect(&self, name: &str) {
        self.dispatcher.disconnect(name);
        let (had_token_session, removed_apps) = {
            let mut state = self.state.lock().await;
            let had_token_session = state.sessions.remove(name).is_some();
            let removed_apps = state.registry.disconnected(name);
            (had_token_session, removed_apps)
        };
        if removed_apps > 0 {
            self.notify();
        }
        if had_token_session || removed_apps > 0 {
            tracing::info!(
                event = "session.disconnect",
                owner = %name,
                had_token_session = had_token_session,
                removed_apps = removed_apps
            );
        }
    }

    async fn records(&self) -> Vec<Record> {
        let mut state = self.state.lock().await;
        if state.registry.refresh_commands() {
            self.notify();
        }
        state
            .registry
            .apps
            .values()
            .map(|a| a.record.clone())
            .collect()
    }

    async fn login(&self, session: &Session, token: &str) -> CallResult<AccessGrant> {
        let invalid = || {
            CallError::new(
                "InvalidToken",
                "The manager rejected the client credentials.",
            )
        };
        let result: CallResult<AccessGrant> = async {
            if token.len() > 4096 {
                return Err(invalid().into());
            }
            let key = config::token_key(token);
            let mut state = self.state.lock().await;
            let grant = state
                .config
                .current
                .authenticate(&key)
                .ok_or_else(invalid)?;
            if !session.connected().await.unwrap_or(false) {
                return Err(CallError::new("Disconnected", "Reconnect to the manager.").into());
            }
            state.sessions.insert(session.owner.clone(), key);
            Ok(grant)
        }
        .await;
        match &result {
            Ok(grant) => {
                tracing::info!(
                    event = "session.auth",
                    transport = session.transport_name(),
                    owner = %session.owner,
                    ok = true,
                    client = grant.client.as_deref().unwrap_or(""),
                    auth_source = %grant.source,
                    can_read = grant.can_read,
                    can_write = grant.can_write
                );
            }
            Err(err) => {
                tracing::warn!(
                    event = "session.auth",
                    transport = session.transport_name(),
                    owner = %session.owner,
                    ok = false,
                    error_code = %err.code
                );
            }
        }
        result
    }

    async fn access(&self, session: &Session) -> AccessGrant {
        let exe = self.caller_exe(session).await;
        self.state.lock().await.access(&session.owner, exe)
    }

    async fn start(
        &self,
        session: &Session,
        req: Invocation,
    ) -> CallResult<(Effect, impl Future<Output = CallResult> + Send + use<>)> {
        let started_at = Instant::now();
        let transport = session.transport_name();
        let owner = session.owner.clone();
        let exe = self.caller_exe(session).await;
        let (entry, grant) = {
            let state = self.state.lock().await;
            let grant = state.access(&owner, exe);
            let Some(entry) = state.registry.apps.get(&req.app).cloned() else {
                let err = CallError::new(
                    "UnknownApplication",
                    "Refresh the application list and select a registered provider.",
                );
                let t_ms = started_at.elapsed().as_millis() as u64;
                tracing::warn!(
                    event = "capability.invoke",
                    transport = transport,
                    owner = %owner,
                    client = grant.client.as_deref().unwrap_or(""),
                    auth_source = %grant.source,
                    request_id = %req.request_id,
                    app = %req.app,
                    action = %req.action,
                    version = req.version,
                    ok = false,
                    error_code = %err.code,
                    outcome = "",
                    t_gate_ms = t_ms,
                    t_activate_ms = 0u64,
                    t_exec_ms = 0u64,
                    t_total_ms = t_ms
                );
                return Err(err.into());
            };
            (entry, grant)
        };
        let effect = entry
            .record
            .manifest
            .actions
            .iter()
            .find(|a| a.id == req.action)
            .map_or(Effect::Read, |a| a.effect);
        let normalize = move |mut error: CallError| {
            if effect == Effect::Write && error.outcome.is_none() {
                error = error.for_write(false);
            }
            Box::new(error)
        };
        let pending = match self.dispatcher.reserve(&owner, &req.request_id) {
            Ok(pending) => pending,
            Err(e) => {
                let err = normalize(*e);
                let t_ms = started_at.elapsed().as_millis() as u64;
                tracing::warn!(
                    event = "capability.invoke",
                    transport = transport,
                    owner = %owner,
                    client = grant.client.as_deref().unwrap_or(""),
                    auth_source = %grant.source,
                    request_id = %req.request_id,
                    app = %req.app,
                    action = %req.action,
                    version = req.version,
                    effect = match effect { Effect::Read => "read", Effect::Write => "write" },
                    backend = entry.backend.kind(),
                    ok = false,
                    error_code = %err.code,
                    outcome = outcome_name(err.outcome),
                    t_gate_ms = t_ms,
                    t_activate_ms = 0u64,
                    t_exec_ms = 0u64,
                    t_total_ms = t_ms
                );
                return Err(err);
            }
        };
        let trace = InvokeTrace {
            transport,
            owner,
            started_at,
        };
        Ok((effect, async move {
            pending.invoke(entry, req, grant, trace).await.map_err(|e| {
                normalize(
                    e.downcast::<CallError>()
                        .unwrap_or_else(|_| internal_error()),
                )
            })
        }))
    }

    async fn monitor(&self) -> Result<()> {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tick.tick().await;
            logging::cleanup_if_needed();
            self.refresh(false).await?;
        }
    }
}

fn internal_error() -> CallError {
    CallError::new(
        "InternalError",
        "The manager could not process the request.",
    )
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (use_bus, use_uds) = match args.as_slice() {
        [] => (true, std::env::var_os("XDG_RUNTIME_DIR").is_some()),
        [flag] if flag == "--uds-only" => (false, true),
        [flag] if flag == "--dbus-only" => (true, false),
        _ => anyhow::bail!("Usage: aci-manager [--uds-only | --dbus-only]"),
    };
    logging::init();
    let listener = if use_uds {
        Some(socket::Listener::bind().await?)
    } else {
        None
    };
    let config = ConfigStore::load(policy::config()?.join("config.toml"));
    let registry = Registry::load(&config.current)?;
    let loaded_apps = registry.apps.len();
    let (allow_all, default_access, providers_count, clients_count) = config.current.summary();
    let manager = Manager {
        state: Arc::new(Mutex::new(State {
            config,
            registry,
            sessions: HashMap::new(),
        })),
        dispatcher: Arc::default(),
        changes: watch::Sender::new(0),
    };
    tracing::info!(
        event = "manager.start",
        use_bus = use_bus,
        use_uds = use_uds,
        loaded_apps = loaded_apps,
        allow_all = allow_all,
        default_access = default_access,
        providers_count = providers_count,
        clients_count = clients_count,
        retention_days = logging::RETENTION_DAYS
    );
    let result = tokio::select! {
        result = manager.monitor() => result,
        result = bus::serve(&manager), if use_bus => result,
        result = async {listener.unwrap().serve(&manager).await}, if use_uds => result,
    };
    if let Err(err) = &result {
        tracing::error!(event = "manager.stop", error = %err);
    }
    result
}
