mod cli;
mod dbus;
use crate::{Executable, policy};
use aci_protocol::{CallError, Invocation, ProviderFailure, Record};
use aci_uds as uds;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use zbus::{Connection, fdo};

/// A caller may also publish actions over its connection. Provider ownership
/// is bound to that exact connection, never a caller-supplied process ID.
#[derive(Clone)]
pub struct Session {
    pub owner: String,
    transport: Transport,
}

#[derive(Clone)]
enum Transport {
    Bus(Connection),
    Socket {
        peer: uds::Peer,
        pid: u32,
        stamp: Option<policy::Stamp>,
    },
}

impl Session {
    pub fn bus(conn: &Connection, name: &str) -> Self {
        Self {
            owner: name.into(),
            transport: Transport::Bus(conn.clone()),
        }
    }

    pub fn socket(peer: uds::Peer, pid: u32) -> Self {
        let stamp = policy::process_executable(pid).ok().map(|e| e.2);
        Self {
            owner: format!("uds:{}", uuid::Uuid::new_v4()),
            transport: Transport::Socket { peer, pid, stamp },
        }
    }

    pub fn transport_name(&self) -> &'static str {
        match &self.transport {
            Transport::Bus(_) => "dbus",
            Transport::Socket { .. } => "uds",
        }
    }

    pub async fn executable(&self) -> Result<Executable> {
        match &self.transport {
            Transport::Bus(conn) => policy::executable(conn, &self.owner).await,
            Transport::Socket { pid, stamp, .. } => {
                let exe = policy::process_executable(*pid)?;
                ensure!(Some(&exe.2) == stamp.as_ref(), "UnknownExecutable");
                Ok(exe)
            }
        }
    }

    pub async fn connected(&self) -> Result<bool> {
        match &self.transport {
            Transport::Bus(conn) => Ok(fdo::DBusProxy::new(conn)
                .await?
                .name_has_owner(self.owner.as_str().try_into()?)
                .await?),
            Transport::Socket { peer, .. } => Ok(!peer.is_closed()),
        }
    }
}

#[derive(Clone)]
pub enum Backend {
    Command,
    Resident(Session),
}

impl Backend {
    pub fn owner(&self) -> Option<&str> {
        match self {
            Self::Command => None,
            Self::Resident(session) => Some(&session.owner),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Command => "cli",
            Self::Resident(session) => match &session.transport {
                Transport::Bus(_) => "resident_dbus",
                Transport::Socket { .. } => "resident_uds",
            },
        }
    }

    pub async fn execute(
        &self,
        record: &Record,
        req: &Invocation,
        started: &mut bool,
        activate_ms: &mut u64,
    ) -> Result<Value> {
        let Self::Resident(session) = self else {
            return cli::call(record, &serde_json::to_string(req)?, started, activate_ms).await;
        };
        match &session.transport {
            Transport::Bus(conn) => {
                dbus::call(conn, &session.owner, &serde_json::to_string(req)?, started).await
            }
            Transport::Socket { peer, .. } => {
                let reply = peer
                    .begin_call(uds::EXECUTE, uds::encode_execute(req))
                    .map_err(|e| *e)?;
                *started = true;
                Ok(reply.await.map_err(|error| provider_error(*error))?)
            }
        }
    }

    pub async fn cancel(&self, id: &str) -> Result<()> {
        let Self::Resident(session) = self else {
            return Ok(());
        };
        match &session.transport {
            Transport::Bus(conn) => dbus::cancel(conn, &session.owner, id).await,
            Transport::Socket { peer, .. } => peer.notify(
                uds::PROVIDER_CANCEL,
                json!({"dispatch_id":id,"reason":"cancelled"}),
            ),
        }
    }
}

// Rebuild the public category and write outcome at the manager boundary.
// A provider may supply detail only, never a policy decision or diagnostic.
fn provider_error(err: CallError) -> CallError {
    let failure = match err.code.as_str() {
        "ProviderFailed" => err
            .suberr
            .map_or(ProviderFailure::Private, ProviderFailure::Public),
        "InvalidRequest" => ProviderFailure::InvalidRequest,
        "InvalidResult" => ProviderFailure::InvalidResult,
        "Cancelled" => ProviderFailure::Cancelled,
        "HandlerFailed" => ProviderFailure::HandlerFailed,
        "Busy" => return CallError::new("Busy", "The provider is busy. Try again later."),
        "ResponseTooLarge" => {
            return CallError::new(
                "ResponseTooLarge",
                "The provider response exceeded the size limit.",
            );
        }
        "TransportFailed" => {
            return CallError::new("TransportFailed", "Communication with the provider failed.");
        }
        _ => ProviderFailure::Private,
    };
    failure.bounded().into_call_error()
}
