use super::*;
use anyhow::{Context, Result};
use futures_util::{
    StreamExt,
    stream::{self, BoxStream},
};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{sync::watch, time};
use uuid::Uuid;

#[derive(Clone)]
pub struct Client(Transport);

#[derive(Clone)]
enum Transport {
    Dbus(Connection),
    Uds {
        peer: uds::Peer,
        changes: watch::Receiver<()>,
    },
}

/// Normalize failures at a client boundary without exporting internal diagnostics.
pub fn call_error(error: anyhow::Error) -> CallError {
    match error.downcast::<CallError>() {
        Ok(err) => err,
        Err(error) => {
            if let Some(zbus::Error::MethodError(_, Some(message), _)) =
                error.downcast_ref::<zbus::Error>()
            {
                if let Some(err) = CallError::from_wire(message) {
                    return err;
                }
                if message == "InvalidToken" {
                    return CallError::new(
                        "InvalidToken",
                        "The manager rejected the client credentials.",
                    );
                }
                // Older managers sent plain descriptions. Only copy a bounded
                // detail when it came through the legacy provider channel.
                if let Some(detail) = message.strip_prefix("ProviderFailed: ") {
                    return CallError::legacy_provider(detail.as_bytes());
                }
                let err = CallError::new(
                    "ManagerFailed",
                    "The manager could not complete the request.",
                );
                if message == "OutcomeUnknown" {
                    return err.for_write(true);
                }
                return err;
            }
            CallError::new(
                "TransportFailed",
                "Could not communicate with the ACI manager. Verify any pending write before retrying.",
            )
        }
    }
}

impl Client {
    /// Open a session using ACI_TRANSPORT (dbus by default, or uds).
    /// Clones share its credentials and in-flight request IDs.
    pub async fn connect() -> Result<Self> {
        if use_uds()? {
            return Self::connect_uds().await;
        }
        Ok(Self(Transport::Dbus(Connection::session().await?)))
    }

    /// Open a dedicated Unix socket session regardless of ACI_TRANSPORT.
    pub async fn connect_uds() -> Result<Self> {
        let (peer, mut incoming) = uds::connect().await?;
        // A single outstanding notification is enough to refresh session state.
        let (tx, changes) = watch::channel(());
        tokio::spawn(async move {
            while let Some(message) = incoming.recv().await {
                if message.id.is_none() && message.method == uds::CHANGED && tx.send(()).is_err() {
                    break;
                }
            }
        });
        Ok(Self(Transport::Uds { peer, changes }))
    }

