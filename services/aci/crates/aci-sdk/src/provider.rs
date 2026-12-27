mod socket;
use super::*;
use anyhow::{Result, ensure};
use futures_util::StreamExt;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{self, Read},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::watch;
use zbus::{fdo, message::Header};

#[derive(Debug)]
struct PublicDetail(Value);

impl std::fmt::Display for PublicDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Value::String(s) => f.write_str(s),
            other => write!(f, "{other}"),
        }
    }
}
impl std::error::Error for PublicDetail {}

/// Mark only the supplied value as safe to show to the caller and its agent.
/// Additional anyhow context stays private, even when wrapping this error.
pub fn public_error(detail: impl Into<Value>) -> anyhow::Error {
    PublicDetail(detail.into()).into()
}

pub fn public_detail(err: &anyhow::Error) -> Option<&Value> {
    err.downcast_ref::<PublicDetail>().map(|e| &e.0)
}

/// Long-running handlers check this before each costly or irreversible step.
/// A cancellation request never promises rollback of an already finished step.
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
}
type Handler = Arc<dyn Fn(Invocation, Cancellation) -> Result<Value> + Send + Sync>;

pub struct Provider {
    manifest: Manifest,
    handler: Handler,
}
struct Endpoint {
    current: watch::Receiver<Manifest>,
    pending: Mutex<HashMap<String, Cancellation>>,
    handler: Handler,
}

impl Endpoint {
    fn cancel_dispatch(&self, id: &str) {
        if let Some(token) = self.pending.lock().unwrap().get(id) {
            token.cancel();
        }
    }

    // Reserve the dispatch before scheduling the handler. A subsequent
    // cancellation can arrive before the executor first polls the future.
    fn start(
        &self,
        req: Invocation,
    ) -> Option<impl Future<Output = Result<Value, ProviderFailure>>> {
        let token = Cancellation::default();
        let id = req.request_id.clone();
        {
            let mut pending = self.pending.lock().unwrap();
            if pending.len() >= 128 || pending.contains_key(&id) {
                return None;
            }
            pending.insert(id.clone(), token.clone());
        }
        let handler = self.handler.clone();
        let m = self.current.borrow().clone();
        Some(async move {
            let result =
                tokio::task::spawn_blocking(move || execute(&m, &handler, req, token)).await;
            self.pending.lock().unwrap().remove(&id);
            result.unwrap_or(Err(ProviderFailure::HandlerFailed))
        })
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // Blocking handlers can outlive the connection that launched them.
        for token in self.pending.get_mut().unwrap().values() {
            token.cancel();
        }
    }
}

fn execute(
    m: &Manifest,
    handler: &Handler,
    req: Invocation,
    token: Cancellation,
) -> Result<Value, ProviderFailure> {
    let action = m
        .validate_request(&req)
        .map_err(|_| ProviderFailure::InvalidRequest)?;
    if token.is_cancelled() {
        return Err(ProviderFailure::Cancelled);
    }
    let value = handler(req, token).map_err(|err| {
        public_detail(&err)
            .cloned()
            .map_or(ProviderFailure::Private, ProviderFailure::Public)
    })?;
    m.check_value(&action.output, &value)
        .map_err(|_| ProviderFailure::InvalidResult)?;
    Ok(value)
}

async fn require_manager(conn: &Connection, header: &Header<'_>) -> fdo::Result<()> {
    let dbus = fdo::DBusProxy::new(conn).await?;
    let name = dbus.get_name_owner(SERVICE.try_into().unwrap()).await?;
    if header.sender().map(|x| x.as_str()) != Some(name.as_str()) {
        return Err(fdo::Error::AccessDenied("ManagerRequired".into()));
    }
    Ok(())
}

