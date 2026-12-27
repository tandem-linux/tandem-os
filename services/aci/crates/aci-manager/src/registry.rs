use crate::{backends::Backend, config::Config, policy};
use aci_protocol::{Record, Scope};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone)]
pub struct Registration {
    pub record: Record,
    pub backend: Backend,
    pub stamp: Option<policy::Stamp>,
    exe_sha256: Option<String>,
}
pub struct Registry {
    pub apps: BTreeMap<String, Registration>,
}

impl Registry {
    pub fn load(config: &Config) -> Result<Self> {
        let persisted: Vec<Record> = policy::read("commands.json")?;
        let mut apps = BTreeMap::new();
        for mut r in persisted {
            r.manifest.validate()?;
            ensure!(r.on_demand, "InvalidPersistentProvider");
            r.available = r
                .manifest
                .fingerprint(Path::new(&r.source))
                .is_ok_and(|f| f == r.revision);
            r.allowed = false;
            r.generation = uuid::Uuid::new_v4().to_string();
            apps.insert(
                r.manifest.id.clone(),
                Registration {
                    stamp: std::fs::metadata(&r.source).ok().map(policy::Stamp::from),
                    exe_sha256: None,
                    record: r,
                    backend: Backend::Command,
                },
            );
        }
        let mut registry = Self { apps };
        registry.apply_policy(config);
        Ok(registry)
    }

    fn save_commands(apps: &BTreeMap<String, Registration>) -> Result<()> {
        let commands = apps
            .values()
            .filter(|entry| entry.record.on_demand)
            .map(|entry| &entry.record)
            .collect::<Vec<_>>();
        policy::write_private("commands.json", &commands)
    }

    pub fn refresh_commands(&mut self) -> bool {
        let mut changed = false;
        for entry in self
            .apps
            .values_mut()
            .filter(|e| e.record.on_demand && e.record.available)
        {
            let now = std::fs::metadata(&entry.record.source)
                .ok()
                .map(policy::Stamp::from);
            if now.is_none() || entry.stamp != now {
                entry.record.available = false;
                changed = true;
            }
        }
        changed
    }

    pub fn apply_policy(&mut self, config: &Config) -> bool {
        let mut changed = false;
        for entry in self.apps.values_mut() {
            changed |= entry.apply_policy(config);
        }
        changed
    }

    pub fn register(
        &mut self,
        mut r: Record,
        backend: Backend,
        stamp: policy::Stamp,
        config: &Config,
    ) -> Result<bool> {
        let id = r.manifest.id.clone();
        if r.on_demand {
            ensure!(
                r.manifest.instances.is_empty()
                    && r.manifest.actions.iter().all(|a| a.scope == Scope::Global),
                "OnDemandRequiresGlobalActions"
            );
        }
        let mut exe_sha256 = None;
        if let Some(old) = self.apps.get(&id) {
            ensure!(
                old.backend.owner() == backend.owner() && old.record.source == r.source,
                "IdAlreadyRegistered"
            );
            if old.record.revision == r.revision && old.stamp.as_ref() == Some(&stamp) {
                exe_sha256.clone_from(&old.exe_sha256);
                r.allowed = old.record.allowed;
                r.generation = old.record.generation.clone();
                if serde_json::to_value(&old.record)? == serde_json::to_value(&r)? {
                    return Ok(false);
                }
            }
        }
        let persistent = r.on_demand;
        let mut entry = Registration {
            exe_sha256,
            record: r,
            backend,
            stamp: Some(stamp),
        };
        entry.apply_policy(config);
        if persistent {
            let mut next = self.apps.clone();
            next.insert(id, entry);
            Self::save_commands(&next)?;
            self.apps = next;
        } else {
            self.apps.insert(id, entry);
        }
        Ok(true)
    }
    pub fn unregister(&mut self, id: &str, sender: &str) -> Result<()> {
        let app = self.apps.get(id).context("UnknownApplication")?;
        if let Some(owner) = app.backend.owner() {
            ensure!(owner == sender, "NotOwner");
            self.apps.remove(id);
        } else {
            let mut next = self.apps.clone();
            next.remove(id);
            Self::save_commands(&next)?;
            self.apps = next;
        }
        Ok(())
    }
    pub fn disconnected(&mut self, sender: &str) -> usize {
        let initial = self.apps.len();
        self.apps.retain(|_, a| a.backend.owner() != Some(sender));
        initial - self.apps.len()
    }
}

