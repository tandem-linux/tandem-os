//! Backend domain service for TandemOS `权限与审计` (`audit`) built-in application.
//!
//! Aligned with TandemOS's security model:
//! - Agent permission policy persisted atomically at `~/.config/tandem/agent-permissions.json`
//! - Append-only audit timeline persisted atomically at `~/.local/share/tandem/agent-audit.json`
//! - Third-party ACI checklist plugin discovery & hygiene inspection under `/usr/lib/tandem/checklists/*/app.json`
//! - Bubblewrap (`bwrap`) / `prlimit` sandbox runtime probe
//! - Emergency global revoke disabling all active sessions & write/layout grants

use crate::{files::home_dir, system_status::command_with_timeout};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// System-wide administrator-installed directory for third-party ACI checklist plugins.
pub const DEFAULT_CHECKLIST_REGISTRY: &str = "/usr/lib/tandem/checklists";

const POLICY_VERSION: u32 = 1;
const AUDIT_VERSION: u32 = 1;
const MAX_AUDIT_EVENTS: usize = 500;
const MAX_MANIFEST_BYTES: u64 = 2048;
const MAX_PROVIDER_BYTES: u64 = 512 * 1024;
const RESERVED_APP_ID: &str = "org.example.Inbox";
const RESERVED_PREFIX: &str = "org.tandem.";
const RESERVED_NAMES: &[&str] = &["本机待办", "Markdown 清单"];

/// Sensitivity tier for a permission scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeRisk {
    Low,
    Medium,
    High,
}

impl ScopeRisk {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "低敏",
            Self::Medium => "中敏",
            Self::High => "高敏",
        }
    }
}

/// Fine-grained capability scope governed by TandemOS Agent Permission Policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    WindowRead,
    WindowLayout,
    FilesRead,
    FilesWrite,
    ClipboardRead,
    AudioControl,
    Notifications,
    ChecklistCopy,
}

impl PermissionScope {
    pub const ALL: &'static [PermissionScope] = &[
        Self::WindowRead,
        Self::WindowLayout,
        Self::FilesRead,
        Self::FilesWrite,
        Self::ClipboardRead,
        Self::AudioControl,
        Self::Notifications,
        Self::ChecklistCopy,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::WindowRead => "窗口读取",
            Self::WindowLayout => "窗口布局",
            Self::FilesRead => "文件读取",
            Self::FilesWrite => "文件写入",
            Self::ClipboardRead => "剪贴板读取",
            Self::AudioControl => "音频控制",
            Self::Notifications => "桌面通知",
            Self::ChecklistCopy => "清单副本",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::WindowRead => "读取活动窗口标题、工作区与应用标识（只读）",
            Self::WindowLayout => "调整窗口平铺、焦点切换与工作区编排",
            Self::FilesRead => "读取用户显式选中的文件路径与元数据",
            Self::FilesWrite => "在授权目录执行创建、移动、重命名或删除写入",
            Self::ClipboardRead => "读取 Wayland 剪贴板当前文本内容",
            Self::AudioControl => "调节系统音量、静音状态或媒体播放控制",
            Self::Notifications => "向桌面通知中心发送本地提醒与执行回执",
            Self::ChecklistCopy => "经用户确认后向清单提供方创建或归档任务副本",
        }
    }

    /// Returns `true` for mutating write/layout/control capabilities disabled by emergency revoke.
    pub fn is_write_or_layout(self) -> bool {
        matches!(
            self,
            Self::WindowLayout | Self::FilesWrite | Self::AudioControl | Self::ChecklistCopy
        )
    }

    pub fn risk_level(self) -> ScopeRisk {
        match self {
            Self::FilesWrite | Self::WindowLayout | Self::ClipboardRead => ScopeRisk::High,
            Self::FilesRead | Self::AudioControl | Self::ChecklistCopy => ScopeRisk::Medium,
            Self::WindowRead | Self::Notifications => ScopeRisk::Low,
        }
    }
}

/// Classification of an authorized local agent or sandboxed adapter subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    BuiltinAssistant,
    LocalMcpHost,
    ThirdPartyChecklist,
}

impl AgentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltinAssistant => "内置助手",
            Self::LocalMcpHost => "本地 MCP 宿主",
            Self::ThirdPartyChecklist => "第三方清单插件",
        }
    }
}

/// Permission grant record for a single agent subject.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentGrant {
    pub id: String,
    pub name: String,
    pub kind: AgentKind,
    pub active_session: bool,
    pub allowed_scopes: Vec<PermissionScope>,
    pub expires_label: String,
}

impl AgentGrant {
    pub fn has_scope(&self, scope: PermissionScope) -> bool {
        self.allowed_scopes.contains(&scope)
    }

    pub fn elevated_scope_count(&self) -> usize {
        self.allowed_scopes
            .iter()
            .filter(|scope| scope.is_write_or_layout())
            .count()
    }
}

/// Policy enforcement decision recorded in the append-only audit timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditDecision {
    Allowed,
    Denied,
    Revoked,
}

impl AuditDecision {
    pub fn label(self) -> &'static str {
        match self {
            Self::Allowed => "已允许",
            Self::Denied => "已拒绝",
            Self::Revoked => "已撤权",
        }
    }
}

/// Immutable append-only audit event entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: u64,
    pub timestamp_epoch: u64,
    pub actor: String,
    pub action: String,
    pub scope: PermissionScope,
    pub decision: AuditDecision,
    pub detail: String,
}

/// Result summary returned after executing an emergency global revoke.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeSummary {
    pub revoked_sessions: usize,
    pub revoked_scopes: usize,
    pub affected_subjects: Vec<String>,
}

