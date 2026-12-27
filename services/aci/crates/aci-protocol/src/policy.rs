//! Configuration schema shared by the offline editor and the manager.
//! Keep credentials out of Debug output and validation errors.
use crate::Access;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

#[derive(Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub policy: PolicyConfig,
    pub providers: Vec<ProviderRule>,
    pub clients: Vec<ClientRule>,
}

#[derive(Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct PolicyConfig {
    pub allow_all: bool,
    pub default_access: DefaultAccess,
}

#[derive(Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultAccess {
    #[default]
    Discover,
    Read,
    ReadWrite,
}

#[derive(PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderRule {
    pub id: String,
    pub executable: String,
    pub sha256: Option<String>,
}

#[derive(PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClientRule {
    pub name: String,
    pub executable: Option<String>,
    pub token: Option<String>,
    pub access: Vec<Access>,
    pub sha256: Option<String>,
}

fn check_path(path: &str, pin: Option<&str>) -> Result<()> {
    ensure!(
        Path::new(path).is_absolute() || path.starts_with("~/"),
        "ExpectedAbsolutePath"
    );
    if let Some(hex) = pin {
        ensure!(
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "InvalidSha256"
        );
    }
    Ok(())
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        for rule in &self.providers {
            super::unique(std::iter::once(rule.id.as_str()))?;
            ensure!(ids.insert(&rule.id), "DuplicateProvider");
            check_path(&rule.executable, rule.sha256.as_deref())?;
        }
        let mut names = BTreeSet::new();
        let mut tokens = BTreeSet::new();
        let mut paths = BTreeSet::new();
        for rule in &self.clients {
            ensure!(
                !rule.name.trim().is_empty() && names.insert(&rule.name),
                "InvalidOrDuplicateClientName"
            );
            match (&rule.executable, &rule.token) {
                (Some(path), None) => {
                    check_path(path, rule.sha256.as_deref())?;
                    ensure!(paths.insert(path), "DuplicateClientPath");
                }
                (None, Some(token)) => {
                    ensure!(
                        rule.sha256.is_none()
                            && !token.trim().is_empty()
                            && token.len() <= 4096
                            && token.trim() == token,
                        "InvalidClientToken"
                    );
                    ensure!(tokens.insert(token), "DuplicateClientToken");
                }
                _ => anyhow::bail!("SpecifyExactlyOneCredential"),
            }
        }
        Ok(())
    }
}
