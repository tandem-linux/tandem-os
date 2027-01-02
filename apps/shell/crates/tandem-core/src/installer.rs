//! TandemOS Visual System Installer Domain Core (`tandem_core::installer`).
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) decoupled from GPUI:
//! - Extensible language, XKB keyboard layout/variant, and IANA timezone catalogs
//! - Block device inventory with non-bypassable host/live medium safety locking
//! - Unrestricted-length password/LUKS2 configuration validation
//! - Dual-SquashFS (`01-base.squashfs` / `filesystem.squashfs`) provisioning engine
//! - Newline-delimited JSON IPC protocol between `tandem-shell` and `tandem-installd`

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

pub const DEFAULT_INSTALLD_SOCKET: &str = "/run/tandem-installd/install.sock";
pub const LUKS_MAPPER_NAME: &str = "tandem_crypt_root";
const ADMIN_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirmwareMode {
    #[default]
    Uefi,
    Bios,
}

impl FirmwareMode {
    pub fn detect() -> Self {
        if Path::new("/sys/firmware/efi").exists() {
            Self::Uefi
        } else {
            Self::Bios
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Uefi => "UEFI",
            Self::Bios => "BIOS",
        }
    }
}

/// Execution safety policy enforcing disk-write boundaries.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyMode {
    /// Pure in-memory simulation; never touches real disks or invokes privileged tools.
    #[default]
    Mock,
    /// Safe host testing mode: only `/dev/loop*` file-backed block devices are unlocked.
    LoopOnly,
    /// Live ISO installation mode: unlocks physical/VirtIO disks that do NOT back
    /// the Live boot medium or any non-overlay mounted host root.
    LiveInstall,
}

#[derive(Clone, Copy, Debug)]
pub struct LanguageOption {
    pub locale: &'static str,
    pub name: &'static str,
}

pub const LANGUAGES: &[LanguageOption] = &[
    LanguageOption { locale: "zh_CN.UTF-8", name: "简体中文" },
    LanguageOption { locale: "zh_TW.UTF-8", name: "繁體中文" },
    LanguageOption { locale: "en_US.UTF-8", name: "English (US)" },
    LanguageOption { locale: "ja_JP.UTF-8", name: "日本語" },
    LanguageOption { locale: "ko_KR.UTF-8", name: "한국어" },
    LanguageOption { locale: "de_DE.UTF-8", name: "Deutsch" },
    LanguageOption { locale: "fr_FR.UTF-8", name: "Français" },
];

#[derive(Clone, Copy, Debug)]
pub struct KeyboardVariantOption {
    pub id: &'static str,
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct KeyboardLayoutOption {
    pub code: &'static str,
    pub name: &'static str,
    pub variants: &'static [KeyboardVariantOption],
}

pub const KEYBOARD_LAYOUTS: &[KeyboardLayoutOption] = &[
    KeyboardLayoutOption {
        code: "us",
        name: "英语（美式）",
        variants: &[
            KeyboardVariantOption { id: "", name: "标准 QWERTY" },
            KeyboardVariantOption { id: "intl", name: "美式国际（带死键）" },
            KeyboardVariantOption { id: "dvorak", name: "Dvorak" },
            KeyboardVariantOption { id: "colemak", name: "Colemak" },
        ],
    },
    KeyboardLayoutOption {
        code: "cn",
        name: "中文",
        variants: &[
            KeyboardVariantOption { id: "", name: "美式布局 + fcitx5 拼音" },
            KeyboardVariantOption { id: "wubi", name: "美式布局 + fcitx5 五笔" },
        ],
    },
    KeyboardLayoutOption {
        code: "gb",
        name: "英语（英式）",
        variants: &[KeyboardVariantOption { id: "", name: "标准 UK" }],
    },
    KeyboardLayoutOption {
        code: "jp",
        name: "日语",
        variants: &[KeyboardVariantOption { id: "", name: "JIS OADG 109A" }],
    },
    KeyboardLayoutOption {
        code: "kr",
        name: "韩语",
        variants: &[KeyboardVariantOption { id: "", name: "101/104 键兼容" }],
    },
    KeyboardLayoutOption {
        code: "de",
        name: "德语",
        variants: &[
            KeyboardVariantOption { id: "", name: "标准 QWERTZ" },
            KeyboardVariantOption { id: "nodeadkeys", name: "无死键" },
        ],
    },
    KeyboardLayoutOption {
        code: "fr",
        name: "法语",
        variants: &[KeyboardVariantOption { id: "", name: "标准 AZERTY" }],
    },
];

#[derive(Clone, Copy, Debug)]
pub struct TimezoneOption {
    pub id: &'static str,
    pub label: &'static str,
    pub utc_offset: &'static str,
}

pub const TIMEZONES: &[TimezoneOption] = &[
    TimezoneOption { id: "Asia/Shanghai", label: "北京 / 上海", utc_offset: "UTC+8" },
    TimezoneOption { id: "Asia/Hong_Kong", label: "香港", utc_offset: "UTC+8" },
    TimezoneOption { id: "Asia/Taipei", label: "台北", utc_offset: "UTC+8" },
    TimezoneOption { id: "Asia/Singapore", label: "新加坡", utc_offset: "UTC+8" },
    TimezoneOption { id: "Asia/Tokyo", label: "东京", utc_offset: "UTC+9" },
    TimezoneOption { id: "Asia/Seoul", label: "首尔", utc_offset: "UTC+9" },
    TimezoneOption { id: "UTC", label: "UTC", utc_offset: "UTC+0" },
    TimezoneOption { id: "Europe/London", label: "伦敦", utc_offset: "UTC+0" },
    TimezoneOption { id: "Europe/Berlin", label: "柏林 / 巴黎", utc_offset: "UTC+1" },
    TimezoneOption { id: "America/New_York", label: "纽约", utc_offset: "UTC-5" },
    TimezoneOption { id: "America/Los_Angeles", label: "洛杉矶", utc_offset: "UTC-8" },
];

pub fn find_keyboard_layout(code: &str) -> &'static KeyboardLayoutOption {
    KEYBOARD_LAYOUTS
        .iter()
        .find(|k| k.code == code)
        .unwrap_or(&KEYBOARD_LAYOUTS[0])
}

pub fn find_language_name(locale: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|l| l.locale == locale)
        .map(|l| l.name)
        .unwrap_or("简体中文")
}

/// Candidate target block device surfaced in the installer UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetDisk {
    pub dev_path: String,
    pub model: String,
    pub transport: String,
    pub size_bytes: u64,
    pub serial: String,
    pub tag: String,
    /// When `Some(reason)`, this disk is protected and cannot be wiped.
    pub locked_reason: Option<String>,
}

impl TargetDisk {
    pub fn is_locked(&self) -> bool {
        self.locked_reason.is_some()
    }
}

/// Complete user-approved installation blueprint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallConfig {
    pub language: String,
    pub keyboard_layout: String,
    pub keyboard_variant: String,
    pub target_disk: String,
    pub firmware: FirmwareMode,
    pub encrypt_luks2: bool,
    pub luks_passphrase: String,
    pub timezone: String,
    pub ntp_enabled: bool,
    pub full_name: String,
    pub username: String,
    pub hostname: String,
    pub user_password: String,
}

impl Default for InstallConfig {
    fn default() -> Self {
        Self {
            language: "zh_CN.UTF-8".into(),
            keyboard_layout: "us".into(),
            keyboard_variant: String::new(),
            target_disk: String::new(),
            firmware: FirmwareMode::detect(),
            encrypt_luks2: false,
            luks_passphrase: String::new(),
            timezone: "Asia/Shanghai".into(),
            ntp_enabled: true,
            full_name: String::new(),
            username: "tandem".into(),
            hostname: "tandem-pc".into(),
            user_password: String::new(),
        }
    }
}

const RESERVED_USERNAMES: &[&str] = &[
    "root",
    "daemon",
    "bin",
    "sys",
    "sync",
    "games",
    "man",
    "lp",
    "mail",
    "news",
    "uucp",
    "proxy",
    "www-data",
    "backup",
    "nobody",
    "systemd-network",
    "systemd-resolve",
    "systemd-timesync",
    "messagebus",
    "sddm",
    "polkitd",
];

pub fn validate_username(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > 32 {
        return Err("用户名需为 1–32 个字符");
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap_or(' ');
    if !(first.is_ascii_lowercase() || first == '_') {
        return Err("需以小写字母或下划线开头");
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') {
        return Err("仅限小写字母、数字、_ 或 -");
    }
    if RESERVED_USERNAMES.contains(&name) {
        return Err("该名称为系统保留账户");
    }
    Ok(())
}

pub fn validate_hostname(host: &str) -> Result<(), &'static str> {
    if host.is_empty() || host.len() > 63 {
        return Err("设备名需为 1–63 个字符");
    }
    let bytes = host.as_bytes();
    let first = bytes[0];
    let last = bytes[bytes.len() - 1];
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err("需以小写字母或数字开头");
    }
    if !last.is_ascii_lowercase() && !last.is_ascii_digit() {
        return Err("不能以连字符结尾");
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("仅限小写字母、数字和 -");
    }
    Ok(())
}

pub fn validate_locale(locale: &str) -> Result<(), &'static str> {
    if locale.is_empty() || locale.len() > 64 {
        return Err("语言标识无效");
    }
    if !locale
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '-'))
    {
        return Err("语言标识包含非法字符");
    }
    Ok(())
}

pub fn validate_keyboard(layout: &str, variant: &str) -> Result<(), &'static str> {
    if layout.is_empty()
        || layout.len() > 32
        || !layout
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
    {
        return Err("键盘布局代码无效");
    }
    if variant.len() > 32
        || !variant
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    {
        return Err("键盘变体代码无效");
    }
    Ok(())
}

pub fn validate_timezone(tz: &str) -> Result<(), &'static str> {
    if tz.is_empty() || tz.len() > 64 || tz.starts_with('/') || tz.ends_with('/') {
        return Err("时区标识无效");
    }
    for seg in tz.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || !seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
        {
            return Err("时区路径包含非法段");
        }
    }
    Ok(())
}

