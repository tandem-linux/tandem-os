//! Backend domain service for TandemOS `keyring` (`密码与密钥`) built-in application.
//!
//! Provides pure-safe-Rust (`#![forbid(unsafe_code)]`) inspection and management for:
//! - Keyring & crypto daemon/tool probes (`gnome-keyring-daemon`, `secret-tool`, `ssh-agent`, `gpg`, `~/.ssh`)
//! - SSH key inventory (`.pub` + private key pairing, permissions audit, `ssh-keygen -lf` fingerprints)
//! - Non-overwriting Ed25519 SSH key generation and `0600` permission hardening
//! - GPG public key inventory (`gpg --list-keys --with-colons`)
//! - Saved NetworkManager connection metadata (`nmcli`, strictly metadata-only without plaintext secrets)
//! - Local GNOME Keyring vault file metadata and `secret-tool search --all` metadata lookup (stripping secrets)

use crate::{
    files::home_dir,
    system_status::{CommandError, command_with_timeout},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

const CMD_TIMEOUT: Duration = Duration::from_secs(3);
const KEYGEN_TIMEOUT: Duration = Duration::from_secs(5);

const IGNORED_SSH_FILES: &[&str] = &[
    "authorized_keys",
    "authorized_keys2",
    "config",
    "environment",
    "known_hosts",
    "known_hosts.old",
    "rc",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceAvailability {
    Running,
    Installed,
    #[default]
    Missing,
}

impl ServiceAvailability {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "运行中",
            Self::Installed => "已安装未运行",
            Self::Missing => "未安装",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshDirStatus {
    pub path: PathBuf,
    pub exists: bool,
    pub mode: Option<u32>,
    pub permissions_secure: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshAgentStatus {
    pub socket_path: Option<PathBuf>,
    pub socket_exists: bool,
    pub loaded_keys: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultStatus {
    pub gnome_keyring: ServiceAvailability,
    pub secret_tool_available: bool,
    pub ssh_keygen_available: bool,
    pub gpg_available: bool,
    pub nmcli_available: bool,
    pub ssh_dir: SshDirStatus,
    pub ssh_agent: SshAgentStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSshPubKey {
    pub key_type: String,
    pub key_data: String,
    pub comment: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshFingerprint {
    pub bits: Option<u32>,
    pub hash: String,
    pub comment: String,
    pub algorithm: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SshPermissionStatus {
    Secure(u32),
    TooPermissive(u32),
    PublicOnly,
}

impl SshPermissionStatus {
    pub fn badge_label(self) -> String {
        match self {
            Self::Secure(mode) => format!("安全 {mode:04o}"),
            Self::TooPermissive(mode) => format!("权限过宽 {mode:04o}"),
            Self::PublicOnly => "仅公钥".into(),
        }
    }

    pub fn is_warning(self) -> bool {
        matches!(self, Self::TooPermissive(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshKeyInfo {
    pub name: String,
    pub key_type: String,
    pub comment: String,
    pub bits: Option<u32>,
    pub fingerprint: String,
    pub public_key: String,
    pub pub_path: Option<PathBuf>,
    pub private_path: Option<PathBuf>,
    pub permission: SshPermissionStatus,
}

impl SshKeyInfo {
    pub fn algorithm_badge(&self) -> &'static str {
        match self.key_type.to_ascii_lowercase().as_str() {
            "ssh-ed25519" | "ed25519" => "ED25519",
            "sk-ssh-ed25519@openssh.com" | "ed25519-sk" => "ED25519-SK",
            "ssh-rsa" | "rsa" => "RSA",
            "ecdsa-sha2-nistp256"
            | "ecdsa-sha2-nistp384"
            | "ecdsa-sha2-nistp521"
            | "ecdsa" => "ECDSA",
            "sk-ecdsa-sha2-nistp256@openssh.com" | "ecdsa-sk" => "ECDSA-SK",
            "ssh-dss" | "dsa" => "DSA",
            _ => "SSH",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpgKeyInfo {
    pub key_id: String,
    pub fingerprint: String,
    pub algorithm: String,
    pub bits: Option<u32>,
    pub primary_uid: String,
    pub name: String,
    pub email: String,
    pub uids: Vec<String>,
    pub created: String,
    pub expires: String,
    pub validity: String,
    pub expired: bool,
    pub revoked: bool,
}

impl GpgKeyInfo {
    pub fn formatted_fingerprint(&self) -> String {
        format_gpg_fingerprint(&self.fingerprint)
    }

    pub fn status_label(&self) -> &'static str {
        if self.revoked {
            "已吊销"
        } else if self.expired {
            "已过期"
        } else {
            "有效"
        }
    }

    pub fn algorithm_badge(&self) -> String {
        match self.bits {
            Some(bits) if bits > 0 => format!("{} {bits}", self.algorithm),
            _ => self.algorithm.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkProfileKind {
    Wifi,
    Vpn,
    WireGuard,
    Ethernet,
    Bluetooth,
    Other,
}

impl NetworkProfileKind {
    pub fn from_nmcli_type(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "802-11-wireless" | "wifi" => Self::Wifi,
            "vpn" => Self::Vpn,
            "wireguard" => Self::WireGuard,
            "802-3-ethernet" | "ethernet" => Self::Ethernet,
            "bluetooth" => Self::Bluetooth,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wifi => "Wi-Fi",
            Self::Vpn => "VPN",
            Self::WireGuard => "WireGuard",
            Self::Ethernet => "以太网",
            Self::Bluetooth => "蓝牙",
            Self::Other => "其他",
        }
    }

    fn sort_rank(self) -> u8 {
        match self {
            Self::Wifi => 0,
            Self::Vpn => 1,
            Self::WireGuard => 2,
            Self::Ethernet => 3,
            Self::Bluetooth => 4,
            Self::Other => 5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkProfileInfo {
    pub name: String,
    pub raw_type: String,
    pub kind: NetworkProfileKind,
    pub uuid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretItemMeta {
    pub object_path: String,
    pub label: String,
    pub schema: String,
    pub created: String,
    pub modified: String,
    pub attributes: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalVaultFile {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub mode: Option<u32>,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityCheckLevel {
    Pass,
    Warn,
    Info,
}

impl SecurityCheckLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pass => "安全",
            Self::Warn => "需关注",
            Self::Info => "提示",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityCheckItem {
    pub id: &'static str,
    pub title: String,
    pub detail: String,
    pub level: SecurityCheckLevel,
}

#[derive(Clone, Debug, Default)]
pub struct KeyringSnapshot {
    pub status: VaultStatus,
    pub ssh_keys: Vec<SshKeyInfo>,
    pub gpg_keys: Vec<GpgKeyInfo>,
    pub network_profiles: Vec<NetworkProfileInfo>,
    pub local_vaults: Vec<LocalVaultFile>,
    pub checklist: Vec<SecurityCheckItem>,
}

impl KeyringSnapshot {
    /// Collect a complete live snapshot from local filesystem & CLI tools.
    /// Intended to be invoked on a background worker thread, never on the UI thread.
    pub fn load() -> Self {
        let ssh_dir = default_ssh_dir();
        let keyrings_dir = default_keyrings_dir();
        let status = probe_vault_status();
        let ssh_keys = scan_ssh_keys(&ssh_dir);
        let gpg_keys = if status.gpg_available {
            list_gpg_keys()
        } else {
            Vec::new()
        };
        let network_profiles = if status.nmcli_available {
            list_saved_network_profiles()
        } else {
            Vec::new()
        };
        let local_vaults = scan_local_keyrings(&keyrings_dir);
        let checklist = build_security_checklist(&status, &ssh_keys, &gpg_keys);
        Self {
            status,
            ssh_keys,
            gpg_keys,
            network_profiles,
            local_vaults,
            checklist,
        }
    }
}

pub fn default_ssh_dir() -> PathBuf {
    home_dir().join(".ssh")
}

pub fn default_keyrings_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("keyrings")
}

/// Probe keyring daemon, CLI tools, `~/.ssh` directory permissions, and `ssh-agent`.
pub fn probe_vault_status() -> VaultStatus {
    let ssh_dir = default_ssh_dir();
    let ssh_auth_sock = env::var_os("SSH_AUTH_SOCK").map(PathBuf::from);
    let gnome_installed = find_executable_in_path("gnome-keyring-daemon").is_some();
    let gnome_running =
        env::var_os("GNOME_KEYRING_CONTROL").is_some() || is_process_running("gnome-keyring-daemon");
    let gnome_keyring = if gnome_running {
        ServiceAvailability::Running
    } else if gnome_installed {
        ServiceAvailability::Installed
    } else {
        ServiceAvailability::Missing
    };

    let ssh_agent = probe_ssh_agent(ssh_auth_sock);

    VaultStatus {
        gnome_keyring,
        secret_tool_available: find_executable_in_path("secret-tool").is_some(),
        ssh_keygen_available: find_executable_in_path("ssh-keygen").is_some(),
        gpg_available: find_executable_in_path("gpg").is_some(),
        nmcli_available: find_executable_in_path("nmcli").is_some(),
        ssh_dir: inspect_ssh_dir(&ssh_dir),
        ssh_agent,
    }
}

pub fn inspect_ssh_dir(ssh_dir: &Path) -> SshDirStatus {
    if !ssh_dir.is_dir() {
        return SshDirStatus {
            path: ssh_dir.to_path_buf(),
            exists: false,
            mode: None,
            permissions_secure: false,
        };
    }
    let mode = fs::metadata(ssh_dir)
        .ok()
        .map(|m| m.permissions().mode() & 0o777);
    let permissions_secure = mode.is_some_and(|m| m & 0o077 == 0);
    SshDirStatus {
        path: ssh_dir.to_path_buf(),
        exists: true,
        mode,
        permissions_secure,
    }
}

fn probe_ssh_agent(socket_path: Option<PathBuf>) -> SshAgentStatus {
    let socket_exists = socket_path.as_ref().is_some_and(|p| p.exists());
    let loaded_keys = if socket_exists {
        match command_with_timeout("ssh-add", &["-l"], CMD_TIMEOUT) {
            Ok(out) => {
                let count = out
                    .stdout
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .count();
                Some(count)
            }
            Err(CommandError::Failed { code: Some(1), .. }) => Some(0),
            Err(_) => None,
        }
    } else {
        None
    };
    SshAgentStatus {
        socket_path,
        socket_exists,
        loaded_keys,
    }
}

fn find_executable_in_path(program: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && meta.permissions().mode() & 0o111 != 0
        {
            return Some(candidate);
        }
    }
    None
}

fn is_process_running(name: &str) -> bool {
    let Ok(proc_entries) = fs::read_dir("/proc") else {
        return false;
    };
    let short_comm: String = name.chars().take(15).collect();
    for entry in proc_entries.flatten() {
        let pid_name = entry.file_name();
        let Some(pid_str) = pid_name.to_str() else {
            continue;
        };
        if !pid_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let path = entry.path();
        if let Ok(comm) = fs::read_to_string(path.join("comm"))
            && comm.trim() == short_comm
        {
            return true;
        }
        if let Ok(cmdline) = fs::read(path.join("cmdline")) {
            let text = String::from_utf8_lossy(&cmdline);
            if text.split('\0').any(|arg| {
                Path::new(arg)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .is_some_and(|f| f == name)
            }) {
                return true;
            }
        }
    }
    false
}

/// Pure parser for an OpenSSH `.pub` file line (`<type> <base64> [comment]`).
pub fn parse_ssh_public_key(content: &str) -> Option<ParsedSshPubKey> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut iter = line.split_whitespace();
        let key_type = iter.next()?;
        if !is_known_ssh_key_type(key_type) {
            continue;
        }
        let key_data = iter.next()?;
        if key_data.len() < 8 {
            continue;
        }
        let after_type = line.strip_prefix(key_type)?.trim_start();
        let comment = after_type
            .strip_prefix(key_data)
            .map(str::trim)
            .unwrap_or_default()
            .to_string();
        return Some(ParsedSshPubKey {
            key_type: key_type.to_string(),
            key_data: key_data.to_string(),
            comment,
        });
    }
    None
}

fn is_known_ssh_key_type(token: &str) -> bool {
    token.starts_with("ssh-") || token.starts_with("ecdsa-") || token.starts_with("sk-")
}

/// Pure parser for `ssh-keygen -lf <path>` output.
///
/// Examples:
/// - `256 SHA256:abcdef1234567890 user@host (ED25519)`
/// - `3072 SHA256:xyz123 no comment (RSA)`
/// - `256 SHA256:abc123 (ED25519)`
pub fn parse_ssh_fingerprint(output: &str) -> Option<SshFingerprint> {
    let line = output.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut parts = line.split_whitespace();
    let first = parts.next()?;
    let (bits, hash) = if let Ok(bit_len) = first.parse::<u32>() {
        let hash = parts.next()?;
        (Some(bit_len), hash)
    } else {
        (None, first)
    };
    if !hash.contains(':') {
        return None;
    }

    let hash_pos = line.find(hash)?;
    let rest = line[hash_pos + hash.len()..].trim();

    let (raw_comment, algorithm) = if let Some(stripped) = rest.strip_suffix(')')
        && let Some((before, alg)) = stripped.rsplit_once('(')
    {
        (before.trim(), alg.trim().to_string())
    } else {
        (rest, String::new())
    };

    let comment = if raw_comment.eq_ignore_ascii_case("no comment") {
        String::new()
    } else {
        raw_comment.to_string()
    };

    Some(SshFingerprint {
        bits,
        hash: hash.to_string(),
        comment,
        algorithm,
    })
}

/// Scan `ssh_dir` (typically `~/.ssh`) for `.pub` and private key pairs.
pub fn scan_ssh_keys(ssh_dir: &Path) -> Vec<SshKeyInfo> {
    let Ok(rd) = fs::read_dir(ssh_dir) else {
        return Vec::new();
    };

    let mut file_names = BTreeSet::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if let Some(name) = entry.file_name().to_str() {
            file_names.insert(name.to_string());
        }
    }

    let mut keys = Vec::new();
    let mut handled_private = BTreeSet::new();

    for name in &file_names {
        let Some(stem) = name.strip_suffix(".pub") else {
            continue;
        };
        if stem.is_empty() {
            continue;
        }
        let pub_path = ssh_dir.join(name);
        let Ok(content) = fs::read_to_string(&pub_path) else {
            continue;
        };
        let Some(parsed) = parse_ssh_public_key(&content) else {
            continue;
        };
        let priv_candidate = ssh_dir.join(stem);
        let (private_path, permission) = if file_names.contains(stem) && priv_candidate.is_file() {
            handled_private.insert(stem.to_string());
            let perm = inspect_private_key_permission(&priv_candidate);
            (Some(priv_candidate), perm)
        } else {
            (None, SshPermissionStatus::PublicOnly)
        };

        let fp = read_ssh_fingerprint(&pub_path);
        let (bits, fingerprint) = match fp {
            Some(parsed_fp) => (parsed_fp.bits, parsed_fp.hash),
            None => (None, "未获取指纹".into()),
        };

        keys.push(SshKeyInfo {
            name: stem.to_string(),
            key_type: parsed.key_type,
            comment: parsed.comment,
            bits,
            fingerprint,
            public_key: content.trim().to_string(),
            pub_path: Some(pub_path),
            private_path,
            permission,
        });
    }

    // Detect standalone private keys that have no accompanying `.pub` file.
    for name in &file_names {
        if name.ends_with(".pub")
            || name.ends_with(".old")
            || name.ends_with(".bak")
            || IGNORED_SSH_FILES.contains(&name.as_str())
            || handled_private.contains(name)
        {
            continue;
        }
        let candidate = ssh_dir.join(name);
        if !looks_like_private_key_file(&candidate) {
            continue;
        }
        let permission = inspect_private_key_permission(&candidate);
        let fp = read_ssh_fingerprint(&candidate);
        let (bits, fingerprint, key_type, comment) = match fp {
            Some(parsed_fp) => (
                parsed_fp.bits,
                parsed_fp.hash,
                if parsed_fp.algorithm.is_empty() {
                    "ssh".into()
                } else {
                    parsed_fp.algorithm
                },
                parsed_fp.comment,
            ),
            None => (None, "缺少 .pub 文件，无法读取指纹".into(), "ssh".into(), String::new()),
        };
        keys.push(SshKeyInfo {
            name: name.clone(),
            key_type,
            comment,
            bits,
            fingerprint,
            public_key: String::new(),
            pub_path: None,
            private_path: Some(candidate),
            permission,
        });
    }

    keys.sort_by_key(|a| a.name.to_ascii_lowercase());
    keys
}

fn inspect_private_key_permission(path: &Path) -> SshPermissionStatus {
    let mode = fs::metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0o600);
    if mode & 0o077 == 0 {
        SshPermissionStatus::Secure(mode)
    } else {
        SshPermissionStatus::TooPermissive(mode)
    }
}

fn looks_like_private_key_file(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(96)]);
    head.lines().next().is_some_and(|line| {
        let trimmed = line.trim();
        trimmed.starts_with("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----")
    })
}

fn read_ssh_fingerprint(path: &Path) -> Option<SshFingerprint> {
    let path_str = path.to_str()?;
    let out = command_with_timeout("ssh-keygen", &["-lf", path_str], CMD_TIMEOUT).ok()?;
    parse_ssh_fingerprint(&out.stdout)
}

/// Harden a private SSH key file permission to `0600`.
pub fn fix_ssh_key_permissions(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("私钥文件不存在: {}", path.display()));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("修改权限为 0600 失败: {e}"))
}

/// Validate a new SSH key basename to prevent path traversal or invalid filenames.
pub fn validate_ssh_key_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("密钥名称不能为空".into());
    }
    if trimmed.len() > 64 {
        return Err("密钥名称过长（最多 64 个字符）".into());
    }
    if trimmed.starts_with('.') || trimmed.contains("..") {
        return Err("密钥名称不能以点号开头或包含 ..".into());
    }
    if trimmed.ends_with(".pub") {
        return Err("请填写密钥基础名称，无需包含 .pub 后缀".into());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err("密钥名称仅支持字母、数字、下划线、连字符与点号".into());
    }
    Ok(trimmed.to_string())
}

/// Verify that neither `<ssh_dir>/<name>` nor `<ssh_dir>/<name>.pub` exists.
pub fn check_ssh_key_target_available(ssh_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let clean = validate_ssh_key_name(name)?;
    let target = ssh_dir.join(&clean);
    let target_pub = ssh_dir.join(format!("{clean}.pub"));
    if target.exists() || target_pub.exists() {
        return Err(format!("密钥 {clean} 已存在，已拒绝覆盖"));
    }
    Ok(target)
}

/// Generate a new Ed25519 SSH key pair in `ssh_dir` via `ssh-keygen`, strictly refusing overwrite.
pub fn generate_ed25519_key(
    ssh_dir: &Path,
    name: &str,
    comment: &str,
) -> Result<SshKeyInfo, String> {
    let target = check_ssh_key_target_available(ssh_dir, name)?;
    let clean_name = target
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(name)
        .to_string();

    if !ssh_dir.exists() {
        fs::create_dir_all(ssh_dir).map_err(|e| format!("创建 SSH 目录失败: {e}"))?;
        let _ = fs::set_permissions(ssh_dir, fs::Permissions::from_mode(0o700));
    }

    let target_str = target
        .to_str()
        .ok_or_else(|| "SSH 密钥路径包含无效 UTF-8 字符".to_string())?;
    let clean_comment = comment.trim();

    command_with_timeout(
        "ssh-keygen",
        &[
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            clean_comment,
            "-f",
            target_str,
        ],
        KEYGEN_TIMEOUT,
    )
    .map_err(|err| match err {
        CommandError::Unavailable(_) => "系统未安装 ssh-keygen（openssh-client）".into(),
        other => format!("生成 Ed25519 密钥失败: {other}"),
    })?;

    let _ = fix_ssh_key_permissions(&target);

    let pub_path = ssh_dir.join(format!("{clean_name}.pub"));
    let pub_content =
        fs::read_to_string(&pub_path).map_err(|e| format!("读取生成的公钥失败: {e}"))?;
    let parsed = parse_ssh_public_key(&pub_content).unwrap_or(ParsedSshPubKey {
        key_type: "ssh-ed25519".into(),
        key_data: String::new(),
        comment: clean_comment.to_string(),
    });
    let fp = read_ssh_fingerprint(&pub_path);
    let (bits, fingerprint) = match fp {
        Some(parsed_fp) => (parsed_fp.bits, parsed_fp.hash),
        None => (Some(256), "未获取指纹".into()),
    };

    Ok(SshKeyInfo {
        name: clean_name,
        key_type: parsed.key_type,
        comment: parsed.comment,
        bits,
        fingerprint,
        public_key: pub_content.trim().to_string(),
        pub_path: Some(pub_path),
        private_path: Some(target.clone()),
        permission: inspect_private_key_permission(&target),
    })
}

/// List GPG public keys via `gpg --list-keys --with-colons`.
pub fn list_gpg_keys() -> Vec<GpgKeyInfo> {
    match command_with_timeout("gpg", &["--list-keys", "--with-colons"], CMD_TIMEOUT) {
        Ok(out) => parse_gpg_colons(&out.stdout),
        Err(_) => Vec::new(),
    }
}

/// Pure parser for `gpg --list-keys --with-colons` output.
pub fn parse_gpg_colons(input: &str) -> Vec<GpgKeyInfo> {
    let mut keys: Vec<GpgKeyInfo> = Vec::new();
    let mut in_subkey = false;

    for raw_line in input.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(':').collect();
        let Some(&record_type) = fields.first() else {
            continue;
        };

        match record_type {
            "pub" => {
                in_subkey = false;
                let validity = fields.get(1).copied().unwrap_or_default().to_string();
                let bits = fields.get(2).and_then(|s| s.parse::<u32>().ok());
                let algo_id = fields.get(3).copied().unwrap_or_default();
                let curve = fields.get(16).copied().unwrap_or_default();
                let algorithm = gpg_algorithm_name(algo_id, curve);
                let key_id = fields.get(4).copied().unwrap_or_default().to_string();
                let created = format_gpg_date(fields.get(5).copied().unwrap_or_default());
                let expires = format_gpg_date(fields.get(6).copied().unwrap_or_default());
                let expired = validity == "e";
                let revoked = validity == "r";
                keys.push(GpgKeyInfo {
                    key_id,
                    fingerprint: String::new(),
                    algorithm,
                    bits,
                    primary_uid: String::new(),
                    name: String::new(),
                    email: String::new(),
                    uids: Vec::new(),
                    created,
                    expires,
                    validity,
                    expired,
                    revoked,
                });
            }
            "sub" => {
                in_subkey = true;
            }
            "fpr" if !in_subkey => {
                if let Some(current) = keys.last_mut()
                    && current.fingerprint.is_empty()
                    && let Some(fpr) = fields.get(9).copied()
                    && !fpr.is_empty()
                {
                    current.fingerprint = fpr.to_string();
                }
            }
            "uid" => {
                if let Some(current) = keys.last_mut()
                    && let Some(raw_uid) = fields.get(9).copied()
                    && !raw_uid.is_empty()
                {
                    let uid_validity = fields.get(1).copied().unwrap_or_default();
                    let uid = unescape_gpg_field(raw_uid);
                    let is_revoked_uid = uid_validity == "r";
                    if current.primary_uid.is_empty() && !is_revoked_uid {
                        let (name, email) = split_uid_name_email(&uid);
                        current.primary_uid = uid.clone();
                        current.name = name;
                        current.email = email;
                    }
                    current.uids.push(uid);
                }
            }
            _ => {}
        }
    }

    // Fallback if a key only had revoked UIDs
    for key in &mut keys {
        if key.primary_uid.is_empty()
            && let Some(first_uid) = key.uids.first().cloned()
        {
            let (name, email) = split_uid_name_email(&first_uid);
            key.primary_uid = first_uid;
            key.name = name;
            key.email = email;
        }
    }

    keys
}

fn gpg_algorithm_name(id: &str, curve: &str) -> String {
    match id {
        "1" | "2" | "3" => "RSA".into(),
        "16" | "20" => "Elgamal".into(),
        "17" => "DSA".into(),
        "18" => {
            if curve.is_empty() {
                "ECDH".into()
            } else {
                format!("ECDH/{curve}")
            }
        }
        "19" => {
            if curve.is_empty() {
                "ECDSA".into()
            } else {
                format!("ECDSA/{curve}")
            }
        }
        "22" => {
            if curve.is_empty() {
                "EdDSA".into()
            } else {
                format!("EdDSA/{curve}")
            }
        }
        "" => "未知".into(),
        other => format!("ALG-{other}"),
    }
}

fn unescape_gpg_field(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'x' if i + 3 < bytes.len() => {
                    if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 2]), hex_nibble(bytes[i + 3]))
                    {
                        out.push((hi << 4) | lo);
                        i += 4;
                        continue;
                    }
                    out.push(bytes[i]);
                    i += 1;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                }
                other => {
                    out.push(other);
                    i += 2;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn split_uid_name_email(uid: &str) -> (String, String) {
    if let Some(open) = uid.rfind('<')
        && let Some(close_rel) = uid[open + 1..].find('>')
    {
        let email = uid[open + 1..open + 1 + close_rel].trim().to_string();
        let name = uid[..open].trim().to_string();
        return (name, email);
    }
    (uid.trim().to_string(), String::new())
}

pub fn format_gpg_date(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "永不过期".into();
    }
    if trimmed.is_ascii()
        && trimmed.len() >= 10
        && trimmed.as_bytes()[4] == b'-'
        && trimmed.as_bytes()[7] == b'-'
    {
        return trimmed[..10].to_string();
    }
    if let Ok(secs) = trimmed.parse::<i64>() {
        let days = secs.div_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        return format!("{year:04}-{month:02}-{day:02}");
    }
    trimmed.to_string()
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

pub fn format_gpg_fingerprint(fpr: &str) -> String {
    let chars: Vec<char> = fpr
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    chars
        .chunks(4)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// List saved NetworkManager connection metadata (never reads or displays plaintext secrets).
pub fn list_saved_network_profiles() -> Vec<NetworkProfileInfo> {
    match command_with_timeout(
        "nmcli",
        &["-t", "-f", "NAME,TYPE,UUID", "connection", "show"],
        CMD_TIMEOUT,
    ) {
        Ok(out) => parse_nmcli_profiles(&out.stdout),
        Err(_) => Vec::new(),
    }
}

/// Pure parser for `nmcli -t -f NAME,TYPE,UUID connection show`.
pub fn parse_nmcli_profiles(output: &str) -> Vec<NetworkProfileInfo> {
    let mut profiles = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let fields = split_nmcli_terse_fields(trimmed);
        if fields.len() < 3 {
            continue;
        }
        let name = fields[0].clone();
        let raw_type = fields[1].clone();
        let uuid = fields[2].clone();
        if name.is_empty() || uuid.is_empty() {
            continue;
        }
        let kind = NetworkProfileKind::from_nmcli_type(&raw_type);
        profiles.push(NetworkProfileInfo {
            name,
            raw_type,
            kind,
            uuid,
        });
    }
    profiles.sort_by(|a, b| {
        a.kind
            .sort_rank()
            .cmp(&b.kind.sort_rank())
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    profiles
}

fn split_nmcli_terse_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if escaped {
        cur.push('\\');
    }
    fields.push(cur);
    fields
}

/// Search Secret Service item metadata via `secret-tool search --all`.
///
/// Accepts either `attribute=value` syntax (e.g. `service=github`) or a plain
/// keyword (searched against `service` then `application`). Empty query lists
/// `xdg:schema=org.freedesktop.Secret.Generic`. Plaintext secrets are always
/// stripped by `parse_secret_tool_output`.
pub fn search_secret_items(query: &str) -> Result<Vec<SecretItemMeta>, String> {
    let trimmed = query.trim();
    if let Some((attr, val)) = trimmed.split_once('=') {
        let attr = attr.trim();
        let val = val.trim();
        if attr.is_empty() || val.is_empty() {
            return Err("属性查询格式应为 属性=值，例如 service=github".into());
        }
        return run_secret_tool_search(attr, val);
    }

    if trimmed.is_empty() {
        return run_secret_tool_search("xdg:schema", "org.freedesktop.Secret.Generic");
    }

    let mut items = run_secret_tool_search("service", trimmed)?;
    if items.is_empty()
        && let Ok(more) = run_secret_tool_search("application", trimmed)
    {
        items = more;
    }
    Ok(items)
}

fn run_secret_tool_search(attr: &str, value: &str) -> Result<Vec<SecretItemMeta>, String> {
    match command_with_timeout("secret-tool", &["search", "--all", attr, value], CMD_TIMEOUT) {
        Ok(out) => {
            let mut combined = String::new();
            if !out.stderr.is_empty() {
                combined.push_str(&out.stderr);
                combined.push('\n');
            }
            if !out.stdout.is_empty() {
                combined.push_str(&out.stdout);
            }
            Ok(parse_secret_tool_output(&combined))
        }
        Err(CommandError::Unavailable(_)) => Err("未检测到 secret-tool（libsecret-tools）".into()),
        Err(CommandError::Failed { code: Some(1), .. }) => Ok(Vec::new()),
        Err(err) => Err(format!("检索密钥环元数据失败: {err}")),
    }
}

/// Pure parser for `secret-tool search --all` output that extracts metadata only
/// and explicitly discards `secret = ...` lines so plaintext secrets are never stored.
pub fn parse_secret_tool_output(output: &str) -> Vec<SecretItemMeta> {
    let mut items: Vec<SecretItemMeta> = Vec::new();
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(path) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            items.push(SecretItemMeta {
                object_path: path.to_string(),
                label: String::new(),
                schema: String::new(),
                created: String::new(),
                modified: String::new(),
                attributes: Vec::new(),
            });
            continue;
        }
        let Some(current) = items.last_mut() else {
            continue;
        };
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "secret" => {
                // Deliberately dropped: never store or render plaintext secrets.
            }
            "label" => current.label = val.to_string(),
            "schema" => current.schema = val.to_string(),
            "created" => current.created = val.to_string(),
            "modified" => current.modified = val.to_string(),
            other => {
                let attr_name = other.strip_prefix("attribute.").unwrap_or(other);
                current
                    .attributes
                    .push((attr_name.to_string(), val.to_string()));
            }
        }
    }
    items
}

/// Inspect local encrypted keyring vault files (typically `~/.local/share/keyrings`).
pub fn scan_local_keyrings(keyrings_dir: &Path) -> Vec<LocalVaultFile> {
    let Ok(rd) = fs::read_dir(keyrings_dir) else {
        return Vec::new();
    };
    let default_name = fs::read_to_string(keyrings_dir.join("default"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut vaults = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !name.ends_with(".keyring") {
            continue;
        }
        let meta = entry.metadata().ok();
        let size_bytes = meta.as_ref().map_or(0, |m| m.len());
        let mode = meta.as_ref().map(|m| m.permissions().mode() & 0o777);
        let stem = name.strip_suffix(".keyring").unwrap_or(&name);
        let is_default = default_name
            .as_deref()
            .is_some_and(|def| def == stem || def == name);
        vaults.push(LocalVaultFile {
            name,
            path,
            size_bytes,
            mode,
            is_default,
        });
    }
    vaults.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    vaults
}

/// Build an actionable security checklist from live status and key inventories.
pub fn build_security_checklist(
    status: &VaultStatus,
    ssh_keys: &[SshKeyInfo],
    gpg_keys: &[GpgKeyInfo],
) -> Vec<SecurityCheckItem> {
    let mut items = Vec::new();

    // 1. ~/.ssh directory permissions
    if !status.ssh_dir.exists {
        items.push(SecurityCheckItem {
            id: "ssh-dir",
            title: "~/.ssh 目录尚未初始化".into(),
            detail: "首次生成 SSH 密钥时将自动以安全权限 0700 创建该目录。".into(),
            level: SecurityCheckLevel::Info,
        });
    } else if status.ssh_dir.permissions_secure {
        let mode = status.ssh_dir.mode.unwrap_or(0o700);
        items.push(SecurityCheckItem {
            id: "ssh-dir",
            title: format!("~/.ssh 目录权限合规（{mode:04o}）"),
            detail: "仅当前用户可读写与进入 SSH 配置目录。".into(),
            level: SecurityCheckLevel::Pass,
        });
    } else {
        let mode = status.ssh_dir.mode.unwrap_or(0o755);
        items.push(SecurityCheckItem {
            id: "ssh-dir",
            title: format!("~/.ssh 目录权限过宽（{mode:04o}）"),
            detail: "建议收紧为 0700（chmod 700 ~/.ssh），避免其他用户访问目录。".into(),
            level: SecurityCheckLevel::Warn,
        });
    }

    // 2. SSH private key permissions
    let permissive_count = ssh_keys
        .iter()
        .filter(|k| k.permission.is_warning())
        .count();
    let private_count = ssh_keys
        .iter()
        .filter(|k| k.private_path.is_some())
        .count();
    if permissive_count > 0 {
        items.push(SecurityCheckItem {
            id: "ssh-perms",
            title: format!("发现 {permissive_count} 个私钥文件权限过宽"),
            detail: "OpenSSH 会拒绝权限过宽的私钥；请在 SSH 密钥页点击“修复为 0600”。".into(),
            level: SecurityCheckLevel::Warn,
        });
    } else if private_count > 0 {
        items.push(SecurityCheckItem {
            id: "ssh-perms",
            title: format!("全部 {private_count} 个 SSH 私钥权限均符合 0600 要求"),
            detail: "组用户与其他用户均无读写权限。".into(),
            level: SecurityCheckLevel::Pass,
        });
    } else {
        items.push(SecurityCheckItem {
            id: "ssh-perms",
            title: "尚未检测到本地 SSH 私钥".into(),
            detail: "可在 SSH 密钥页一键生成推荐的 Ed25519 密钥对。".into(),
            level: SecurityCheckLevel::Info,
        });
    }

    // 3. gnome-keyring-daemon
    match status.gnome_keyring {
        ServiceAvailability::Running => items.push(SecurityCheckItem {
            id: "gnome-keyring",
            title: "gnome-keyring-daemon 正在运行".into(),
            detail: "桌面 Secret Service 密钥环守护进程已就绪，应用凭据可安全加密存储。".into(),
            level: SecurityCheckLevel::Pass,
        }),
        ServiceAvailability::Installed => items.push(SecurityCheckItem {
            id: "gnome-keyring",
            title: "gnome-keyring-daemon 已安装但未检测到运行".into(),
            detail: "登录会话若未自动拉起密钥环，部分桌面应用的密码保存功能可能不可用。".into(),
            level: SecurityCheckLevel::Warn,
        }),
        ServiceAvailability::Missing => items.push(SecurityCheckItem {
            id: "gnome-keyring",
            title: "未安装 gnome-keyring-daemon".into(),
            detail: "可安装 gnome-keyring 软件包以启用标准 Freedesktop Secret Service。".into(),
            level: SecurityCheckLevel::Warn,
        }),
    }

    // 4. ssh-agent
    if status.ssh_agent.socket_exists {
        let detail = match status.ssh_agent.loaded_keys {
            Some(0) => "代理套接字可用，当前未托管任何活跃私钥。".into(),
            Some(n) => format!("代理套接字可用，当前已托管 {n} 把密钥。"),
            None => "代理套接字已就绪（SSH_AUTH_SOCK 有效）。".into(),
        };
        items.push(SecurityCheckItem {
            id: "ssh-agent",
            title: "ssh-agent 会话代理已连接".into(),
            detail,
            level: SecurityCheckLevel::Pass,
        });
    } else {
        items.push(SecurityCheckItem {
            id: "ssh-agent",
            title: "未检测到活跃的 ssh-agent 套接字".into(),
            detail: "环境变量 SSH_AUTH_SOCK 未设置或套接字文件不存在。".into(),
            level: SecurityCheckLevel::Info,
        });
    }

    // 5. GPG key expiration check
    let expired_gpg = gpg_keys.iter().filter(|k| k.expired).count();
    if expired_gpg > 0 {
        items.push(SecurityCheckItem {
            id: "gpg-expiry",
            title: format!("有 {expired_gpg} 把 GPG 密钥已过期"),
            detail: "请检查 GPG 密钥页并决定是否续期或替换已过期的公钥。".into(),
            level: SecurityCheckLevel::Warn,
        });
    } else if !gpg_keys.is_empty() {
        items.push(SecurityCheckItem {
            id: "gpg-expiry",
            title: format!("全部 {} 把 GPG 密钥均在有效期内", gpg_keys.len()),
            detail: "未发现已过期的主密钥。".into(),
            level: SecurityCheckLevel::Pass,
        });
    } else if status.gpg_available {
        items.push(SecurityCheckItem {
            id: "gpg-expiry",
            title: "GPG 工具已就绪（当前无公钥）".into(),
            detail: "可通过 gpg 命令导入或创建用于签名与加密的 OpenPGP 密钥。".into(),
            level: SecurityCheckLevel::Info,
        });
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_ssh_dir_permissions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ssh_dir = dir.path().join("ssh");
        assert!(!inspect_ssh_dir(&ssh_dir).exists);

        fs::create_dir(&ssh_dir).unwrap();
        fs::set_permissions(&ssh_dir, fs::Permissions::from_mode(0o755)).unwrap();
        let wide = inspect_ssh_dir(&ssh_dir);
        assert!(wide.exists);
        assert_eq!(wide.mode, Some(0o755));
        assert!(!wide.permissions_secure);

        fs::set_permissions(&ssh_dir, fs::Permissions::from_mode(0o700)).unwrap();
        let tight = inspect_ssh_dir(&ssh_dir);
        assert!(tight.exists);
        assert_eq!(tight.mode, Some(0o700));
        assert!(tight.permissions_secure);
    }

    #[test]
    fn parses_ssh_public_keys_cleanly() {
        let ed = parse_ssh_public_key(
            "# header comment\n\nssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMockData123456 alice@tandem\n",
        )
        .expect("valid ed25519 key");
        assert_eq!(ed.key_type, "ssh-ed25519");
        assert_eq!(ed.key_data, "AAAAC3NzaC1lZDI1NTE5AAAAIMockData123456");
        assert_eq!(ed.comment, "alice@tandem");

        let rsa_multi = parse_ssh_public_key(
            "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQC123456 Alice Work Laptop (2026)",
        )
        .expect("valid rsa key with spaces in comment");
        assert_eq!(rsa_multi.key_type, "ssh-rsa");
        assert_eq!(rsa_multi.comment, "Alice Work Laptop (2026)");

        let no_comment =
            parse_ssh_public_key("ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTY=")
                .expect("valid ecdsa key without comment");
        assert_eq!(no_comment.key_type, "ecdsa-sha2-nistp256");
        assert!(no_comment.comment.is_empty());

        assert!(parse_ssh_public_key("not-a-valid-key-line").is_none());
        assert!(parse_ssh_public_key("   \n# only comments").is_none());
    }

    #[test]
    fn parses_ssh_keygen_fingerprints() {
        let fp1 = parse_ssh_fingerprint(
            "256 SHA256:9f86d081884c7d659a2feaa0c55ad015 alice@tandem (ED25519)\n",
        )
        .expect("valid ed25519 fingerprint");
        assert_eq!(fp1.bits, Some(256));
        assert_eq!(fp1.hash, "SHA256:9f86d081884c7d659a2feaa0c55ad015");
        assert_eq!(fp1.comment, "alice@tandem");
        assert_eq!(fp1.algorithm, "ED25519");

        let fp2 = parse_ssh_fingerprint("3072 SHA256:AbCdEf123456 no comment (RSA)")
            .expect("valid rsa no-comment fingerprint");
        assert_eq!(fp2.bits, Some(3072));
        assert_eq!(fp2.comment, "");
        assert_eq!(fp2.algorithm, "RSA");

        let fp3 = parse_ssh_fingerprint("4096 SHA256:ZzYyXx999 My Multi Word Key (RSA)")
            .expect("multi-word comment");
        assert_eq!(fp3.comment, "My Multi Word Key");
        assert_eq!(fp3.algorithm, "RSA");

        let fp4 = parse_ssh_fingerprint("256 SHA256:NoSpaceComment (ED25519)")
            .expect("empty comment");
        assert_eq!(fp4.comment, "");
        assert_eq!(fp4.algorithm, "ED25519");

        assert!(parse_ssh_fingerprint("invalid output without hash").is_none());
    }

    #[test]
    fn scans_ssh_keys_pairs_permissions_and_fixes_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ssh_dir = dir.path();

        // Secure paired key (0600)
        let ed_priv = ssh_dir.join("id_ed25519");
        let ed_pub = ssh_dir.join("id_ed25519.pub");
        fs::write(&ed_priv, "-----BEGIN OPENSSH PRIVATE KEY-----\nMOCK\n-----END OPENSSH PRIVATE KEY-----\n").unwrap();
        fs::set_permissions(&ed_priv, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(
            &ed_pub,
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMockKeyData123456 dev@tandem\n",
        )
        .unwrap();

        // Overly permissive paired key (0644)
        let rsa_priv = ssh_dir.join("id_rsa_legacy");
        let rsa_pub = ssh_dir.join("id_rsa_legacy.pub");
        fs::write(&rsa_priv, "-----BEGIN RSA PRIVATE KEY-----\nMOCK\n-----END RSA PRIVATE KEY-----\n").unwrap();
        fs::set_permissions(&rsa_priv, fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(
            &rsa_pub,
            "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQCMockKeyData legacy@host\n",
        )
        .unwrap();

        // Public-only key
        fs::write(
            ssh_dir.join("deploy.pub"),
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPubOnlyKeyData123 ci@server\n",
        )
        .unwrap();

        // Orphan private key (no .pub file)
        let orphan_priv = ssh_dir.join("orphan_key");
        fs::write(
            &orphan_priv,
            "-----BEGIN OPENSSH PRIVATE KEY-----\nMOCK\n-----END OPENSSH PRIVATE KEY-----\n",
        )
        .unwrap();
        fs::set_permissions(&orphan_priv, fs::Permissions::from_mode(0o600)).unwrap();

        // Ignored standard files
        fs::write(ssh_dir.join("config"), "Host *\n  AddKeysToAgent yes\n").unwrap();
        fs::write(ssh_dir.join("known_hosts"), "github.com ssh-ed25519 AAAA...\n").unwrap();
        fs::write(ssh_dir.join("authorized_keys"), "ssh-ed25519 AAAA...\n").unwrap();

        let keys = scan_ssh_keys(ssh_dir);
        assert_eq!(keys.len(), 4);

        let orphan = keys
            .iter()
            .find(|k| k.name == "orphan_key")
            .expect("orphan private key");
        assert!(orphan.pub_path.is_none());
        assert!(orphan.private_path.is_some());
        assert_eq!(orphan.permission, SshPermissionStatus::Secure(0o600));

        let deploy = keys.iter().find(|k| k.name == "deploy").expect("deploy key");
        assert_eq!(deploy.permission, SshPermissionStatus::PublicOnly);
        assert_eq!(deploy.algorithm_badge(), "ED25519");
        assert!(deploy.private_path.is_none());

        let ed = keys.iter().find(|k| k.name == "id_ed25519").expect("ed25519 key");
        assert_eq!(ed.permission, SshPermissionStatus::Secure(0o600));
        assert_eq!(ed.permission.badge_label(), "安全 0600");
        assert_eq!(ed.comment, "dev@tandem");

        let rsa = keys
            .iter()
            .find(|k| k.name == "id_rsa_legacy")
            .expect("rsa key");
        assert_eq!(rsa.permission, SshPermissionStatus::TooPermissive(0o644));
        assert!(rsa.permission.is_warning());
        assert_eq!(rsa.algorithm_badge(), "RSA");

        // Harden permissions to 0600 and verify
        fix_ssh_key_permissions(&rsa_priv).expect("fix perms");
        let after = scan_ssh_keys(ssh_dir);
        let rsa_after = after
            .iter()
            .find(|k| k.name == "id_rsa_legacy")
            .expect("rsa key after fix");
        assert_eq!(rsa_after.permission, SshPermissionStatus::Secure(0o600));
    }

    #[test]
    fn refuses_unsafe_names_and_existing_key_overwrite() {
        let dir = tempfile::tempdir().expect("tempdir");
        let ssh_dir = dir.path();

        assert!(validate_ssh_key_name("").is_err());
        assert!(validate_ssh_key_name("../escape").is_err());
        assert!(validate_ssh_key_name("sub/key").is_err());
        assert!(validate_ssh_key_name(".hidden").is_err());
        assert!(validate_ssh_key_name("mykey.pub").is_err());
        assert!(validate_ssh_key_name("bad name").is_err());
        assert_eq!(
            validate_ssh_key_name("  id_ed25519_work  ").unwrap(),
            "id_ed25519_work"
        );

        // Existing private key blocks creation
        fs::write(ssh_dir.join("existing_priv"), "secret").unwrap();
        let err1 = generate_ed25519_key(ssh_dir, "existing_priv", "test@tandem").unwrap_err();
        assert!(err1.contains("已存在"));

        // Existing .pub file alone also blocks creation
        fs::write(ssh_dir.join("existing_pub.pub"), "ssh-ed25519 AAAA").unwrap();
        let err2 = check_ssh_key_target_available(ssh_dir, "existing_pub").unwrap_err();
        assert!(err2.contains("已存在"));

        // Unused name passes target check
        let target = check_ssh_key_target_available(ssh_dir, "fresh_key").expect("available");
        assert_eq!(target, ssh_dir.join("fresh_key"));
    }

    #[test]
    fn parses_gpg_with_colons_and_preserves_primary_fingerprint() {
        let sample = "\
tru::1:1700000000:0:3:1:5
pub:u:4096:1:AABBCCDD11223344:1700000000:1893456000::-:::scESC::::::23::0:
fpr:::::::::1111222233334444555566667777888899990000:
uid:u::::1700000000::HASH1::Alice Zhang (Dept\\x3a Core) <alice@tandem.os>::::::::::0:
uid:u::::1700000000::HASH2::Alice Alt <alt@tandem.os>::::::::::0:
sub:u:4096:1:5566778899AABBCC:1700000000:1893456000:::::e::::::23:
fpr:::::::::FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF:
pub:e:255:22:1122334455667788:2024-02-29:::-:::scSC:::::ed25519:::0:
fpr:::::::::AAAABBBBCCCCDDDDEEEEFFFF0000111122223333:
uid:e::::1709164800::HASH3::Bob Expired <bob@example.org>::::::::::0:
";

        let keys = parse_gpg_colons(sample);
        assert_eq!(keys.len(), 2);

        let first = &keys[0];
        assert_eq!(first.key_id, "AABBCCDD11223344");
        assert_eq!(
            first.fingerprint,
            "1111222233334444555566667777888899990000"
        );
        assert_eq!(first.algorithm, "RSA");
        assert_eq!(first.bits, Some(4096));
        assert_eq!(first.name, "Alice Zhang (Dept: Core)");
        assert_eq!(first.email, "alice@tandem.os");
        assert_eq!(first.uids.len(), 2);
        assert_eq!(first.created, "2023-11-14");
        assert_eq!(first.expires, "2030-01-01");
        assert!(!first.expired);
        assert_eq!(first.status_label(), "有效");
        assert_eq!(
            first.formatted_fingerprint(),
            "1111 2222 3333 4444 5555 6666 7777 8888 9999 0000"
        );

        let second = &keys[1];
        assert_eq!(second.key_id, "1122334455667788");
        assert_eq!(second.algorithm, "EdDSA/ed25519");
        assert_eq!(second.bits, Some(255));
        assert_eq!(second.created, "2024-02-29");
        assert_eq!(second.expires, "永不过期");
        assert!(second.expired);
        assert_eq!(second.status_label(), "已过期");
        assert_eq!(second.name, "Bob Expired");
        assert_eq!(second.email, "bob@example.org");
    }

    #[test]
    fn formats_gpg_unix_dates_including_leap_day() {
        assert_eq!(format_gpg_date(""), "永不过期");
        assert_eq!(format_gpg_date("0"), "1970-01-01");
        assert_eq!(format_gpg_date("1700000000"), "2023-11-14");
        assert_eq!(format_gpg_date("1709164800"), "2024-02-29");
        assert_eq!(format_gpg_date("2026-05-01"), "2026-05-01");
    }

    #[test]
    fn parses_nmcli_profiles_with_escaped_colons_and_ranks() {
        let sample = "\
Wired connection 1:802-3-ethernet:11111111-2222-3333-4444-555555555555
Office\\:5G:802-11-wireless:aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee
Corp VPN:vpn:99999999-8888-7777-6666-555555555555
wg0:wireguard:12345678-1234-1234-1234-1234567890ab
malformed_line_only_two:fields
";
        let profiles = parse_nmcli_profiles(sample);
        assert_eq!(profiles.len(), 4);
        assert_eq!(profiles[0].name, "Office:5G");
        assert_eq!(profiles[0].kind, NetworkProfileKind::Wifi);
        assert_eq!(profiles[1].kind, NetworkProfileKind::Vpn);
        assert_eq!(profiles[2].kind, NetworkProfileKind::WireGuard);
        assert_eq!(profiles[3].kind, NetworkProfileKind::Ethernet);
    }

    #[test]
    fn parses_secret_tool_metadata_and_strips_plaintext_secrets() {
        let sample = "\
[/org/freedesktop/secrets/collection/login/42]
label = GitHub Personal Token
secret = ghp_SUPER_SECRET_DO_NOT_KEEP
created = 2026-01-15 10:00:00
modified = 2026-02-20 12:30:00
schema = org.freedesktop.Secret.Generic
attribute.service = github
attribute.username = coderleex
";
        let items = parse_secret_tool_output(sample);
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.object_path, "/org/freedesktop/secrets/collection/login/42");
        assert_eq!(item.label, "GitHub Personal Token");
        assert_eq!(item.schema, "org.freedesktop.Secret.Generic");
        assert_eq!(item.attributes.len(), 2);
        assert_eq!(item.attributes[0], ("service".into(), "github".into()));
        assert_eq!(item.attributes[1], ("username".into(), "coderleex".into()));
        let serialized = serde_json::to_string(item).unwrap();
        assert!(!serialized.contains("ghp_SUPER_SECRET_DO_NOT_KEEP"));
    }

    #[test]
    fn scans_local_keyrings_and_marks_default() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("default"), "login\n").unwrap();
        fs::write(dir.path().join("login.keyring"), b"encrypted-bytes").unwrap();
        fs::write(dir.path().join("work.keyring"), b"more").unwrap();
        fs::write(dir.path().join("ignored.txt"), b"nope").unwrap();

        let vaults = scan_local_keyrings(dir.path());
        assert_eq!(vaults.len(), 2);
        assert_eq!(vaults[0].name, "login.keyring");
        assert!(vaults[0].is_default);
        assert_eq!(vaults[0].size_bytes, 15);
        assert_eq!(vaults[1].name, "work.keyring");
        assert!(!vaults[1].is_default);
    }

    #[test]
    fn builds_security_checklist_reflecting_warnings_and_passes() {
        let status = VaultStatus {
            gnome_keyring: ServiceAvailability::Missing,
            secret_tool_available: false,
            ssh_keygen_available: true,
            gpg_available: true,
            nmcli_available: true,
            ssh_dir: SshDirStatus {
                path: PathBuf::from("/tmp/mock_ssh"),
                exists: true,
                mode: Some(0o755),
                permissions_secure: false,
            },
            ssh_agent: SshAgentStatus {
                socket_path: Some(PathBuf::from("/tmp/mock.sock")),
                socket_exists: true,
                loaded_keys: Some(2),
            },
        };
        let ssh_keys = vec![SshKeyInfo {
            name: "id_rsa".into(),
            key_type: "ssh-rsa".into(),
            comment: "test".into(),
            bits: Some(4096),
            fingerprint: "SHA256:abc".into(),
            public_key: "ssh-rsa AAAA".into(),
            pub_path: Some(PathBuf::from("/tmp/mock_ssh/id_rsa.pub")),
            private_path: Some(PathBuf::from("/tmp/mock_ssh/id_rsa")),
            permission: SshPermissionStatus::TooPermissive(0o644),
        }];
        let gpg_keys = vec![GpgKeyInfo {
            key_id: "1234".into(),
            fingerprint: "ABCD".into(),
            algorithm: "RSA".into(),
            bits: Some(4096),
            primary_uid: "User <u@e>".into(),
            name: "User".into(),
            email: "u@e".into(),
            uids: vec!["User <u@e>".into()],
            created: "2020-01-01".into(),
            expires: "2024-01-01".into(),
            validity: "e".into(),
            expired: true,
            revoked: false,
        }];

        let checks = build_security_checklist(&status, &ssh_keys, &gpg_keys);
        assert!(checks.iter().any(|c| c.id == "ssh-dir" && c.level == SecurityCheckLevel::Warn));
        assert!(checks.iter().any(|c| c.id == "ssh-perms" && c.level == SecurityCheckLevel::Warn));
        assert!(checks.iter().any(|c| c.id == "gnome-keyring" && c.level == SecurityCheckLevel::Warn));
        assert!(checks.iter().any(|c| c.id == "ssh-agent" && c.level == SecurityCheckLevel::Pass));
        assert!(checks.iter().any(|c| c.id == "gpg-expiry" && c.level == SecurityCheckLevel::Warn));
    }
}
