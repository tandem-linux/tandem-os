//! Run with scripts/check_dispatch.sh. The client, second client and provider
//! use independent connections to a real manager on a private bus or Unix socket.
use aci_sdk::{CallError, Client, Invocation, Manifest, Provider, Record, WriteOutcome};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, thread,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{sleep, timeout},
};

const APP: &str = "org.example.DispatchCheck";
const LIMIT: Duration = Duration::from_secs(8);

fn manifest() -> Result<Manifest> {
    let actions = [
        "read",
        "write",
        "wrong_result",
        "wait",
        "write_wait",
        "write_bad_result",
        "private_error",
    ]
    .map(|id| {
        json!({
            "id": id, "name": id, "scope": "instance",
            "effect": if id.starts_with("write") { "write" } else { "read" },
            "input": {"type":"object","properties":{},"required":[],"additionalProperties":false},
            "output": {"type":"boolean"}
        })
    });
    let mut actions = Vec::from(actions);
    actions.push(json!({
        "id":"search", "name":"Search", "scope":"instance",
        "input":{
            "type":"object",
            "properties":{
                "query":{"type":"string","default":"sample"},
                "limit":{"type":"integer","minimum":0,"default":10},
                "cursor":{"type":"string"}
            },
            "required":["query"],"additionalProperties":false
        },
        "output":{"type":"integer"}
    }));
    let m: Manifest = serde_json::from_value(json!({
        "id": APP, "name":"Dispatch check", "actions": actions,
        "instances":[{"id":"A","label":"Test window","revision":1}]
    }))?;
    m.validate()?;
    Ok(m)
}

type Events = mpsc::UnboundedSender<String>;

fn serve(events: Events) -> Result<(watch::Sender<Manifest>, JoinHandle<Result<()>>)> {
    let (updates, rx) = watch::channel(manifest()?);
    let provider = Provider::with_cancellation(manifest()?, move |req, token| {
        events.send(req.action.clone())?;
        match req.action.as_str() {
            "read" | "write" => Ok(json!(true)),
            "search" => {
                ensure!(req.args["query"] == "test" && req.args.get("cursor").is_none());
                Ok(req.args["limit"].clone())
            }
            "wrong_result" | "write_bad_result" => Ok(json!("not a boolean")),
            "private_error" => bail!("internal diagnostic"),
            "wait" | "write_wait" => {
                let start = Instant::now();
                while !token.is_cancelled() {
                    ensure!(
                        start.elapsed() < LIMIT,
                        "handler did not receive cancellation"
                    );
                    thread::sleep(Duration::from_millis(5));
                }
                events.send("stopped".into())?;
                bail!("cooperative cancellation")
            }
            _ => bail!("unexpected action"),
        }
    });
    Ok((updates, tokio::spawn(provider.serve_with(rx))))
}