impl InstallConfig {
    /// Validate full configuration prior to launching installation.
    /// Note: Password and LUKS passphrase impose NO minimum or maximum character-length
    /// restriction beyond being non-empty and free of NUL/CR/LF control bytes that
    /// would corrupt `chpasswd` or `cryptsetup --key-file -` boot unlock.
    pub fn validate(&self, available_disks: &[TargetDisk]) -> Result<(), String> {
        validate_locale(&self.language).map_err(String::from)?;
        validate_keyboard(&self.keyboard_layout, &self.keyboard_variant).map_err(String::from)?;
        validate_timezone(&self.timezone).map_err(String::from)?;

        if self.target_disk.trim().is_empty() {
            return Err("请选择目标磁盘".into());
        }
        let disk = available_disks
            .iter()
            .find(|d| d.dev_path == self.target_disk)
            .ok_or_else(|| format!("未找到目标磁盘 {}", self.target_disk))?;
        if let Some(reason) = &disk.locked_reason {
            return Err(format!("磁盘 {} 已锁定（{}），禁止写入", disk.dev_path, reason));
        }
        if disk.size_bytes < 4 * 1024 * 1024 * 1024 {
            return Err("目标磁盘容量不足 4 GiB".into());
        }
        if self.encrypt_luks2 {
            if self.luks_passphrase.is_empty() {
                return Err("请输入全盘加密口令".into());
            }
            if self
                .luks_passphrase
                .chars()
                .any(|c| matches!(c, '\0' | '\n' | '\r'))
            {
                return Err("加密口令不能包含换行或空字符".into());
            }
        }
        validate_username(&self.username).map_err(String::from)?;
        validate_hostname(&self.hostname).map_err(String::from)?;
        if self.user_password.is_empty() {
            return Err("请输入账户密码".into());
        }
        if self
            .user_password
            .chars()
            .any(|c| matches!(c, '\0' | '\n' | '\r'))
        {
            return Err("密码不能包含换行或空字符".into());
        }
        if self
            .full_name
            .chars()
            .any(|c| matches!(c, ':' | '\n' | '\r' | '\0'))
        {
            return Err("姓名不能包含冒号或换行符".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStage {
    Partition,
    LuksSetup,
    ExtractBase,
    ConfigureSystem,
    Initramfs,
    Bootloader,
    Finalize,
}

impl InstallStage {
    pub const ALL: &'static [InstallStage] = &[
        Self::Partition,
        Self::LuksSetup,
        Self::ExtractBase,
        Self::ConfigureSystem,
        Self::Initramfs,
        Self::Bootloader,
        Self::Finalize,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Partition => "分区与格式化",
            Self::LuksSetup => "初始化加密卷",
            Self::ExtractBase => "复制系统文件",
            Self::ConfigureSystem => "写入系统与账户",
            Self::Initramfs => "生成启动镜像",
            Self::Bootloader => "安装引导程序",
            Self::Finalize => "完成收尾",
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Partition => 0,
            Self::LuksSetup => 1,
            Self::ExtractBase => 2,
            Self::ConfigureSystem => 3,
            Self::Initramfs => 4,
            Self::Bootloader => 5,
            Self::Finalize => 6,
        }
    }
}

/// Client -> `tandem-installd` JSON request over Unix socket.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum InstallRequest {
    ProbeDisks,
    StartInstall {
        config: Box<InstallConfig>,
        #[serde(default)]
        simulate_failure: bool,
    },
}

/// `tandem-installd` -> Client streaming JSON event over Unix socket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum InstallEvent {
    DiskInventory {
        firmware: FirmwareMode,
        disks: Vec<TargetDisk>,
    },
    Progress {
        stage: InstallStage,
        percent: u8,
        message: String,
    },
    Log {
        line: String,
    },
    Completed,
    Failed {
        stage: InstallStage,
        error: String,
    },
}

/// Compute Linux partition device path (`/dev/vda` -> `/dev/vda1`, `/dev/nvme0n1` -> `/dev/nvme0n1p1`, `/dev/loop0` -> `/dev/loop0p1`).
pub fn partition_path(disk_dev: &str, part_num: u8) -> String {
    let ends_with_digit = disk_dev
        .chars()
        .last()
        .is_some_and(|c| c.is_ascii_digit());
    if ends_with_digit {
        format!("{disk_dev}p{part_num}")
    } else {
        format!("{disk_dev}{part_num}")
    }
}

/// Generate `sfdisk` GPT script for full-disk TandemOS provisioning.
/// When `encrypt_luks2` is true, creates a dedicated 1024 MiB unencrypted `/boot`
/// partition (`p2`) before the LUKS2 root container (`p3`) so GRUB2 boots natively
/// on both UEFI and BIOS while preserving full `argon2id` LUKS2 root encryption.
pub fn sfdisk_script(firmware: FirmwareMode, encrypt_luks2: bool) -> &'static str {
    match (firmware, encrypt_luks2) {
        (FirmwareMode::Uefi, false) => {
            "label: gpt\n\
             size=512M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=\"EFI System\"\n\
             type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"TandemOS\"\n"
        }
        (FirmwareMode::Uefi, true) => {
            "label: gpt\n\
             size=512M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=\"EFI System\"\n\
             size=1024M, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"TandemBoot\"\n\
             type=CA7D7CCB-63ED-4C53-861C-1742536059CC, name=\"TandemCrypt\"\n"
        }
        (FirmwareMode::Bios, false) => {
            "label: gpt\n\
             size=1M, type=21686148-6449-6E6F-744E-656564454649, name=\"BIOS Boot\"\n\
             type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"TandemOS\"\n"
        }
        (FirmwareMode::Bios, true) => {
            "label: gpt\n\
             size=1M, type=21686148-6449-6E6F-744E-656564454649, name=\"BIOS Boot\"\n\
             size=1024M, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"TandemBoot\"\n\
             type=CA7D7CCB-63ED-4C53-861C-1742536059CC, name=\"TandemCrypt\"\n"
        }
    }
}

pub fn generate_fstab(
    firmware: FirmwareMode,
    root_fs_uuid: &str,
    boot_fs_uuid: Option<&str>,
    efi_fs_uuid: Option<&str>,
    encrypted_mapper: Option<&str>,
) -> String {
    let mut out = String::from("# /etc/fstab: TandemOS static filesystem table\n");
    if let Some(mapper) = encrypted_mapper {
        out.push_str(&format!(
            "/dev/mapper/{mapper}  /  ext4  errors=remount-ro  0  1\n"
        ));
    } else {
        out.push_str(&format!(
            "UUID={root_fs_uuid}  /  ext4  errors=remount-ro  0  1\n"
        ));
    }
    if let Some(b_uuid) = boot_fs_uuid
        && !b_uuid.is_empty()
    {
        out.push_str(&format!("UUID={b_uuid}  /boot  ext4  defaults  0  2\n"));
    }
    if firmware == FirmwareMode::Uefi
        && let Some(esp_uuid) = efi_fs_uuid
        && !esp_uuid.is_empty()
    {
        out.push_str(&format!(
            "UUID={esp_uuid}  /boot/efi  vfat  umask=0077  0  1\n"
        ));
    }
    out
}

pub fn generate_crypttab(luks_uuid: &str, mapper_name: &str) -> String {
    format!("{mapper_name} UUID={luks_uuid} none luks,discard\n")
}

pub fn generate_hosts(hostname: &str) -> String {
    format!(
        "127.0.0.1\tlocalhost\n127.0.1.1\t{hostname}\n::1\t\tlocalhost ip6-localhost ip6-loopback\n"
    )
}

pub fn generate_keyboard_conf(layout: &str, variant: &str) -> String {
    format!(
        "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{layout}\"\nXKBVARIANT=\"{variant}\"\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n"
    )
}

/// Synthetic disk inventory for `--mock` mode (100% isolated from host disks).
pub fn mock_disks() -> Vec<TargetDisk> {
    vec![
        TargetDisk {
            dev_path: "/dev/vda".into(),
            model: "VirtIO Disk".into(),
            transport: "VirtIO".into(),
            size_bytes: 32 * 1024 * 1024 * 1024,
            serial: "TANDEM-MOCK-001".into(),
            tag: "空白".into(),
            locked_reason: None,
        },
        TargetDisk {
            dev_path: "/dev/nvme0n1".into(),
            model: "Samsung SSD 980 PRO".into(),
            transport: "NVMe".into(),
            size_bytes: 500_107_862_016,
            serial: "S5GXNX0R812490".into(),
            tag: "Windows 11".into(),
            locked_reason: None,
        },
        TargetDisk {
            dev_path: "/dev/sda".into(),
            model: "SanDisk Ultra USB".into(),
            transport: "USB".into(),
            size_bytes: 16_000_000_000,
            serial: "LIVE-USB-BOOT".into(),
            tag: "启动盘".into(),
            locked_reason: Some("启动盘".into()),
        },
    ]
}

#[derive(Deserialize)]
struct LsblkRoot {
    #[serde(default)]
    blockdevices: Vec<LsblkNode>,
}

#[derive(Deserialize)]
struct LsblkNode {
    #[serde(default)]
    kname: String,
    #[serde(rename = "type", default)]
    dev_type: String,
    #[serde(default, deserialize_with = "de_u64")]
    size: u64,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    serial: Option<String>,
    #[serde(default)]
    fstype: Option<String>,
    #[serde(default)]
    mountpoint: Option<String>,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    tran: Option<String>,
    #[serde(default, deserialize_with = "de_bool")]
    ro: bool,
    #[serde(default)]
    children: Vec<LsblkNode>,
}

fn de_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Val {
        Num(u64),
        Str(String),
        Null,
    }
    Ok(match Val::deserialize(d)? {
        Val::Num(n) => n,
        Val::Str(s) => s.trim().parse().unwrap_or(0),
        Val::Null => 0,
    })
}

fn de_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Val {
        Bool(bool),
        Num(u64),
        Str(String),
        Null,
    }
    Ok(match Val::deserialize(d)? {
        Val::Bool(b) => b,
        Val::Num(n) => n != 0,
        Val::Str(s) => matches!(s.trim(), "1" | "true" | "True"),
        Val::Null => false,
    })
}

