//! MCP stdio bridge. Tool discovery is independent of the number of applications.
use aci_sdk::{AccessGrant, ActionDetail, CallError, Client, Effect, call_error};
use anyhow::Result;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        JsonObject, ListToolsResult, PaginatedRequestParams, ProtocolVersion, ServerCapabilities,
        ServerConfig, SubscriptionFilter, Tool, ToolAnnotations,
    },
    service::{NotificationContext, RequestContext, SubscriptionContext},
    transport::stdio_pipes,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::{Mutex, watch};

fn tools(grant: Option<AccessGrant>) -> Vec<Tool> {
    let Some(grant) = grant.filter(|g| g.can_read || g.can_write) else {
        return vec![];
    };
    let tool = |name: &'static str,
                description: &'static str,
                properties: Value,
                required: &[&str],
                write: bool| {
        let schema = json!({
            "type": "object", "properties": properties,
            "required": required, "additionalProperties": false
        });
        Tool::new(
            name,
            description,
            Arc::new(schema.as_object().unwrap().clone()),
        )
        .with_annotations(ToolAnnotations::new().read_only(!write).destructive(write))
    };
    let app = json!({"type":"string","description":"Application ID from search_apps."});
    let action = json!({"type":"string","description":"Action ID from list_actions."});
    vec![
        tool(
            "search_apps",
            "Find available applications by name, ID, description or capability. Omit query to list all.",
            json!({"query":{"type":"string","description":"Case-insensitive substring."}}),
            &[],
            false,
        ),
        tool(
            "list_actions",
            "List action IDs, descriptions and effects for one application.",
            json!({"app_id":app}),
            &["app_id"],
            false,
        ),
        tool(
            "describe_action",
            "Get one action's input and output schemas, effect and available instances. Refresh here if the target changed.",
            json!({"app_id":app,"action_id":action}),
            &["app_id", "action_id"],
            false,
        ),
        tool(
            "call_action",
            "Run one action. Use describe_action for its schema and effect. Verify the outcome of uncertain writes before retrying.",
            json!({
                "app_id":app,"action_id":action,
                "args":{"type":"object","description":"Business arguments matching the action's input schema. Omission means {}."},
                "instance":{"type":"string","description":"Required only for instance actions. Use an ID from describe_action."}
            }),
            &["app_id", "action_id"],
            grant.can_write,
        ),
    ]
}

#[derive(Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Operation {
    SearchApps {
        #[serde(default)]
        query: String,
    },
    ListActions {
        app_id: String,
    },
    DescribeAction {
        app_id: String,
        action_id: String,
    },
    CallAction {
        app_id: String,
        action_id: String,
        #[serde(default)]
        args: JsonObject,
        instance: Option<String>,
    },
}

struct AciMcp {
    token: Option<String>,
    access: watch::Receiver<Option<AccessGrant>>,
    // Only explicit descriptions pin a target. The manager checks the saved
    // generation and instance revision again at dispatch, including after restart.
    described: Mutex<BTreeMap<(String, String), Arc<ActionDetail>>>,
}

impl AciMcp {
    fn new(token: Option<String>) -> Self {
        let (tx, access) = watch::channel(None);
        tokio::spawn(aci_sdk::watch_access(token.clone(), move |grant| {
            tx.send_replace(grant);
        }));
        Self {
            token,
            access,
            described: Mutex::default(),
        }
    }

    async fn current_access(&self) -> Option<AccessGrant> {
        let mut rx = self.access.clone();
        // The stored receiver never advances. Only wait for the first
        // authorization decision; a later None means the manager is offline.
        if !rx.has_changed().unwrap_or(true) {
            let _ = tokio::time::timeout(Duration::from_secs(3), rx.changed()).await;
        }
        rx.borrow().clone()
    }

    async fn execute(&self, operation: Operation, grant: AccessGrant) -> Result<Value> {
        let client = Client::connect_with_token(self.token.as_deref()).await?;
        match operation {
            Operation::SearchApps { query } => {
                Ok(json!({"apps":client.search_apps(&query).await?}))
            }
            Operation::ListActions { app_id } => {
                Ok(json!({"actions":client.list_actions(&app_id).await?}))
            }
            Operation::DescribeAction { app_id, action_id } => {
                let detail = client.describe_action(&app_id, &action_id).await?;
                let mut response = json!(detail);
                response.as_object_mut().unwrap().remove("generation");
                self.described
                    .lock()
                    .await
                    .insert((app_id, action_id), Arc::new(detail));
                Ok(response)
            }
            Operation::CallAction {
                app_id,
                action_id,
                args,
                instance,
            } => {
                let key = (app_id, action_id);
                let saved = self.described.lock().await.get(&key).cloned();
                let detail = match saved {
                    Some(detail) => detail,
                    None => Arc::new(client.describe_action(&key.0, &key.1).await?),
                };
                if !grant.permits(detail.effect) {
                    let e =
                        CallError::new("AccessDenied", "The session does not permit this action.");
                    return Err(if detail.effect == Effect::Write {
                        e.for_write(false)
                    } else {
                        e
                    }
                    .into());
                }
                client
                    .call_action(&detail, Value::Object(args), instance)
                    .await
            }
        }
    }
}