/// Protocol profile declared by a third-party ACI checklist plugin `app.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChecklistProfile {
    V1,
    V2,
    Unknown,
}

impl ChecklistProfile {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "tandem.checklist.v1" => Self::V1,
            "tandem.checklist.v2" => Self::V2,
            _ => Self::Unknown,
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::V1 => "v1",
            Self::V2 => "v2 · 支持核对副本",
            Self::Unknown => "未知协议",
        }
    }
}

/// Discovered third-party ACI checklist plugin package with static integrity & hygiene audit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistPluginInfo {
    pub folder_name: String,
    pub path: PathBuf,
    pub id: String,
    pub name: String,
    pub profile: ChecklistProfile,
    pub raw_profile: String,
    pub sha256: String,
    pub sha256_prefix: String,
    pub provider_present: bool,
    pub provider_size: u64,
    pub sha256_matches: bool,
    pub root_owned: bool,
    pub mode_safe: bool,
    pub no_symlinks: bool,
    pub owner_uid: Option<u32>,
    pub mode_octal: Option<u32>,
    pub hygiene_warnings: Vec<String>,
}

impl ChecklistPluginInfo {
    /// Returns `true` only if manifest, SHA-256 digest, UID 0 ownership, non-writable permissions,
    /// and symlink checks all passed without warnings.
    pub fn is_trusted(&self) -> bool {
        self.hygiene_warnings.is_empty()
    }
}

/// Host sandbox runtime availability (`bubblewrap`, `prlimit`, and checklist registry hygiene).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxRuntimeStatus {
    pub bwrap_available: bool,
    pub bwrap_version: Option<String>,
    pub prlimit_available: bool,
    pub registry_dir: PathBuf,
    pub registry_exists: bool,
    pub registry_root_owned: bool,
    pub registry_mode_safe: bool,
}

impl SandboxRuntimeStatus {
    pub fn is_ready(&self) -> bool {
        self.bwrap_available && self.prlimit_available
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PermissionPolicyFile {
    version: u32,
    grants: Vec<AgentGrant>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AuditLogFile {
    version: u32,
    next_id: u64,
    events: Vec<AuditEvent>,
}

/// Persistent Agent Permission Policy and Append-Only Audit Log store.
#[derive(Clone, Debug)]
pub struct AuditStore {
    policy_path: PathBuf,
    audit_path: PathBuf,
    pub grants: Vec<AgentGrant>,
    pub events: Vec<AuditEvent>,
    next_event_id: u64,
}

/// Default path for the permission policy JSON (`~/.config/tandem/agent-permissions.json`).
pub fn default_policy_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("tandem/agent-permissions.json")
}

/// Default path for the append-only audit log JSON (`~/.local/share/tandem/agent-audit.json`).
pub fn default_audit_path() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("tandem/agent-audit.json")
}

impl AuditStore {
    /// Load policy and audit log from the user's XDG default paths, gracefully falling back
    /// to baseline TandemOS defaults on first run or unreadable files.
    pub fn load_default() -> Self {
        let policy_path = default_policy_path();
        let audit_path = default_audit_path();
        Self::load_from(policy_path.clone(), audit_path.clone()).unwrap_or_else(|_| {
            let events = default_seed_events();
            let next_event_id = events.iter().map(|e| e.id).max().unwrap_or(0) + 1;
            Self {
                policy_path,
                audit_path,
                grants: default_grants(),
                events,
                next_event_id,
            }
        })
    }

