//! Backend domain service for TandemOS `磁盘与存储` (`disks`) built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) decoupled from GPUI:
//! - Parses `lsblk -J -b -o NAME,KNAME,TYPE,SIZE,MODEL,FSTYPE,MOUNTPOINT,LABEL,RM,RO,TRAN,UUID`
//! - Parses `df -B1 -P -T`
//! - Combines block devices and mountpoints into internal/removable disk inventory
//! - Wraps `udisksctl` for safe mount, unmount, and power-off operations
//! - Analyzes directory disk usage with bounded, symlink-safe traversal

use crate::system_status::{CommandError, command_with_timeout};
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const QUERY_TIMEOUT: Duration = Duration::from_secs(4);
const UDISKS_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ENTRIES_PER_TOP_ITEM: usize = 60_000;
const MAX_TOTAL_VISITED_ENTRIES: usize = 300_000;

/// Raw block device node parsed from `lsblk -J -b`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockDevice {
    pub name: String,
    pub kname: String,
    pub dev_type: String,
    pub size_bytes: u64,
    pub model: Option<String>,
    pub fstype: Option<String>,
    pub mountpoint: Option<String>,
    pub label: Option<String>,
    pub removable: bool,
    pub read_only: bool,
    pub transport: Option<String>,
    pub uuid: Option<String>,
    pub children: Vec<BlockDevice>,
}

impl BlockDevice {
    pub fn dev_path(&self) -> String {
        format!("/dev/{}", self.kname)
    }

    /// Removable if flagged by kernel `rm == true` or connected over USB (`tran == "usb"`).
    pub fn is_removable(&self) -> bool {
        self.removable
            || self
                .transport
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("usb"))
    }

    pub fn transport_badge(&self) -> String {
        match self
            .transport
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("nvme") => "NVMe".into(),
            Some("sata") => "SATA".into(),
            Some("usb") => "USB".into(),
            Some("virtio") => "VirtIO".into(),
            Some("scsi") | Some("sas") => "SCSI".into(),
            Some("mmc") => "MMC".into(),
            Some("iscsi") => "iSCSI".into(),
            Some(other) if !other.is_empty() => other.to_ascii_uppercase(),
            _ => match self.dev_type.as_str() {
                "rom" => "光驱".into(),
                "loop" => "循环设备".into(),
                _ if self.is_removable() => "可移动".into(),
                _ => "本地磁盘".into(),
            },
        }
    }

    pub fn display_name(&self) -> String {
        if let Some(model) = self.model.as_deref().filter(|s| !s.is_empty()) {
            return model.to_string();
        }
        if let Some(label) = self.label.as_deref().filter(|s| !s.is_empty()) {
            return label.to_string();
        }
        self.name.clone()
    }
}

/// Mountpoint capacity entry parsed from `df -B1 -P -T`.
#[derive(Clone, Debug, PartialEq)]
pub struct MountUsage {
    pub filesystem: String,
    pub fstype: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub avail_bytes: u64,
    pub percent: f32,
    pub mountpoint: String,
}

