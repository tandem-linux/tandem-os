//! Private session socket. The same stream carries caller and provider RPCs.
use crate::{Manager, Session, discovery::Query, internal_error};
use aci_protocol::{CallError, CallResult, Effect, Record};
use aci_uds as uds;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
    path::PathBuf,
};
use tokio::net::{UnixListener, UnixStream};

pub struct Listener {
    socket: UnixListener,
    _lock: File,
    path: PathBuf,
}

impl Listener {
    pub async fn bind() -> Result<Self> {
        let dir = uds::runtime_dir()?;
        if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir)
            && e.kind() != ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        let path = uds::socket_path()?;
        // Serialize stale-socket recovery and never unlink a live endpoint.
        let lock = File::open(&dir)?;
        lock.try_lock().context("Another ACI manager is running")?;
        if let Ok(meta) = fs::symlink_metadata(&path) {
            ensure!(
                meta.file_type().is_socket() && meta.uid() == uds::uid(),
                "Unexpected ACI socket path"
            );
            match UnixStream::connect(&path).await {
                Err(e) if e.kind() == ErrorKind::ConnectionRefused => fs::remove_file(&path)?,
                _ => anyhow::bail!("The ACI socket is already in use"),
            }
        }
        let socket = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(Self {
            socket,
            _lock: lock,
            path,
        })
    }

    pub async fn serve(self, manager: &Manager) -> Result<()> {
        loop {
            let (stream, _) = self.socket.accept().await?;
            let Ok(cred) = stream.peer_cred() else {
                continue;
            };
            let Some(pid) = cred.pid().and_then(|p| u32::try_from(p).ok()) else {
                continue;
            };
            if cred.uid() != uds::uid() || pid == 0 {
                continue;
            }
            let manager = manager.clone();
            tokio::spawn(async move {
                let (peer, mut incoming) = uds::attach(stream);
                let session = Session::socket(peer.clone(), pid);
                let mut catalog = manager.changes.subscribe();
                loop {
                    let message = tokio::select! {
                        message = incoming.recv() => {
                            let Some(message) = message else {break};
                            message
                        },
                        _ = catalog.changed() => {
                            let version = *catalog.borrow_and_update();
                            if peer.notify(uds::CHANGED, json!({"catalog_version":version,"changed_apps":[]})).is_err() {
                                break;
                            }
                            continue;
                        }
                    };
                    if peer.is_closed() {
                        break;
                    }
                    let Some(id) = message.id else { continue };
                    // Complete session mutations in wire order. Only action
                    // execution is concurrent with later requests and cancellation.
                    let result = if message.method == uds::INVOKE {
                        match manager.prepare(&session, message.params).await {
                            Ok((effect, work)) => {
                                let peer = peer.clone();
                                tokio::spawn(async move {
                                    let _ = peer.respond_action(id, work.await, effect);
                                });
                                continue;
                            }
                            Err(err) => Err(err),
                        }
                    } else {
                        manager.rpc(&session, &message.method, message.params).await
                    };
                    if peer.respond(id, result).is_err() {
                        break;
                    }
                }
                manager.disconnect(&session.owner).await;
            });
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.file_type().is_socket() && m.uid() == uds::uid())
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn invalid() -> Box<CallError> {
    CallError::new("InvalidParams", "Check the parameters for this ACI method.").into()
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Filter {
    app_id: Option<String>,
    effect: Option<Effect>,
    include_disabled: Option<bool>,
}

impl Filter {
    fn apply(&self, mut records: Vec<Record>) -> Vec<Record> {
        records.retain_mut(|r| {
            if self.app_id.as_ref().is_some_and(|id| id != &r.manifest.id) {
                return false;
            }
            r.manifest.actions.retain(|a| {
                (a.enabled || self.include_disabled.unwrap_or(true))
                    && self.effect.is_none_or(|effect| effect == a.effect)
            });
            !r.manifest.actions.is_empty()
        });
        records
    }
}

impl Manager {
    async fn prepare(
        &self,
        session: &Session,
        params: Value,
    ) -> CallResult<(Effect, impl Future<Output = CallResult> + Send + use<>)> {
        self.refresh(false).await.map_err(|_| internal_error())?;
        let req = uds::decode_invoke(params).map_err(|_| {
            tracing::warn!(
                event = "capability.invoke",
                transport = session.transport_name(),
                owner = %session.owner,
                ok = false,
                error_code = "InvalidRequest",
                t_gate_ms = 0u64,
                t_activate_ms = 0u64,
                t_exec_ms = 0u64,
                t_total_ms = 0u64
            );
            CallError::new("InvalidRequest", "Check the request structure and size.")
        })?;
        self.start(session, req).await
    }

    async fn rpc(&self, session: &Session, method: &str, params: Value) -> CallResult {
        if !params.is_object() {
            return Err(invalid());
        }
        let field = |key: &str| params[key].as_str().ok_or_else(invalid);
        if method == uds::RELOAD {
            return self.refresh(true).await.map(Value::Bool).map_err(|_| {
                CallError::new("ReloadFailed", "Check the policy file and try again.").into()
            });
        }
        self.refresh(false).await.map_err(|_| internal_error())?;
        match method {
            uds::AUTHENTICATE => Ok(json!(self.login(session, field("token")?).await?)),
            uds::ACCESS => Ok(json!(self.access(session).await)),
            uds::DISCOVER => {
                let filter: Filter = params
                    .get("filter")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|_| invalid())?
                    .unwrap_or_default();
                Ok(json!(filter.apply(self.records().await)))
            }
            uds::SEARCH_APPS => {
                let args: uds::SearchApps =
                    serde_json::from_value(params).map_err(|_| invalid())?;
                self.discover(session, Query::Apps(&args.query)).await
            }
            uds::LIST_ACTIONS => {
                let args: uds::ListActions =
                    serde_json::from_value(params).map_err(|_| invalid())?;
                self.discover(session, Query::Actions(&args.app_id)).await
            }
            uds::DESCRIBE_ACTION => {
                let args: uds::DescribeAction =
                    serde_json::from_value(params).map_err(|_| invalid())?;
                self.discover(session, Query::Detail(&args.app_id, &args.action_id))
                    .await
            }
            uds::CANCEL => Ok(json!(self.cancel_request(
                session.transport_name(),
                &session.owner,
                field("request_id")?
            ))),
            uds::REGISTER => {
                let args: uds::Register = serde_json::from_value(params).map_err(|_| invalid())?;
                self.install(args.manifest, args.on_demand, session)
                    .await
                    .map_err(registration_error)?;
                Ok(Value::Null)
            }
            uds::UNREGISTER => {
                self.remove(field("app")?, &session.owner)
                    .await
                    .map_err(registration_error)?;
                Ok(Value::Null)
            }
            _ => Err(CallError::new("MethodNotFound", "Unknown ACI manager method.").into()),
        }
    }
}

fn registration_error(err: anyhow::Error) -> CallError {
    match err.to_string().as_str() {
        "NotOwner" => CallError::new(
            "NotOwner",
            "Unregister the provider on its owning connection.",
        ),
        "IdAlreadyRegistered" => CallError::new(
            "IdAlreadyRegistered",
            "Another provider owns this application ID.",
        ),
        "UnknownApplication" => {
            CallError::new("UnknownApplication", "Refresh the application list.")
        }
        "OnDemandRequiresGlobalActions" => CallError::new(
            "OnDemandRequiresGlobalActions",
            "Use a resident provider for instance actions.",
        ),
        "Disconnected" => CallError::new("TransportFailed", "Reconnect to the manager."),
        _ => CallError::new(
            "RegistrationFailed",
            "Check the provider manifest and executable.",
        ),
    }
}
