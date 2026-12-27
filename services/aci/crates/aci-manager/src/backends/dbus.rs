use aci_protocol::{CallError, MAX_BYTES, PROVIDER_PATH, ProviderFailure};
use anyhow::{Result, ensure};
use serde_json::Value;
use zbus::{Connection, Proxy};

pub async fn call(
    conn: &Connection,
    owner: &str,
    request: &str,
    started: &mut bool,
) -> Result<Value> {
    let proxy = Proxy::new(conn, owner, PROVIDER_PATH, "org.tandem.Aci1.Provider").await?;
    *started = true;
    let body: String = match proxy.call("Execute", &(request,)).await {
        Ok(body) => body,
        Err(zbus::Error::MethodError(name, detail, _)) => {
            let text = detail.as_deref().unwrap_or_default();
            let err = match (name.as_str(), text) {
                ("org.freedesktop.DBus.Error.Failed", text) => ProviderFailure::from_wire(text)
                    .unwrap_or(ProviderFailure::Private)
                    .into_call_error(),
                ("org.freedesktop.DBus.Error.LimitsExceeded", "Busy") => {
                    CallError::new("Busy", "The provider is busy. Try again later.")
                }
                ("org.freedesktop.DBus.Error.LimitsExceeded", "RequestTooLarge") => {
                    CallError::new("RequestTooLarge", "Reduce the size of the request.")
                }
                ("org.freedesktop.DBus.Error.InvalidArgs", _) => {
                    ProviderFailure::InvalidRequest.into_call_error()
                }
                _ => CallError::new(
                    "TransportFailed",
                    "The provider did not return a valid D-Bus reply.",
                ),
            };
            return Err(err.into());
        }
        Err(err) => return Err(err.into()),
    };
    ensure!(
        body.len() <= MAX_BYTES,
        CallError::new(
            "ResponseTooLarge",
            "The provider response exceeded the size limit."
        )
    );
    Ok(serde_json::from_str(&body).map_err(|_| CallError::invalid_result())?)
}

pub async fn cancel(conn: &Connection, owner: &str, id: &str) -> Result<()> {
    let proxy = Proxy::new(conn, owner, PROVIDER_PATH, "org.tandem.Aci1.Provider").await?;
    Ok(proxy.call_noreply("Cancel", &(id,)).await?)
}
