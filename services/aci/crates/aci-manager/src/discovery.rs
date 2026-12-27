//! Resolve queries against the current registry without calling a provider or
//! copying its other schemas into the reply.
use crate::{Manager, Registry, Session, dispatcher::outcome_name};
use aci_protocol::{
    AccessGrant, Action, ActionDetail, ActionSummary, AppSummary, CallError, CallResult, Effect,
    Record,
};
use serde_json::json;
use std::time::Instant;

pub enum Query<'a> {
    Apps(&'a str),
    Actions(&'a str),
    Detail(&'a str, &'a str),
}

impl Manager {
    // Both transports refresh policy before entering this method. Resolve the
    // grant and select records under the same lock, including token revocations.
    pub async fn discover(&self, session: &Session, query: Query<'_>) -> CallResult {
        let started_at = Instant::now();
        let (query_kind, app_id, action_id) = match query {
            Query::Apps(_) => ("apps", "", ""),
            Query::Actions(app) => ("actions", app, ""),
            Query::Detail(app, action) => ("detail", app, action),
        };
        let exe = self.caller_exe(session).await;
        let (grant, result) = {
            let mut state = self.state.lock().await;
            if state.registry.refresh_commands() {
                self.notify();
            }
            let grant = state.access(&session.owner, exe);
            let result = state.registry.discover(&grant, query);
            (grant, result)
        };
        let t_ms = started_at.elapsed().as_millis() as u64;
        let client = grant.client.as_deref().unwrap_or("");
        match &result {
            Ok(_) => {
                tracing::debug!(
                    event = "discovery.query",
                    transport = session.transport_name(),
                    owner = %session.owner,
                    client = %client,
                    auth_source = %grant.source,
                    query_kind = query_kind,
                    app = %app_id,
                    action = %action_id,
                    ok = true,
                    t_ms = t_ms
                );
            }
            Err(err) => {
                tracing::warn!(
                    event = "discovery.query",
                    transport = session.transport_name(),
                    owner = %session.owner,
                    client = %client,
                    auth_source = %grant.source,
                    query_kind = query_kind,
                    app = %app_id,
                    action = %action_id,
                    ok = false,
                    error_code = %err.code,
                    outcome = outcome_name(err.outcome),
                    t_ms = t_ms
                );
            }
        }
        result
    }
}

fn visible<'a>(record: &'a Record, grant: &'a AccessGrant) -> impl Iterator<Item = &'a Action> {
    record
        .manifest
        .actions
        .iter()
        .filter(move |a| a.is_callable(record, grant))
}

fn summary(record: &Record, grant: &AccessGrant, query: &str) -> Option<AppSummary> {
    let app = &record.manifest;
    let matches = |s: &str| s.to_lowercase().contains(query);
    let app_matches =
        query.is_empty() || matches(&app.id) || matches(&app.name) || matches(&app.description);
    // A hidden action must not cause a match, even if other actions in the
    // same application are visible to the caller.
    visible(record, grant)
        .any(|a| app_matches || matches(&a.id) || matches(&a.name) || matches(&a.description))
        .then(|| AppSummary {
            id: app.id.clone(),
            name: app.name.clone(),
            description: app.description.clone(),
        })
}

impl Registry {
    pub(super) fn discover(&self, grant: &AccessGrant, query: Query<'_>) -> CallResult {
        let missing = || {
            Box::new(CallError::new(
                "UnknownApplication",
                "Search for an available application.",
            ))
        };
        let app = |id: &str| {
            self.apps
                .get(id)
                .map(|entry| &entry.record)
                .ok_or_else(missing)
        };
        match query {
            Query::Apps(text) => {
                let needle = text.trim().to_lowercase();
                let apps: Vec<_> = self
                    .apps
                    .values()
                    .filter_map(|entry| summary(&entry.record, grant, &needle))
                    .collect();
                Ok(json!(apps))
            }
            Query::Actions(app_id) => {
                let actions: Vec<_> = visible(app(app_id)?, grant)
                    .map(ActionSummary::from)
                    .collect();
                if actions.is_empty() {
                    return Err(missing());
                }
                Ok(json!(actions))
            }
            Query::Detail(app_id, action_id) => {
                let record = app(app_id)?;
                let action = record
                    .manifest
                    .actions
                    .iter()
                    .find(|a| a.id == action_id)
                    .ok_or_else(|| {
                        CallError::new(
                            "UnknownAction",
                            "List the available actions for this application.",
                        )
                    })?;
                // A caller with an exact ID can diagnose a rejected request
                // without receiving the action's schema.
                if !action.is_callable(record, grant) {
                    let error = if !record.allowed {
                        CallError::new(
                            "ProviderNotAllowed",
                            "This provider is not allowed by the current policy.",
                        )
                    } else if !grant.permits(action.effect) {
                        CallError::new(
                            "AccessDenied",
                            "The client lacks the required permission for this action.",
                        )
                    } else {
                        CallError::new(
                            "Unavailable",
                            "Refresh the application and choose an available action.",
                        )
                    };
                    return Err(if action.effect == Effect::Write {
                        error.for_write(false)
                    } else {
                        error
                    }
                    .into());
                }
                Ok(json!(ActionDetail::from_record(record, action)?))
            }
        }
    }
}