fn invalid(error: CallError) -> ErrorData {
    ErrorData::invalid_params(error.to_string(), Some(json!(error)))
}

impl ServerHandler for AciMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .build(),
        )
        .with_server_info(Implementation::new("aci-mcp", env!("CARGO_PKG_VERSION")))
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        if context
            .peer
            .peer_info()
            .is_none_or(|i| i.protocol_version < ProtocolVersion::V_2026_07_28)
        {
            self.current_access().await;
            let mut rx = self.access.clone();
            rx.borrow_and_update();
            tokio::spawn(async move {
                while rx.changed().await.is_ok() {
                    if context.peer.notify_tool_list_changed().await.is_err() {
                        break;
                    }
                }
            });
        }
    }

    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        let mut accepted = SubscriptionFilter::new();
        if requested.tools_list_changed == Some(true) {
            accepted.tools_list_changed = Some(true);
        }
        Some(accepted)
    }

    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        if context.accepted().tools_list_changed != Some(true) {
            context.cancelled().await;
            return Ok(());
        }
        let mut rx = self.access.clone();
        rx.borrow_and_update();
        loop {
            tokio::select! {
                _ = context.cancelled() => return Ok(()),
                changed = rx.changed() => {
                    if changed.is_err() || context.sink().notify_tool_list_changed().await.is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult {
            tools: tools(self.current_access().await),
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let grant = self
            .current_access()
            .await
            .filter(|g| g.can_read || g.can_write)
            .ok_or_else(|| {
                invalid(CallError::new(
                    "AccessDenied",
                    "No action tools are available to this session.",
                ))
            })?;
        let operation = serde_json::from_value(json!({
            "name": request.name, "arguments": request.arguments.unwrap_or_default()
        }))
        .map_err(|_| {
            invalid(CallError::new(
                "InvalidArguments",
                "Check the tool's required fields and argument types.",
            ))
        })?;
        // Dropping Client::invoke propagates cancellation to the manager.
        let result = tokio::select! {
            biased;
            _ = context.ct.cancelled() => return Err(ErrorData::internal_error("Request cancelled.", None)),
            value = self.execute(operation, grant) => value.map_err(call_error),
        };
        let reply = match result {
            Ok(value) if value.is_object() => CallToolResult::structured(value),
            Ok(Value::String(text)) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
            Err(e) if e.code == "InvalidArguments" => return Err(invalid(e)),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(json!(e).to_string())]),
        };
        Ok(CallToolResponse::Complete(reply))
    }
}

fn credentials() -> Result<Option<String>> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next(), args.next()) {
        (None, None, None) => Client::env_token(),
        (Some(flag), Some(path), None) if flag == "--token-file" => {
            let raw = std::fs::read_to_string(path)?;
            let token = raw.trim_end_matches(['\n', '\r']).to_owned();
            anyhow::ensure!(!token.is_empty(), "Empty token file");
            Ok(Some(token))
        }
        _ => anyhow::bail!("usage: aci-mcp [--token-file PATH]"),
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let server = AciMcp::new(credentials()?);
    let running = server.serve(stdio_pipes()).await?;
    running.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_rejects_extra_parameters_and_keeps_action_arguments_nested() {
        let parse = |name: &str, arguments: Value| {
            serde_json::from_value::<Operation>(json!({"name":name,"arguments":arguments}))
        };
        assert!(parse("search_apps", json!({"app_id":"x"})).is_err());
        assert!(parse("list_actions", json!({"app_id":"x","args":{}})).is_err());
        assert!(parse("describe_action", json!({"app_id":"x"})).is_err());
        assert!(
            parse(
                "call_action",
                json!({"app_id":"x","action_id":"a","args":[]})
            )
            .is_err()
        );
        let Operation::CallAction { args, instance, .. } = parse(
            "call_action",
            json!({"app_id":"x","action_id":"a","args":{"instance":false,"limit":0}}),
        )
        .unwrap() else {
            panic!("expected call_action")
        };
        assert_eq!(args["instance"], false);
        assert_eq!(args["limit"], 0);
        assert!(instance.is_none());
    }
}