impl MountUsage {
    pub fn usage_fraction(&self) -> f32 {
        if self.percent > 0.0 {
            (self.percent / 100.0).clamp(0.0, 1.0)
        } else if self.total_bytes > 0 {
            (self.used_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    pub fn is_pseudo_fs(&self) -> bool {
        let fs = self.fstype.to_ascii_lowercase();
        matches!(
            fs.as_str(),
            "tmpfs"
                | "devtmpfs"
                | "efivarfs"
                | "proc"
                | "sysfs"
                | "devpts"
                | "cgroup"
                | "cgroup2"
                | "mqueue"
                | "hugetlbfs"
                | "debugfs"
                | "tracefs"
                | "securityfs"
                | "pstore"
                | "autofs"
                | "rpc_pipefs"
                | "nsfs"
                | "fusectl"
                | "configfs"
                | "ramfs"
                | "binfmt_misc"
                | "squashfs"
                | "overlay"
                | "fuse.portal"
                | "fuse.gvfsd-fuse"
                | "fuse.doc-portal"
        ) || self.mountpoint.starts_with("/run/credentials/")
            || self.mountpoint.starts_with("/sys/")
            || self.mountpoint.starts_with("/proc/")
            || self.mountpoint == "/dev"
            || self.mountpoint.starts_with("/dev/")
            || self.mountpoint.starts_with("/snap/")
    }
}

/// Physical classification of a top-level storage device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Internal,
    Removable,
    Virtual,
}

/// Enriched partition or logical volume beneath a disk.
#[derive(Clone, Debug, PartialEq)]
pub struct PartitionInfo {
    pub name: String,
    pub kname: String,
    pub dev_path: String,
    pub dev_type: String,
    pub size_bytes: u64,
    pub fstype: Option<String>,
    pub label: Option<String>,
    pub mountpoint: Option<String>,
    pub uuid: Option<String>,
    pub read_only: bool,
    pub removable: bool,
    pub usage: Option<MountUsage>,
}

impl PartitionInfo {
    pub fn is_swap(&self) -> bool {
        self.fstype
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case("swap"))
            || self.mountpoint.as_deref() == Some("[SWAP]")
    }

    pub fn is_mounted(&self) -> bool {
        self.mountpoint
            .as_deref()
            .is_some_and(|m| !m.is_empty() && m != "[SWAP]")
    }

    pub fn is_system_protected(&self) -> bool {
        matches!(
            self.mountpoint.as_deref(),
            Some("/" | "/boot" | "/boot/efi" | "/usr" | "/var")
        )
    }

    pub fn can_mount(&self) -> bool {
        if self.is_mounted() || self.is_swap() {
            return false;
        }
        let Some(fs) = self.fstype.as_deref() else {
            return false;
        };
        !matches!(
            fs.to_ascii_lowercase().as_str(),
            "swap" | "crypto_luks" | "lvm2_member" | "linux_raid_member"
        )
    }

    pub fn can_unmount(&self) -> bool {
        self.is_mounted() && !self.is_system_protected()
    }

    pub fn display_label(&self) -> String {
        if let Some(label) = self.label.as_deref().filter(|s| !s.is_empty()) {
            return label.to_string();
        }
        if let Some(mp) = self.mountpoint.as_deref().filter(|s| !s.is_empty()) {
            return mp.to_string();
        }
        self.name.clone()
    }
}

/// Top-level storage drive with resolved metadata and child partitions.
#[derive(Clone, Debug, PartialEq)]
pub struct DiskInfo {
    pub name: String,
    pub kname: String,
    pub dev_path: String,
    pub dev_type: String,
    pub model: String,
    pub size_bytes: u64,
    pub transport: String,
    pub transport_badge: String,
    pub removable: bool,
    pub read_only: bool,
    pub kind: DriveKind,
    pub fstype: Option<String>,
    pub label: Option<String>,
    pub mountpoint: Option<String>,
    pub uuid: Option<String>,
    pub direct_usage: Option<MountUsage>,
    pub partitions: Vec<PartitionInfo>,
}

impl DiskInfo {
    /// Returns partitions, or synthesizes a single whole-disk volume entry if
    /// the disk is formatted directly without a partition table (e.g. superfloppy USB).
    pub fn effective_volumes(&self) -> Vec<PartitionInfo> {
        if !self.partitions.is_empty() {
            return self.partitions.clone();
        }
        if self.fstype.is_some() || self.mountpoint.is_some() || self.direct_usage.is_some() {
            return vec![PartitionInfo {
                name: self.name.clone(),
                kname: self.kname.clone(),
                dev_path: self.dev_path.clone(),
                dev_type: self.dev_type.clone(),
                size_bytes: self.size_bytes,
                fstype: self.fstype.clone(),
                label: self.label.clone(),
                mountpoint: self.mountpoint.clone(),
                uuid: self.uuid.clone(),
                read_only: self.read_only,
                removable: self.removable,
                usage: self.direct_usage.clone(),
            }];
        }
        Vec::new()
    }

    pub fn mounted_partition_count(&self) -> usize {
        self.effective_volumes()
            .iter()
            .filter(|p| p.is_mounted())
            .count()
    }
}

/// High-level category for Mount Overview summary cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MountCategory {
    SystemRoot = 0,
    Home = 1,
    Removable = 2,
    Other = 3,
}

impl MountCategory {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::SystemRoot => "系统根分区",
            Self::Home => "主目录",
            Self::Removable => "可移动存储",
            Self::Other => "挂载分区",
        }
    }
}

/// Summary card model for the Mount Overview page.
#[derive(Clone, Debug, PartialEq)]
pub struct OverviewMount {
    pub title: String,
    pub subtitle: String,
    pub category: MountCategory,
    pub device_kname: Option<String>,
    pub can_unmount: bool,
    pub usage: MountUsage,
}

/// Complete snapshot combining `lsblk` and `df`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorageInventory {
    pub disks: Vec<DiskInfo>,
    pub mounts: Vec<MountUsage>,
    pub overview_mounts: Vec<OverviewMount>,
}

impl StorageInventory {
    pub fn total_physical_bytes(&self) -> u64 {
        self.disks
            .iter()
            .filter(|d| d.kind != DriveKind::Virtual)
            .fold(0_u64, |acc, d| acc.saturating_add(d.size_bytes))
    }

    pub fn internal_disk_count(&self) -> usize {
        self.disks
            .iter()
            .filter(|d| d.kind == DriveKind::Internal)
            .count()
    }

    pub fn removable_disk_count(&self) -> usize {
        self.disks
            .iter()
            .filter(|d| d.kind == DriveKind::Removable)
            .count()
    }

    pub fn find_disk(&self, kname: &str) -> Option<&DiskInfo> {
        self.disks.iter().find(|d| d.kname == kname)
    }

    pub fn has_separate_home_mount(&self) -> bool {
        self.overview_mounts
            .iter()
            .any(|m| m.category == MountCategory::Home)
    }
}

/// Ranked space consumer returned by [`analyze_directory_usage`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirUsageEntry {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub file_count: u64,
    pub is_dir: bool,
}

#[derive(Deserialize)]
struct RawLsblkOutput {
    blockdevices: Vec<RawBlockDevice>,
}

#[derive(Deserialize)]
struct RawBlockDevice {
    name: String,
    #[serde(default)]
    kname: Option<String>,
    #[serde(rename = "type", default)]
    dev_type: String,
    #[serde(default, deserialize_with = "deserialize_u64_flexible")]
    size: u64,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    fstype: Option<String>,
    #[serde(default)]
    mountpoint: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default, deserialize_with = "deserialize_bool_flexible")]
    rm: bool,
    #[serde(default, deserialize_with = "deserialize_bool_flexible")]
    ro: bool,
    #[serde(default)]
    tran: Option<String>,
    #[serde(default)]
    uuid: Option<String>,
    #[serde(default)]
    children: Option<Vec<RawBlockDevice>>,
}