#[zbus::interface(name = "org.tandem.Aci1.Provider")]
impl Endpoint {
    async fn cancel(
        &self,
        id: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<()> {
        require_manager(conn, &header).await?;
        self.cancel_dispatch(id);
        Ok(())
    }
    async fn execute(
        &self,
        request: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> fdo::Result<String> {
        require_manager(conn, &header).await?;
        if request.len() > MAX_BYTES {
            return Err(fdo::Error::LimitsExceeded("RequestTooLarge".into()));
        }
        let req: Invocation = serde_json::from_str(request)
            .map_err(|_| fdo::Error::InvalidArgs("InvalidRequest".into()))?;
        let output = self
            .start(req)
            .ok_or_else(|| fdo::Error::LimitsExceeded("Busy".into()))?
            .await
            .map_err(|err| fdo::Error::Failed(err.to_wire()))?;
        Ok(output.to_string())
    }
}

impl Provider {
    pub fn new(
        manifest: Manifest,
        handler: impl Fn(Invocation) -> Result<Value> + Send + Sync + 'static,
    ) -> Self {
        Self::with_cancellation(manifest, move |req, _| handler(req))
    }

    pub fn with_cancellation(
        manifest: Manifest,
        handler: impl Fn(Invocation, Cancellation) -> Result<Value> + Send + Sync + 'static,
    ) -> Self {
        Self {
            manifest,
            handler: Arc::new(handler),
        }
    }
    pub async fn serve(self) -> Result<()> {
        let (_keep_alive, rx) = watch::channel(self.manifest.clone());
        self.serve_with(rx).await
    }
    pub async fn serve_with(self, mut current: watch::Receiver<Manifest>) -> Result<()> {
        if use_uds()? {
            return self.serve_uds_with(current).await;
        }
        // Drive this object server on Tokio so handlers can use its process,
        // timer and blocking APIs. GPUI's independent zbus clients keep async-io.
        // Dropping the set stops the driver and releases the bus name.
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
        conn.object_server()
            .at(
                PROVIDER_PATH,
                Endpoint {
                    current: current.clone(),
                    pending: Mutex::default(),
                    handler: self.handler,
                },
            )
            .await?;
        let manager = proxy(&conn).await?;
        let dbus = fdo::DBusProxy::new(&conn).await?;
        let mut owners = dbus
            .receive_name_owner_changed_with_args(&[(0, SERVICE)])
            .await?;
        loop {
            let m = current.borrow_and_update().clone();
            ensure!(self.manifest.id == m.id, "ApplicationIdChanged");
            m.validate()?;
            match manager.register(&serde_json::to_string(&m)?, false).await {
                Ok(()) => (),
                Err(zbus::Error::MethodError(ref name, _, _))
                    if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") =>
                {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                Err(err) => return Err(err.into()),
            }
            tokio::select! {
                changed=current.changed()=> if changed.is_err(){manager.unregister(&m.id).await?;return Ok(())},
                owner=owners.next()=>if owner.is_none(){anyhow::bail!("BusClosed")},
            }
        }
    }
    pub async fn cli(self) -> Result<()> {
        self.manifest.validate()?;
        match std::env::args().nth(1).as_deref() {
            Some("--aci-describe") => println!("{}", serde_json::to_string(&self.manifest)?),
            Some("--aci-register") if use_uds()? => socket::register_command(self.manifest).await?,
            Some("--aci-register") => {
                let conn = Connection::session().await?;
                proxy(&conn)
                    .await?
                    .register(&serde_json::to_string(&self.manifest)?, true)
                    .await?;
            }
            Some("--aci-invoke") => {
                let mut bytes = Vec::new();
                io::stdin()
                    .take(MAX_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)?;
                ensure!(bytes.len() <= MAX_BYTES, "RequestTooLarge");
                let request = serde_json::from_slice(&bytes)?;
                match execute(
                    &self.manifest,
                    &self.handler,
                    request,
                    Cancellation::default(),
                ) {
                    Ok(value) => println!("{value}"),
                    Err(err) => {
                        // On failure stdout carries only the marked frame. Logs on
                        // stderr cannot displace it. Keep a safe legacy diagnostic.
                        println!("{}", err.to_wire());
                        return Err(err.into_call_error().into());
                    }
                }
            }
            Some("--aci-serve") => return self.serve().await,
            Some("--aci-serve-uds") => return self.serve_uds().await,
            _ => anyhow::bail!(
                "--aci-describe | --aci-register | --aci-invoke | --aci-serve | --aci-serve-uds"
            ),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exposes_only_explicit_public_detail() {
        let detail = json!({"code":"FileExists","hint":"Choose a different destination."});
        let err = public_error(detail.clone()).context("private path");
        assert_eq!(public_detail(&err), Some(&detail));
        assert!(public_detail(&anyhow::anyhow!("private path")).is_none());
    }
}