    /// Load policy and audit log from explicit paths (used in production and tests).
    pub fn load_from(policy_path: PathBuf, audit_path: PathBuf) -> Result<Self, String> {
        let grants = match fs::read(&policy_path) {
            Ok(bytes) => {
                let parsed: PermissionPolicyFile = serde_json::from_slice(&bytes)
                    .map_err(|err| format!("解析权限策略 {} 失败: {err}", policy_path.display()))?;
                parsed.grants
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => default_grants(),
            Err(err) => {
                return Err(format!("读取权限策略 {} 失败: {err}", policy_path.display()));
            }
        };

        let (events, persisted_next_id) = match fs::read(&audit_path) {
            Ok(bytes) => {
                let parsed: AuditLogFile = serde_json::from_slice(&bytes)
                    .map_err(|err| format!("解析审计日志 {} 失败: {err}", audit_path.display()))?;
                (parsed.events, parsed.next_id)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let seed = default_seed_events();
                let next_id = seed.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                (seed, next_id)
            }
            Err(err) => {
                return Err(format!("读取审计日志 {} 失败: {err}", audit_path.display()));
            }
        };

        let max_id = events.iter().map(|e| e.id).max().unwrap_or(0);
        let next_event_id = persisted_next_id.max(max_id + 1);

        Ok(Self {
            policy_path,
            audit_path,
            grants,
            events,
            next_event_id,
        })
    }

    pub fn policy_path(&self) -> &Path {
        &self.policy_path
    }

    pub fn audit_path(&self) -> &Path {
        &self.audit_path
    }

    pub fn save_policy(&self) -> Result<(), String> {
        let file = PermissionPolicyFile {
            version: POLICY_VERSION,
            grants: self.grants.clone(),
        };
        write_json_atomic(&self.policy_path, &file)
    }

    pub fn save_audit(&self) -> Result<(), String> {
        let file = AuditLogFile {
            version: AUDIT_VERSION,
            next_id: self.next_event_id,
            events: self.events.clone(),
        };
        write_json_atomic(&self.audit_path, &file)
    }

    pub fn save_all(&self) -> Result<(), String> {
        self.save_policy()?;
        self.save_audit()
    }

    /// Toggle a single `PermissionScope` on the target `AgentGrant`, append an audit record,
    /// and persist both policy and audit files atomically. Returns the new enabled state.
    pub fn toggle_scope(
        &mut self,
        grant_id: &str,
        scope: PermissionScope,
    ) -> Result<bool, String> {
        let Some(grant) = self.grants.iter_mut().find(|g| g.id == grant_id) else {
            return Err(format!("未找到授权主体: {grant_id}"));
        };
        let grant_name = grant.name.clone();
        let grant_id_owned = grant.id.clone();

        let enabled = if let Some(pos) = grant.allowed_scopes.iter().position(|s| *s == scope) {
            grant.allowed_scopes.remove(pos);
            false
        } else {
            grant.allowed_scopes.push(scope);
            grant.allowed_scopes.sort();
            grant.allowed_scopes.dedup();
            true
        };

        if enabled {
            self.append_event(
                format!("{grant_name} ({grant_id_owned})"),
                "授予权限范围",
                scope,
                AuditDecision::Allowed,
                format!("用户已开启「{}」权限（{}）", scope.label(), scope.description()),
            );
        } else {
            self.append_event(
                format!("{grant_name} ({grant_id_owned})"),
                "收回权限范围",
                scope,
                AuditDecision::Revoked,
                format!("用户已收回「{}」权限", scope.label()),
            );
        }

        self.save_all()?;
        Ok(enabled)
    }

    /// Pause or resume an `AgentGrant` session, append an audit record, and persist.
    pub fn toggle_session(&mut self, grant_id: &str) -> Result<bool, String> {
        let Some(grant) = self.grants.iter_mut().find(|g| g.id == grant_id) else {
            return Err(format!("未找到授权主体: {grant_id}"));
        };
        grant.active_session = !grant.active_session;
        let active = grant.active_session;
        grant.expires_label = if active {
            match grant.kind {
                AgentKind::BuiltinAssistant => "本次登录会话有效".into(),
                AgentKind::LocalMcpHost => "空闲 30 分钟后自动过期".into(),
                AgentKind::ThirdPartyChecklist => "仅单次确认后生效".into(),
            }
        } else {
            "会话已手动暂停".into()
        };
        let actor = format!("{} ({})", grant.name, grant.id);
        let scope = grant
            .allowed_scopes
            .first()
            .copied()
            .unwrap_or(PermissionScope::WindowRead);

        if active {
            self.append_event(
                actor,
                "恢复授权会话",
                scope,
                AuditDecision::Allowed,
                "用户手动恢复该主体的活动授权会话",
            );
        } else {
            self.append_event(
                actor,
                "暂停授权会话",
                scope,
                AuditDecision::Revoked,
                "用户手动暂停该主体的活动授权会话",
            );
        }

        self.save_all()?;
        Ok(active)
    }

    /// Emergency global revoke: terminates all active sessions, strips every write/layout
    /// permission scope (`WindowLayout`, `FilesWrite`, `AudioControl`, `ChecklistCopy`),
    /// appends an authoritative `AuditDecision::Revoked` record, and persists atomically.
    pub fn revoke_all_active_sessions(&mut self) -> Result<RevokeSummary, String> {
        let mut revoked_sessions = 0usize;
        let mut revoked_scopes = 0usize;
        let mut affected_subjects = Vec::new();

        for grant in &mut self.grants {
            let was_active = grant.active_session;
            let before_len = grant.allowed_scopes.len();
            grant
                .allowed_scopes
                .retain(|scope| !scope.is_write_or_layout());
            let removed = before_len.saturating_sub(grant.allowed_scopes.len());

            if was_active {
                grant.active_session = false;
                grant.expires_label = "已一键紧急撤销".into();
                revoked_sessions += 1;
            } else if removed > 0 {
                grant.expires_label = "写入权限已一键撤销".into();
            }

            if was_active || removed > 0 {
                revoked_scopes += removed;
                affected_subjects.push(grant.name.clone());
            }
        }

        let detail = if affected_subjects.is_empty() {
            "全局紧急撤权已确认：当前无活动会话或可写入/布局权限残留".to_string()
        } else {
            format!(
                "已终止 {revoked_sessions} 个活动会话并收回 {revoked_scopes} 项写入/布局权限，受影响主体：{}",
                affected_subjects.join("、")
            )
        };

        self.append_event(
            "系统安全策略 (用户一键触发)",
            "一键撤销全部活动授权",
            PermissionScope::FilesWrite,
            AuditDecision::Revoked,
            detail,
        );

        self.save_all()?;
        Ok(RevokeSummary {
            revoked_sessions,
            revoked_scopes,
            affected_subjects,
        })
    }

    /// Append a new immutable event to the audit timeline.
    pub fn append_event(
        &mut self,
        actor: impl Into<String>,
        action: impl Into<String>,
        scope: PermissionScope,
        decision: AuditDecision,
        detail: impl Into<String>,
    ) -> AuditEvent {
        let event = AuditEvent {
            id: self.next_event_id,
            timestamp_epoch: now_epoch_secs(),
            actor: actor.into(),
            action: action.into(),
            scope,
            decision,
            detail: detail.into(),
        };
        self.next_event_id = self.next_event_id.saturating_add(1);
        self.events.push(event.clone());
        if self.events.len() > MAX_AUDIT_EVENTS {
            let overflow = self.events.len() - MAX_AUDIT_EVENTS;
            self.events.drain(0..overflow);
        }
        event
    }

    /// Filter audit events by optional decision and case-insensitive keyword query,
    /// returning newest events first.
    pub fn filter_events(
        &self,
        decision: Option<AuditDecision>,
        query: &str,
    ) -> Vec<&AuditEvent> {
        let needle = query.trim().to_ascii_lowercase();
        let mut matched: Vec<&AuditEvent> = self
            .events
            .iter()
            .filter(|ev| {
                if let Some(target) = decision
                    && ev.decision != target
                {
                    return false;
                }
                if needle.is_empty() {
                    return true;
                }
                ev.actor.to_ascii_lowercase().contains(&needle)
                    || ev.action.to_ascii_lowercase().contains(&needle)
                    || ev.detail.to_ascii_lowercase().contains(&needle)
                    || ev.scope.label().to_ascii_lowercase().contains(&needle)
                    || ev.decision.label().to_ascii_lowercase().contains(&needle)
            })
            .collect();
        matched.sort_by(|a, b| {
            b.timestamp_epoch
                .cmp(&a.timestamp_epoch)
                .then_with(|| b.id.cmp(&a.id))
        });
        matched
    }

    pub fn active_grant_count(&self) -> usize {
        self.grants.iter().filter(|g| g.active_session).count()
    }

    pub fn total_enabled_scopes(&self) -> usize {
        self.grants.iter().map(|g| g.allowed_scopes.len()).sum()
    }

    pub fn elevated_scope_count(&self) -> usize {
        self.grants
            .iter()
            .filter(|g| g.active_session)
            .map(AgentGrant::elevated_scope_count)
            .sum()
    }

    pub fn decision_counts(&self) -> (usize, usize, usize) {
        let mut allowed = 0;
        let mut denied = 0;
        let mut revoked = 0;
        for ev in &self.events {
            match ev.decision {
                AuditDecision::Allowed => allowed += 1,
                AuditDecision::Denied => denied += 1,
                AuditDecision::Revoked => revoked += 1,
            }
        }
        (allowed, denied, revoked)
    }

    /// Format a compact plain-text audit snapshot suitable for clipboard export.
    pub fn export_audit_summary(&self) -> String {
        let (allowed, denied, revoked) = self.decision_counts();
        let mut out = format!(
            "TandemOS 权限与审计摘要\n活动授权主体: {}/{}\n活动写/布局权限: {}\n审计记录: {} (允许 {allowed} / 拒绝 {denied} / 撤权 {revoked})\n",
            self.active_grant_count(),
            self.grants.len(),
            self.elevated_scope_count(),
            self.events.len(),
        );
        for ev in self.filter_events(None, "").into_iter().take(12) {
            out.push_str(&format!(
                "- [{}] [{}] {} | {} | {} — {}\n",
                format_epoch_utc(ev.timestamp_epoch),
                ev.decision.label(),
                ev.actor,
                ev.scope.label(),
                ev.action,
                ev.detail
            ));
        }
        out
    }
}

/// Discover third-party ACI checklist plugin packages under `dir` (typically `/usr/lib/tandem/checklists`),
/// validating `app.json` fields (`id`, `name`, `profile`, `sha256`), `provider.py` presence & SHA-256 digest,
/// and UID 0 / non-group-or-world-writable / non-symlink hygiene.
pub fn scan_checklist_plugins(dir: &Path) -> Vec<ChecklistPluginInfo> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<_> = read_dir.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    let mut discovered = Vec::new();
    for entry in entries {
        let path = entry.path();
        let Ok(dir_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let is_dir_or_link_to_dir = dir_meta.is_dir() || (dir_meta.file_type().is_symlink() && path.is_dir());
        if !is_dir_or_link_to_dir {
            continue;
        }
        let manifest_path = path.join("app.json");
        let provider_path = path.join("provider.py");
        if !manifest_path.exists() && !provider_path.exists() {
            continue;
        }
        discovered.push(inspect_checklist_package(&path, &dir_meta));
    }
    discovered
}

fn inspect_checklist_package(pkg_dir: &Path, dir_meta: &fs::Metadata) -> ChecklistPluginInfo {
    let folder_name = pkg_dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut warnings = Vec::new();
    let mut root_owned = true;
    let mut mode_safe = true;
    let mut no_symlinks = true;

    let owner_uid = Some(dir_meta.uid());
    let mode_octal = Some(dir_meta.mode() & 0o777);

    if dir_meta.file_type().is_symlink() {
        no_symlinks = false;
        warnings.push("包目录为符号链接，违反防篡改要求".into());
    }
    if dir_meta.uid() != 0 {
        root_owned = false;
        warnings.push(format!(
            "包目录归属 UID {}（须由管理员以 UID 0 安装）",
            dir_meta.uid()
        ));
    }
    if (dir_meta.mode() & 0o022) != 0 {
        mode_safe = false;
        warnings.push(format!(
            "包目录权限 {:04o} 允许组或其他用户写入（建议 0755）",
            dir_meta.mode() & 0o777
        ));
    }

    let manifest_path = pkg_dir.join("app.json");
    let mut id = folder_name.clone();
    let mut name = String::from("（未声明名称）");
    let mut raw_profile = String::new();
    let mut profile = ChecklistProfile::Unknown;
    let mut sha256 = String::new();

    match fs::symlink_metadata(&manifest_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                no_symlinks = false;
                warnings.push("app.json 为符号链接".into());
            } else if !meta.is_file() {
                warnings.push("app.json 不是普通文件".into());
            }
            if meta.uid() != 0 {
                root_owned = false;
                if dir_meta.uid() == 0 {
                    warnings.push(format!("app.json 归属 UID {}（须为 UID 0）", meta.uid()));
                }
            }
            if (meta.mode() & 0o022) != 0 {
                mode_safe = false;
                warnings.push(format!(
                    "app.json 权限 {:04o} 可被非属主写入（建议 0644）",
                    meta.mode() & 0o777
                ));
            }
            if meta.len() > MAX_MANIFEST_BYTES {
                warnings.push(format!(
                    "app.json 体积 {} B 超过 {MAX_MANIFEST_BYTES} B 上限",
                    meta.len()
                ));
            }
            match fs::read(&manifest_path) {
                Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                    Ok(serde_json::Value::Object(map)) => {
                        let allowed_keys = ["id", "name", "profile", "sha256"];
                        for key in map.keys() {
                            if !allowed_keys.contains(&key.as_str()) {
                                warnings.push(format!("app.json 包含未允许的额外字段「{key}」"));
                            }
                        }

                        if let Some(val) = map.get("id").and_then(|v| v.as_str()) {
                            id = val.to_string();
                            if val != folder_name {
                                warnings.push(format!(
                                    "app.json id ({val}) 与目录名 ({folder_name}) 不一致"
                                ));
                            }
                            if !is_valid_checklist_id(val) {
                                warnings.push(format!("app.json id ({val}) 不符合反向域名或保留前缀规范"));
                            }
                        } else {
                            warnings.push("app.json 缺少有效的字符串字段 id".into());
                        }

                        if let Some(val) = map.get("name").and_then(|v| v.as_str()) {
                            name = val.to_string();
                            if !is_valid_checklist_name(val) {
                                warnings.push("app.json name 不符合长度、字符或保留名称约束".into());
                            }
                        } else {
                            warnings.push("app.json 缺少有效的字符串字段 name".into());
                        }

                        if let Some(val) = map.get("profile").and_then(|v| v.as_str()) {
                            raw_profile = val.to_string();
                            profile = ChecklistProfile::parse(val);
                            if profile == ChecklistProfile::Unknown {
                                warnings.push(format!(
                                    "不支持的 profile「{val}」（仅允许 tandem.checklist.v1 / v2）"
                                ));
                            }
                        } else {
                            warnings.push("app.json 缺少有效的字符串字段 profile".into());
                        }

                        if let Some(val) = map.get("sha256").and_then(|v| v.as_str()) {
                            sha256 = val.to_string();
                            if !is_valid_sha256_hex(val) {
                                warnings.push("app.json sha256 不是 64 位小写十六进制摘要".into());
                            }
                        } else {
                            warnings.push("app.json 缺少有效的字符串字段 sha256".into());
                        }
                    }
                    Ok(_) => warnings.push("app.json 根节点必须为 JSON 对象".into()),
                    Err(err) => warnings.push(format!("app.json JSON 解析失败: {err}")),
                },
                Err(err) => warnings.push(format!("无法读取 app.json: {err}")),
            }
        }
        Err(_) => warnings.push("缺少 app.json 清单声明文件".into()),
    }

    let provider_path = pkg_dir.join("provider.py");
    let mut provider_present = false;
    let mut provider_size = 0u64;
    let mut sha256_matches = false;

    match fs::symlink_metadata(&provider_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                no_symlinks = false;
                warnings.push("provider.py 为符号链接".into());
            } else if meta.is_file() {
                provider_present = true;
                provider_size = meta.len();
            } else {
                warnings.push("provider.py 不是普通文件".into());
            }

            if meta.uid() != 0 {
                root_owned = false;
                if dir_meta.uid() == 0 {
                    warnings.push(format!("provider.py 归属 UID {}（须为 UID 0）", meta.uid()));
                }
            }
            if (meta.mode() & 0o022) != 0 {
                mode_safe = false;
                warnings.push(format!(
                    "provider.py 权限 {:04o} 允许组或其他用户写入（建议 0644）",
                    meta.mode() & 0o777
                ));
            }
            if provider_present {
                if provider_size == 0 || provider_size > MAX_PROVIDER_BYTES {
                    warnings.push(format!(
                        "provider.py 体积 {provider_size} B 超出允许范围 (1..={MAX_PROVIDER_BYTES} B)"
                    ));
                } else {
                    match fs::read(&provider_path) {
                        Ok(bytes) if is_valid_sha256_hex(&sha256) => {
                            if sha256_hex(&bytes) == sha256 {
                                sha256_matches = true;
                            } else {
                                warnings.push("provider.py 实际 SHA-256 与 app.json 声明不一致".into());
                            }
                        }
                        Ok(_) => {}
                        Err(_) => warnings.push("无法读取 provider.py 以核验摘要".into()),
                    }
                }
            }
        }
        Err(_) => warnings.push("缺少 provider.py 沙盒执行脚本".into()),
    }

    let sha256_prefix = if sha256.is_empty() {
        "未声明".to_string()
    } else {
        sha256.chars().take(12).collect()
    };

    ChecklistPluginInfo {
        folder_name,
        path: pkg_dir.to_path_buf(),
        id,
        name,
        profile,
        raw_profile,
        sha256,
        sha256_prefix,
        provider_present,
        provider_size,
        sha256_matches,
        root_owned,
        mode_safe,
        no_symlinks,
        owner_uid,
        mode_octal,
        hygiene_warnings: warnings,
    }
}