fn deserialize_u64_flexible<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_i64().and_then(|v| u64::try_from(v).ok()))
            .unwrap_or(0),
        Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    })
}

fn deserialize_bool_flexible<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Bool(b)) => b,
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(serde_json::Value::String(s)) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes"
        ),
        _ => false,
    })
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

impl From<RawBlockDevice> for BlockDevice {
    fn from(raw: RawBlockDevice) -> Self {
        let name = raw.name.trim().to_string();
        let kname = clean_opt(raw.kname).unwrap_or_else(|| name.clone());
        let dev_type = raw.dev_type.trim().to_ascii_lowercase();
        let children = raw
            .children
            .unwrap_or_default()
            .into_iter()
            .map(BlockDevice::from)
            .collect();
        Self {
            name,
            kname,
            dev_type,
            size_bytes: raw.size,
            model: clean_opt(raw.model),
            fstype: clean_opt(raw.fstype),
            mountpoint: clean_opt(raw.mountpoint),
            label: clean_opt(raw.label),
            removable: raw.rm,
            read_only: raw.ro,
            transport: clean_opt(raw.tran),
            uuid: clean_opt(raw.uuid),
            children,
        }
    }
}

/// Parse JSON output of:
/// `lsblk -J -b -o NAME,KNAME,TYPE,SIZE,MODEL,FSTYPE,MOUNTPOINT,LABEL,RM,RO,TRAN,UUID`.
pub fn parse_lsblk_json(input: &str) -> Result<Vec<BlockDevice>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("lsblk 输出为空".into());
    }
    let parsed: RawLsblkOutput =
        serde_json::from_str(trimmed).map_err(|e| format!("解析 lsblk JSON 失败: {e}"))?;
    Ok(parsed
        .blockdevices
        .into_iter()
        .map(BlockDevice::from)
        .collect())
}

fn split_df_columns(line: &str) -> Option<([&str; 6], &str)> {
    let mut cols = [""; 6];
    let mut rest = line.trim_start();
    for slot in &mut cols {
        if rest.is_empty() {
            return None;
        }
        let split_at = rest.find(char::is_whitespace)?;
        *slot = &rest[..split_at];
        rest = rest[split_at..].trim_start();
    }
    let mountpoint = rest.trim_end();
    if mountpoint.is_empty() {
        return None;
    }
    Some((cols, mountpoint))
}

