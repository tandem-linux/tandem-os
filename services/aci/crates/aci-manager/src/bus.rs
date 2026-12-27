//! D-Bus adapter. The manager operations and policy decisions are shared with UDS.
use crate::{Manager, Session, discovery::Query};
use aci_protocol::{CallError, MAX_BYTES, PATH, SERVICE};
use anyhow::Result;
use futures_util::StreamExt;
use zbus::{Connection, fdo, message::Header, object_server::SignalEmitter};

fn caller<'a>(h: &'a Header<'_>) -> fdo::Result<&'a str> {
    h.sender()
        .map(|n| n.as_str())
        .ok_or_else(|| fdo::Error::AccessDenied("NoSender".into()))
}

fn failure(e: anyhow::Error) -> fdo::Error {
    fdo::Error::Failed(format!("{e:#}"))
}

fn call_failure(error: CallError) -> fdo::Error {
    fdo::Error::Failed(error.to_wire())
}

fn parse<T: serde::de::DeserializeOwned>(raw: &str) -> fdo::Result<T> {
    if raw.len() > MAX_BYTES {
        return Err(fdo::Error::LimitsExceeded("PayloadTooLarge".into()));
    }
    serde_json::from_str(raw).map_err(|_| fdo::Error::InvalidArgs("InvalidMessage".into()))
}

impl Manager {
    async fn discover_bus(&self, session: Session, query: Query<'_>) -> fdo::Result<String> {
        self.refresh(false).await.map_err(failure)?;
        let response = self
            .discover(&session, query)
            .await
            .map_err(|err| call_failure(*err))?
            .to_string();
        if response.len() > MAX_BYTES {
            return Err(call_failure(CallError::new(
                "ResponseTooLarge",
                "The ACI response exceeded the size limit.",
            )));
        }
        Ok(response)
    }
}

#[zbus::interface(name = "org.tandem.Aci1")]
impl Manager {
    #[zbus(signal)]
    async fn changed(e: &SignalEmitter<'_>) -> zbus::Result<()>;

    async fn register(
        &self,
        manifest: &str,
        on_demand: bool,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<()> {
        self.refresh(false).await.map_err(failure)?;
        self.install(
            parse(manifest)?,
            on_demand,
            &Session::bus(conn, caller(&h)?),
        )
        .await
        .map_err(failure)
    }

    async fn unregister(&self, app: &str, #[zbus(header)] h: Header<'_>) -> fdo::Result<()> {
        self.remove(app, caller(&h)?).await.map_err(failure)
    }

    async fn list(&self) -> fdo::Result<String> {
        self.refresh(false).await.map_err(failure)?;
        serde_json::to_string(&self.records().await).map_err(|err| failure(err.into()))
    }

    async fn search_apps(
        &self,
        query: &str,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        self.discover_bus(Session::bus(conn, caller(&h)?), Query::Apps(query))
            .await
    }

    async fn list_actions(
        &self,
        app_id: &str,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        self.discover_bus(Session::bus(conn, caller(&h)?), Query::Actions(app_id))
            .await
    }

    async fn describe_action(
        &self,
        app_id: &str,
        action_id: &str,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        self.discover_bus(
            Session::bus(conn, caller(&h)?),
            Query::Detail(app_id, action_id),
        )
        .await
    }

    async fn authenticate(
        &self,
        token: &str,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        self.refresh(false).await.map_err(failure)?;
        let grant = self
            .login(&Session::bus(conn, caller(&h)?), token)
            .await
            .map_err(|err| fdo::Error::AccessDenied(err.code))?;
        serde_json::to_string(&grant).map_err(|err| failure(err.into()))
    }

    #[zbus(name = "WhoAmI")]
    async fn who_am_i(
        &self,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        self.refresh(false).await.map_err(failure)?;
        let grant = self.access(&Session::bus(conn, caller(&h)?)).await;
        serde_json::to_string(&grant).map_err(|err| failure(err.into()))
    }

    async fn reload(&self) -> fdo::Result<bool> {
        self.refresh(true).await.map_err(failure)
    }

    async fn invoke(
        &self,
        request: &str,
        #[zbus(header)] h: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        self.refresh(false).await.map_err(failure)?;
        let owner = caller(&h)?;
        let req = parse(request).map_err(|_| {
            tracing::warn!(
                event = "capability.invoke",
                transport = "dbus",
                owner = %owner,
                ok = false,
                error_code = "InvalidRequest",
                t_gate_ms = 0u64,
                t_activate_ms = 0u64,
                t_exec_ms = 0u64,
                t_total_ms = 0u64
            );
            call_failure(CallError::new(
                "InvalidRequest",
                "Check the request structure and size.",
            ))
        })?;
        let (_, work) = self
            .start(&Session::bus(conn, owner), req)
            .await
            .map_err(|err| call_failure(*err))?;
        Ok(work.await.map_err(|err| call_failure(*err))?.to_string())
    }

    fn cancel(&self, id: &str, #[zbus(header)] h: Header<'_>) -> fdo::Result<bool> {
        Ok(self.cancel_request("dbus", caller(&h)?, id))
    }
}

pub async fn serve(manager: &Manager) -> Result<()> {
    let conn = zbus::connection::Builder::session()?
        .internal_executor(false)
        .build()
        .await?;
    let mut driver = tokio::task::JoinSet::new();
    let server = conn.clone();
    driver.spawn(async move {
        loop {
            server.executor().tick().await;
        }
    });
    let bus = fdo::DBusProxy::new(&conn).await?;
    let mut changes = bus.receive_name_owner_changed().await?;
    let mut catalog = manager.changes.subscribe();
    conn.object_server().at(PATH, manager.clone()).await?;
    conn.request_name(SERVICE).await?;
    let emitter = SignalEmitter::new(&conn, PATH)?;
    loop {
        let change = tokio::select! {
            event = changes.next() => match event { Some(event) => event, None => break },
            _ = catalog.changed() => {
                Manager::changed(&emitter).await?;
                continue;
            }
        };
        let args = change.args()?;
        let name = args.name().as_str();
        if name.starts_with(':') && args.new_owner().is_none() {
            manager.disconnect(name).await;
        }
    }
    Ok(())
}
