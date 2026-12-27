use crate::policy::Stamp;
use aci_protocol::{
    Access, AccessGrant,
    policy::{Config as Document, DefaultAccess},
};
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};
use subtle::ConstantTimeEq;

// Session keys are never persisted. Compare fixed-size digests even for
// user-supplied credentials of different lengths.
pub type Token = [u8; 32];
pub fn token_key(token: &str) -> Token {
    Sha256::digest(token.as_bytes()).into()
}

#[derive(Default, PartialEq, Eq)]
pub struct Config {
    doc: Document,
    tokens: Vec<(Token, AccessGrant)>,
}

fn normalize(path: &mut String) -> bool {
    let full = match path.strip_prefix("~/") {
        Some(rest) => env::var_os("HOME").map(|home| PathBuf::from(home).join(rest)),
        None => Some(PathBuf::from(&*path)),
    };
    if let Some(real) = full.and_then(|p| p.canonicalize().ok())
        && real.is_file()
        && let Some(s) = real.to_str()
    {
        *path = s.into();
        return true;
    }
    tracing::warn!(event = "policy.missing_executable", path = %path);
    false
}

fn matches_pin(pin: Option<&str>, sha256: impl FnOnce() -> Option<String>) -> bool {
    pin.is_none_or(|expected| sha256().as_deref() == Some(expected))
}

fn grant(name: &str, source: &str, access: &[Access]) -> AccessGrant {
    AccessGrant {
        client: Some(name.into()),
        source: source.into(),
        can_read: access.contains(&Access::Read),
        can_write: access.contains(&Access::Write),
    }
}

impl Config {
    fn parse(raw: &str) -> Result<Self> {
        // A TOML diagnostic includes input lines, which can contain secrets.
        let mut doc: Document = toml::from_str(raw).map_err(|e| {
            anyhow::anyhow!(
                "invalid config.toml at byte {}",
                e.span().map_or(0, |s| s.start)
            )
        })?;
        doc.validate()?;
        doc.providers.retain_mut(|p| normalize(&mut p.executable));
        let mut tokens = Vec::new();
        doc.clients.retain_mut(|c| {
            if let Some(token) = c.token.take() {
                tokens.push((token_key(&token), grant(&c.name, "token", &c.access)));
                false
            } else {
                c.executable.as_mut().is_some_and(normalize)
            }
        });
        doc.validate()?;
        Ok(Self { doc, tokens })
    }

    pub fn is_provider_allowed(
        &self,
        id: &str,
        source: &str,
        digest: impl FnOnce() -> Option<String>,
    ) -> bool {
        self.doc.policy.allow_all
            || self
                .doc
                .providers
                .iter()
                .find(|p| p.id == id && p.executable == source)
                .is_some_and(|p| matches_pin(p.sha256.as_deref(), digest))
    }

    pub fn authenticate(&self, key: &Token) -> Option<AccessGrant> {
        let mut result = None;
        for (stored, grant) in &self.tokens {
            if bool::from(stored.ct_eq(key)) {
                result = Some(grant.clone());
            }
        }
        result
    }

    pub fn has_native_clients(&self) -> bool {
        !self.doc.clients.is_empty()
    }

    pub fn summary(&self) -> (bool, &'static str, usize, usize) {
        let default_access = match self.doc.policy.default_access {
            DefaultAccess::Discover => "discover",
            DefaultAccess::Read => "read",
            DefaultAccess::ReadWrite => "read_write",
        };
        (
            self.doc.policy.allow_all,
            default_access,
            self.doc.providers.len(),
            self.doc.clients.len() + self.tokens.len(),
        )
    }

    pub fn resolve_access(
        &self,
        token: Option<&Token>,
        caller_exe: Option<&Path>,
        digest: impl FnOnce() -> Option<String>,
    ) -> AccessGrant {
        if let Some(token) = token {
            if let Some(access) = self.authenticate(token) {
                return access;
            }
        } else if let Some(path) = caller_exe.and_then(Path::to_str)
            && let Some(client) = self
                .doc
                .clients
                .iter()
                .find(|c| c.executable.as_deref() == Some(path))
            && matches_pin(client.sha256.as_deref(), digest)
        {
            return grant(&client.name, "executable", &client.access);
        }
        let access = &self.doc.policy.default_access;
        AccessGrant {
            client: None,
            source: "default".into(),
            can_read: *access != DefaultAccess::Discover,
            can_write: *access == DefaultAccess::ReadWrite,
        }
    }
}