/// Parse POSIX table output of `df -B1 -P -T` (handles both English and localized
/// headers as well as mountpoints containing spaces).
pub fn parse_df_output(input: &str) -> Vec<MountUsage> {
    let mut out = Vec::new();
    for line in input.lines() {
        let Some((cols, mountpoint)) = split_df_columns(line) else {
            continue;
        };
        let Ok(total_bytes) = cols[2].parse::<u64>() else {
            continue;
        };
        let Ok(used_bytes) = cols[3].parse::<u64>() else {
            continue;
        };
        let Ok(avail_bytes) = cols[4].parse::<u64>() else {
            continue;
        };
        let percent = cols[5]
            .strip_suffix('%')
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or_else(|| {
                if total_bytes > 0 {
                    ((used_bytes as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32
                } else {
                    0.0
                }
            });
        out.push(MountUsage {
            filesystem: cols[0].to_string(),
            fstype: cols[1].to_string(),
            total_bytes,
            used_bytes,
            avail_bytes,
            percent,
            mountpoint: mountpoint.to_string(),
        });
    }
    out
}

fn find_mount_for_device(dev: &BlockDevice, mounts: &[MountUsage]) -> Option<MountUsage> {
    if let Some(mp) = dev.mountpoint.as_deref()
        && mp != "[SWAP]"
        && let Some(found) = mounts.iter().find(|m| m.mountpoint == mp)
    {
        return Some(found.clone());
    }
    let dev_kname = format!("/dev/{}", dev.kname);
    let dev_name = format!("/dev/{}", dev.name);
    let dev_mapper = format!("/dev/mapper/{}", dev.name);
    mounts
        .iter()
        .find(|m| {
            m.filesystem == dev_kname || m.filesystem == dev_name || m.filesystem == dev_mapper
        })
        .cloned()
}

fn collect_partitions(
    children: &[BlockDevice],
    parent_removable: bool,
    mounts: &[MountUsage],
    out: &mut Vec<PartitionInfo>,
) {
    for child in children {
        let usage = find_mount_for_device(child, mounts);
        let mountpoint = child
            .mountpoint
            .clone()
            .or_else(|| usage.as_ref().map(|u| u.mountpoint.clone()));
        let fstype = child
            .fstype
            .clone()
            .or_else(|| usage.as_ref().map(|u| u.fstype.clone()));
        let removable = parent_removable || child.is_removable();

        out.push(PartitionInfo {
            name: child.name.clone(),
            kname: child.kname.clone(),
            dev_path: child.dev_path(),
            dev_type: child.dev_type.clone(),
            size_bytes: child.size_bytes,
            fstype,
            label: child.label.clone(),
            mountpoint,
            uuid: child.uuid.clone(),
            read_only: child.read_only,
            removable,
            usage,
        });

        if !child.children.is_empty() {
            collect_partitions(&child.children, removable, mounts, out);
        }
    }
}

fn should_include_top_device(dev: &BlockDevice) -> bool {
    if dev.name.starts_with("zram") || dev.name.starts_with("ram") {
        return false;
    }
    if dev.dev_type == "loop" {
        return dev.mountpoint.is_some()
            || dev.children.iter().any(|c| c.mountpoint.is_some());
    }
    if dev.dev_type == "rom" {
        return dev.size_bytes > 0 || dev.mountpoint.is_some();
    }
    true
}

/// Combine parsed `lsblk` block devices and `df` mount usages into a unified
/// disk, partition, and mount-overview inventory.
pub fn combine_inventory(
    devices: Vec<BlockDevice>,
    mounts: Vec<MountUsage>,
) -> StorageInventory {
    let mut disks = Vec::new();

    for dev in devices {
        if !should_include_top_device(&dev) {
            continue;
        }
        let removable = dev.is_removable();
        let kind = if dev.dev_type == "loop" {
            DriveKind::Virtual
        } else if removable {
            DriveKind::Removable
        } else {
            DriveKind::Internal
        };

        let direct_usage = find_mount_for_device(&dev, &mounts);
        let mountpoint = dev
            .mountpoint
            .clone()
            .or_else(|| direct_usage.as_ref().map(|u| u.mountpoint.clone()));
        let fstype = dev
            .fstype
            .clone()
            .or_else(|| direct_usage.as_ref().map(|u| u.fstype.clone()));

        let mut partitions = Vec::new();
        collect_partitions(&dev.children, removable, &mounts, &mut partitions);

        let transport = dev
            .transport
            .as_deref()
            .map(str::to_ascii_uppercase)
            .unwrap_or_else(|| dev.transport_badge());
        let transport_badge = dev.transport_badge();
        let model = dev.display_name();
        let dev_path = dev.dev_path();

        disks.push(DiskInfo {
            name: dev.name,
            kname: dev.kname,
            dev_path,
            dev_type: dev.dev_type,
            model,
            size_bytes: dev.size_bytes,
            transport,
            transport_badge,
            removable,
            read_only: dev.read_only,
            kind,
            fstype,
            label: dev.label,
            mountpoint,
            uuid: dev.uuid,
            direct_usage,
            partitions,
        });
    }

    disks.sort_by(|a, b| {
        let rank = |k: DriveKind| match k {
            DriveKind::Internal => 0_u8,
            DriveKind::Removable => 1_u8,
            DriveKind::Virtual => 2_u8,
        };
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then_with(|| a.name.cmp(&b.name))
    });

    let overview_mounts = build_overview_mounts(&disks, &mounts);

    StorageInventory {
        disks,
        mounts,
        overview_mounts,
    }
}

fn build_overview_mounts(disks: &[DiskInfo], mounts: &[MountUsage]) -> Vec<OverviewMount> {
    let mut seen_mountpoints = HashSet::new();
    let mut overview = Vec::new();

    for usage in mounts {
        if usage.is_pseudo_fs() {
            continue;
        }
        if !seen_mountpoints.insert(usage.mountpoint.clone()) {
            continue;
        }

        let matched_volume = find_volume_by_mount(disks, usage);
        let is_removable_mount = matched_volume
            .as_ref()
            .is_some_and(|(_, rem, _)| *rem)
            || usage.mountpoint.starts_with("/media/")
            || usage.mountpoint.starts_with("/run/media/");

        let category = if usage.mountpoint == "/" {
            MountCategory::SystemRoot
        } else if usage.mountpoint == "/home" {
            MountCategory::Home
        } else if is_removable_mount {
            MountCategory::Removable
        } else {
            MountCategory::Other
        };

        let device_kname = matched_volume
            .as_ref()
            .map(|(kname, _, _)| kname.clone())
            .or_else(|| {
                usage
                    .filesystem
                    .strip_prefix("/dev/")
                    .filter(|k| validate_device_kname(k).is_ok())
                    .map(str::to_string)
            });

        let label = matched_volume.and_then(|(_, _, lbl)| lbl);

        let title = match category {
            MountCategory::SystemRoot => "系统根目录 (/)".to_string(),
            MountCategory::Home => "主目录分区 (/home)".to_string(),
            MountCategory::Removable => label
                .or_else(|| {
                    Path::new(&usage.mountpoint)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                })
                .unwrap_or_else(|| usage.mountpoint.clone()),
            MountCategory::Other => label.unwrap_or_else(|| usage.mountpoint.clone()),
        };

        let subtitle = match category {
            MountCategory::SystemRoot | MountCategory::Home => usage.filesystem.clone(),
            MountCategory::Removable | MountCategory::Other => {
                format!("{} · {}", usage.filesystem, usage.mountpoint)
            }
        };

        let can_unmount = device_kname.is_some()
            && !matches!(
                usage.mountpoint.as_str(),
                "/" | "/boot" | "/boot/efi" | "/usr" | "/var" | "/home"
            );

        overview.push(OverviewMount {
            title,
            subtitle,
            category,
            device_kname,
            can_unmount,
            usage: usage.clone(),
        });
    }

    overview.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| a.usage.mountpoint.cmp(&b.usage.mountpoint))
    });

    overview
}

/// Returns `(kname, removable, label)` for the volume matching a `MountUsage`.
fn find_volume_by_mount(
    disks: &[DiskInfo],
    usage: &MountUsage,
) -> Option<(String, bool, Option<String>)> {
    for disk in disks {
        for vol in disk.effective_volumes() {
            if vol.mountpoint.as_deref() == Some(usage.mountpoint.as_str())
                || vol.dev_path == usage.filesystem
            {
                let label = vol.label.or_else(|| {
                    if disk.partitions.is_empty() {
                        Some(disk.model.clone())
                    } else {
                        None
                    }
                });
                return Some((vol.kname, disk.removable || vol.removable, label));
            }
        }
    }
    None
}