impl LsblkNode {
    fn all_mounts(&self, out: &mut HashSet<String>) {
        if let Some(m) = &self.mountpoint
            && !m.is_empty()
        {
            out.insert(m.clone());
        }
        for m in self.mountpoints.iter().flatten() {
            if !m.is_empty() {
                out.insert(m.clone());
            }
        }
        for child in &self.children {
            child.all_mounts(out);
        }
    }

    fn all_fstypes(&self, out: &mut Vec<String>) {
        if let Some(fs) = &self.fstype
            && !fs.is_empty()
        {
            out.push(fs.to_ascii_lowercase());
        }
        for child in &self.children {
            child.all_fstypes(out);
        }
    }
}

/// Parse `lsblk -J -b` JSON output and enforce `SafetyMode` locks so the running
/// host root disk and Live ISO boot medium can NEVER be overwritten.
pub fn parse_disks_with_safety(lsblk_json: &str, mode: SafetyMode) -> Result<Vec<TargetDisk>, String> {
    if mode == SafetyMode::Mock {
        return Ok(mock_disks());
    }
    let parsed: LsblkRoot =
        serde_json::from_str(lsblk_json).map_err(|e| format!("解析 lsblk 失败: {e}"))?;
    let mut result = Vec::new();

    for node in parsed.blockdevices {
        let include = match mode {
            SafetyMode::Mock => false,
            SafetyMode::LoopOnly => node.dev_type == "loop" || node.dev_type == "disk",
            SafetyMode::LiveInstall => node.dev_type == "disk",
        };
        if !include || node.kname.is_empty() || node.size == 0 {
            continue;
        }
        if node.kname.starts_with("zram")
            || node.kname.starts_with("ram")
            || node.kname.starts_with("fd")
            || node.kname.starts_with("sr")
        {
            continue;
        }

        let dev_path = format!("/dev/{}", node.kname);
        let mut mounts = HashSet::new();
        node.all_mounts(&mut mounts);
        let mut fstypes = Vec::new();
        node.all_fstypes(&mut fstypes);

        let backs_live = mounts.iter().any(|m| {
            m.starts_with("/run/live")
                || m.starts_with("/lib/live")
                || m == "/cdrom"
                || m.starts_with("/media/cdrom")
        });
        let backs_host = mounts.iter().any(|m| {
            matches!(
                m.as_str(),
                "/" | "/home" | "/boot" | "/boot/efi" | "/usr" | "/var" | "[SWAP]"
            )
        });
        let has_other_mounts = !mounts.is_empty();

        let locked_reason = if backs_live {
            Some("启动盘".to_string())
        } else if backs_host {
            Some("当前系统盘".to_string())
        } else if has_other_mounts {
            Some("包含已挂载分区".to_string())
        } else if node.ro {
            Some("只读设备".to_string())
        } else if mode == SafetyMode::LoopOnly && node.dev_type != "loop" {
            Some("安全测试已锁定物理盘".to_string())
        } else {
            None
        };

        let tag = if let Some(reason) = &locked_reason {
            reason.clone()
        } else if node.children.is_empty() && fstypes.is_empty() {
            "空白".into()
        } else if fstypes.iter().any(|f| f == "ntfs" || f == "bitlocker") {
            "已有 Windows 分区".into()
        } else if fstypes.iter().any(|f| f.starts_with("ext") || f == "btrfs" || f == "xfs" || f == "crypto_luks") {
            "已有 Linux 分区".into()
        } else {
            format!("{} 个分区", node.children.len())
        };

        let model = node
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| {
                if node.dev_type == "loop" {
                    format!("Loop 虚拟磁盘 ({})", node.kname)
                } else {
                    format!("本地磁盘 ({})", node.kname)
                }
            });
        let transport = node
            .tran
            .as_deref()
            .map(|t| t.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if node.dev_type == "loop" {
                    "LOOP".into()
                } else {
                    "DISK".into()
                }
            });
        let serial = node
            .serial
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("N/A")
            .to_string();

        result.push(TargetDisk {
            dev_path,
            model,
            transport,
            size_bytes: node.size,
            serial,
            tag,
            locked_reason,
        });
    }

    Ok(result)
}

/// Probe real or mock block devices under the given safety policy.
pub fn probe_disks(mode: SafetyMode) -> Result<Vec<TargetDisk>, String> {
    if mode == SafetyMode::Mock {
        return Ok(mock_disks());
    }
    let output = admin_cmd("lsblk")
        .args([
            "-J",
            "-b",
            "-o",
            "NAME,KNAME,TYPE,SIZE,MODEL,SERIAL,FSTYPE,MOUNTPOINT,MOUNTPOINTS,TRAN,RO",
        ])
        .output()
        .map_err(|e| format!("无法执行 lsblk: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "lsblk 退出码异常: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_disks_with_safety(&String::from_utf8_lossy(&output.stdout), mode)
}

/// Locate the SquashFS image to unpack, preferring Dual-SquashFS `01-base.squashfs`
/// (zero Live residue) and falling back to single `filesystem.squashfs`.
pub fn resolve_base_squashfs(explicit: Option<&Path>) -> Result<(PathBuf, bool), String> {
    if let Some(p) = explicit {
        if p.is_file() {
            let is_clean_base = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains("01-base"));
            return Ok((p.to_path_buf(), is_clean_base));
        }
        return Err(format!("指定的 SquashFS 镜像不存在: {}", p.display()));
    }
    if let Ok(env_path) = std::env::var("TANDEM_BASE_SQUASHFS") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            let is_clean_base = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains("01-base"));
            return Ok((p, is_clean_base));
        }
    }
    let candidates = [
        ("/run/live/medium/live/01-base.squashfs", true),
        ("/lib/live/mount/medium/live/01-base.squashfs", true),
        ("/cdrom/live/01-base.squashfs", true),
        ("/run/live/medium/live/filesystem.squashfs", false),
        ("/lib/live/mount/medium/live/filesystem.squashfs", false),
        ("/cdrom/live/filesystem.squashfs", false),
    ];
    for (path, is_clean_base) in candidates {
        let p = Path::new(path);
        if p.is_file() {
            return Ok((p.to_path_buf(), is_clean_base));
        }
    }
    Err("未找到安装源 SquashFS（01-base.squashfs 或 filesystem.squashfs）".into())
}

/// Pure in-memory installation simulator for `--mock` verification.
pub fn simulate_mock_install(
    config: &InstallConfig,
    simulate_failure: bool,
    step_delay: Duration,
    emit: &mut dyn FnMut(InstallEvent),
) {
    emit(InstallEvent::Log {
        line: format!(
            "[MOCK] 目标={} 固件={} 加密={} 账户={}@{}",
            config.target_disk,
            config.firmware.label(),
            config.encrypt_luks2,
            config.username,
            config.hostname
        ),
    });

    let stages: &[(InstallStage, u8, &str)] = &[
        (InstallStage::Partition, 15, "已规划 GPT 分区表并格式化文件系统"),
        (InstallStage::LuksSetup, 26, "已初始化 LUKS2 加密容器"),
        (InstallStage::ExtractBase, 70, "已展开 01-base.squashfs 到 /target"),
        (InstallStage::ConfigureSystem, 82, "已生成 fstab、时区、语言与管理员账户"),
        (InstallStage::Initramfs, 92, "已重建目标内核 initramfs"),
        (InstallStage::Bootloader, 97, "已写入 GRUB 引导配置"),
        (InstallStage::Finalize, 100, "已卸载 /target 并同步缓存"),
    ];

    for &(stage, pct, msg) in stages {
        if stage == InstallStage::LuksSetup && !config.encrypt_luks2 {
            continue;
        }
        emit(InstallEvent::Progress {
            stage,
            percent: pct.saturating_sub(8),
            message: stage.label().into(),
        });
        if !step_delay.is_zero() {
            thread::sleep(step_delay);
        }
        if simulate_failure && stage == InstallStage::Bootloader {
            emit(InstallEvent::Log {
                line: "[ERR] 模拟引导写入失败，已自动卸载 /target 并回退挂载状态".into(),
            });
            emit(InstallEvent::Failed {
                stage,
                error: "模拟引导写入异常（未改动任何真实磁盘）".into(),
            });
            return;
        }
        emit(InstallEvent::Log {
            line: format!("[OK] {msg}"),
        });
        emit(InstallEvent::Progress {
            stage,
            percent: pct,
            message: msg.into(),
        });
    }
    emit(InstallEvent::Completed);
}

fn admin_cmd(prog: &str) -> Command {
    let mut cmd = Command::new(prog);
    cmd.env("PATH", ADMIN_PATH)
        .env("DEBIAN_FRONTEND", "noninteractive");
    cmd
}

