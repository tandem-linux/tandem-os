use aci_protocol::{Invocation, Manifest};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const AUTHENTICATE: &str = "session.authenticate";
pub const ACCESS: &str = "session.access";
pub const RELOAD: &str = "manager.reload";
pub const DISCOVER: &str = "catalog.discover";
pub const CHANGED: &str = "catalog.changed";
pub const SEARCH_APPS: &str = "app.search";
pub const LIST_ACTIONS: &str = "action.list";
pub const DESCRIBE_ACTION: &str = "action.describe";
pub const INVOKE: &str = "capability.invoke";
pub const CANCEL: &str = "capability.cancel";
pub const REGISTER: &str = "provider.register";
pub const UNREGISTER: &str = "provider.unregister";
pub const EXECUTE: &str = "provider.execute";
pub const PROVIDER_CANCEL: &str = "provider.cancel";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchApps {
    #[serde(default)]
    pub query: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListActions {
    pub app_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeAction {
    pub app_id: String,
    pub action_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {
    pub manifest: Manifest,
    pub on_demand: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    app: String,
    action: String,
    version: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invoke {
    request_id: String,
    target: Target,
    args: Value,
    instance: Option<String>,
    revision: Option<u64>,
    generation: String,
    #[serde(default = "default_timeout")]
    timeout_ms: u64,
}

fn default_timeout() -> u64 {
    15000
}

pub fn encode_invoke(req: &Invocation) -> Value {
    json!({
        "request_id":req.request_id,
        "target":{"app":req.app,"action":req.action,"version":req.version},
        "args":req.args, "instance":req.instance, "revision":req.revision,
        "generation":req.generation, "timeout_ms":req.timeout_ms
    })
}

pub fn decode_invoke(params: Value) -> Result<Invocation> {
    let req: Invoke = serde_json::from_value(params)?;
    Ok(Invocation {
        request_id: req.request_id,
        app: req.target.app,
        action: req.target.action,
        version: req.target.version,
        args: req.args,
        instance: req.instance,
        revision: req.revision,
        generation: req.generation,
        timeout_ms: req.timeout_ms,
    })
}

/// The manager replaces the caller's request ID before handing off to a provider.
/// Keep the v1 relative time budget. The manager enforces the deadline.
pub fn encode_execute(req: &Invocation) -> Value {
    json!({
        "dispatch_id":req.request_id, "app":req.app, "action":req.action,
        "version":req.version, "args":req.args, "instance":req.instance,
        "revision":req.revision, "generation":req.generation,"timeout_ms":req.timeout_ms
    })
}

pub fn decode_execute(mut params: Value) -> Result<Invocation> {
    let obj = params
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("Invalid execution parameters"))?;
    anyhow::ensure!(!obj.contains_key("request_id"), "Unexpected request ID");
    if let Some(id) = obj.remove("dispatch_id") {
        obj.insert("request_id".into(), id);
    }
    Ok(serde_json::from_value(params)?)
}
