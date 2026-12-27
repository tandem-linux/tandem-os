//! Offline policy administration. Never print a parsed document or TOML error.
use aci_sdk::{Client, policy::Config};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};

const TEMPLATE: &str = include_str!("../../../config/aci.toml");
const USAGE: &str = "policy check | init [--force] | allow ID PATH | deny ID | token NAME [--access read|read,write]";

fn location() -> Result<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .context("Missing HOME")?;
    ensure!(base.is_absolute(), "InvalidConfigPath");
    Ok(base.join("aci/config.toml"))
}

fn parse(raw: &str) -> Result<Config> {
    let cfg: Config = toml::from_str(raw).map_err(|e| {
        anyhow::anyhow!(
            "invalid config.toml at byte {}",
            e.span().map_or(0, |s| s.start)
        )
    })?;
    cfg.validate()?;
    Ok(cfg)
}

fn write_private(path: &Path, text: &str, replace: bool) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("InvalidConfigPath")?)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    if replace {
        file.persist(path)?;
    } else {
        file.persist_noclobber(path)
            .context("Configuration exists (use init --force to replace)")?;
    }
    Ok(())
}

#[derive(Serialize)]
struct Summary {
    valid: bool,
    providers: usize,
    clients: usize,
    allow_all: bool,
}

fn tables<'a>(doc: &'a mut DocumentMut, key: &str) -> Result<&'a mut ArrayOfTables> {
    let item = doc
        .entry(key)
        .or_insert(Item::ArrayOfTables(ArrayOfTables::new()));
    if item.is_array() {
        let old = std::mem::take(item);
        *item = if old.as_array().is_some_and(Array::is_empty) {
            Item::ArrayOfTables(ArrayOfTables::new())
        } else {
            Item::ArrayOfTables(
                old.into_array_of_tables()
                    .map_err(|_| anyhow::anyhow!("Expected table array"))?,
            )
        };
    }
    item.as_array_of_tables_mut()
        .context("Expected table array")
}

fn edit(doc: &mut DocumentMut, args: &[&str]) -> Result<Value> {
    match args {
        ["allow", id, path] => {
            let providers = tables(doc, "providers")?;
            let path = if path.starts_with("~/") {
                path.to_string()
            } else {
                ensure!(!path.is_empty(), "MissingExecutablePath");
                std::path::absolute(path)?
                    .to_str()
                    .context("InvalidPath")?
                    .to_owned()
            };
            if let Some(existing) = providers.iter_mut().find(|p| p["id"].as_str() == Some(id)) {
                // Never drop an explicit digest pin on a path update.
                existing["executable"] = value(path);
            } else {
                let mut rule = Table::new();
                rule["id"] = value(*id);
                rule["executable"] = value(path);
                providers.push(rule);
            }
        }
        ["deny", id] => {
            if doc
                .get("policy")
                .and_then(|p| p.get("allow_all"))
                .and_then(Item::as_bool)
                == Some(true)
            {
                eprintln!(
                    "aci-cli: allow_all is enabled, removing the rule will not block this provider"
                );
            }
            tables(doc, "providers")?.retain(|p| p["id"].as_str() != Some(id));
        }
        ["token", name] | ["token", name, "--access", "read" | "read,write"] => {
            let token = format!("aci_{}", uuid::Uuid::new_v4().simple());
            let mut client = Table::new();
            client["name"] = value(*name);
            client["token"] = value(&token);
            let mut access = Array::new();
            access.push("read");
            if args.last() == Some(&"read,write") && args.len() == 4 {
                access.push("write");
            }
            client["access"] = value(access);
            tables(doc, "clients")?.push(client);
            return Ok(
                json!({"token": token, "mcpServers": {"aci": {"command":"aci-mcp", "env":{"ACI_TOKEN":token}}}}),
            );
        }
        _ => bail!(USAGE),
    }
    Ok(json!(true))
}

pub async fn run(args: Vec<String>) -> Result<()> {
    let path = location()?;
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    if args == ["check"] {
        let cfg = parse(&fs::read_to_string(&path)?)?;
        let summary = Summary {
            valid: true,
            providers: cfg.providers.len(),
            clients: cfg.clients.len(),
            allow_all: cfg.policy.allow_all,
        };
        println!("{}", serde_json::to_string(&summary)?);
        return Ok(());
    }
    let output = {
        let parent = path.parent().context("InvalidConfigPath")?;
        fs::create_dir_all(parent)?;
        // Serialize concurrent offline editors even across atomic renames.
        let directory = fs::File::open(parent)?;
        directory.lock()?;
        if args == ["init"] || args == ["init", "--force"] {
            write_private(&path, TEMPLATE, args.len() == 2)?;
            json!(true)
        } else {
            let raw = match fs::read_to_string(&path) {
                Ok(raw) => raw,
                Err(e) if e.kind() == io::ErrorKind::NotFound => TEMPLATE.to_owned(),
                Err(e) => return Err(e.into()),
            };
            parse(&raw)?;
            let mut doc = raw
                .parse::<DocumentMut>()
                .map_err(|_| anyhow::anyhow!("Invalid config.toml"))?;
            let result = edit(&mut doc, &args)?;
            let text = doc.to_string();
            parse(&text)?;
            write_private(&path, &text, true)?;
            result
        }
    };
    if let Ok(client) = Client::connect_from_env().await {
        let _ = client.reload().await;
    }
    println!("{output}");
    Ok(())
}