    async fn changes(&self) -> Result<BoxStream<'static, ()>> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => proxy(conn)
                .await?
                .receive_changed()
                .await?
                .map(|_| ())
                .boxed(),
            Transport::Uds { changes, .. } => {
                stream::unfold(changes.clone(), |mut rx| async move {
                    rx.changed().await.ok()?;
                    Some(((), rx))
                })
                .boxed()
            }
        })
    }

    /// Search callable applications without downloading action schemas.
    /// An empty query returns all applications visible to this session.
    pub async fn search_apps(&self, query: &str) -> Result<Vec<AppSummary>> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => {
                let reply = proxy(conn)
                    .await?
                    .search_apps(query)
                    .await
                    .map_err(|e| call_error(e.into()))?;
                serde_json::from_str(&reply)?
            }
            Transport::Uds { peer, .. } => {
                let params = uds::SearchApps {
                    query: query.into(),
                };
                serde_json::from_value(peer.call(uds::SEARCH_APPS, json!(params)).await?)?
            }
        })
    }

    /// Return summaries of the actions this session can call in one app.
    pub async fn list_actions(&self, app_id: &str) -> Result<Vec<ActionSummary>> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => {
                let reply = proxy(conn)
                    .await?
                    .list_actions(app_id)
                    .await
                    .map_err(|e| call_error(e.into()))?;
                serde_json::from_str(&reply)?
            }
            Transport::Uds { peer, .. } => {
                let params = uds::ListActions {
                    app_id: app_id.into(),
                };
                serde_json::from_value(peer.call(uds::LIST_ACTIONS, json!(params)).await?)?
            }
        })
    }

    /// Fetch the self-contained contract and target snapshot for one action.
    pub async fn describe_action(&self, app_id: &str, action_id: &str) -> Result<ActionDetail> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => {
                let reply = proxy(conn)
                    .await?
                    .describe_action(app_id, action_id)
                    .await
                    .map_err(|e| call_error(e.into()))?;
                serde_json::from_str(&reply)?
            }
            Transport::Uds { peer, .. } => {
                let params = uds::DescribeAction {
                    app_id: app_id.into(),
                    action_id: action_id.into(),
                };
                serde_json::from_value(peer.call(uds::DESCRIBE_ACTION, json!(params)).await?)?
            }
        })
    }

    /// Complete administrative snapshot, including disabled actions.
    pub async fn list(&self) -> Result<Vec<Record>> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => serde_json::from_str(&proxy(conn).await?.list().await?)?,
            Transport::Uds { peer, .. } => {
                serde_json::from_value(peer.call(uds::DISCOVER, json!({})).await?)?
            }
        })
    }
    pub async fn describe(&self, id: &str) -> Result<Record> {
        let records = match &self.0 {
            Transport::Dbus(_) => self.list().await?,
            Transport::Uds { peer, .. } => serde_json::from_value(
                peer.call(uds::DISCOVER, json!({"filter":{"app_id":id}}))
                    .await?,
            )?,
        };
        records
            .into_iter()
            .find(|r| r.manifest.id == id)
            .with_context(|| {
                CallError::new(
                    "UnknownApplication",
                    "Refresh the application list and select a registered provider.",
                )
            })
    }
    pub async fn connect_with_token(token: Option<&str>) -> Result<Self> {
        let client = Self::connect().await?;
        if let Some(token) = token {
            client.authenticate(token).await?;
        }
        Ok(client)
    }

    pub async fn connect_from_env() -> Result<Self> {
        Self::connect_with_token(Self::env_token()?.as_deref()).await
    }

    pub fn env_token() -> Result<Option<String>> {
        match std::env::var("ACI_TOKEN") {
            Ok(value) => Ok((!value.is_empty()).then_some(value)),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(_) => anyhow::bail!("Invalid ACI_TOKEN encoding"),
        }
    }

    pub async fn authenticate(&self, token: &str) -> Result<AccessGrant> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => {
                serde_json::from_str(&proxy(conn).await?.authenticate(token).await?)?
            }
            Transport::Uds { peer, .. } => serde_json::from_value(
                peer.call(uds::AUTHENTICATE, json!({"token": token}))
                    .await?,
            )?,
        })
    }

    pub async fn access(&self) -> Result<AccessGrant> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => serde_json::from_str(&proxy(conn).await?.who_am_i().await?)?,
            Transport::Uds { peer, .. } => {
                serde_json::from_value(peer.call(uds::ACCESS, json!({})).await?)?
            }
        })
    }

    pub async fn reload(&self) -> Result<bool> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => proxy(conn).await?.reload().await?,
            Transport::Uds { peer, .. } => {
                serde_json::from_value(peer.call(uds::RELOAD, json!({})).await?)?
            }
        })
    }
    pub async fn unregister(&self, id: &str) -> Result<()> {
        match &self.0 {
            Transport::Dbus(conn) => proxy(conn).await?.unregister(id).await?,
            Transport::Uds { peer, .. } => {
                peer.call(uds::UNREGISTER, json!({"app": id})).await?;
            }
        }
        Ok(())
    }
    pub async fn cancel(&self, id: &str) -> Result<bool> {
        Ok(match &self.0 {
            Transport::Dbus(conn) => proxy(conn).await?.cancel(id).await?,
            Transport::Uds { peer, .. } => {
                serde_json::from_value(peer.call(uds::CANCEL, json!({"request_id": id})).await?)?
            }
        })
    }
    /// Build a request bound to the discovered action and instance. Keep the
    /// caller's omissions intact so the manager can apply the active defaults.
    pub fn request(
        record: &Record,
        action: &str,
        args: Value,
        instance: Option<String>,
    ) -> Result<Invocation> {
        Self::build_request(&record.manifest, &record.generation, action, args, instance)
    }

    /// Bind a request to a previously described action without rediscovery.
    pub fn request_action(
        detail: &ActionDetail,
        args: Value,
        instance: Option<String>,
    ) -> Result<Invocation> {
        Self::build_request(
            &detail.to_manifest(),
            &detail.generation,
            &detail.action_id,
            args,
            instance,
        )
    }

    fn build_request(
        manifest: &Manifest,
        generation: &str,
        action: &str,
        args: Value,
        instance: Option<String>,
    ) -> Result<Invocation> {
        let descriptor = manifest
            .actions
            .iter()
            .find(|a| a.id == action)
            .with_context(|| {
                CallError::new(
                    "UnknownAction",
                    "Refresh the application and choose an available action.",
                )
            })?;
        let revision = manifest
            .instances
            .iter()
            .find(|i| Some(&i.id) == instance.as_ref())
            .map(|i| i.revision);
        let req = Invocation {
            app: manifest.id.clone(),
            request_id: Uuid::new_v4().to_string(),
            version: descriptor.version,
            action: action.into(),
            args,
            instance,
            revision,
            generation: generation.into(),
            timeout_ms: 15000,
        };
        manifest.validate_request(&req).map_err(|e| {
            let err = call_error(e);
            if descriptor.effect == Effect::Write {
                err.for_write(false)
            } else {
                err
            }
        })?;
        Ok(req)
    }
    /// Invoke an action from the snapshot the caller selected. Never rebind a
    /// stale instance by looking it up again. For explicit cancellation by ID,
    /// use `Client::request` and `Client::invoke` separately.
    pub async fn call(
        &self,
        record: &Record,
        action: &str,
        args: Value,
        instance: Option<String>,
    ) -> Result<Value> {
        let req = Self::request(record, action, args, instance)?;
        self.invoke(&req).await
    }

    /// Invoke the selected action using its original generation and revision.
    pub async fn call_action(
        &self,
        detail: &ActionDetail,
        args: Value,
        instance: Option<String>,
    ) -> Result<Value> {
        let req = Self::request_action(detail, args, instance)?;
        self.invoke(&req).await
    }

    pub async fn invoke(&self, req: &Invocation) -> Result<Value> {
        match &self.0 {
            Transport::Dbus(conn) => {
                let manager = proxy(conn).await?;
                let request = serde_json::to_string(req)?;
                let raw = self
                    .track(req, manager.invoke(&request))
                    .await
                    .map_err(|err| call_error(err.into()))?;
                Ok(serde_json::from_str(&raw).map_err(|_| CallError::invalid_result())?)
            }
            Transport::Uds { peer, .. } => {
                self.track(req, peer.call(uds::INVOKE, uds::encode_invoke(req)))
                    .await
            }
        }
    }

    async fn track<T>(&self, req: &Invocation, call: impl Future<Output = T>) -> T {
        let mut guard = Pending(Some((self.clone(), req.request_id.clone())));
        let reply = call.await;
        guard.0 = None;
        reply
    }
}