/// Query live Linux storage inventory via `lsblk` and `df`.
pub fn read_storage_inventory() -> Result<StorageInventory, String> {
    let lsblk_out = command_with_timeout(
        "lsblk",
        &[
            "-J",
            "-b",
            "-o",
            "NAME,KNAME,TYPE,SIZE,MODEL,FSTYPE,MOUNTPOINT,LABEL,RM,RO,TRAN,UUID",
        ],
        QUERY_TIMEOUT,
    )
    .map_err(|e| format!("读取块设备列表失败: {e}"))?;

    let devices = parse_lsblk_json(&lsblk_out.stdout)?;
    let mounts = match command_with_timeout("df", &["-B1", "-P", "-T"], QUERY_TIMEOUT) {
        Ok(df_out) => parse_df_output(&df_out.stdout),
        Err(_) => Vec::new(),
    };

    Ok(combine_inventory(devices, mounts))
}

/// Strictly validate a Linux block device kernel name (`kname`) and format `/dev/<kname>`.
pub fn validate_device_kname(kname: &str) -> Result<String, String> {
    let trimmed = kname.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("无效的设备名称".into());
    }
    if trimmed.starts_with('.') || trimmed.contains("..") {
        return Err(format!("拒绝非法设备名称: {trimmed}"));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(format!("设备名称包含非法字符: {trimmed}"));
    }
    Ok(format!("/dev/{trimmed}"))
}

fn run_udisksctl(args: &[&str], action_label: &str) -> Result<String, String> {
    match command_with_timeout("udisksctl", args, UDISKS_TIMEOUT) {
        Ok(out) => {
            let msg = out.stdout.trim();
            if msg.is_empty() {
                Ok(format!("{action_label}成功"))
            } else {
                Ok(format!("{action_label}成功: {msg}"))
            }
        }
        Err(CommandError::Unavailable(_)) => {
            Err("系统未安装 udisksctl（udisks2），无法执行存储设备操作".into())
        }
        Err(CommandError::Failed { stderr, .. }) => {
            let detail = stderr.trim();
            if detail.is_empty() {
                Err(format!("{action_label}失败"))
            } else {
                Err(format!("{action_label}失败: {detail}"))
            }
        }
        Err(err) => Err(format!("{action_label}失败: {err}")),
    }
}

/// Mount a block partition via `udisksctl mount -b /dev/<kname>`.
pub fn mount_device(kname: &str) -> Result<String, String> {
    let dev = validate_device_kname(kname)?;
    run_udisksctl(&["mount", "-b", &dev], &format!("挂载 {dev}"))
}

/// Unmount a mounted partition via `udisksctl unmount -b /dev/<kname>`.
pub fn unmount_device(kname: &str) -> Result<String, String> {
    let dev = validate_device_kname(kname)?;
    run_udisksctl(&["unmount", "-b", &dev], &format!("卸载 {dev}"))
}

/// Safely power off a removable drive via `udisksctl power-off -b /dev/<kname>`.
pub fn power_off_device(kname: &str) -> Result<String, String> {
    let dev = validate_device_kname(kname)?;
    run_udisksctl(&["power-off", "-b", &dev], &format!("安全弹出 {dev}"))
}

/// Unmount all mounted partitions on a removable disk and then safely power it off.
pub fn safely_eject_disk(disk: &DiskInfo) -> Result<String, String> {
    if !disk.removable {
        return Err(format!("{} 不是可移动设备，已拒绝安全弹出", disk.dev_path));
    }
    for vol in disk.effective_volumes() {
        if vol.is_system_protected() {
            return Err(format!(
                "分区 {} 处于受保护系统路径，无法弹出",
                vol.dev_path
            ));
        }
        if vol.is_mounted() {
            unmount_device(&vol.kname)?;
        }
    }
    power_off_device(&disk.kname)
}

#[cfg(unix)]
fn metadata_dev(meta: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.dev())
}

#[cfg(not(unix))]
fn metadata_dev(_meta: &fs::Metadata) -> Option<u64> {
    None
}

/// Compute top space consumers directly inside `root` using bounded, iterative,
/// symlink-safe traversal (never follows symlinks or crosses filesystem boundaries).
pub fn analyze_directory_usage(root: &Path, max_depth: usize) -> Vec<DirUsageEntry> {
    let Ok(rd) = fs::read_dir(root) else {
        return Vec::new();
    };
    let root_dev = fs::symlink_metadata(root)
        .ok()
        .and_then(|m| metadata_dev(&m));

    let mut entries = Vec::new();
    let mut total_visited = 0_usize;

    for item in rd.flatten() {
        if total_visited >= MAX_TOTAL_VISITED_ENTRIES {
            break;
        }
        let Ok(ft) = item.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = item.path();
        let name = item.file_name().to_string_lossy().to_string();

        if ft.is_file() {
            total_visited += 1;
            let size_bytes = item.metadata().map_or(0, |m| m.len());
            entries.push(DirUsageEntry {
                name,
                path,
                size_bytes,
                file_count: 1,
                is_dir: false,
            });
            continue;
        }

        if ft.is_dir() {
            let same_dev = match root_dev {
                Some(expected) => item
                    .metadata()
                    .ok()
                    .and_then(|m| metadata_dev(&m))
                    .is_none_or(|d| d == expected),
                None => true,
            };
            if !same_dev {
                continue;
            }
            let (size_bytes, file_count) =
                measure_dir_bounded(&path, root_dev, max_depth, &mut total_visited);
            entries.push(DirUsageEntry {
                name,
                path,
                size_bytes,
                file_count,
                is_dir: true,
            });
        }
    }

    entries.sort_by(|a, b| {
        b.size_bytes
            .cmp(&a.size_bytes)
            .then_with(|| a.name.cmp(&b.name))
    });
    entries
}