fn find_admin_tool(name: &str) -> Option<PathBuf> {
    for dir in ADMIN_PATH.split(':') {
        let p = Path::new(dir).join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn run_cmd(
    prog: &str,
    args: &[&str],
    stdin_data: Option<&[u8]>,
    emit: &mut dyn FnMut(InstallEvent),
) -> Result<String, String> {
    emit(InstallEvent::Log {
        line: format!("$ {} {}", prog, args.join(" ")),
    });
    let mut cmd = admin_cmd(prog);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动 {prog}: {e}"))?;
    if let Some(input) = stdin_data
        && let Some(mut sin) = child.stdin.take()
    {
        sin.write_all(input)
            .map_err(|e| format!("写入 {prog} 标准输入失败: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("等待 {prog} 失败: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(format!("{prog} 执行失败: {detail}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn blkid_uuid(dev: &str) -> Result<String, String> {
    let out = admin_cmd("blkid")
        .args(["-s", "UUID", "-o", "value", dev])
        .output()
        .map_err(|e| format!("执行 blkid 失败: {e}"))?;
    let uuid = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if uuid.is_empty() {
        return Err(format!("未能读取 {dev} 的文件系统 UUID"));
    }
    Ok(uuid)
}

/// Write a clean GPT partition table onto `target_disk`:
/// - Unencrypted: `p1` = ESP/BIOS Boot (`p1_mib`), `p2` = remaining TandemOS `/`
/// - LUKS2 (`sep_boot_mib = Some(m)`): `p1` = ESP/BIOS Boot, `p2` = `m` MiB `/boot`, `p3` = remaining LUKS2 `/`
///
/// Supports `sgdisk` (Debian 13 default via `gdisk`), `sfdisk`, and `parted`.
pub fn partition_gpt_disk(
    target_disk: &str,
    firmware: FirmwareMode,
    p1_mib: u32,
    sep_boot_mib: Option<u32>,
    emit: &mut dyn FnMut(InstallEvent),
) -> Result<(), String> {
    if find_admin_tool("sgdisk").is_some() {
        let p1_spec = format!("1:1MiB:+{p1_mib}MiB");
        let (p1_type, p1_name) = match firmware {
            FirmwareMode::Uefi => ("1:EF00", "1:EFI System"),
            FirmwareMode::Bios => ("1:EF02", "1:BIOS Boot"),
        };
        if let Some(boot_mib) = sep_boot_mib {
            let p2_spec = format!("2:0:+{boot_mib}MiB");
            run_cmd(
                "sgdisk",
                &[
                    "--zap-all",
                    "-n",
                    &p1_spec,
                    "-t",
                    p1_type,
                    "-c",
                    p1_name,
                    "-n",
                    &p2_spec,
                    "-t",
                    "2:8300",
                    "-c",
                    "2:TandemBoot",
                    "-n",
                    "3:0:0",
                    "-t",
                    "3:8309",
                    "-c",
                    "3:TandemCrypt",
                    target_disk,
                ],
                None,
                emit,
            )?;
        } else {
            run_cmd(
                "sgdisk",
                &[
                    "--zap-all",
                    "-n",
                    &p1_spec,
                    "-t",
                    p1_type,
                    "-c",
                    p1_name,
                    "-n",
                    "2:0:0",
                    "-t",
                    "2:8300",
                    "-c",
                    "2:TandemOS",
                    target_disk,
                ],
                None,
                emit,
            )?;
        }
        return Ok(());
    }
    if find_admin_tool("sfdisk").is_some() {
        let p1_type = match firmware {
            FirmwareMode::Uefi => "C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=\"EFI System\"",
            FirmwareMode::Bios => "21686148-6449-6E6F-744E-656564454649, name=\"BIOS Boot\"",
        };
        let script = if let Some(boot_mib) = sep_boot_mib {
            format!(
                "label: gpt\nsize={p1_mib}M, type={p1_type}\nsize={boot_mib}M, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"TandemBoot\"\ntype=CA7D7CCB-63ED-4C53-861C-1742536059CC, name=\"TandemCrypt\"\n"
            )
        } else {
            format!(
                "label: gpt\nsize={p1_mib}M, type={p1_type}\ntype=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"TandemOS\"\n"
            )
        };
        run_cmd(
            "sfdisk",
            &["--wipe", "always", target_disk],
            Some(script.as_bytes()),
            emit,
        )?;
        return Ok(());
    }
    if find_admin_tool("parted").is_some() {
        let p1_end = 1 + p1_mib;
        let p1_end_str = format!("{p1_end}MiB");
        run_cmd("parted", &["-s", target_disk, "mklabel", "gpt"], None, emit)?;
        match firmware {
            FirmwareMode::Uefi => {
                run_cmd(
                    "parted",
                    &[
                        "-s",
                        target_disk,
                        "mkpart",
                        "EFI",
                        "fat32",
                        "1MiB",
                        &p1_end_str,
                        "set",
                        "1",
                        "esp",
                        "on",
                    ],
                    None,
                    emit,
                )?;
            }
            FirmwareMode::Bios => {
                run_cmd(
                    "parted",
                    &[
                        "-s",
                        target_disk,
                        "mkpart",
                        "BIOS",
                        "1MiB",
                        &p1_end_str,
                        "set",
                        "1",
                        "bios_grub",
                        "on",
                    ],
                    None,
                    emit,
                )?;
            }
        }
        if let Some(boot_mib) = sep_boot_mib {
            let p2_end_str = format!("{}MiB", p1_end + boot_mib);
            run_cmd(
                "parted",
                &[
                    "-s",
                    target_disk,
                    "mkpart",
                    "TandemBoot",
                    "ext4",
                    &p1_end_str,
                    &p2_end_str,
                ],
                None,
                emit,
            )?;
            run_cmd(
                "parted",
                &[
                    "-s",
                    target_disk,
                    "mkpart",
                    "TandemCrypt",
                    "ext4",
                    &p2_end_str,
                    "100%",
                ],
                None,
                emit,
            )?;
        } else {
            run_cmd(
                "parted",
                &[
                    "-s",
                    target_disk,
                    "mkpart",
                    "TandemOS",
                    "ext4",
                    &p1_end_str,
                    "100%",
                ],
                None,
                emit,
            )?;
        }
        return Ok(());
    }
    Err("未找到 GPT 分区工具（需要 sgdisk、sfdisk 或 parted）".into())
}

struct RollbackGuard {
    mounts: Vec<PathBuf>,
    luks_mapper: Option<String>,
    armed: bool,
}

impl RollbackGuard {
    fn new() -> Self {
        Self {
            mounts: Vec::new(),
            luks_mapper: None,
            armed: true,
        }
    }

    fn record_mount(&mut self, path: PathBuf) {
        self.mounts.push(path);
    }

    fn teardown(&mut self) {
        while let Some(m) = self.mounts.pop() {
            let _ = admin_cmd("umount").arg("-l").arg(&m).status();
        }
        if let Some(mapper) = self.luks_mapper.take() {
            let _ = admin_cmd("cryptsetup")
                .args(["close", &mapper])
                .status();
        }
        let _ = admin_cmd("sync").status();
        self.armed = false;
    }
}

impl Drop for RollbackGuard {
    fn drop(&mut self) {
        if self.armed {
            self.teardown();
        }
    }
}

/// Remove Live-only service masks and temporary setup hooks when unpacking a
/// single `filesystem.squashfs` fallback instead of a clean `01-base.squashfs`.
pub fn strip_live_residue(target: &Path) {
    let removals = [
        "etc/systemd/system/tandem-live-setup.service",
        "etc/systemd/system/tandem-installd.service",
        "etc/systemd/system/sddm.service.d/10-live.conf",
        "usr/local/libexec/tandem-live-setup",
        "usr/local/libexec/tandem-live-greeter",
        "usr/local/libexec/tandem-live-session",
        "usr/local/libexec/tandem-installd",
        "usr/local/bin/tandem-installer",
        "usr/share/applications/tandem-installer.desktop",
    ];
    for rel in removals {
        let _ = fs::remove_file(target.join(rel));
    }
    let unmasks = [
        "getty@tty1.service",
        "NetworkManager.service",
        "NetworkManager-wait-online.service",
        "systemd-networkd.service",
        "systemd-networkd.socket",
        "systemd-timesyncd.service",
        "wpa_supplicant.service",
        "bluetooth.service",
        "udisks2.service",
        "sleep.target",
        "suspend.target",
        "hibernate.target",
        "hybrid-sleep.target",
        "suspend-then-hibernate.target",
    ];
    for unit in unmasks {
        let p = target.join("etc/systemd/system").join(unit);
        if fs::symlink_metadata(&p)
            .ok()
            .is_some_and(|m| m.file_type().is_symlink())
            && fs::read_link(&p).ok().as_deref() == Some(Path::new("/dev/null"))
        {
            let _ = fs::remove_file(&p);
        }
    }
}

/// Deterministic filesystem configuration writer for `/target/etc/*` (fstab,
/// crypttab, hostname, hosts, locale, keyboard, localtime symlink, machine-id,
/// and optional Live residue stripping). Extracted so it can be unit-tested on
/// real directories without root.
pub fn write_target_system_configs(
    target_mount_dir: &Path,
    config: &InstallConfig,
    root_uuid: &str,
    boot_uuid: Option<&str>,
    efi_uuid: Option<&str>,
    luks_uuid: Option<&str>,
    is_clean_base: bool,
) -> Result<(), String> {
    if !is_clean_base {
        strip_live_residue(target_mount_dir);
    }

    let etc_dir = target_mount_dir.join("etc");
    let default_dir = etc_dir.join("default");
    fs::create_dir_all(&default_dir).map_err(|e| format!("创建 /etc/default 失败: {e}"))?;

    let fstab = generate_fstab(
        config.firmware,
        root_uuid,
        boot_uuid,
        efi_uuid,
        config.encrypt_luks2.then_some(LUKS_MAPPER_NAME),
    );
    fs::write(etc_dir.join("fstab"), fstab).map_err(|e| format!("写入 fstab 失败: {e}"))?;

    if config.encrypt_luks2 {
        let lu = luks_uuid.ok_or_else(|| "缺少 LUKS 分区 UUID".to_string())?;
        fs::write(
            etc_dir.join("crypttab"),
            generate_crypttab(lu, LUKS_MAPPER_NAME),
        )
        .map_err(|e| format!("写入 crypttab 失败: {e}"))?;
        let crypt_hook_dir = etc_dir.join("cryptsetup-initramfs");
        fs::create_dir_all(&crypt_hook_dir)
            .map_err(|e| format!("创建 cryptsetup-initramfs 目录失败: {e}"))?;
        fs::write(crypt_hook_dir.join("conf-hook"), "CRYPTSETUP=y\n")
            .map_err(|e| format!("写入 cryptsetup conf-hook 失败: {e}"))?;
    }

    fs::write(etc_dir.join("hostname"), format!("{}\n", config.hostname))
        .map_err(|e| format!("写入 hostname 失败: {e}"))?;
    fs::write(etc_dir.join("hosts"), generate_hosts(&config.hostname))
        .map_err(|e| format!("写入 hosts 失败: {e}"))?;
    fs::write(
        default_dir.join("locale"),
        format!("LANG={}\n", config.language),
    )
    .map_err(|e| format!("写入 /etc/default/locale 失败: {e}"))?;
    fs::write(
        default_dir.join("keyboard"),
        generate_keyboard_conf(&config.keyboard_layout, &config.keyboard_variant),
    )
    .map_err(|e| format!("写入 /etc/default/keyboard 失败: {e}"))?;

    let localtime = etc_dir.join("localtime");
    let _ = fs::remove_file(&localtime);
    std::os::unix::fs::symlink(
        format!("/usr/share/zoneinfo/{}", config.timezone),
        &localtime,
    )
    .map_err(|e| format!("创建 /etc/localtime 符号链接失败: {e}"))?;

    fs::write(etc_dir.join("machine-id"), "").map_err(|e| format!("初始化 machine-id 失败: {e}"))?;
    Ok(())
}

/// Execute the privileged installation pipeline (or safe mock simulation).
pub fn execute_install(
    config: &InstallConfig,
    safety_mode: SafetyMode,
    explicit_squashfs: Option<&Path>,
    target_mount_dir: &Path,
    emit: &mut dyn FnMut(InstallEvent),
) -> Result<(), String> {
    if safety_mode == SafetyMode::Mock {
        simulate_mock_install(config, false, Duration::from_millis(220), emit);
        return Ok(());
    }

    let mut guard = RollbackGuard::new();
    let mut cur_stage = InstallStage::Partition;
    let run_step = |st: InstallStage, pct: u8, msg: &str, emit: &mut dyn FnMut(InstallEvent)| {
        emit(InstallEvent::Progress {
            stage: st,
            percent: pct,
            message: msg.into(),
        });
    };

    let result: Result<(), String> = (|| {
        // Re-probe and re-validate under the active safety guardrail right before writing!
        let disks = probe_disks(safety_mode)?;
        config.validate(&disks)?;
        if safety_mode == SafetyMode::LoopOnly && !config.target_disk.starts_with("/dev/loop") {
            return Err(format!(
                "LoopOnly 安全模式拒绝非 loop 设备: {}",
                config.target_disk
            ));
        }
        let (squashfs_path, is_clean_base) = resolve_base_squashfs(explicit_squashfs)?;

        // Stage 1: Partition
        run_step(cur_stage, 5, "正在写入 GPT 分区表", emit);
        let _ = admin_cmd("wipefs").args(["-a", &config.target_disk]).status();
        let p1_mib = match config.firmware {
            FirmwareMode::Uefi => 512,
            FirmwareMode::Bios => 1,
        };
        let sep_boot_mib = config.encrypt_luks2.then_some(1024);
        partition_gpt_disk(&config.target_disk, config.firmware, p1_mib, sep_boot_mib, emit)?;
        let _ = admin_cmd("partprobe").arg(&config.target_disk).status();
        let _ = admin_cmd("udevadm").args(["settle", "--timeout=10"]).status();

        let p1 = partition_path(&config.target_disk, 1);
        let p2 = partition_path(&config.target_disk, 2);
        let p3 = partition_path(&config.target_disk, 3);

        if config.firmware == FirmwareMode::Uefi {
            run_cmd("mkfs.vfat", &["-F", "32", "-n", "EFI", &p1], None, emit)?;
        }

        // Stage 2: Optional separate /boot + LUKS2 root container formatting
        let (boot_part, luks_raw_part, root_block_dev) = if config.encrypt_luks2 {
            run_cmd(
                "mkfs.ext4",
                &["-F", "-L", "TandemBoot", &p2],
                None,
                emit,
            )?;
            cur_stage = InstallStage::LuksSetup;
            run_step(cur_stage, 18, "正在格式化 LUKS2 全盘加密分区", emit);
            run_cmd(
                "cryptsetup",
                &[
                    "luksFormat",
                    "--batch-mode",
                    "--type",
                    "luks2",
                    "--key-file",
                    "-",
                    &p3,
                ],
                Some(config.luks_passphrase.as_bytes()),
                emit,
            )?;
            run_cmd(
                "cryptsetup",
                &["open", "--key-file", "-", &p3, LUKS_MAPPER_NAME],
                Some(config.luks_passphrase.as_bytes()),
                emit,
            )?;
            guard.luks_mapper = Some(LUKS_MAPPER_NAME.to_string());
            (Some(p2.clone()), Some(p3.clone()), format!("/dev/mapper/{LUKS_MAPPER_NAME}"))
        } else {
            (None, None, p2.clone())
        };

        run_cmd(
            "mkfs.ext4",
            &["-F", "-L", "TandemOS", &root_block_dev],
            None,
            emit,
        )?;
        let _ = admin_cmd("udevadm").args(["settle", "--timeout=10"]).status();

        // Stage 3: Mount & Extract Base SquashFS
        cur_stage = InstallStage::ExtractBase;
        run_step(cur_stage, 30, "正在复制系统镜像文件", emit);
        fs::create_dir_all(target_mount_dir)
            .map_err(|e| format!("创建挂载目录失败: {e}"))?;
        let target_str = target_mount_dir.to_string_lossy().to_string();
        run_cmd("mount", &[&root_block_dev, &target_str], None, emit)?;
        guard.record_mount(target_mount_dir.to_path_buf());

        if let Some(bp) = &boot_part {
            let boot_dir = target_mount_dir.join("boot");
            fs::create_dir_all(&boot_dir).map_err(|e| format!("创建 /boot 挂载点失败: {e}"))?;
            let boot_str = boot_dir.to_string_lossy().to_string();
            run_cmd("mount", &[bp, &boot_str], None, emit)?;
            guard.record_mount(boot_dir);
        }

        if config.firmware == FirmwareMode::Uefi {
            let efi_dir = target_mount_dir.join("boot/efi");
            fs::create_dir_all(&efi_dir).map_err(|e| format!("创建 EFI 挂载点失败: {e}"))?;
            let efi_str = efi_dir.to_string_lossy().to_string();
            run_cmd("mount", &[&p1, &efi_str], None, emit)?;
            guard.record_mount(efi_dir);
        }

        let sq_str = squashfs_path.to_string_lossy().to_string();
        run_cmd("unsquashfs", &["-f", "-no-progress", "-d", &target_str, &sq_str], None, emit)?;
        run_step(cur_stage, 68, "系统文件复制完成", emit);

        // Stage 4: Configure System
        cur_stage = InstallStage::ConfigureSystem;
        run_step(cur_stage, 74, "正在写入系统配置与管理员账户", emit);
        let root_uuid = blkid_uuid(&root_block_dev)?;
        let boot_uuid = match &boot_part {
            Some(bp) => Some(blkid_uuid(bp)?),
            None => None,
        };
        let efi_uuid = if config.firmware == FirmwareMode::Uefi {
            Some(blkid_uuid(&p1)?)
        } else {
            None
        };
        let luks_uuid = match &luks_raw_part {
            Some(lp) => Some(blkid_uuid(lp)?),
            None => None,
        };
        write_target_system_configs(
            target_mount_dir,
            config,
            &root_uuid,
            boot_uuid.as_deref(),
            efi_uuid.as_deref(),
            luks_uuid.as_deref(),
            is_clean_base,
        )?;

        // Bind virtual filesystems for chroot provisioning
        for bind in ["dev", "dev/pts", "proc", "sys", "run"] {
            let dst = target_mount_dir.join(bind);
            fs::create_dir_all(&dst).ok();
            let src = format!("/{bind}");
            let dst_str = dst.to_string_lossy().to_string();
            run_cmd("mount", &["--bind", &src, &dst_str], None, emit)?;
            guard.record_mount(dst);
        }
        if config.firmware == FirmwareMode::Uefi
            && Path::new("/sys/firmware/efi/efivars").exists()
        {
            let efivars = target_mount_dir.join("sys/firmware/efi/efivars");
            if efivars.exists()
                && run_cmd(
                    "mount",
                    &["--bind", "/sys/firmware/efi/efivars", &efivars.to_string_lossy()],
                    None,
                    emit,
                )
                .is_ok()
            {
                guard.record_mount(efivars);
            }
        }

        let _ = run_cmd("chroot", &[&target_str, "systemd-machine-id-setup"], None, emit);
        if !is_clean_base && config.username != "tandem" {
            let _ = admin_cmd("chroot")
                .args([&target_str, "userdel", "-r", "tandem"])
                .status();
        }
        let gecos = config.full_name.trim();
        let user_exists = admin_cmd("chroot")
            .args([&target_str, "id", "-u", &config.username])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if user_exists {
            run_cmd(
                "chroot",
                &[
                    &target_str,
                    "usermod",
                    "-s",
                    "/bin/bash",
                    "-aG",
                    "sudo,video,render,audio,input,netdev,plugdev",
                    "-c",
                    gecos,
                    &config.username,
                ],
                None,
                emit,
            )?;
        } else {
            run_cmd(
                "chroot",
                &[
                    &target_str,
                    "useradd",
                    "-m",
                    "-s",
                    "/bin/bash",
                    "-G",
                    "sudo,video,render,audio,input,netdev,plugdev",
                    "-c",
                    gecos,
                    &config.username,
                ],
                None,
                emit,
            )?;
        }
        let chpasswd_line = format!("{}:{}\n", config.username, config.user_password);
        run_cmd(
            "chroot",
            &[&target_str, "chpasswd"],
            Some(chpasswd_line.as_bytes()),
            emit,
        )?;
        let _ = run_cmd("chroot", &[&target_str, "passwd", "-l", "root"], None, emit);

        if config.ntp_enabled {
            let _ = admin_cmd("chroot")
                .args([&target_str, "systemctl", "enable", "systemd-timesyncd.service"])
                .status();
        }

        // Stage 5: Initramfs
        cur_stage = InstallStage::Initramfs;
        run_step(cur_stage, 85, "正在重建目标内核启动镜像", emit);
        run_cmd(
            "chroot",
            &[&target_str, "update-initramfs", "-u", "-k", "all"],
            None,
            emit,
        )?;

        // Stage 6: Bootloader (GRUB)
        cur_stage = InstallStage::Bootloader;
        run_step(cur_stage, 93, "正在安装 GRUB 引导程序", emit);
        match config.firmware {
            FirmwareMode::Uefi => {
                // Always populate \EFI\BOOT\BOOTX64.EFI fallback so fresh/reset UEFI NVRAM boots,
                // and register NVRAM entry `tandem` in real LiveInstall mode when efivars is writable.
                if safety_mode != SafetyMode::LoopOnly
                    && Path::new("/sys/firmware/efi/efivars").exists()
                {
                    let _ = run_cmd(
                        "chroot",
                        &[
                            &target_str,
                            "grub-install",
                            "--target=x86_64-efi",
                            "--efi-directory=/boot/efi",
                            "--bootloader-id=tandem",
                            "--recheck",
                        ],
                        None,
                        emit,
                    );
                }
                run_cmd(
                    "chroot",
                    &[
                        &target_str,
                        "grub-install",
                        "--target=x86_64-efi",
                        "--efi-directory=/boot/efi",
                        "--removable",
                        "--no-nvram",
                        "--recheck",
                    ],
                    None,
                    emit,
                )?;
            }
            FirmwareMode::Bios => {
                run_cmd(
                    "chroot",
                    &[
                        &target_str,
                        "grub-install",
                        "--target=i386-pc",
                        "--recheck",
                        &config.target_disk,
                    ],
                    None,
                    emit,
                )?;
            }
        }
        run_cmd("chroot", &[&target_str, "update-grub"], None, emit)?;

        // Stage 7: Finalize
        cur_stage = InstallStage::Finalize;
        run_step(cur_stage, 98, "正在卸载分区并同步磁盘缓存", emit);
        guard.teardown();
        run_step(cur_stage, 100, "安装完成", emit);
        Ok(())
    })();

    if let Err(err) = result {
        guard.teardown();
        emit(InstallEvent::Failed {
            stage: cur_stage,
            error: err.clone(),
        });
        return Err(err);
    }

    emit(InstallEvent::Completed);
    Ok(())
}

/// Best-effort `nmcli` Wi-Fi radio toggle for the Live ISO installer environment.
pub fn set_wifi_radio(enabled: bool) -> Result<(), String> {
    let state = if enabled { "on" } else { "off" };
    let out = Command::new("nmcli")
        .args(["radio", "wifi", state])
        .output()
        .map_err(|e| format!("无法调用 nmcli: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Best-effort `nmcli` Wi-Fi connection helper for the Live ISO installer.
pub fn connect_wifi_nmcli(ssid: &str, password: Option<&str>) -> Result<(), String> {
    let mut cmd = Command::new("nmcli");
    cmd.args(["--wait", "15", "device", "wifi", "connect", ssid]);
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        cmd.args(["password", pw]);
    }
    let out = cmd.output().map_err(|e| format!("无法调用 nmcli: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Best-effort `nmcli` Wi-Fi disconnect for active wireless interfaces.
pub fn disconnect_wifi_nmcli(device: &str) -> Result<(), String> {
    if device.trim().is_empty() {
        return Ok(());
    }
    let out = Command::new("nmcli")
        .args(["device", "disconnect", device])
        .output()
        .map_err(|e| format!("无法调用 nmcli: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Unix Domain Socket client for talking to `tandem-installd`.
pub struct InstallerClient {
    socket_path: PathBuf,
}

impl InstallerClient {
    pub fn new(socket_path: impl Into<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.into(),
        }
    }

    pub fn from_env() -> Self {
        let p = std::env::var("TANDEM_INSTALLD_SOCKET")
            .unwrap_or_else(|_| DEFAULT_INSTALLD_SOCKET.to_string());
        Self::new(p)
    }

    pub fn socket_exists(&self) -> bool {
        self.socket_path.exists()
    }

    pub fn probe_disks(&self) -> Result<(FirmwareMode, Vec<TargetDisk>), String> {
        let mut stream = UnixStream::connect(&self.socket_path)
            .map_err(|e| format!("连接安装守护进程失败 ({}): {e}", self.socket_path.display()))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(6)))
            .ok();
        let req = serde_json::to_string(&InstallRequest::ProbeDisks)
            .map_err(|e| e.to_string())?;
        writeln!(stream, "{req}").map_err(|e| format!("发送探测请求失败: {e}"))?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|e| format!("读取探测结果失败: {e}"))?;
        let ev: InstallEvent =
            serde_json::from_str(line.trim()).map_err(|e| format!("解析探测结果失败: {e}"))?;
        match ev {
            InstallEvent::DiskInventory { firmware, disks } => Ok((firmware, disks)),
            InstallEvent::Failed { error, .. } => Err(error),
            other => Err(format!("意外的探测响应: {other:?}")),
        }
    }

    pub fn stream_install(
        &self,
        config: InstallConfig,
        simulate_failure: bool,
        mut on_event: impl FnMut(InstallEvent),
    ) -> Result<(), String> {
        let mut stream = UnixStream::connect(&self.socket_path)
            .map_err(|e| format!("连接安装守护进程失败 ({}): {e}", self.socket_path.display()))?;
        let req = serde_json::to_string(&InstallRequest::StartInstall {
            config: Box::new(config),
            simulate_failure,
        })
        .map_err(|e| e.to_string())?;
        writeln!(stream, "{req}").map_err(|e| format!("发送安装请求失败: {e}"))?;

        let reader = BufReader::new(stream);
        let mut saw_terminal = false;
        for line_res in reader.lines() {
            let line = line_res.map_err(|e| format!("安装进度流中断: {e}"))?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let ev: InstallEvent =
                serde_json::from_str(trimmed).map_err(|e| format!("解析进度事件失败: {e}"))?;
            let done = matches!(ev, InstallEvent::Completed | InstallEvent::Failed { .. });
            on_event(ev);
            if done {
                saw_terminal = true;
                break;
            }
        }
        if !saw_terminal {
            return Err("安装守护进程连接意外断开".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn password_length_is_unrestricted_when_non_empty() {
        let disks = mock_disks();
        let mut cfg = InstallConfig {
            target_disk: "/dev/vda".into(),
            user_password: "1".into(), // 1-character password allowed!
            encrypt_luks2: true,
            luks_passphrase: "a".into(), // 1-character LUKS passphrase allowed!
            ..InstallConfig::default()
        };
        assert!(cfg.validate(&disks).is_ok());

        // Empty password still rejected
        cfg.user_password.clear();
        assert!(cfg.validate(&disks).is_err());

        // Empty LUKS passphrase when encryption enabled rejected
        cfg.user_password = "x".into();
        cfg.luks_passphrase.clear();
        assert!(cfg.validate(&disks).is_err());
    }

    #[test]
    fn safety_guard_locks_host_root_live_usb_and_non_loop_disks() {
        let sample = r#"{
            "blockdevices": [
                {
                    "kname": "nvme0n1",
                    "type": "disk",
                    "size": 512110190592,
                    "model": "Host NVMe",
                    "tran": "nvme",
                    "ro": false,
                    "children": [
                        { "kname": "nvme0n1p1", "type": "part", "size": 536870912, "fstype": "vfat", "mountpoint": "/boot/efi" },
                        { "kname": "nvme0n1p2", "type": "part", "size": 511000000000, "fstype": "ext4", "mountpoint": "/" }
                    ]
                },
                {
                    "kname": "sda",
                    "type": "disk",
                    "size": 16000000000,
                    "model": "Live USB",
                    "tran": "usb",
                    "ro": false,
                    "mountpoints": ["/run/live/medium"]
                },
                {
                    "kname": "vda",
                    "type": "disk",
                    "size": 34359738368,
                    "model": "Target VirtIO",
                    "tran": "virtio",
                    "ro": false,
                    "children": []
                },
                {
                    "kname": "loop0",
                    "type": "loop",
                    "size": 21474836480,
                    "ro": false,
                    "children": []
                }
            ]
        }"#;

        // LiveInstall: locks host `/` and Live USB, unlocks VirtIO target disk
        let live_disks = parse_disks_with_safety(sample, SafetyMode::LiveInstall).unwrap();
        assert_eq!(live_disks.len(), 3);
        assert_eq!(live_disks[0].locked_reason.as_deref(), Some("当前系统盘"));
        assert_eq!(live_disks[1].locked_reason.as_deref(), Some("启动盘"));
        assert_eq!(live_disks[2].locked_reason, None);

        // Attempt to validate against locked host disk MUST fail
        let bad_cfg = InstallConfig {
            target_disk: "/dev/nvme0n1".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        assert!(bad_cfg.validate(&live_disks).is_err());

        // LoopOnly: locks even unmounted physical/VirtIO disks, unlocks ONLY /dev/loop0
        let loop_disks = parse_disks_with_safety(sample, SafetyMode::LoopOnly).unwrap();
        let vda = loop_disks.iter().find(|d| d.dev_path == "/dev/vda").unwrap();
        let loop0 = loop_disks.iter().find(|d| d.dev_path == "/dev/loop0").unwrap();
        assert!(vda.is_locked());
        assert!(!loop0.is_locked());
    }

    #[test]
    fn partition_paths_handle_nvme_loop_and_standard_disks() {
        assert_eq!(partition_path("/dev/vda", 1), "/dev/vda1");
        assert_eq!(partition_path("/dev/sda", 2), "/dev/sda2");
        assert_eq!(partition_path("/dev/nvme0n1", 1), "/dev/nvme0n1p1");
        assert_eq!(partition_path("/dev/mmcblk0", 2), "/dev/mmcblk0p2");
        assert_eq!(partition_path("/dev/loop0", 2), "/dev/loop0p2");
    }

    #[test]
    fn username_and_hostname_validation_reject_reserved_and_malformed() {
        assert!(validate_username("tandem").is_ok());
        assert!(validate_username("coder_1").is_ok());
        assert!(validate_username("root").is_err());
        assert!(validate_username("sddm").is_err());
        assert!(validate_username("Admin").is_err());
        assert!(validate_username("1user").is_err());

        assert!(validate_hostname("tandem-pc").is_ok());
        assert!(validate_hostname("node01").is_ok());
        assert!(validate_hostname("-bad").is_err());
        assert!(validate_hostname("bad-").is_err());
        assert!(validate_hostname("BadHost").is_err());
    }

    #[test]
    fn fstab_crypttab_and_sfdisk_generators_match_firmware_and_encryption() {
        let fstab_plain =
            generate_fstab(FirmwareMode::Uefi, "root-123", None, Some("esp-456"), None);
        assert!(fstab_plain.contains("UUID=root-123  /  ext4"));
        assert!(fstab_plain.contains("UUID=esp-456  /boot/efi  vfat"));
        assert!(!fstab_plain.contains(" /boot "));

        let fstab_luks = generate_fstab(
            FirmwareMode::Bios,
            "root-123",
            Some("boot-789"),
            None,
            Some(LUKS_MAPPER_NAME),
        );
        assert!(fstab_luks.contains("/dev/mapper/tandem_crypt_root  /  ext4"));
        assert!(fstab_luks.contains("UUID=boot-789  /boot  ext4"));
        assert!(!fstab_luks.contains("/boot/efi"));

        let crypt = generate_crypttab("luks-999", LUKS_MAPPER_NAME);
        assert_eq!(crypt, "tandem_crypt_root UUID=luks-999 none luks,discard\n");
        assert!(sfdisk_script(FirmwareMode::Uefi, false).contains("C12A7328"));
        assert!(sfdisk_script(FirmwareMode::Uefi, true).contains("TandemBoot"));
        assert!(sfdisk_script(FirmwareMode::Bios, false).contains("21686148"));
        assert!(sfdisk_script(FirmwareMode::Bios, true).contains("TandemCrypt"));
    }

    #[test]
    fn uds_client_server_roundtrip_streams_mock_install_events() {
        let tmp = tempfile::tempdir().unwrap();
        let sock_path = tmp.path().join("install.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();

        let server = thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                let req: InstallRequest = serde_json::from_str(&line).unwrap();
                match req {
                    InstallRequest::ProbeDisks => {
                        let ev = InstallEvent::DiskInventory {
                            firmware: FirmwareMode::Uefi,
                            disks: mock_disks(),
                        };
                        writeln!(stream, "{}", serde_json::to_string(&ev).unwrap()).unwrap();
                    }
                    InstallRequest::StartInstall { config, simulate_failure } => {
                        simulate_mock_install(
                            &config,
                            simulate_failure,
                            Duration::ZERO,
                            &mut |ev| {
                                let _ = writeln!(stream, "{}", serde_json::to_string(&ev).unwrap());
                            },
                        );
                    }
                }
            }
        });

        let client = InstallerClient::new(&sock_path);
        let (fw, disks) = client.probe_disks().unwrap();
        assert_eq!(fw, FirmwareMode::Uefi);
        assert_eq!(disks.len(), 3);

        let cfg = InstallConfig {
            target_disk: "/dev/vda".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        let mut events = Vec::new();
        client
            .stream_install(cfg, false, |ev| events.push(ev))
            .unwrap();
        assert!(events.iter().any(|e| matches!(e, InstallEvent::Completed)));
        server.join().unwrap();

        // Abrupt EOF without Completed/Failed must return Err rather than silently hanging UI
        let drop_sock = tmp.path().join("drop.sock");
        let drop_listener = UnixListener::bind(&drop_sock).unwrap();
        let drop_srv = thread::spawn(move || {
            let (mut s, _) = drop_listener.accept().unwrap();
            let mut line = String::new();
            let _ = BufReader::new(s.try_clone().unwrap()).read_line(&mut line);
            let ev = InstallEvent::Progress {
                stage: InstallStage::Partition,
                percent: 10,
                message: "开始".into(),
            };
            let _ = writeln!(s, "{}", serde_json::to_string(&ev).unwrap());
            // Close socket without Completed/Failed!
        });
        let err_cfg = InstallConfig {
            target_disk: "/dev/vda".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        let abrupt_res = InstallerClient::new(&drop_sock).stream_install(err_cfg, false, |_| {});
        assert!(abrupt_res.is_err());
        drop_srv.join().unwrap();
    }

    #[test]
    fn execute_install_early_validation_failure_always_emits_failed_event() {
        let tmp = tempfile::tempdir().unwrap();
        let bad_cfg = InstallConfig {
            target_disk: "/dev/not_a_real_disk_xyz".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        let mut emitted = Vec::new();
        let res = execute_install(
            &bad_cfg,
            SafetyMode::LoopOnly,
            None,
            tmp.path(),
            &mut |e| emitted.push(e),
        );
        assert!(res.is_err());
        assert_eq!(emitted.len(), 1);
        assert!(matches!(emitted[0], InstallEvent::Failed { .. }));
    }

    #[test]
    fn password_supports_cjk_and_512_chars_while_blocking_control_chars() {
        let disks = mock_disks();
        // 512-char password & CJK passphrase both valid ("密码长度不做限制")
        let long_pw = "Tandem密码🚀".repeat(60);
        assert!(long_pw.chars().count() > 400);
        let cfg = InstallConfig {
            target_disk: "/dev/vda".into(),
            user_password: long_pw.clone(),
            encrypt_luks2: true,
            luks_passphrase: "短".into(),
            ..InstallConfig::default()
        };
        assert!(cfg.validate(&disks).is_ok());

        // Control characters (\n, \r, \0) in user_password or luks_passphrase must be rejected
        for bad in ["abc\ndef", "abc\rdef", "abc\0def"] {
            let bad_user = InstallConfig {
                target_disk: "/dev/vda".into(),
                user_password: bad.into(),
                ..InstallConfig::default()
            };
            assert!(bad_user.validate(&disks).is_err(), "accepted bad pw {bad:?}");

            let bad_luks = InstallConfig {
                target_disk: "/dev/vda".into(),
                user_password: "ok".into(),
                encrypt_luks2: true,
                luks_passphrase: bad.into(),
                ..InstallConfig::default()
            };
            assert!(bad_luks.validate(&disks).is_err(), "accepted bad luks {bad:?}");
        }
    }

    #[test]
    fn privilege_boundary_rejects_path_traversal_and_shell_injection_fields() {
        let disks = mock_disks();
        let base = InstallConfig {
            target_disk: "/dev/vda".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        assert!(base.validate(&disks).is_ok());

        // Timezone path traversal / absolute path / empty segment attacks
        for bad_tz in [
            "",
            "/etc/shadow",
            "../../etc/passwd",
            "Asia/../etc/shadow",
            "Asia//Shanghai",
            "Asia/Shanghai/",
            "Asia/Shang hai",
            "Asia/Shanghai;id",
        ] {
            let mut c = base.clone();
            c.timezone = bad_tz.into();
            assert!(c.validate(&disks).is_err(), "accepted bad timezone: {bad_tz:?}");
        }

        // Keyboard shell-injection attacks (/etc/default/keyboard is shell-sourced)
        for (bad_layout, bad_var) in [
            ("", ""),
            ("US", ""),
            ("us\"; touch /tmp/pwn #", ""),
            ("us$(id)", ""),
            ("us\nFOO=1", ""),
            ("us", "intl\";id"),
            ("us", "intl\n"),
        ] {
            let mut c = base.clone();
            c.keyboard_layout = bad_layout.into();
            c.keyboard_variant = bad_var.into();
            assert!(
                c.validate(&disks).is_err(),
                "accepted bad keyboard: ({bad_layout:?}, {bad_var:?})"
            );
        }

        // Locale injection attacks
        for bad_lang in ["", "zh_CN.UTF-8\nROOT=1", "en_US;id", "en US", "\"en\""] {
            let mut c = base.clone();
            c.language = bad_lang.into();
            assert!(c.validate(&disks).is_err(), "accepted bad locale: {bad_lang:?}");
        }

        // GECOS /etc/passwd field injection
        for bad_name in ["Alice:0:0:root:/root:/bin/sh", "Alice\nBob", "Alice\rBob", "A\0B"] {
            let mut c = base.clone();
            c.full_name = bad_name.into();
            assert!(c.validate(&disks).is_err(), "accepted bad full_name: {bad_name:?}");
        }

        // Undersized (< 4 GiB) or missing target disk
        let tiny_disks = vec![TargetDisk {
            dev_path: "/dev/vdb".into(),
            model: "Tiny".into(),
            transport: "VirtIO".into(),
            size_bytes: 2 * 1024 * 1024 * 1024,
            serial: "TINY".into(),
            tag: "空白".into(),
            locked_reason: None,
        }];
        let mut tiny_cfg = base.clone();
        tiny_cfg.target_disk = "/dev/vdb".into();
        assert!(tiny_cfg.validate(&tiny_disks).is_err());
    }

    #[test]
    fn safety_guard_locks_swap_mounted_data_readonly_and_filters_zram() {
        let sample = r#"{
            "blockdevices": [
                {
                    "kname": "zram0",
                    "type": "disk",
                    "size": "8589934592",
                    "ro": "0",
                    "mountpoints": ["[SWAP]"]
                },
                {
                    "kname": "fd0",
                    "type": "disk",
                    "size": "4096",
                    "ro": "0"
                },
                {
                    "kname": "sdb",
                    "type": "disk",
                    "size": "68719476736",
                    "ro": "0",
                    "children": [
                        { "kname": "sdb1", "type": "part", "size": "68719476736", "fstype": "swap", "mountpoints": ["[SWAP]"] }
                    ]
                },
                {
                    "kname": "sdc",
                    "type": "disk",
                    "size": "137438953472",
                    "ro": "0",
                    "children": [
                        { "kname": "sdc1", "type": "part", "size": "137438953472", "fstype": "ext4", "mountpoint": "/mnt/work" }
                    ]
                },
                {
                    "kname": "sdd",
                    "type": "disk",
                    "size": "68719476736",
                    "ro": "1",
                    "children": []
                }
            ]
        }"#;
        let disks = parse_disks_with_safety(sample, SafetyMode::LiveInstall).unwrap();
        // zram0 filtered out
        assert_eq!(disks.len(), 3);
        assert_eq!(disks[0].dev_path, "/dev/sdb");
        assert_eq!(disks[0].locked_reason.as_deref(), Some("当前系统盘"));
        assert_eq!(disks[1].dev_path, "/dev/sdc");
        assert_eq!(disks[1].locked_reason.as_deref(), Some("包含已挂载分区"));
        assert_eq!(disks[2].dev_path, "/dev/sdd");
        assert_eq!(disks[2].locked_reason.as_deref(), Some("只读设备"));
    }

    #[test]
    fn write_target_system_configs_creates_etc_default_and_strips_only_live_residue() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // Simulate a single-squashfs root WITHOUT pre-existing /etc/default, WITH live residue
        let sysd = root.join("etc/systemd/system");
        fs::create_dir_all(sysd.join("sddm.service.d")).unwrap();
        fs::create_dir_all(root.join("usr/local/bin")).unwrap();
        fs::create_dir_all(root.join("usr/local/libexec")).unwrap();
        fs::create_dir_all(root.join("usr/share/applications")).unwrap();

        fs::write(sysd.join("tandem-live-setup.service"), "[Unit]\n").unwrap();
        fs::write(sysd.join("tandem-installd.service"), "[Unit]\n").unwrap();
        fs::write(sysd.join("sddm.service.d/10-live.conf"), "[Service]\n").unwrap();
        fs::write(root.join("usr/local/bin/tandem-installer"), "bin").unwrap();
        fs::write(root.join("usr/local/libexec/tandem-installd"), "bin").unwrap();
        fs::write(root.join("usr/share/applications/tandem-installer.desktop"), "desk").unwrap();

        // Masked units (-> /dev/null) should be unmasked; real symlinks must be kept!
        std::os::unix::fs::symlink("/dev/null", sysd.join("NetworkManager.service")).unwrap();
        std::os::unix::fs::symlink("/dev/null", sysd.join("sleep.target")).unwrap();
        std::os::unix::fs::symlink(
            "/lib/systemd/system/graphical.target",
            sysd.join("default.target"),
        )
        .unwrap();

        let cfg = InstallConfig {
            language: "en_US.UTF-8".into(),
            keyboard_layout: "de".into(),
            keyboard_variant: "nodeadkeys".into(),
            target_disk: "/dev/vda".into(),
            firmware: FirmwareMode::Uefi,
            encrypt_luks2: true,
            luks_passphrase: "x".into(),
            timezone: "Asia/Shanghai".into(),
            ntp_enabled: true,
            full_name: "测试用户".into(),
            username: "tandem".into(),
            hostname: "tandem-box".into(),
            user_password: "y".into(),
        };

        write_target_system_configs(
            root,
            &cfg,
            "root-uuid-111",
            Some("boot-uuid-000"),
            Some("efi-uuid-222"),
            Some("luks-uuid-333"),
            false,
        )
        .unwrap();

        // Verify all /etc configs were written accurately
        assert_eq!(
            fs::read_to_string(root.join("etc/default/locale")).unwrap(),
            "LANG=en_US.UTF-8\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("etc/cryptsetup-initramfs/conf-hook")).unwrap(),
            "CRYPTSETUP=y\n"
        );
        let kb = fs::read_to_string(root.join("etc/default/keyboard")).unwrap();
        assert!(kb.contains("XKBLAYOUT=\"de\""));
        assert!(kb.contains("XKBVARIANT=\"nodeadkeys\""));

        let fstab = fs::read_to_string(root.join("etc/fstab")).unwrap();
        assert!(fstab.contains("/dev/mapper/tandem_crypt_root  /  ext4"));
        assert!(fstab.contains("UUID=boot-uuid-000  /boot  ext4"));
        assert!(fstab.contains("UUID=efi-uuid-222  /boot/efi  vfat"));

        let crypttab = fs::read_to_string(root.join("etc/crypttab")).unwrap();
        assert_eq!(
            crypttab,
            "tandem_crypt_root UUID=luks-uuid-333 none luks,discard\n"
        );
        assert_eq!(
            fs::read_to_string(root.join("etc/hostname")).unwrap(),
            "tandem-box\n"
        );
        assert!(
            fs::read_to_string(root.join("etc/hosts"))
                .unwrap()
                .contains("127.0.1.1\ttandem-box")
        );
        assert_eq!(
            fs::read_link(root.join("etc/localtime")).unwrap(),
            PathBuf::from("/usr/share/zoneinfo/Asia/Shanghai")
        );
        assert_eq!(fs::read_to_string(root.join("etc/machine-id")).unwrap(), "");

        // Verify Live residue & /dev/null masks were stripped, while real symlink survived
        assert!(!sysd.join("tandem-live-setup.service").exists());
        assert!(!sysd.join("tandem-installd.service").exists());
        assert!(!sysd.join("sddm.service.d/10-live.conf").exists());
        assert!(!root.join("usr/local/bin/tandem-installer").exists());
        assert!(!root.join("usr/local/libexec/tandem-installd").exists());
        assert!(!root.join("usr/share/applications/tandem-installer.desktop").exists());
        assert!(fs::symlink_metadata(sysd.join("NetworkManager.service")).is_err());
        assert!(fs::symlink_metadata(sysd.join("sleep.target")).is_err());
        assert_eq!(
            fs::read_link(sysd.join("default.target")).unwrap(),
            PathBuf::from("/lib/systemd/system/graphical.target")
        );
    }

    #[test]
    fn resolve_base_squashfs_distinguishes_clean_dual_base_from_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let clean = tmp.path().join("01-base.squashfs");
        let single = tmp.path().join("filesystem.squashfs");
        fs::write(&clean, b"sqsh").unwrap();
        fs::write(&single, b"sqsh").unwrap();

        let (p1, is_clean1) = resolve_base_squashfs(Some(&clean)).unwrap();
        assert_eq!(p1, clean);
        assert!(is_clean1);

        let (p2, is_clean2) = resolve_base_squashfs(Some(&single)).unwrap();
        assert_eq!(p2, single);
        assert!(!is_clean2);

        assert!(resolve_base_squashfs(Some(&tmp.path().join("missing.squashfs"))).is_err());
    }

    #[test]
    fn mock_install_simulator_covers_luks_skip_and_failure_rollback() {
        let plain_cfg = InstallConfig {
            target_disk: "/dev/vda".into(),
            encrypt_luks2: false,
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        let mut plain_events = Vec::new();
        simulate_mock_install(&plain_cfg, false, Duration::ZERO, &mut |e| {
            plain_events.push(e)
        });
        assert!(!plain_events.iter().any(|e| matches!(
            e,
            InstallEvent::Progress {
                stage: InstallStage::LuksSetup,
                ..
            }
        )));
        assert!(plain_events.iter().any(|e| matches!(e, InstallEvent::Completed)));

        let mut luks_cfg = plain_cfg.clone();
        luks_cfg.encrypt_luks2 = true;
        luks_cfg.luks_passphrase = "1".into();
        let mut fail_events = Vec::new();
        simulate_mock_install(&luks_cfg, true, Duration::ZERO, &mut |e| {
            fail_events.push(e)
        });
        assert!(fail_events.iter().any(|e| matches!(
            e,
            InstallEvent::Progress {
                stage: InstallStage::LuksSetup,
                ..
            }
        )));
        assert!(fail_events.iter().any(|e| matches!(
            e,
            InstallEvent::Failed {
                stage: InstallStage::Bootloader,
                ..
            }
        )));
        assert!(!fail_events.iter().any(|e| matches!(e, InstallEvent::Completed)));
    }

    #[test]
    fn real_sparse_image_gpt_partitioning_mkfs_and_blkid_uuid_work_unprivileged() {
        if find_admin_tool("sgdisk").is_none()
            && find_admin_tool("sfdisk").is_none()
            && find_admin_tool("parted").is_none()
        {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();

        // 1. Test UEFI GPT layout on a 64 MiB sparse image
        let uefi_img = tmp.path().join("uefi.img");
        fs::File::create(&uefi_img)
            .unwrap()
            .set_len(64 * 1024 * 1024)
            .unwrap();
        let mut logs = Vec::new();
        partition_gpt_disk(
            &uefi_img.to_string_lossy(),
            FirmwareMode::Uefi,
            16,
            None,
            &mut |e| logs.push(e),
        )
        .unwrap();
        if find_admin_tool("sgdisk").is_some() {
            let out = admin_cmd("sgdisk")
                .arg("-p")
                .arg(&uefi_img)
                .output()
                .unwrap();
            let table = String::from_utf8_lossy(&out.stdout);
            assert!(table.contains("EF00"), "missing EF00 in:\n{table}");
            assert!(table.contains("8300"), "missing 8300 in:\n{table}");
            assert!(table.contains("TandemOS"), "missing TandemOS label in:\n{table}");
        }

        // 2. Test BIOS + LUKS2 3-partition GPT layout on a 64 MiB sparse image
        let bios_img = tmp.path().join("bios.img");
        fs::File::create(&bios_img)
            .unwrap()
            .set_len(64 * 1024 * 1024)
            .unwrap();
        partition_gpt_disk(
            &bios_img.to_string_lossy(),
            FirmwareMode::Bios,
            1,
            Some(16),
            &mut |_| {},
        )
        .unwrap();
        if find_admin_tool("sgdisk").is_some() {
            let out = admin_cmd("sgdisk")
                .arg("-p")
                .arg(&bios_img)
                .output()
                .unwrap();
            let table = String::from_utf8_lossy(&out.stdout);
            assert!(table.contains("EF02"), "missing EF02 in:\n{table}");
            assert!(table.contains("TandemBoot"), "missing TandemBoot in:\n{table}");
            assert!(table.contains("8309"), "missing 8309 LUKS in:\n{table}");
        }

        // 3. Test real mkfs.vfat + mkfs.ext4 + blkid_uuid on sparse partition files
        if find_admin_tool("mkfs.ext4").is_some() && find_admin_tool("blkid").is_some() {
            let ext4_img = tmp.path().join("root.ext4");
            fs::File::create(&ext4_img)
                .unwrap()
                .set_len(32 * 1024 * 1024)
                .unwrap();
            run_cmd(
                "mkfs.ext4",
                &["-q", "-F", "-L", "TandemOS", &ext4_img.to_string_lossy()],
                None,
                &mut |_| {},
            )
            .unwrap();
            let uuid = blkid_uuid(&ext4_img.to_string_lossy()).unwrap();
            assert_eq!(uuid.len(), 36, "expected standard ext4 UUID, got {uuid}");
        }
        if find_admin_tool("mkfs.vfat").is_some() && find_admin_tool("blkid").is_some() {
            let vfat_img = tmp.path().join("esp.vfat");
            fs::File::create(&vfat_img)
                .unwrap()
                .set_len(64 * 1024 * 1024)
                .unwrap();
            run_cmd(
                "mkfs.vfat",
                &["-F", "32", "-n", "EFI", &vfat_img.to_string_lossy()],
                None,
                &mut |_| {},
            )
            .unwrap();
            let esp_uuid = blkid_uuid(&vfat_img.to_string_lossy()).unwrap();
            assert!(!esp_uuid.is_empty());
        }
    }
}