// Dropping an in-flight workflow future requests cancellation at the broker too.
struct Pending(Option<(Client, String)>);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some((client, id)) = self.0.take()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            rt.spawn(async move {
                let _ = client.cancel(&id).await;
            });
        }
    }
}

/// Subscribe before fetching the snapshot to avoid missing updates during startup.
/// Periodic resync also detects a restarted manager, even when the old owner vanished.
pub async fn watch(mut update: impl FnMut(Option<Vec<Record>>) + Send) {
    watch_session(None, move |snapshot| {
        update(snapshot.map(|(records, _)| records))
    })
    .await;
}

/// Access can change even when the set of registered providers is identical.
pub async fn watch_session(
    token: Option<String>,
    update: impl FnMut(Option<(Vec<Record>, AccessGrant)>) + Send,
) {
    watch_updates(token, true, update).await;
}

/// Report access changes and reconnects without loading any application records.
pub async fn watch_access(
    token: Option<String>,
    mut update: impl FnMut(Option<AccessGrant>) + Send,
) {
    watch_updates(token, false, move |state| {
        update(state.map(|(_, grant)| grant))
    })
    .await;
}

async fn watch_updates(
    token: Option<String>,
    include_records: bool,
    mut update: impl FnMut(Option<(Vec<Record>, AccessGrant)>) + Send,
) {
    let mut offline = false;
    loop {
        if let Ok(client) = Client::connect_with_token(token.as_deref()).await
            && let Ok(mut changed) = client.changes().await
        {
            let mut previous = None;
            loop {
                let records = if include_records {
                    let Ok(records) = client.list().await else {
                        break;
                    };
                    records
                } else {
                    Vec::new()
                };
                let Ok(mut access) = client.access().await else {
                    break;
                };
                // The session bus connection can outlive the manager process.
                if let Some(token) = &token
                    && access.source != "token"
                {
                    let Ok(restored) = client.authenticate(token).await else {
                        break;
                    };
                    access = restored;
                }
                let key = serde_json::to_string(&(&records, &access)).ok();
                if key != previous {
                    offline = false;
                    update(Some((records, access)));
                    previous = key;
                }
                if matches!(
                    time::timeout(Duration::from_secs(4), changed.next()).await,
                    Ok(None)
                ) {
                    break;
                }
            }
        }
        if !offline {
            update(None);
            offline = true;
        }
        time::sleep(Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_request_uses_original_target_and_validates_sparse_input() -> Result<()> {
        let detail: ActionDetail = serde_json::from_value(json!({
            "app_id": "example.Writer", "action_id": "replace",
            "name": "Replace", "description": "Replace the selection.",
            "version": 3, "effect": "write", "scope": "instance",
            "generation": "original",
            "instances": [{"id": "A", "label": "Document A", "revision": 18}],
            "input": {
                "type": "object", "additionalProperties": false, "required": ["text"],
                "properties": {
                    "text": {"type": "string"},
                    "preview": {"type": "boolean", "default": true}
                }
            },
            "output": {"type":"boolean"}
        }))?;
        let request = Client::request_action(&detail, json!({"text":"example"}), Some("A".into()))?;
        assert_eq!(request.app, detail.app_id);
        assert_eq!(request.action, detail.action_id);
        assert_eq!(request.version, 3);
        assert_eq!(request.generation, "original");
        assert_eq!(request.revision, Some(18));
        assert_eq!(request.args, json!({"text":"example"}));
        let error =
            call_error(Client::request_action(&detail, json!({}), Some("A".into())).unwrap_err());
        assert_eq!(error.code, "InvalidArguments");
        assert_eq!(error.outcome, Some(WriteOutcome::NotStarted));
        Ok(())
    }
}