/// Probe host Bubblewrap (`bwrap`) / `prlimit` availability and checklist registry hygiene.
pub fn probe_sandbox_runtime(registry_dir: &Path) -> SandboxRuntimeStatus {
    let bwrap_version = command_with_timeout("bwrap", &["--version"], Duration::from_millis(800))
        .ok()
        .map(|out| out.stdout.trim().to_string())
        .filter(|s| !s.is_empty());
    let bwrap_available = bwrap_version.is_some();

    let prlimit_available =
        command_with_timeout("prlimit", &["--version"], Duration::from_millis(800)).is_ok();

    let (registry_exists, registry_root_owned, registry_mode_safe) =
        match fs::symlink_metadata(registry_dir) {
            Ok(meta) if meta.is_dir() => (true, meta.uid() == 0, (meta.mode() & 0o022) == 0),
            _ => (false, false, false),
        };

    SandboxRuntimeStatus {
        bwrap_available,
        bwrap_version,
        prlimit_available,
        registry_dir: registry_dir.to_path_buf(),
        registry_exists,
        registry_root_owned,
        registry_mode_safe,
    }
}

/// Validate a TandemOS checklist plugin ID according to `CHECKLIST-APPS.md`.
pub fn is_valid_checklist_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 80 {
        return false;
    }
    if id == RESERVED_APP_ID || id.starts_with(RESERVED_PREFIX) {
        return false;
    }
    let mut count = 0usize;
    for seg in id.split('.') {
        count += 1;
        let mut chars = seg.chars();
        if !chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            || !chars.all(|c| c.is_ascii_alphanumeric())
        {
            return false;
        }
    }
    count >= 3
}

