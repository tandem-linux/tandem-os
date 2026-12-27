//! One read-only ACI action describing the tandem OS prototype catalog.
use aci_sdk::{Manifest, Provider};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

const DECLARATIONS: &str = include_str!("../app-functions.json");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    schema_version: u32,
    status: String,
    providers: Vec<App>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct App {
    app_id: String,
    functions: Vec<Function>,
}

// Project only reviewed fields. Never publish arbitrary input/output examples or defaults.
#[derive(Deserialize)]
struct Function {
    id: String,
    version: u32,
    description: String,
    scope: String,
    effect: String,
}

fn declarations(source: &str) -> Result<Value> {
    let catalog: Catalog = serde_json::from_str(source)?;
    ensure!(catalog.schema_version == 1 && catalog.status == "review-only");
    let mut functions = Vec::new();
    for app in catalog.providers {
        for function in app.functions {
            functions.push(json!({
                "appId": app.app_id,
                "id": function.id,
                "version": function.version,
                "description": function.description,
                "scope": function.scope,
                "effect": function.effect,
                "callable": false
            }));
        }
    }
    Ok(json!({
        "status": catalog.status,
        "count": functions.len(),
        "functions": functions
    }))
}

fn manifest() -> Result<Manifest> {
    Ok(serde_json::from_str(include_str!("../manifest.json"))?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let manifest = manifest()?;
    let snapshot = declarations(DECLARATIONS)?;
    // The SDK validates action ID, version, scope and the closed argument schema.
    Provider::new(manifest, move |_| Ok(snapshot.clone()))
        .cli()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use aci_sdk::{Effect, Scope};

    #[test]
    fn only_one_read_action_with_no_arguments() -> Result<()> {
        let manifest = manifest()?;
        manifest.validate()?;
        assert_eq!(manifest.actions.len(), 1);
        let action = &manifest.actions[0];
        assert_eq!(action.id, "list_functions");
        assert_eq!(action.effect, Effect::Read);
        assert_eq!(action.scope, Scope::Global);
        manifest.check_value(&action.input, &json!({}))?;
        let extra = json!({"action": "pinPhotoCard"});
        assert!(manifest.check_value(&action.input, &extra).is_err());
        Ok(())
    }

    #[test]
    fn snapshot_contains_declarations_only() -> Result<()> {
        let result = declarations(DECLARATIONS)?;
        let manifest = manifest()?;
        manifest.check_value(&manifest.actions[0].output, &result)?;
        let entries = result["functions"].as_array().unwrap();
        assert_eq!(result["count"], 4);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0]["appId"], "files");
        assert_eq!(entries[0]["id"], "getSelection");
        assert!(entries.iter().all(|item| item["callable"] == false));
        assert!(!result.to_string().contains("selectionRef"));
        Ok(())
    }

    #[test]
    fn refuse_unreviewed_formats() {
        assert!(declarations(&DECLARATIONS.replace("review-only", "active")).is_err());
        let newer = r#"{"schemaVersion":2,"status":"review-only","providers":[]}"#;
        assert!(declarations(newer).is_err());
    }
}
