//! Inspect and exercise ACI without a graphical session.
mod policy;
use aci_sdk::{CallError, Client, Manifest, call_error};
use anyhow::{Context, Result, bail, ensure};
use serde_json::json;
use std::{path::Path, process::ExitCode};
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<ExitCode> {
    let mut args = std::env::args().skip(1);
    let op = args.next().unwrap_or_default();
    if let Err(error) = run(&op, args).await {
        if !matches!(
            op.as_str(),
            "invoke" | "search-apps" | "list-actions" | "describe-action"
        ) {
            return Err(error);
        }
        eprintln!("{}", json!(call_error(error)));
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

async fn run(op: &str, mut args: impl ExactSizeIterator<Item = String>) -> Result<()> {
    if op == "policy" {
        return policy::run(args.collect()).await;
    }
    if op == "fingerprint" {
        let name = args.next().context("expected executable path")?;
        let exe = Path::new(&name).canonicalize()?;
        let output = std::process::Command::new(&exe)
            .env_remove("ACI_TOKEN")
            .arg("--aci-describe")
            .output()?;
        ensure!(output.status.success(), "Description failed");
        let manifest: Manifest = serde_json::from_slice(&output.stdout)?;
        manifest.validate()?;
        println!("{}", manifest.fingerprint(&exe)?);
        return Ok(());
    }
    if op == "watch" {
        aci_sdk::watch_session(Client::env_token()?, |session| {
            println!("{}", json!(session.map(|(records, _)| records)))
        })
        .await;
        return Ok(());
    }
    let usage = match op {
        "search-apps" if args.len() > 1 => Some("search-apps [QUERY]"),
        "list-actions" if args.len() != 1 => Some("list-actions APP"),
        "describe-action" if args.len() != 2 => Some("describe-action APP ACTION"),
        _ => None,
    };
    if let Some(usage) = usage {
        bail!(CallError::new(
            "InvalidArguments",
            format!("Usage: aci-cli {usage}")
        ));
    }
    let client = Client::connect_from_env().await?;
    let mut next = || {
        args.next().with_context(|| {
            CallError::new(
                "InvalidArguments",
                "A required command argument is missing.",
            )
        })
    };
    let output = match op {
        "search-apps" => json!(client.search_apps(&args.next().unwrap_or_default()).await?),
        "list-actions" => json!(client.list_actions(&next()?).await?),
        "describe-action" => json!(client.describe_action(&next()?, &next()?).await?),
        "list" => json!(client.list().await?),
        "describe" => json!(client.describe(&next()?).await?),
        "invoke" => {
            let detail = client.describe_action(&next()?, &next()?).await?;
            client
                .call_action(
                    &detail,
                    serde_json::from_str(&next()?).map_err(|_| {
                        CallError::new(
                            "InvalidArguments",
                            "Pass the action arguments as a valid JSON object.",
                        )
                    })?,
                    args.next(),
                )
                .await?
        }
        "access" => json!(client.access().await?),
        "reload" => json!(client.reload().await?),
        "unregister" => {
            client.unregister(&next()?).await?;
            json!(true)
        }
        _ => bail!(
            "search-apps [QUERY] | list-actions APP | describe-action APP ACTION | list | describe ID | invoke ID ACTION JSON [INSTANCE] | watch | access | reload | policy check/init/allow/deny/token | unregister ID | fingerprint PATH"
        ),
    };
    println!("{output}");
    Ok(())
}