async fn ready(client: &Client, revision: u64) -> Result<Record> {
    timeout(LIMIT, async {
        loop {
            if let Ok(record) = client.describe(APP).await
                && record.available
                && record.manifest.instances[0].revision == revision
            {
                return record;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .context("provider registration or update timed out")
}

fn request(record: &Record, action: &str) -> Result<Invocation> {
    Client::request(record, action, json!({}), Some("A".into()))
}

fn rejected(reply: Result<Value>, expected: &str) -> Result<()> {
    let error = reply.expect_err("unexpected successful invocation");
    ensure!(
        format!("{error:#}").contains(expected),
        "expected {expected}, got {error:#}"
    );
    Ok(())
}

async fn check(allowed: bool) -> Result<()> {
    let client = Client::connect().await?;
    timeout(LIMIT, async {
        while client.list().await.is_err() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .context("manager did not start")?;
    let (events, mut observed) = mpsc::unbounded_channel();
    let (updates, worker) = serve(events.clone())?;
    let record = ready(&client, 1).await?;
    ensure!(record.allowed == allowed, "unexpected provider policy");
    let read = request(&record, "read")?;
    if !allowed {
        rejected(client.invoke(&read).await, "ProviderNotAllowed")?;
        ensure!(observed.is_empty(), "blocked call reached provider");
        drop(updates);
        worker.await??;
        println!("PASS provider outside policy rejected before dispatch");
        return Ok(());
    }

    // Re-register the same binary, then update the same window. These are
    // real stale requests, constructed from earlier valid registrations.
    drop(updates);
    worker.await??;
    let (updates, worker) = serve(events)?;
    let newer = ready(&client, 1).await?;
    ensure!(newer.generation != record.generation, "generation reused");
    rejected(client.invoke(&read).await, "StaleProvider")?;
    let old_selection = request(&newer, "read")?;
    updates.send_modify(|m| m.instances[0].revision += 1);
    let current = ready(&client, 2).await?;
    rejected(client.invoke(&old_selection).await, "StaleContext")?;
    let read = request(&current, "read")?;
    let write = request(&current, "write")?;
    ensure!(client.access().await?.source == "default");
    rejected(client.invoke(&read).await, "AccessDenied")?;
    rejected(client.invoke(&write).await, "AccessDenied")?;
    ensure!(
        client
            .authenticate("invalid")
            .await
            .unwrap_err()
            .to_string()
            .contains("InvalidToken")
    );
    ensure!(!client.authenticate("fixture-ro").await?.can_write);
    rejected(client.invoke(&write).await, "AccessDenied")?;
    ensure!(observed.is_empty(), "rejected call reached provider");
    ensure!(client.invoke(&read).await? == true && observed.try_recv()? == "read");
    let args = json!({"query":"test"});
    let mut search = Client::request(&current, "search", args.clone(), Some("A".into()))?;
    ensure!(
        search.args == args,
        "caller filled defaults before dispatch"
    );
    ensure!(client.invoke(&search).await? == 10 && observed.try_recv()? == "search");
    search.args["limit"] = json!(0);
    ensure!(client.invoke(&search).await? == 0 && observed.try_recv()? == "search");
    // Bypass SDK preflight. A required field stays required even with a default.
    for invalid in [json!({}), json!({"query":"test","extra":1})] {
        search.args = invalid;
        let err = client
            .invoke(&search)
            .await
            .unwrap_err()
            .downcast::<CallError>()?;
        ensure!(err.code == "InvalidArguments" && observed.is_empty());
    }
    println!("PASS sparse arguments, manager defaults, explicit zero and required fields");
    let writer = Client::connect_with_token(Some("fixture-rw")).await?;
    ensure!(writer.invoke(&write).await? == true && observed.try_recv()? == "write");
    let denied = client
        .invoke(&write)
        .await
        .unwrap_err()
        .downcast::<CallError>()?;
    ensure!(denied.code == "AccessDenied" && denied.outcome == Some(WriteOutcome::NotStarted));
    let bad = writer
        .invoke(&request(&current, "write_bad_result")?)
        .await
        .unwrap_err()
        .downcast::<CallError>()?;
    ensure!(bad.code == "InvalidResult" && bad.outcome == Some(WriteOutcome::Unknown));
    ensure!(observed.try_recv()? == "write_bad_result");
    let private = client
        .invoke(&request(&current, "private_error")?)
        .await
        .unwrap_err()
        .downcast::<CallError>()?;
    ensure!(private.code == "ProviderFailed" && private.suberr.is_none());
    ensure!(!private.to_string().contains("internal diagnostic"));
    ensure!(observed.try_recv()? == "private_error");
    rejected(
        Client::connect().await?.invoke(&write).await,
        "AccessDenied",
    )?;
    ensure!(observed.is_empty());
    println!("PASS anonymous, read, write and fresh connection permissions");
    rejected(
        client.invoke(&request(&current, "wrong_result")?).await,
        "InvalidResult",
    )?;
    ensure!(observed.try_recv()? == "wrong_result");
    println!("PASS stale generation, stale revision and wrong result rejected");

    let other = Client::connect().await?;
    for (client, action, manual) in [
        (&client, "wait", true),
        (&client, "wait", false),
        (&writer, "write_wait", true),
        (&writer, "write_wait", false),
    ] {
        let mut req = request(&current, action)?;
        req.timeout_ms = if manual { 6000 } else { 1000 };
        let id = req.request_id.clone();
        let caller = client.clone();
        let now = Instant::now();
        let invocation = tokio::spawn(async move { caller.invoke(&req).await });
        // Wait for real handler entry instead of guessing when to cancel.
        ensure!(timeout(LIMIT, observed.recv()).await?.as_deref() == Some(action));
        if manual {
            ensure!(
                !other.cancel(&id).await?,
                "another connection cancelled the request"
            );
            ensure!(client.cancel(&id).await?, "caller failed to cancel");
        }
        let reply = timeout(LIMIT, invocation).await??;
        let err = reply.unwrap_err().downcast::<CallError>()?;
        ensure!(err.code == if manual { "Cancelled" } else { "Timeout" });
        ensure!(err.outcome == (action == "write_wait").then_some(WriteOutcome::Unknown));
        if !manual {
            ensure!(
                now.elapsed() >= Duration::from_millis(1000),
                "premature timeout"
            );
        }
        ensure!(
            timeout(Duration::from_secs(3), observed.recv())
                .await?
                .as_deref()
                == Some("stopped"),
            "cancellation did not reach the handler"
        );
        ensure!(!client.cancel(&id).await?, "completed request still active");
    }
    ensure!(client.invoke(&request(&current, "read")?).await? == json!(true));
    ensure!(observed.try_recv()? == "read");

    if let Ok(mcp_bin) = env::var("ACI_MCP_BIN") {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        for token in ["", "fixture-rw", "fixture-ro"] {
            let mut child = tokio::process::Command::new(&mcp_bin)
                .env("ACI_TOKEN", token)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .context("failed to spawn aci-mcp")?;
            let mut stdin = child.stdin.take().unwrap();
            let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
            async fn send(
                stdin: &mut tokio::process::ChildStdin,
                msg: Value,
            ) -> std::io::Result<()> {
                let raw = format!("{msg}\n");
                stdin.write_all(raw.as_bytes()).await?;
                stdin.flush().await
            }
            send(
                &mut stdin,
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": {
                        "protocolVersion": "2025-06-18",
                        "capabilities": {},
                        "clientInfo": {"name": "check-dispatch", "version": "1"}
                    }
                }),
            )
            .await?;
            let _ = timeout(LIMIT, lines.next_line()).await??;
            send(
                &mut stdin,
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            )
            .await?;
            send(
                &mut stdin,
                json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
            )
            .await?;
            let list_line = timeout(LIMIT, lines.next_line())
                .await??
                .context("mcp closed before tools/list")?;
            let list: Value = serde_json::from_str(&list_line)?;
            let tools = list["result"]["tools"]
                .as_array()
                .context("missing tools array")?;
            if token.is_empty() {
                ensure!(tools.is_empty());
                drop(stdin);
                timeout(LIMIT, child.wait()).await??;
                continue;
            }
            ensure!(tools.len() == 4);
            let call = tools
                .iter()
                .find(|t| t["name"] == "call_action")
                .context("missing call_action")?;
            let write = token == "fixture-rw";
            ensure!(
                call["annotations"]["readOnlyHint"] == !write
                    && call["annotations"]["destructiveHint"] == write
            );
            if write {
                send(
                    &mut stdin,
                    json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
                        "params":{"name":"call_action","arguments":{"app_id":APP,"action_id":"write","instance":"A"}}}),
                )
                .await?;
                let reply: Value = serde_json::from_str(
                    &timeout(LIMIT, lines.next_line())
                        .await??
                        .context("missing write result")?,
                )?;
                ensure!(
                    reply["result"]["content"][0]["text"] == "true",
                    "MCP write failed: {reply}"
                );
                ensure!(observed.try_recv()? == "write");
                drop(stdin);
                timeout(LIMIT, child.wait()).await??;
                println!("PASS aci-mcp write annotation and provider invocation");
                continue;
            }
            send(&mut stdin, json!({"jsonrpc":"2.0","id":5,"method":"tools/call",
                "params":{"name":"describe_action","arguments":{"app_id":APP,"action_id":"search"}}})).await?;
            let detail: Value = serde_json::from_str(
                &timeout(LIMIT, lines.next_line())
                    .await??
                    .context("missing action detail")?,
            )?;
            let schema = &detail["result"]["structuredContent"]["input"];
            ensure!(schema["required"] == json!(["query"]));
            ensure!(schema["properties"]["limit"]["default"] == 10);
            send(
                &mut stdin,
                json!({"jsonrpc":"2.0","id":4,"method":"tools/call",
                    "params":{"name":"call_action","arguments":{"app_id":APP,"action_id":"search","instance":"A","args":{"query":"test"}}}}),
            )
            .await?;
            let reply: Value = serde_json::from_str(
                &timeout(LIMIT, lines.next_line())
                    .await??
                    .context("missing search result")?,
            )?;
            ensure!(
                reply["result"]["content"][0]["text"] == "10",
                "MCP search failed: {reply}"
            );
            ensure!(observed.try_recv()? == "search");
            println!("PASS aci-mcp optional argument discovery and invocation");
            send(
                &mut stdin,
                json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {"name": "call_action", "arguments": {"app_id": APP, "action_id": "wait", "instance": "A"}}
                }),
            )
            .await?;
            ensure!(timeout(LIMIT, observed.recv()).await?.as_deref() == Some("wait"));
            let cancelled_at = Instant::now();
            send(
                &mut stdin,
                json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/cancelled",
                    "params": {"requestId": 3, "reason": "client cancelled"}
                }),
            )
            .await?;
            ensure!(
                timeout(Duration::from_secs(3), observed.recv())
                    .await?
                    .as_deref()
                    == Some("stopped"),
                "MCP cancellation did not reach provider handler"
            );
            ensure!(
                cancelled_at.elapsed() < Duration::from_secs(3),
                "MCP cancellation waited too long"
            );
            drop(stdin);
            let _ = timeout(Duration::from_secs(3), child.wait()).await;
            println!("PASS aci-mcp cancellation propagation to provider handler");
        }
    }

    drop(updates);
    worker.await??;
    println!("PASS caller-scoped cancellation, timeout, handler notification and recovery");
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("--fixture") => {
            println!(
                r#"[[providers]]
id = "{APP}"
executable = {}
[[clients]]
name = "reader"
token = "fixture-ro"
access = ["read"]
[[clients]]
name = "writer"
token = "fixture-rw"
access = ["read", "write"]"#,
                json!(env::current_exe()?)
            );
            Ok(())
        }
        Some("--blocked") => check(false).await,
        Some("--allowed") => check(true).await,
        _ => bail!("Run scripts/check_dispatch.sh on an isolated bus"),
    }
}