fn measure_dir_bounded(
    dir: &Path,
    root_dev: Option<u64>,
    max_depth: usize,
    total_visited: &mut usize,
) -> (u64, u64) {
    if max_depth == 0 {
        return (0, 0);
    }

    let mut total_bytes = 0_u64;
    let mut file_count = 0_u64;
    let mut item_visited = 0_usize;
    let mut stack: Vec<(PathBuf, usize)> = vec![(dir.to_path_buf(), 1)];

    while let Some((current, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&current) else {
            continue;
        };
        for entry in rd.flatten() {
            if item_visited >= MAX_ENTRIES_PER_TOP_ITEM
                || *total_visited >= MAX_TOTAL_VISITED_ENTRIES
            {
                return (total_bytes, file_count);
            }
            item_visited += 1;
            *total_visited += 1;

            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_file()
                && let Ok(meta) = entry.metadata()
            {
                total_bytes = total_bytes.saturating_add(meta.len());
                file_count = file_count.saturating_add(1);
            } else if ft.is_dir() && depth < max_depth {
                let same_dev = match root_dev {
                    Some(expected) => entry
                        .metadata()
                        .ok()
                        .and_then(|m| metadata_dev(&m))
                        .is_none_or(|d| d == expected),
                    None => true,
                };
                if same_dev {
                    stack.push((entry.path(), depth + 1));
                }
            }
        }
    }

    (total_bytes, file_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_LSBLK_JSON: &str = r#"{
        "blockdevices": [
            {
                "name": "nvme0n1",
                "kname": "nvme0n1",
                "type": "disk",
                "size": 512110190592,
                "model": "WDC PC SN730 SDBPNTY-512G-1027  ",
                "fstype": null,
                "mountpoint": null,
                "label": null,
                "rm": false,
                "ro": false,
                "tran": "nvme",
                "uuid": null,
                "children": [
                    {
                        "name": "nvme0n1p1",
                        "kname": "nvme0n1p1",
                        "type": "part",
                        "size": 536870912,
                        "model": null,
                        "fstype": "vfat",
                        "mountpoint": "/boot/efi",
                        "label": "TANDEMEFI",
                        "rm": false,
                        "ro": false,
                        "tran": "nvme",
                        "uuid": "6279-A5DF"
                    },
                    {
                        "name": "nvme0n1p2",
                        "kname": "nvme0n1p2",
                        "type": "part",
                        "size": 17179869184,
                        "model": null,
                        "fstype": "swap",
                        "mountpoint": "[SWAP]",
                        "label": "TANDEMSWAP",
                        "rm": false,
                        "ro": false,
                        "tran": "nvme",
                        "uuid": "a251e8e8-ec52-42bf-880e-d5c4d66b49e0"
                    },
                    {
                        "name": "nvme0n1p3",
                        "kname": "nvme0n1p3",
                        "type": "part",
                        "size": 494392385024,
                        "model": null,
                        "fstype": "ext4",
                        "mountpoint": "/",
                        "label": "TANDEMROOT",
                        "rm": false,
                        "ro": false,
                        "tran": "nvme",
                        "uuid": "e0d12268-d738-4a2b-8a18-01c4737df1d2"
                    }
                ]
            },
            {
                "name": "sda",
                "kname": "sda",
                "type": "disk",
                "size": 63864569856,
                "model": "SanDisk Extreme Pro",
                "fstype": null,
                "mountpoint": null,
                "label": null,
                "rm": true,
                "ro": false,
                "tran": "usb",
                "uuid": null,
                "children": [
                    {
                        "name": "sda1",
                        "kname": "sda1",
                        "type": "part",
                        "size": 63863521280,
                        "model": null,
                        "fstype": "exfat",
                        "mountpoint": "/media/alice/My USB Drive",
                        "label": "WORK_USB",
                        "rm": true,
                        "ro": false,
                        "tran": null,
                        "uuid": "90AB-CDEF"
                    }
                ]
            },
            {
                "name": "loop0",
                "kname": "loop0",
                "type": "loop",
                "size": 104857600,
                "model": null,
                "fstype": "squashfs",
                "mountpoint": null,
                "label": null,
                "rm": false,
                "ro": true,
                "tran": null,
                "uuid": null
            }
        ]
    }"#;

    const SAMPLE_DF_OUTPUT: &str = "\
Filesystem     Type     1-blocks         Used    Available Capacity Mounted on
udev           devtmpfs 8193757184          0   8193757184       0% /dev
tmpfs          tmpfs    1650417664  110518272   1539899392       7% /run
/dev/nvme0n1p3 ext4   485482704896 82841882624 377904427008     18% /
/dev/nvme0n1p1 vfat      535805952     311296    535494656       1% /boot/efi
/dev/sdb2      btrfs  200000000000 50000000000 150000000000     25% /home
/dev/sda1      exfat   63863521280 12772704256  51090817024     20% /media/alice/My USB Drive
";

    #[test]
    fn parse_lsblk_json_parses_nvme_usb_and_trims_model() {
        let devices = parse_lsblk_json(SAMPLE_LSBLK_JSON).unwrap();
        assert_eq!(devices.len(), 3);

        let nvme = &devices[0];
        assert_eq!(nvme.name, "nvme0n1");
        assert_eq!(nvme.size_bytes, 512_110_190_592);
        assert_eq!(nvme.model.as_deref(), Some("WDC PC SN730 SDBPNTY-512G-1027"));
        assert!(!nvme.is_removable());
        assert_eq!(nvme.transport_badge(), "NVMe");
        assert_eq!(nvme.children.len(), 3);
        assert_eq!(nvme.children[2].mountpoint.as_deref(), Some("/"));

        let usb = &devices[1];
        assert!(usb.is_removable());
        assert_eq!(usb.transport_badge(), "USB");
        assert_eq!(
            usb.children[0].mountpoint.as_deref(),
            Some("/media/alice/My USB Drive")
        );
    }

    #[test]
    fn parse_lsblk_json_handles_legacy_string_types_and_errors() {
        let legacy = r#"{
            "blockdevices": [
                {
                    "name": "sdb",
                    "type": "disk",
                    "size": "32000000000",
                    "rm": "0",
                    "ro": 1,
                    "tran": "usb",
                    "children": null
                }
            ]
        }"#;
        let devices = parse_lsblk_json(legacy).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].kname, "sdb");
        assert_eq!(devices[0].size_bytes, 32_000_000_000);
        // Even with rm="0", tran="usb" marks it removable.
        assert!(devices[0].is_removable());
        assert!(devices[0].read_only);
        assert!(devices[0].children.is_empty());

        assert!(parse_lsblk_json("").is_err());
        assert!(parse_lsblk_json("{invalid").is_err());
        assert!(parse_lsblk_json(r#"{"other": []}"#).is_err());
    }

    #[test]
    fn parse_df_output_handles_localized_headers_spaces_and_dash_percent() {
        let localized = "\
文件系统       类型         1的块       已用        可用 容量 挂载点
/dev/nvme0n1p3 ext4   1000000000 250000000  750000000  25% /
/dev/sda1      exfat  2000000000 500000000 1500000000   -  /media/user/Backup 2027
tmpfs          tmpfs   500000000         0  500000000   0% /run
";
        let mounts = parse_df_output(localized);
        assert_eq!(mounts.len(), 3);
        assert_eq!(mounts[0].mountpoint, "/");
        assert_eq!(mounts[0].fstype, "ext4");
        assert_eq!(mounts[0].percent, 25.0);
        assert!(!mounts[0].is_pseudo_fs());

        assert_eq!(mounts[1].mountpoint, "/media/user/Backup 2027");
        assert!((mounts[1].percent - 25.0).abs() < 0.01);
        assert!((mounts[1].usage_fraction() - 0.25).abs() < 0.01);

        assert!(mounts[2].is_pseudo_fs());
    }

    #[test]
    fn combine_inventory_distinguishes_internal_removable_and_orders_overview() {
        let devices = parse_lsblk_json(SAMPLE_LSBLK_JSON).unwrap();
        let mounts = parse_df_output(SAMPLE_DF_OUTPUT);
        let inv = combine_inventory(devices, mounts);

        // Unmounted loop0 filtered out; internal nvme0n1 first, removable sda second.
        assert_eq!(inv.disks.len(), 2);
        assert_eq!(inv.internal_disk_count(), 1);
        assert_eq!(inv.removable_disk_count(), 1);
        assert_eq!(inv.disks[0].kname, "nvme0n1");
        assert_eq!(inv.disks[0].kind, DriveKind::Internal);
        assert_eq!(inv.disks[1].kname, "sda");
        assert_eq!(inv.disks[1].kind, DriveKind::Removable);

        // Partition mount usages resolved
        let root_part = &inv.disks[0].partitions[2];
        assert!(root_part.is_mounted());
        assert!(root_part.is_system_protected());
        assert!(!root_part.can_unmount());
        assert_eq!(
            root_part.usage.as_ref().map(|u| u.used_bytes),
            Some(82_841_882_624)
        );

        let swap_part = &inv.disks[0].partitions[1];
        assert!(swap_part.is_swap());
        assert!(!swap_part.is_mounted());
        assert!(!swap_part.can_mount());

        let usb_part = &inv.disks[1].partitions[0];
        assert!(usb_part.removable);
        assert!(usb_part.can_unmount());
        assert_eq!(
            usb_part.usage.as_ref().map(|u| u.mountpoint.as_str()),
            Some("/media/alice/My USB Drive")
        );

        // Overview cards exclude pseudo filesystems and order: /, /home, removable, other
        let cats: Vec<MountCategory> = inv.overview_mounts.iter().map(|m| m.category).collect();
        assert_eq!(
            cats,
            vec![
                MountCategory::SystemRoot,
                MountCategory::Home,
                MountCategory::Removable,
                MountCategory::Other,
            ]
        );
        assert_eq!(inv.overview_mounts[2].title, "WORK_USB");
        assert!(inv.overview_mounts[2].can_unmount);
        assert!(inv.has_separate_home_mount());
    }

    #[test]
    fn validate_device_kname_guards_path_safety() {
        assert_eq!(validate_device_kname("nvme0n1p3").unwrap(), "/dev/nvme0n1p3");
        assert_eq!(validate_device_kname("dm-0").unwrap(), "/dev/dm-0");
        assert!(validate_device_kname("").is_err());
        assert!(validate_device_kname("../etc/passwd").is_err());
        assert!(validate_device_kname("/dev/sda1").is_err());
        assert!(validate_device_kname("sda1; rm -rf /").is_err());
    }

    #[test]
    fn analyze_directory_usage_ranks_entries_respects_depth_and_skips_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("Downloads");
        let nested = big.join("archive");
        let deep = nested.join("too_deep");
        let small = dir.path().join("Notes");
        fs::create_dir_all(&deep).unwrap();
        fs::create_dir_all(&small).unwrap();

        fs::write(big.join("iso.bin"), vec![0_u8; 4096]).unwrap();
        fs::write(nested.join("pack.bin"), vec![0_u8; 2048]).unwrap();
        fs::write(deep.join("hidden_deep.bin"), vec![0_u8; 8192]).unwrap();
        fs::write(small.join("memo.txt"), vec![0_u8; 512]).unwrap();
        fs::write(dir.path().join("root_dump.dat"), vec![0_u8; 1024]).unwrap();

        // Circular symlinks must never loop or double-count
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), dir.path().join("self_loop")).unwrap();
            std::os::unix::fs::symlink(&big, nested.join("inner_loop")).unwrap();
        }

        // Depth 2 counts Downloads/iso.bin (4096) + Downloads/archive/pack.bin (2048) = 6144,
        // while excluding Downloads/archive/too_deep/hidden_deep.bin (depth 3).
        let shallow = analyze_directory_usage(dir.path(), 2);
        assert_eq!(shallow.len(), 3);
        assert_eq!(shallow[0].name, "Downloads");
        assert_eq!(shallow[0].size_bytes, 6144);
        assert_eq!(shallow[0].file_count, 2);
        assert!(shallow[0].is_dir);

        assert_eq!(shallow[1].name, "root_dump.dat");
        assert_eq!(shallow[1].size_bytes, 1024);
        assert!(!shallow[1].is_dir);

        assert_eq!(shallow[2].name, "Notes");
        assert_eq!(shallow[2].size_bytes, 512);
        assert_eq!(shallow[2].file_count, 1);

        // Depth 3 includes the deep file (6144 + 8192 = 14336).
        let deeper = analyze_directory_usage(dir.path(), 3);
        assert_eq!(deeper[0].name, "Downloads");
        assert_eq!(deeper[0].size_bytes, 14336);
        assert_eq!(deeper[0].file_count, 3);

        // Depth 0 does not descend into subdirectories, only counts top-level files.
        let depth_zero = analyze_directory_usage(dir.path(), 0);
        assert_eq!(depth_zero[0].name, "root_dump.dat");
        assert_eq!(depth_zero[0].size_bytes, 1024);
        assert_eq!(
            depth_zero.iter().find(|e| e.name == "Downloads").unwrap().size_bytes,
            0
        );

        // Non-existent path safely returns empty list.
        let missing = analyze_directory_usage(&dir.path().join("does_not_exist"), 3);
        assert!(missing.is_empty());
    }

    #[test]
    fn combine_inventory_handles_superfloppy_nested_luks_and_eject_guard() {
        let json = r#"{
            "blockdevices": [
                {
                    "name": "vda",
                    "kname": "vda",
                    "type": "disk",
                    "size": 100000000000,
                    "model": "VirtIO Root Disk",
                    "rm": false,
                    "ro": false,
                    "tran": "virtio",
                    "children": [
                        {
                            "name": "vda1",
                            "kname": "vda1",
                            "type": "part",
                            "size": 100000000000,
                            "fstype": "crypto_LUKS",
                            "rm": false,
                            "ro": false,
                            "children": [
                                {
                                    "name": "cryptroot",
                                    "kname": "dm-0",
                                    "type": "crypt",
                                    "size": 99900000000,
                                    "fstype": "ext4",
                                    "mountpoint": "/",
                                    "rm": false,
                                    "ro": false
                                }
                            ]
                        }
                    ]
                },
                {
                    "name": "sdc",
                    "kname": "sdc",
                    "type": "disk",
                    "size": 16000000000,
                    "model": "Flash Superfloppy",
                    "fstype": "vfat",
                    "mountpoint": "/media/user/FLASH",
                    "label": "FLASH",
                    "rm": true,
                    "ro": false,
                    "tran": "usb"
                }
            ]
        }"#;
        let df = "\
Filesystem            Type 1-blocks        Used   Available Capacity Mounted on
/dev/mapper/cryptroot ext4 95000000000 30000000000 65000000000 32% /
/dev/sdc              vfat 15900000000  1590000000 14310000000 10% /media/user/FLASH
";
        let inv = combine_inventory(parse_lsblk_json(json).unwrap(), parse_df_output(df));
        assert_eq!(inv.disks.len(), 2);

        // Nested crypt child flattened under internal disk and matched via /dev/mapper/
        let internal = &inv.disks[0];
        assert_eq!(internal.partitions.len(), 2);
        assert!(!internal.partitions[0].can_mount()); // crypto_LUKS
        assert_eq!(internal.partitions[1].kname, "dm-0");
        assert!(internal.partitions[1].usage.is_some());
        assert!(safely_eject_disk(internal).is_err());

        // Whole-disk unpartitioned removable drive synthesizes an effective volume
        let flash = &inv.disks[1];
        assert!(flash.partitions.is_empty());
        let vols = flash.effective_volumes();
        assert_eq!(vols.len(), 1);
        assert_eq!(vols[0].kname, "sdc");
        assert!(vols[0].can_unmount());
        assert_eq!(vols[0].usage.as_ref().map(|u| u.percent), Some(10.0));
    }
}
