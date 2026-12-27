//! Public interface for application authors and callers.
mod client;
mod provider;
pub use aci_protocol::*;
pub use aci_uds as uds;
pub use client::{Client, call_error, watch, watch_access, watch_session};
pub use provider::{Cancellation, Provider, public_detail, public_error};
use zbus::Connection;

fn use_uds() -> anyhow::Result<bool> {
    match std::env::var("ACI_TRANSPORT").as_deref() {
        Ok("uds") => Ok(true),
        Ok("dbus") | Err(std::env::VarError::NotPresent) => Ok(false),
        _ => Err(CallError::new("InvalidTransport", "Set ACI_TRANSPORT to dbus or uds.").into()),
    }
}

#[zbus::proxy(
    interface = "org.tandem.Aci1",
    default_service = "org.tandem.Aci1",
    default_path = "/org/tandem/Aci1"
)]
trait Manager {
    fn register(&self, manifest: &str, on_demand: bool) -> zbus::Result<()>;
    fn unregister(&self, app: &str) -> zbus::Result<()>;
    fn authenticate(&self, token: &str) -> zbus::Result<String>;
    #[zbus(name = "WhoAmI")]
    fn who_am_i(&self) -> zbus::Result<String>;
    fn reload(&self) -> zbus::Result<bool>;
    fn list(&self) -> zbus::Result<String>;
    fn search_apps(&self, query: &str) -> zbus::Result<String>;
    fn list_actions(&self, app_id: &str) -> zbus::Result<String>;
    fn describe_action(&self, app_id: &str, action_id: &str) -> zbus::Result<String>;
    fn invoke(&self, request: &str) -> zbus::Result<String>;
    fn cancel(&self, id: &str) -> zbus::Result<bool>;
    #[zbus(signal)]
    fn changed(&self) -> zbus::Result<()>;
}
async fn proxy(conn: &Connection) -> zbus::Result<ManagerProxy<'_>> {
    ManagerProxy::builder(conn)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
}