impl Registration {
    fn apply_policy(&mut self, config: &Config) -> bool {
        let r = &mut self.record;
        let allowed = config.is_provider_allowed(&r.manifest.id, &r.source, || {
            if self.exe_sha256.is_none() {
                let mut file = std::fs::File::open(&r.source).ok()?;
                if self.stamp.as_ref() != Some(&policy::Stamp::from(file.metadata().ok()?)) {
                    return None;
                }
                self.exe_sha256 = aci_protocol::file_sha256(&mut file).ok();
            }
            self.exe_sha256.clone()
        });
        let changed = r.allowed != allowed;
        r.allowed = allowed;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::Query;
    use aci_protocol::AccessGrant;
    use serde_json::json;

    #[test]
    fn discovery_finds_visible_actions_without_disclosing_hidden_ones() -> Result<()> {
        let id = "org.example.Files";
        let input =
            json!({"type":"object","properties":{},"required":[],"additionalProperties":false});
        let record: Record = serde_json::from_value(json!({
            "manifest":{"id":id,"name":"文件","description":"Workspace tools",
                "actions":[
                    {"id":"read","name":"读取","description":"Open a Document","input":input,"output":{"type":"string"}},
                    {"id":"overwrite","name":"覆盖","effect":"write","input":input,"output":{"type":"boolean"}},
                    {"id":"selection","name":"选区","scope":"instance","input":input,"output":{"type":"string"}},
                    {"id":"inactive","name":"不可用","enabled":false,"input":input,"output":{"type":"string"}}
                ]},
            "source":"/unused","generation":"current","revision":"1","allowed":true,
            "available":true,"on_demand":false
        }))?;
        record.manifest.validate()?;
        let entry = Registration {
            record,
            backend: Backend::Command,
            stamp: None,
            exe_sha256: None,
        };
        let registry = Registry {
            apps: BTreeMap::from([(id.into(), entry)]),
        };
        let mut grant = AccessGrant {
            client: None,
            source: "test".into(),
            can_read: true,
            can_write: false,
        };
        let discover = |q| registry.discover(&grant, q);
        for query in ["", "文件", "workspace", "  doCUMEnt  ", "READ", "读取"] {
            assert_eq!(
                discover(Query::Apps(query))?,
                json!([{"id":id,"name":"文件","description":"Workspace tools"}])
            );
        }
        let actions = discover(Query::Actions(id))?;
        assert_eq!(actions.as_array().unwrap().len(), 1);
        assert_eq!(actions[0]["id"], "read");
        assert!(actions[0].get("input").is_none() && actions[0].get("output").is_none());
        assert_eq!(discover(Query::Detail(id, "read"))?["input"], input);
        for (hidden, code) in [
            ("overwrite", "AccessDenied"),
            ("selection", "Unavailable"),
            ("inactive", "Unavailable"),
            ("missing", "UnknownAction"),
        ] {
            assert_eq!(discover(Query::Apps(hidden))?, json!([]));
            assert_eq!(discover(Query::Detail(id, hidden)).unwrap_err().code, code);
        }
        grant.can_read = false;
        assert_eq!(registry.discover(&grant, Query::Apps(id))?, json!([]));
        assert_eq!(
            registry
                .discover(&grant, Query::Actions(id))
                .unwrap_err()
                .code,
            "UnknownApplication"
        );
        Ok(())
    }
}
