//! Independent resident provider registrations share the desktop pipe.
//! Only opaque task references pass through ACI. The actual selection, title,
//! text, search query and any authority to change a note stay inside Qt.
use aci_sdk::{ActionDetail, Client, Effect, Manifest, Scope};
use anyhow::{Result, ensure};
use serde_json::json;
use std::collections::HashMap;

pub const INDEX: &str = "org.tandem.Index";
pub const REVIEW: &str = "org.tandem.Review";
pub const NOTES: &str = "org.tandem.Notes";
pub const LISTS: &str = "org.tandem.Lists";
pub const APPS: [&str; 4] = [INDEX, REVIEW, NOTES, LISTS];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Step {
    Search,
    Review,
    Create,
    Status,
    Undo,
    CreateList,
    ListStatus,
    UndoList,
}

impl Step {
    const ALL: [Self; 8] = [
        Self::Search,
        Self::Review,
        Self::Create,
        Self::Status,
        Self::Undo,
        Self::CreateList,
        Self::ListStatus,
        Self::UndoList,
    ];

    pub fn contract(self) -> (&'static str, &'static str, Effect) {
        match self {
            Self::Search => (INDEX, "search", Effect::Read),
            Self::Review => (REVIEW, "show", Effect::Write),
            Self::Create => (NOTES, "create_draft", Effect::Write),
            Self::Status => (NOTES, "get_status", Effect::Read),
            Self::Undo => (NOTES, "undo", Effect::Write),
            Self::CreateList => (LISTS, "create", Effect::Write),
            Self::ListStatus => (LISTS, "get_status", Effect::Read),
            Self::UndoList => (LISTS, "undo", Effect::Write),
        }
    }

    pub fn wire(self) -> String {
        let (app, method, _) = self.contract();
        format!(
            "{}.{}",
            app.trim_start_matches("org.tandem.").to_ascii_lowercase(),
            method
        )
    }
}

pub fn manifest(app: &str) -> Result<Manifest> {
    let actions = Step::ALL
        .into_iter()
        .filter_map(|step| {
            let (provider, id, effect) = step.contract();
            (provider == app).then(|| json!({
            "id": id, "name": step.wire(), "version": 1, "effect": effect,
            "input": {
                "type":"object","additionalProperties":false,"required":["task","revision"],
                "properties":{"task":{"type":"string"},"revision":{"type":"string"}}
            },
            "output": {
                "type":"object","additionalProperties":false,"required":["status","count"],
                "properties":{
                    "status":{"type":"string","enum":["ok","empty","stale","denied","cancelled",
                            "failed","created","undone","missing","changed","unknown"]},
                    "count":{"type":"integer","minimum":0,"maximum":4294967295_u32}
                }
            }
        }))
        })
        .collect::<Vec<_>>();
    let m: Manifest = serde_json::from_value(json!({"id":app, "name":app, "actions":actions}))?;
    m.validate()?;
    Ok(m)
}

/// Resolve a closed set of actions once. Each later request is bound to the
/// discovered generation, so an application restart requires a fresh session.
pub async fn discover(client: &Client) -> Result<HashMap<Step, ActionDetail>> {
    let grant = client.access().await?;
    ensure!(grant.can_read && grant.can_write && grant.source == "executable");
    loop {
        let visible = client.search_apps("").await?;
        ensure!(visible.iter().all(|app| APPS.contains(&app.id.as_str())));
        if visible.len() == APPS.len() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }
    let mut catalog = HashMap::new();
    for step in Step::ALL {
        let (app, id, effect) = step.contract();
        let detail = client.describe_action(app, id).await?;
        ensure!(detail.app_id == app && detail.action_id == id && detail.version == 1);
        ensure!(detail.scope == Scope::Global && detail.effect == effect);
        catalog.insert(step, detail);
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contracts_expose_only_typed_task_references() -> Result<()> {
        let mut total = 0;
        for app in APPS {
            let m = manifest(app)?;
            for a in &m.actions {
                total += 1;
                m.check_value(&a.input, &json!({"task":"t","revision":"r"}))?;
                assert!(
                    m.check_value(&a.input, &json!({"task":"t","revision":"r","body":"x"}))
                        .is_err()
                );
                assert!(
                    m.check_value(&a.output, &json!({"status":"ok","count":0,"path":"x"}))
                        .is_err()
                );
            }
        }
        assert_eq!(total, 8);
        Ok(())
    }
}