pub struct ConfigStore {
    path: PathBuf,
    stamp: Option<Stamp>,
    pub current: Config,
}

impl ConfigStore {
    pub fn load(path: PathBuf) -> Self {
        let mut store = Self {
            path,
            stamp: None,
            current: Config::default(),
        };
        if let Err(e) = store.force_reload() {
            tracing::warn!(
                event = "policy.load_failed",
                fallback = "closed",
                error = %e
            );
        }
        store
    }

    fn stamp(&self) -> Result<Option<Stamp>> {
        match fs::metadata(&self.path) {
            Ok(meta) => Ok(Some(Stamp::from(meta))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn reload_if_changed(&mut self) -> bool {
        if self.stamp().is_ok_and(|stamp| self.stamp == stamp) {
            return false;
        }
        self.force_reload().unwrap_or_else(|e| {
            tracing::warn!(
                event = "policy.reload_failed",
                fallback = "previous",
                error = %e
            );
            false
        })
    }

    pub fn force_reload(&mut self) -> Result<bool> {
        self.stamp = self.stamp()?;
        let next = if self.stamp.is_some() {
            Config::parse(&fs::read_to_string(&self.path).context("cannot read config.toml")?)?
        } else {
            Config::default()
        };
        let changed = next != self.current;
        self.current = next;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_by_default_and_tolerates_missing_apps() -> Result<()> {
        let conf = Config::parse("")?;
        assert!(!conf.is_provider_allowed("app", "/bin/x", || panic!()));
        assert!(!conf.resolve_access(None, None, || panic!()).can_read);
        let conf = Config::parse(
            "[[providers]]\nid='app'\nexecutable='/nonexistent/aci-app'\n[policy]\nallow_all=true",
        )?;
        assert!(conf.is_provider_allowed("app", "/bin/x", || panic!()));
        assert!(!conf.resolve_access(None, None, || panic!()).can_write);
        for extra in [
            "",
            "executable='/bin/sh'\ntoken='x'",
            "token='x'\nsha256='bad'",
            "token='x'\nacess=[]",
        ] {
            assert!(
                Config::parse(&format!("[[clients]]\nname='a'\naccess=['read']\n{extra}")).is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn reload_preserves_good_rules_and_rechecks_existing_session() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("config.toml");
        fs::write(&path, "typo = 'secret'")?;
        let mut store = ConfigStore::load(path.clone());
        let key = token_key("session");
        let access = |s: &ConfigStore| s.current.resolve_access(Some(&key), None, || panic!());
        assert!(!access(&store).can_read);
        let rule = "[[clients]]\nname='a'\ntoken='session'\naccess=['read','write']";
        fs::write(&path, rule)?;
        assert!(store.reload_if_changed());
        assert!(access(&store).can_write);
        fs::write(&path, "token='secret")?;
        assert!(!store.reload_if_changed());
        assert!(access(&store).can_write);
        assert!(
            !store
                .force_reload()
                .unwrap_err()
                .to_string()
                .contains("secret")
        );
        fs::write(&path, rule.replace(",'write'", ""))?;
        assert!(store.reload_if_changed());
        assert!(access(&store).can_read && !access(&store).can_write);
        fs::remove_file(path)?;
        assert!(store.reload_if_changed());
        assert_eq!(access(&store).source, "default");
        Ok(())
    }

    #[test]
    fn pins_are_optional_and_token_takes_precedence() -> Result<()> {
        let exe = std::env::current_exe()?;
        let digest = "a".repeat(64);
        let conf = Config::parse(&format!(
            "[[providers]]\nid='app'\nexecutable={exe:?}\nsha256='{digest}'\n[[clients]]\nname='native'\nexecutable={exe:?}\naccess=['read']"
        ))?;
        assert!(conf.is_provider_allowed("app", exe.to_str().unwrap(), || Some(digest)));
        assert!(!conf.is_provider_allowed("app", exe.to_str().unwrap(), || None));
        assert!(conf.resolve_access(None, Some(&exe), || panic!()).can_read);
        assert!(
            !conf
                .resolve_access(Some(&token_key("removed")), Some(&exe), || panic!())
                .can_read
        );
        Ok(())
    }
}
