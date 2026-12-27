//! ACI v1 wire types. No GUI, executor, or D-Bus types cross this boundary.
mod discovery;
mod error;
pub mod policy;
mod schema;
use anyhow::{Context, Result, ensure};
pub use discovery::{ActionDetail, ActionSummary, AppSummary};
pub use error::{CallError, LEGACY_DETAIL_BYTES, ProviderFailure, WriteOutcome};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs::File, io, path::Path};

/// Keep rare, potentially structured errors off the success path of RPC futures.
pub type CallResult<T = Value> = Result<T, Box<CallError>>;

pub const SERVICE: &str = "org.tandem.Aci1";
pub const PATH: &str = "/org/tandem/Aci1";
pub const PROVIDER_PATH: &str = "/org/tandem/Aci1/Provider";
pub const MAX_BYTES: usize = 1024 * 1024;
fn one() -> u32 {
    1
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default = "one")]
    pub protocol: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub entities: Vec<Entity>,
    #[serde(default)]
    pub instances: Vec<Instance>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: String,
    pub schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub id: String,
    pub label: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Global,
    Instance,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    #[default]
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub scope: Scope,
    #[serde(default)]
    pub effect: Effect,
    #[serde(default = "yes")]
    pub enabled: bool,
    pub input: Value,
    pub output: Value,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Discover,
    Read,
    Write,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessGrant {
    pub client: Option<String>,
    pub source: String,
    pub can_read: bool,
    pub can_write: bool,
}

impl AccessGrant {
    pub fn permits(&self, effect: Effect) -> bool {
        match effect {
            Effect::Read => self.can_read,
            Effect::Write => self.can_write,
        }
    }
}

pub fn file_sha256(file: &mut File) -> Result<String> {
    use std::io::Seek;
    file.rewind()?;
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub manifest: Manifest,
    pub revision: String,
    pub source: String,
    pub available: bool,
    #[serde(default, alias = "approved")]
    pub allowed: bool,
    pub on_demand: bool,
    // Unique runtime registration, independent of the stable contract fingerprint.
    pub generation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub request_id: String,
    pub app: String,
    pub action: String,
    pub version: u32,
    pub args: Value,
    pub instance: Option<String>,
    pub revision: Option<u64>,
    pub generation: String,
    pub timeout_ms: u64,
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        ensure!(
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                && seen.insert(id),
            "InvalidIdentifier: {id}"
        );
    }
    Ok(())
}

impl Manifest {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.protocol == 1, "UnsupportedProtocol");
        ensure!(
            !self.name.trim().is_empty() && !self.actions.is_empty(),
            "EmptyManifest"
        );
        unique(std::iter::once(self.id.as_str()))?;
        unique(self.actions.iter().map(|a| a.id.as_str()))?;
        unique(self.instances.iter().map(|i| i.id.as_str()))?;
        unique(self.entities.iter().map(|i| i.id.as_str()))?;
        let mut budget = 8192;
        for e in &self.entities {
            // Shared entities are also checked in the context of each use.
            self.check_schema(&e.schema, schema::Fields::AllowOptional, 0, &mut budget)?;
        }
        for a in &self.actions {
            ensure!(!a.name.trim().is_empty() && a.version > 0, "InvalidAction");
            ensure!(a.input["type"] == "object", "InvalidInputSchema");
            self.check_schema(&a.input, schema::Fields::AllowOptional, 0, &mut budget)?;
            self.check_schema(&a.output, schema::Fields::AllRequired, 0, &mut budget)?;
        }
        Ok(())
    }

    /// Preflight the caller's exact arguments. Omitted fields stay omitted.
    pub fn validate_request(&self, req: &Invocation) -> Result<&Action> {
        ensure!(
            self.id == req.app
                && (1..=128).contains(&req.request_id.len())
                && (1..=20000).contains(&req.timeout_ms),
            CallError::new(
                "InvalidRequest",
                "Check the application ID, request ID and timeout (1 to 20000 ms)."
            )
        );
        let action = self
            .actions
            .iter()
            .find(|a| a.id == req.action)
            .with_context(|| {
                CallError::new(
                    "UnknownAction",
                    "Refresh the application and choose an available action.",
                )
            })?;
        ensure!(
            action.enabled,
            CallError::new("Disabled", "This action is disabled.")
        );
        ensure!(
            req.version == action.version,
            CallError::new(
                "VersionMismatch",
                "Refresh the action to use its current version."
            )
        );
        match action.scope {
            Scope::Global => ensure!(
                req.instance.is_none() && req.revision.is_none(),
                CallError::new(
                    "UnexpectedInstance",
                    "Omit the instance and revision for a global action."
                )
            ),
            Scope::Instance => {
                let i = self
                    .instances
                    .iter()
                    .find(|i| Some(&i.id) == req.instance.as_ref())
                    .with_context(|| {
                        CallError::new(
                            "InstanceGone",
                            "Choose an instance from the current application listing.",
                        )
                    })?;
                ensure!(
                    req.revision == Some(i.revision),
                    CallError::new(
                        "StaleContext",
                        "The instance changed. Read the current context again."
                    )
                );
            }
        }
        self.check_value(&action.input, &req.args)
            .map_err(schema::invalid_arguments)?;
        Ok(action)
    }

    /// Runtime updates do not change an application's contract.
    pub fn contract_bytes(&self) -> Result<Vec<u8>> {
        let mut stable = self.clone();
        stable.instances.clear();
        for a in &mut stable.actions {
            a.enabled = true;
        }
        Ok(serde_json::to_vec(&stable)?)
    }

    /// The revision covers the binary and contracts, never a transient window or availability.
    pub fn fingerprint(&self, exe: &Path) -> Result<String> {
        let path = exe.canonicalize()?;
        self.fingerprint_file(&path, File::open(&path)?)
    }

    /// Use the same descriptor for verification and execution across package updates.
    pub fn fingerprint_file(&self, path: &Path, mut file: File) -> Result<String> {
        ensure!(
            path.is_absolute() && file.metadata()?.is_file(),
            "InvalidExecutable"
        );
        use std::io::Seek;
        file.rewind()?;
        let mut hash = Sha256::new();
        hash.update(self.contract_bytes()?);
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update([0]);
        io::copy(&mut file, &mut hash)?;
        Ok(format!("{:x}", hash.finalize()))
    }
}