/// Validate a TandemOS checklist plugin display name according to `CHECKLIST-APPS.md`.
pub fn is_valid_checklist_name(name: &str) -> bool {
    let len = name.chars().count();
    if !(1..=24).contains(&len) || name.trim() != name || RESERVED_NAMES.contains(&name) {
        return false;
    }
    name.chars()
        .all(|c| c != '<' && c != '>' && !c.is_control() && (c == ' ' || !c.is_whitespace()))
}

fn is_valid_sha256_hex(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Pure safe Rust FIPS 180-4 SHA-256 digest returning 64 lowercase hex characters.
pub fn sha256_hex(data: &[u8]) -> String {
    const H_INIT: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut state = H_INIT;
    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (idx, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[idx] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (&k, &wi) in K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        let delta = [a, b, c, d, e, f, g, h];
        for (slot, val) in state.iter_mut().zip(delta) {
            *slot = slot.wrapping_add(val);
        }
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{word:08x}");
    }
    hex
}

/// Format a UNIX epoch timestamp (seconds) as `YYYY-MM-DD HH:MM:SS UTC`.
pub fn format_epoch_utc(epoch_secs: u64) -> String {
    let secs_in_day = epoch_secs % 86_400;
    let hour = secs_in_day / 3_600;
    let minute = (secs_in_day % 3_600) / 60;
    let second = secs_in_day % 60;
    let days = (epoch_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02} UTC")
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("无效路径: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("创建目录 {} 失败: {err}", parent.display()))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|err| format!("创建临时文件失败: {err}"))?;
    let payload = serde_json::to_vec_pretty(value)
        .map_err(|err| format!("序列化 JSON 失败: {err}"))?;
    tmp.write_all(&payload)
        .and_then(|_| tmp.write_all(b"\n"))
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|err| format!("写入临时文件失败: {err}"))?;
    tmp.persist(path)
        .map_err(|err| format!("持久化 {} 失败: {}", path.display(), err.error))?;
    Ok(())
}

fn default_grants() -> Vec<AgentGrant> {
    vec![
        AgentGrant {
            id: "org.tandem.assistant".into(),
            name: "TandemOS AI 任务助手".into(),
            kind: AgentKind::BuiltinAssistant,
            active_session: true,
            allowed_scopes: vec![
                PermissionScope::WindowRead,
                PermissionScope::WindowLayout,
                PermissionScope::FilesRead,
                PermissionScope::Notifications,
                PermissionScope::ChecklistCopy,
            ],
            expires_label: "本次登录会话有效".into(),
        },
        AgentGrant {
            id: "org.tandem.aci.mcp".into(),
            name: "本地 ACI MCP 桥接器 (aci-mcp)".into(),
            kind: AgentKind::LocalMcpHost,
            active_session: true,
            allowed_scopes: vec![
                PermissionScope::WindowRead,
                PermissionScope::FilesRead,
                PermissionScope::ClipboardRead,
                PermissionScope::AudioControl,
            ],
            expires_label: "空闲 30 分钟后自动过期".into(),
        },
        AgentGrant {
            id: "tandem.checklist.sandbox".into(),
            name: "第三方 ACI 清单沙盒策略".into(),
            kind: AgentKind::ThirdPartyChecklist,
            active_session: false,
            allowed_scopes: vec![PermissionScope::ChecklistCopy],
            expires_label: "仅单次确认后生效".into(),
        },
    ]
}

fn default_seed_events() -> Vec<AuditEvent> {
    let now = now_epoch_secs();
    vec![
        AuditEvent {
            id: 1,
            timestamp_epoch: now.saturating_sub(1_800),
            actor: "TandemOS AI 任务助手 (org.tandem.assistant)".into(),
            action: "查询前台窗口与工作区列表".into(),
            scope: PermissionScope::WindowRead,
            decision: AuditDecision::Allowed,
            detail: "只读查询当前 Wayland 会话窗口元数据，已放行".into(),
        },
        AuditEvent {
            id: 2,
            timestamp_epoch: now.saturating_sub(1_200),
            actor: "本地 ACI MCP 桥接器 (org.tandem.aci.mcp)".into(),
            action: "请求磁盘文件直接写入".into(),
            scope: PermissionScope::FilesWrite,
            decision: AuditDecision::Denied,
            detail: "遵循默认零写入策略：主体未获「文件写入」授权，请求已被拦截".into(),
        },
        AuditEvent {
            id: 3,
            timestamp_epoch: now.saturating_sub(600),
            actor: "TandemOS AI 任务助手 (org.tandem.assistant)".into(),
            action: "推送任务回执桌面通知".into(),
            scope: PermissionScope::Notifications,
            decision: AuditDecision::Allowed,
            detail: "通过本地 org.freedesktop.Notifications 通道发送任务状态回执".into(),
        },
        AuditEvent {
            id: 4,
            timestamp_epoch: now.saturating_sub(180),
            actor: "第三方 ACI 清单沙盒策略 (tandem.checklist.sandbox)".into(),
            action: "单次清单副本会话到期自动回收".into(),
            scope: PermissionScope::ChecklistCopy,
            decision: AuditDecision::Revoked,
            detail: "Bubblewrap 隔离进程退出，临时数据目录访问句柄已自动回收".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn sha256_matches_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn formats_utc_timestamps_accurately() {
        assert_eq!(format_epoch_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_epoch_utc(1_700_000_000), "2023-11-14 22:13:20 UTC");
        assert_eq!(format_epoch_utc(1_709_164_800), "2024-02-29 00:00:00 UTC");
    }

    #[test]
    fn permission_toggling_persists_policy_and_appends_audit_events() {
        let dir = tempfile::tempdir().unwrap();
        let policy_path = dir.path().join("config/tandem/agent-permissions.json");
        let audit_path = dir.path().join("share/tandem/agent-audit.json");

        let mut store = AuditStore::load_from(policy_path.clone(), audit_path.clone()).unwrap();
        let initial_events = store.events.len();
        assert!(!store.grants[0].has_scope(PermissionScope::FilesWrite));

        // Grant FilesWrite to assistant
        let enabled = store
            .toggle_scope("org.tandem.assistant", PermissionScope::FilesWrite)
            .unwrap();
        assert!(enabled);
        assert!(store.grants[0].has_scope(PermissionScope::FilesWrite));
        assert_eq!(store.events.len(), initial_events + 1);
        assert_eq!(store.events.last().unwrap().decision, AuditDecision::Allowed);
        assert_eq!(store.events.last().unwrap().scope, PermissionScope::FilesWrite);

        // Revoke FilesWrite from assistant
        let enabled = store
            .toggle_scope("org.tandem.assistant", PermissionScope::FilesWrite)
            .unwrap();
        assert!(!enabled);
        assert!(!store.grants[0].has_scope(PermissionScope::FilesWrite));
        assert_eq!(store.events.len(), initial_events + 2);
        assert_eq!(store.events.last().unwrap().decision, AuditDecision::Revoked);

        // Reload from persisted JSON files and verify round-trip
        let reloaded = AuditStore::load_from(policy_path, audit_path).unwrap();
        assert_eq!(reloaded.grants, store.grants);
        assert_eq!(reloaded.events, store.events);
    }

    #[test]
    fn toggle_session_persists_and_audits() {
        let dir = tempfile::tempdir().unwrap();
        let policy_path = dir.path().join("policy.json");
        let audit_path = dir.path().join("audit.json");

        let mut store = AuditStore::load_from(policy_path.clone(), audit_path.clone()).unwrap();
        assert!(store.grants[0].active_session);

        let now_active = store.toggle_session("org.tandem.assistant").unwrap();
        assert!(!now_active);
        assert_eq!(store.events.last().unwrap().decision, AuditDecision::Revoked);

        let resumed = store.toggle_session("org.tandem.assistant").unwrap();
        assert!(resumed);
        assert_eq!(store.events.last().unwrap().decision, AuditDecision::Allowed);

        let reloaded = AuditStore::load_from(policy_path, audit_path).unwrap();
        assert!(reloaded.grants[0].active_session);
        assert_eq!(reloaded.events.len(), store.events.len());
    }

    #[test]
    fn emergency_revoke_disables_active_sessions_and_write_layout_scopes() {
        let dir = tempfile::tempdir().unwrap();
        let policy_path = dir.path().join("policy.json");
        let audit_path = dir.path().join("audit.json");

        let mut store = AuditStore::load_from(policy_path.clone(), audit_path.clone()).unwrap();
        store
            .toggle_scope("org.tandem.assistant", PermissionScope::FilesWrite)
            .unwrap();
        assert!(store.active_grant_count() >= 2);
        assert!(store.elevated_scope_count() >= 3);

        let summary = store.revoke_all_active_sessions().unwrap();
        assert_eq!(summary.revoked_sessions, 2);
        assert!(summary.revoked_scopes >= 4);
        assert_eq!(store.active_grant_count(), 0);
        assert_eq!(store.elevated_scope_count(), 0);

        for grant in &store.grants {
            assert!(!grant.active_session);
            assert!(
                grant
                    .allowed_scopes
                    .iter()
                    .all(|s| !s.is_write_or_layout())
            );
        }
        // Read-only WindowRead scope remains intact
        assert!(store.grants[0].has_scope(PermissionScope::WindowRead));

        let last = store.events.last().unwrap();
        assert_eq!(last.decision, AuditDecision::Revoked);
        assert_eq!(last.action, "一键撤销全部活动授权");

        let reloaded = AuditStore::load_from(policy_path, audit_path).unwrap();
        assert_eq!(reloaded.active_grant_count(), 0);
        assert_eq!(reloaded.events.last().unwrap().action, "一键撤销全部活动授权");
    }

    #[test]
    fn audit_filtering_matches_decision_and_search_queries() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = AuditStore::load_from(
            dir.path().join("policy.json"),
            dir.path().join("audit.json"),
        )
        .unwrap();

        let all = store.filter_events(None, "");
        assert_eq!(all.len(), 4);
        assert!(all[0].id > all[3].id);

        let denied = store.filter_events(Some(AuditDecision::Denied), "");
        assert_eq!(denied.len(), 1);
        assert_eq!(denied[0].scope, PermissionScope::FilesWrite);

        let by_keyword = store.filter_events(None, "ACI MCP");
        assert_eq!(by_keyword.len(), 1);
        assert_eq!(by_keyword[0].decision, AuditDecision::Denied);

        let by_scope_label = store.filter_events(Some(AuditDecision::Allowed), "桌面通知");
        assert_eq!(by_scope_label.len(), 1);

        store.revoke_all_active_sessions().unwrap();
        let revoked_emergency = store.filter_events(Some(AuditDecision::Revoked), "一键撤销");
        assert_eq!(revoked_emergency.len(), 1);
    }

    #[test]
    fn scan_checklist_plugins_validates_v1_v2_sha256_and_hygiene() {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

        // 1. Valid v2 checklist package with exact matching SHA-256 and safe 0755/0644 permissions
        let pkg_v2 = dir.path().join("net.example.Travel");
        fs::create_dir(&pkg_v2).unwrap();
        fs::set_permissions(&pkg_v2, fs::Permissions::from_mode(0o755)).unwrap();
        let provider_src = b"print('travel checklist provider')\n";
        let provider_v2 = pkg_v2.join("provider.py");
        fs::write(&provider_v2, provider_src).unwrap();
        fs::set_permissions(&provider_v2, fs::Permissions::from_mode(0o644)).unwrap();
        let manifest_v2 = pkg_v2.join("app.json");
        fs::write(
            &manifest_v2,
            serde_json::json!({
                "id": "net.example.Travel",
                "name": "出行备忘",
                "profile": "tandem.checklist.v2",
                "sha256": sha256_hex(provider_src),
            })
            .to_string(),
        )
        .unwrap();
        fs::set_permissions(&manifest_v2, fs::Permissions::from_mode(0o644)).unwrap();

        // 2. v1 checklist package with mismatched SHA-256 and world-writable provider.py
        let pkg_v1 = dir.path().join("com.acme.Notes");
        fs::create_dir(&pkg_v1).unwrap();
        fs::set_permissions(&pkg_v1, fs::Permissions::from_mode(0o755)).unwrap();
        let provider_v1 = pkg_v1.join("provider.py");
        fs::write(&provider_v1, b"print('tampered')\n").unwrap();
        fs::set_permissions(&provider_v1, fs::Permissions::from_mode(0o666)).unwrap();
        let manifest_v1 = pkg_v1.join("app.json");
        fs::write(
            &manifest_v1,
            serde_json::json!({
                "id": "com.acme.Notes",
                "name": "项目清单",
                "profile": "tandem.checklist.v1",
                "sha256": "0".repeat(64),
            })
            .to_string(),
        )
        .unwrap();
        fs::set_permissions(&manifest_v1, fs::Permissions::from_mode(0o644)).unwrap();

        // 3. Invalid reserved-prefix package missing provider.py
        let pkg_bad = dir.path().join("org.tandem.Forbidden");
        fs::create_dir(&pkg_bad).unwrap();
        fs::set_permissions(&pkg_bad, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            pkg_bad.join("app.json"),
            serde_json::json!({
                "id": "org.tandem.Forbidden",
                "name": "本机待办",
                "profile": "tandem.checklist.v3",
                "sha256": "not-a-hash",
            })
            .to_string(),
        )
        .unwrap();

        let plugins = scan_checklist_plugins(dir.path());
        assert_eq!(plugins.len(), 3);
        // Sorted lexicographically by folder name
        assert_eq!(plugins[0].folder_name, "com.acme.Notes");
        assert_eq!(plugins[1].folder_name, "net.example.Travel");
        assert_eq!(plugins[2].folder_name, "org.tandem.Forbidden");

        // Verify v1 tampered package
        let p1 = &plugins[0];
        assert_eq!(p1.profile, ChecklistProfile::V1);
        assert!(p1.provider_present);
        assert!(!p1.sha256_matches);
        assert!(!p1.mode_safe);
        assert!(p1.hygiene_warnings.iter().any(|w| w.contains("SHA-256")));
        assert!(p1.hygiene_warnings.iter().any(|w| w.contains("写入")));

        // Verify v2 valid package
        let p2 = &plugins[1];
        assert_eq!(p2.id, "net.example.Travel");
        assert_eq!(p2.name, "出行备忘");
        assert_eq!(p2.profile, ChecklistProfile::V2);
        assert!(p2.provider_present);
        assert!(p2.sha256_matches);
        assert!(p2.mode_safe);
        assert!(p2.no_symlinks);
        assert_eq!(p2.sha256_prefix.len(), 12);

        // Verify bad reserved package
        let p3 = &plugins[2];
        assert_eq!(p3.profile, ChecklistProfile::Unknown);
        assert!(!p3.provider_present);
        assert!(!p3.sha256_matches);
        assert!(p3.hygiene_warnings.len() >= 4);

        // Non-existent directory returns empty
        assert!(scan_checklist_plugins(&dir.path().join("does-not-exist")).is_empty());
    }

    #[test]
    fn validates_checklist_ids_and_names() {
        assert!(is_valid_checklist_id("net.example.Travel"));
        assert!(is_valid_checklist_id("io.github.User123.Checklist"));
        assert!(!is_valid_checklist_id("org.example.Inbox"));
        assert!(!is_valid_checklist_id("org.tandem.Custom"));
        assert!(!is_valid_checklist_id("two.parts"));
        assert!(!is_valid_checklist_id("net.1bad.Travel"));

        assert!(is_valid_checklist_name("出行备忘"));
        assert!(is_valid_checklist_name("Travel List"));
        assert!(!is_valid_checklist_name(""));
        assert!(!is_valid_checklist_name(" 含首尾空格 "));
        assert!(!is_valid_checklist_name("本机待办"));
        assert!(!is_valid_checklist_name("Bad<Name>"));
    }
}
