//! Backend domain service for TandemOS `software` built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) package-management inspection and
//! action runner for Debian/Ubuntu (`dpkg-query`, `dpkg-deb`, `apt`, `apt-cache`,
//! `apt-get`, `pkexec`) plus `flatpak` backend detection, curated featured Linux
//! catalog, local `.deb` inspection, and lightweight JSON history persistence.

use crate::{
    files::home_dir,
    system_status::{CommandError, CommandOutput, command_with_timeout},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    io::{self, Read},
    os::{
        fd::OwnedFd,
        unix::{fs::PermissionsExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const DPKG_QUERY_TIMEOUT: Duration = Duration::from_secs(12);
const DPKG_QUERY_MAX_OUTPUT: usize = 16 * 1024 * 1024;
const APT_LIST_TIMEOUT: Duration = Duration::from_secs(15);
const APT_LIST_MAX_OUTPUT: usize = 2 * 1024 * 1024;
const APT_SEARCH_TIMEOUT: Duration = Duration::from_secs(10);
const APT_SEARCH_MAX_OUTPUT: usize = 4 * 1024 * 1024;
const APT_ACTION_TIMEOUT: Duration = Duration::from_secs(180);
const APT_ACTION_TAIL_BYTES: usize = 256 * 1024;
const MAX_HISTORY_ITEMS: usize = 8;

/// Category filter pills shown in the Featured software catalog.
pub const FEATURED_CATEGORIES: &[&str] = &[
    "全部",
    "网络浏览",
    "开发工具",
    "图像与设计",
    "影音媒体",
    "办公效率",
    "安全与效率",
    "系统工具",
];

/// Detected package-management CLI tools on the host system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageBackends {
    pub dpkg_query: bool,
    pub dpkg_deb: bool,
    pub apt_cache: bool,
    pub apt: bool,
    pub apt_get: bool,
    pub flatpak: bool,
    pub pkexec: bool,
}

impl PackageBackends {
    /// Human-readable backend summary for the status bar.
    pub fn summary_label(&self) -> String {
        let mut parts = Vec::new();
        if self.apt || self.apt_cache || self.apt_get {
            parts.push("APT");
        }
        if self.dpkg_query || self.dpkg_deb {
            parts.push("dpkg");
        }
        if self.flatpak {
            parts.push("Flatpak");
        }
        if parts.is_empty() {
            "未检测到包管理器".into()
        } else {
            parts.join(" / ")
        }
    }

    pub fn has_apt_stack(&self) -> bool {
        self.dpkg_query || self.apt || self.apt_cache
    }
}

/// Detect available package tools by inspecting `$PATH` and standard `/usr/bin` directories.
pub fn detect_backends() -> PackageBackends {
    let mut dirs: Vec<PathBuf> = env::var_os("PATH")
        .map(|raw| env::split_paths(&raw).collect())
        .unwrap_or_default();
    for fallback in ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        let p = PathBuf::from(fallback);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    detect_backends_in_paths(&dirs)
}

/// Pure testable backend detector inspecting executable files in `search_dirs`.
pub fn detect_backends_in_paths(search_dirs: &[PathBuf]) -> PackageBackends {
    PackageBackends {
        dpkg_query: has_executable(search_dirs, "dpkg-query"),
        dpkg_deb: has_executable(search_dirs, "dpkg-deb"),
        apt_cache: has_executable(search_dirs, "apt-cache"),
        apt: has_executable(search_dirs, "apt"),
        apt_get: has_executable(search_dirs, "apt-get"),
        flatpak: has_executable(search_dirs, "flatpak"),
        pkexec: has_executable(search_dirs, "pkexec"),
    }
}

fn has_executable(dirs: &[PathBuf], program: &str) -> bool {
    dirs.iter().any(|dir| {
        let candidate = dir.join(program);
        candidate.is_file()
            && fs::metadata(&candidate).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    })
}

/// An installed Debian package parsed from `dpkg-query`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPackage {
    pub name: String,
    pub version: String,
    /// Installed size in KiB as reported by `dpkg-query` `${Installed-Size}`.
    pub installed_size_kb: u64,
    pub status: String,
    pub description: String,
}

impl InstalledPackage {
    pub fn size_bytes(&self) -> u64 {
        self.installed_size_kb.saturating_mul(1024)
    }
}

/// Parse output of:
/// `dpkg-query -W -f='${Package}\t${Version}\t${Installed-Size}\t${Status}\t${Description}\n'`
///
/// Handles multi-line `${Description}` continuation lines (indented with leading space)
/// and filters strictly to packages whose status contains `"installed"` (excluding
/// `deinstall ok config-files`, `purge ok not-installed`, etc.).
pub fn parse_dpkg_query(output: &str) -> Vec<InstalledPackage> {
    let mut packages = Vec::new();
    for line in output.lines() {
        if line.is_empty() || line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        let mut fields = line.splitn(5, '\t');
        let Some(name) = fields.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(version) = fields.next().map(str::trim) else {
            continue;
        };
        let Some(size_str) = fields.next().map(str::trim) else {
            continue;
        };
        let Some(status) = fields.next().map(str::trim) else {
            continue;
        };
        if !status.split_whitespace().any(|tok| tok == "installed") {
            continue;
        }
        let description = fields.next().map_or("", str::trim).to_string();
        let installed_size_kb = size_str.parse::<u64>().unwrap_or(0);
        packages.push(InstalledPackage {
            name: name.to_string(),
            version: version.to_string(),
            installed_size_kb,
            status: status.to_string(),
            description,
        });
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    packages
}

/// A package with a pending update parsed from `apt list --upgradable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradablePackage {
    pub name: String,
    pub suite: String,
    pub new_version: String,
    pub current_version: String,
    pub arch: String,
}

/// Parse output of `apt list --upgradable`.
pub fn parse_upgradable(output: &str) -> Vec<UpgradablePackage> {
    let mut items = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("WARNING:")
            || line.starts_with("Listing")
            || line.starts_with("正在列表")
        {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name_suite) = parts.next() else {
            continue;
        };
        let Some((name, suite)) = name_suite.split_once('/') else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let Some(new_version) = parts.next() else {
            continue;
        };
        let arch = parts.next().unwrap_or("").to_string();
        let current_version = extract_upgradable_from(line).unwrap_or_default();
        items.push(UpgradablePackage {
            name: name.to_string(),
            suite: suite.to_string(),
            new_version: new_version.to_string(),
            current_version,
            arch,
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

fn extract_upgradable_from(line: &str) -> Option<String> {
    let start = line.find('[')?;
    let end = line[start..].rfind(']')? + start;
    let inner = line[start + 1..end].trim();
    if let Some((_, rhs)) = inner.split_once("from:") {
        let v = rhs.trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    if let Some((_, rhs)) = inner.split_once(':') {
        let v = rhs.trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    None
}

/// Package item shown in the Featured catalog or `apt-cache search` results.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogPackage {
    pub package: String,
    pub display_name: String,
    pub category: String,
    pub description: String,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub upgradable_version: Option<String>,
    pub installed_size_kb: Option<u64>,
}

impl CatalogPackage {
    pub fn size_bytes(&self) -> Option<u64> {
        self.installed_size_kb
            .filter(|&kb| kb > 0)
            .map(|kb| kb.saturating_mul(1024))
    }

    pub fn is_upgradable(&self) -> bool {
        self.upgradable_version.is_some()
    }
}

/// Parse output of `apt-cache search <query>`.
pub fn parse_apt_search(output: &str) -> Vec<CatalogPackage> {
    let mut items = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((pkg, desc)) = line.split_once(" - ") else {
            continue;
        };
        let package = pkg.trim();
        if package.is_empty() || package.chars().any(char::is_whitespace) {
            continue;
        }
        items.push(CatalogPackage {
            package: package.to_string(),
            display_name: package.to_string(),
            category: "APT 仓库".into(),
            description: desc.trim().to_string(),
            installed: false,
            installed_version: None,
            upgradable_version: None,
            installed_size_kb: None,
        });
    }
    items
}

/// Cross-reference a list of `CatalogPackage` entries against installed & upgradable packages.
pub fn enrich_catalog_packages(
    items: &mut [CatalogPackage],
    installed: &[InstalledPackage],
    upgradable: &[UpgradablePackage],
) {
    let installed_map: HashMap<&str, &InstalledPackage> =
        installed.iter().map(|p| (p.name.as_str(), p)).collect();
    let upgradable_map: HashMap<&str, &UpgradablePackage> =
        upgradable.iter().map(|p| (p.name.as_str(), p)).collect();

    for item in items {
        if let Some(inst) = installed_map.get(item.package.as_str()) {
            item.installed = true;
            item.installed_version = Some(inst.version.clone());
            item.installed_size_kb = Some(inst.installed_size_kb);
        } else {
            item.installed = false;
            item.installed_version = None;
            item.installed_size_kb = None;
        }
        item.upgradable_version = upgradable_map
            .get(item.package.as_str())
            .map(|u| u.new_version.clone());
    }
}

struct FeaturedSpec {
    package: &'static str,
    aliases: &'static [&'static str],
    display_name: &'static str,
    category: &'static str,
    description: &'static str,
}

const FEATURED_SPECS: &[FeaturedSpec] = &[
    FeaturedSpec {
        package: "firefox-esr",
        aliases: &["firefox"],
        display_name: "Firefox ESR",
        category: "网络浏览",
        description: "开源隐私优先网页浏览器，Debian 长期支持稳定版",
    },
    FeaturedSpec {
        package: "chromium",
        aliases: &["chromium-browser", "google-chrome-stable"],
        display_name: "Chromium",
        category: "网络浏览",
        description: "高性能开源 Chromium 网页浏览器与完整 Web 平台支持",
    },
    FeaturedSpec {
        package: "code",
        aliases: &["codium"],
        display_name: "VS Code",
        category: "开发工具",
        description: "轻量级现代代码编辑器，内置 Git、调试与扩展生态",
    },
    FeaturedSpec {
        package: "foot",
        aliases: &[],
        display_name: "Foot 终端",
        category: "开发工具",
        description: "极速低延迟原生 Wayland 终端模拟器，支持服务端常驻模式",
    },
    FeaturedSpec {
        package: "git",
        aliases: &[],
        display_name: "Git",
        category: "开发工具",
        description: "高效分布式版本控制系统，日常开发与协作必备",
    },
    FeaturedSpec {
        package: "gimp",
        aliases: &[],
        display_name: "GIMP",
        category: "图像与设计",
        description: "GNU 专业位图图像编辑、合成与照片精修工具",
    },
    FeaturedSpec {
        package: "inkscape",
        aliases: &[],
        display_name: "Inkscape",
        category: "图像与设计",
        description: "开源 SVG 矢量图形绘制、图标与排版设计工作室",
    },
    FeaturedSpec {
        package: "blender",
        aliases: &[],
        display_name: "Blender",
        category: "图像与设计",
        description: "开源全流程 3D 建模、雕刻、渲染与动画制作套件",
    },
    FeaturedSpec {
        package: "vlc",
        aliases: &[],
        display_name: "VLC 媒体播放器",
        category: "影音媒体",
        description: "全能跨格式本地音视频与网络串流播放器",
    },
    FeaturedSpec {
        package: "mpv",
        aliases: &[],
        display_name: "mpv 播放器",
        category: "影音媒体",
        description: "极简高性能、原生支持硬件解码的 Wayland 视频播放器",
    },
    FeaturedSpec {
        package: "obs-studio",
        aliases: &[],
        display_name: "OBS Studio",
        category: "影音媒体",
        description: "专业级桌面录屏、多场景合成与推流直播软件",
    },
    FeaturedSpec {
        package: "libreoffice",
        aliases: &["libreoffice-core", "libreoffice-writer"],
        display_name: "LibreOffice",
        category: "办公效率",
        description: "完整开源办公套件，覆盖文字处理、表格计算与演示文稿",
    },
    FeaturedSpec {
        package: "keepassxc",
        aliases: &[],
        display_name: "KeePassXC",
        category: "安全与效率",
        description: "离线本地加密密码管理器，支持硬件密钥与自动填充",
    },
    FeaturedSpec {
        package: "htop",
        aliases: &[],
        display_name: "htop",
        category: "系统工具",
        description: "交互式终端进程树与 CPU / 内存实时监控工具",
    },
];

/// Build the curated featured catalog cross-referenced against installed and upgradable packages.
pub fn build_featured_catalog(
    installed: &[InstalledPackage],
    upgradable: &[UpgradablePackage],
) -> Vec<CatalogPackage> {
    let installed_map: HashMap<&str, &InstalledPackage> =
        installed.iter().map(|p| (p.name.as_str(), p)).collect();
    let upgradable_map: HashMap<&str, &UpgradablePackage> =
        upgradable.iter().map(|p| (p.name.as_str(), p)).collect();

    FEATURED_SPECS
        .iter()
        .map(|spec| {
            let matched_installed = installed_map.get(spec.package).copied().or_else(|| {
                spec.aliases
                    .iter()
                    .find_map(|alias| installed_map.get(alias).copied())
            });
            let active_pkg_name = matched_installed
                .map(|p| p.name.as_str())
                .unwrap_or(spec.package);
            let upgradable_version = upgradable_map
                .get(active_pkg_name)
                .map(|u| u.new_version.clone());

            CatalogPackage {
                package: active_pkg_name.to_string(),
                display_name: spec.display_name.to_string(),
                category: spec.category.to_string(),
                description: spec.description.to_string(),
                installed: matched_installed.is_some(),
                installed_version: matched_installed.map(|p| p.version.clone()),
                upgradable_version,
                installed_size_kb: matched_installed.map(|p| p.installed_size_kb),
            }
        })
        .collect()
}

/// Filter featured packages by category (`"全部"` matches all) and optional search needle.
pub fn filter_featured<'a>(
    featured: &'a [CatalogPackage],
    category: &str,
    query: &str,
) -> Vec<&'a CatalogPackage> {
    let needle = query.trim().to_ascii_lowercase();
    featured
        .iter()
        .filter(|pkg| category == "全部" || pkg.category == category)
        .filter(|pkg| {
            needle.is_empty()
                || pkg.display_name.to_ascii_lowercase().contains(&needle)
                || pkg.package.to_ascii_lowercase().contains(&needle)
                || pkg.description.to_ascii_lowercase().contains(&needle)
                || pkg.category.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

/// Filter installed packages by optional query, optional descending size sort, and cap.
pub fn filter_installed<'a>(
    installed: &'a [InstalledPackage],
    query: &str,
    sort_by_size: bool,
    limit: usize,
) -> Vec<&'a InstalledPackage> {
    let needle = query.trim().to_ascii_lowercase();
    let mut matched: Vec<&'a InstalledPackage> = installed
        .iter()
        .filter(|pkg| {
            needle.is_empty()
                || pkg.name.to_ascii_lowercase().contains(&needle)
                || pkg.description.to_ascii_lowercase().contains(&needle)
        })
        .collect();
    if sort_by_size {
        matched.sort_by(|a, b| {
            b.installed_size_kb
                .cmp(&a.installed_size_kb)
                .then_with(|| a.name.cmp(&b.name))
        });
    }
    if matched.len() > limit {
        matched.truncate(limit);
    }
    matched
}

/// Filter upgradable packages by optional search needle.
pub fn filter_upgradable<'a>(
    upgradable: &'a [UpgradablePackage],
    query: &str,
) -> Vec<&'a UpgradablePackage> {
    let needle = query.trim().to_ascii_lowercase();
    upgradable
        .iter()
        .filter(|pkg| {
            needle.is_empty()
                || pkg.name.to_ascii_lowercase().contains(&needle)
                || pkg.suite.to_ascii_lowercase().contains(&needle)
                || pkg.new_version.to_ascii_lowercase().contains(&needle)
        })
        .collect()
}

/// Query live APT repositories via `apt-cache search -- <query>` and enrich with local state.
pub fn search_apt_packages(
    query: &str,
    installed: &[InstalledPackage],
    upgradable: &[UpgradablePackage],
    limit: usize,
) -> Result<Vec<CatalogPackage>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let output = run_bounded_command(
        "apt-cache",
        &["search", "--", trimmed],
        APT_SEARCH_TIMEOUT,
        APT_SEARCH_MAX_OUTPUT,
        false,
    )
    .map_err(|err| format!("apt-cache 搜索失败：{err}"))?;

    let mut results = parse_apt_search(&output.stdout);
    enrich_catalog_packages(&mut results, installed, upgradable);

    let needle = trimmed.to_ascii_lowercase();
    results.sort_by(|a, b| {
        let rank = |p: &CatalogPackage| -> u8 {
            let lower = p.package.to_ascii_lowercase();
            if lower == needle {
                0
            } else if lower.starts_with(&needle) {
                1
            } else if p.installed {
                2
            } else {
                3
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.package.cmp(&b.package))
    });
    if results.len() > limit {
        results.truncate(limit);
    }
    Ok(results)
}

/// Metadata parsed from a local `.deb` archive via `dpkg-deb -f`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebPackageInfo {
    pub path: PathBuf,
    pub package: String,
    pub version: String,
    pub architecture: String,
    pub installed_size_kb: u64,
    pub file_size_bytes: u64,
    pub summary: String,
    pub long_description: String,
}

impl DebPackageInfo {
    pub fn installed_size_bytes(&self) -> u64 {
        self.installed_size_kb.saturating_mul(1024)
    }
}

/// Pure Deb822 / RFC-822 parser for output of:
/// `dpkg-deb -f <path> Package Version Architecture Installed-Size Description`
pub fn parse_deb_control(output: &str) -> Result<DebPackageInfo, String> {
    let mut package = String::new();
    let mut version = String::new();
    let mut architecture = String::new();
    let mut installed_size_kb = 0_u64;
    let mut summary = String::new();
    let mut long_lines: Vec<String> = Vec::new();
    let mut current_field: Option<String> = None;

    for raw in output.lines() {
        let line = raw.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if current_field.as_deref() == Some("description") {
                let trimmed = line.trim();
                if trimmed == "." {
                    long_lines.push(String::new());
                } else {
                    long_lines.push(trimmed.to_string());
                }
            }
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let field = key.trim().to_ascii_lowercase();
            let val = value.trim();
            match field.as_str() {
                "package" => package = val.to_string(),
                "version" => version = val.to_string(),
                "architecture" => architecture = val.to_string(),
                "installed-size" => installed_size_kb = val.parse::<u64>().unwrap_or(0),
                "description" => summary = val.to_string(),
                _ => {}
            }
            current_field = Some(field);
        }
    }

    if package.is_empty() {
        return Err("无法从 DEB 控制信息中解析 Package 字段".into());
    }

    Ok(DebPackageInfo {
        path: PathBuf::new(),
        package,
        version,
        architecture,
        installed_size_kb,
        file_size_bytes: 0,
        summary,
        long_description: long_lines.join("\n"),
    })
}

/// Inspect a local `.deb` file using `dpkg-deb -f`.
pub fn inspect_deb_file(path: &Path) -> Result<DebPackageInfo, String> {
    if !path.is_file() {
        return Err(format!("文件不存在或不是普通文件：{}", path.display()));
    }
    let path_str = path
        .to_str()
        .ok_or_else(|| "文件路径包含非 UTF-8 字符".to_string())?;
    let file_size_bytes = fs::metadata(path).map_or(0, |m| m.len());
    let output = command_with_timeout(
        "dpkg-deb",
        &[
            "-f",
            path_str,
            "Package",
            "Version",
            "Architecture",
            "Installed-Size",
            "Description",
        ],
        Duration::from_secs(4),
    )
    .map_err(|err| format!("dpkg-deb 解析失败：{err}"))?;

    let mut info = parse_deb_control(&output.stdout)?;
    info.path = path.to_path_buf();
    info.file_size_bytes = file_size_bytes;
    Ok(info)
}

/// Default directories scanned for local `.deb` packages (`~/Downloads`, `~/Desktop`, `~`).
pub fn default_deb_search_dirs() -> Vec<PathBuf> {
    let home = home_dir();
    [home.join("Downloads"), home.join("Desktop"), home]
        .into_iter()
        .filter(|dir| dir.is_dir())
        .collect()
}

/// Discover `.deb` files in `search_dirs` (non-recursive, deduplicated, newest first).
pub fn discover_local_deb_files(search_dirs: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut found: Vec<(u64, PathBuf)> = Vec::new();
    for dir in search_dirs {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_deb = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("deb"));
            if !is_deb || !seen.insert(path.clone()) {
                continue;
            }
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            found.push((mtime, path));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().take(limit).map(|(_, p)| p).collect()
}

/// Validate a Debian package name (`[a-zA-Z0-9][a-zA-Z0-9+.\-:]`, max 128 chars).
pub fn validate_package_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err("软件包名不能为空且长度不能超过 128 字符".into());
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return Err("软件包名不能为空".into());
    };
    if !first.is_ascii_alphanumeric() {
        return Err(format!("非法软件包名（首字符必须为字母或数字）：{trimmed}"));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-' | ':')) {
        return Err(format!("非法软件包名（包含不允许的字符）：{trimmed}"));
    }
    Ok(())
}

/// Package management operations supported by Software Center.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageAction {
    Install(String),
    Remove(String),
    Upgrade(String),
    UpgradeAll,
    UpdateIndex,
    InstallLocalDeb(PathBuf),
}

impl PackageAction {
    pub fn label(&self) -> String {
        match self {
            Self::Install(pkg) => format!("安装 {pkg}"),
            Self::Remove(pkg) => format!("卸载 {pkg}"),
            Self::Upgrade(pkg) => format!("更新 {pkg}"),
            Self::UpgradeAll => "全部系统更新".into(),
            Self::UpdateIndex => "刷新软件源索引".into(),
            Self::InstallLocalDeb(path) => format!(
                "安装本地包 {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Install(pkg) | Self::Remove(pkg) | Self::Upgrade(pkg) => {
                validate_package_name(pkg)
            }
            Self::UpgradeAll | Self::UpdateIndex => Ok(()),
            Self::InstallLocalDeb(path) => {
                if path.as_os_str().is_empty() {
                    return Err("本地 DEB 路径不能为空".into());
                }
                let is_deb = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("deb"));
                if !is_deb {
                    return Err("仅支持扩展名为 .deb 的本地安装包".into());
                }
                Ok(())
            }
        }
    }

    /// Build the exact `apt-get` argv list passed to `pkexec`.
    pub fn apt_args(&self) -> Result<Vec<String>, String> {
        self.validate()?;
        Ok(match self {
            Self::Install(pkg) => vec![
                "apt-get".into(),
                "-y".into(),
                "install".into(),
                "--".into(),
                pkg.trim().to_string(),
            ],
            Self::Remove(pkg) => vec![
                "apt-get".into(),
                "-y".into(),
                "remove".into(),
                "--".into(),
                pkg.trim().to_string(),
            ],
            Self::Upgrade(pkg) => vec![
                "apt-get".into(),
                "-y".into(),
                "install".into(),
                "--only-upgrade".into(),
                "--".into(),
                pkg.trim().to_string(),
            ],
            Self::UpgradeAll => vec!["apt-get".into(), "-y".into(), "upgrade".into()],
            Self::UpdateIndex => vec!["apt-get".into(), "update".into()],
            Self::InstallLocalDeb(path) => {
                let normalized = normalize_local_deb_arg(path);
                vec![
                    "apt-get".into(),
                    "-y".into(),
                    "install".into(),
                    "--".into(),
                    normalized,
                ]
            }
        })
    }

    /// Build a safe, copyable terminal command preview for the user.
    pub fn preview_command(&self) -> String {
        match self {
            Self::Install(pkg) => format!("sudo apt-get install -y {}", pkg.trim()),
            Self::Remove(pkg) => format!("sudo apt-get remove -y {}", pkg.trim()),
            Self::Upgrade(pkg) => {
                format!("sudo apt-get install --only-upgrade -y {}", pkg.trim())
            }
            Self::UpgradeAll => "sudo apt-get update && sudo apt-get upgrade -y".into(),
            Self::UpdateIndex => "sudo apt-get update".into(),
            Self::InstallLocalDeb(path) => {
                let normalized = normalize_local_deb_arg(path);
                format!("sudo apt-get install -y {}", shell_single_quote(&normalized))
            }
        }
    }
}

fn normalize_local_deb_arg(path: &Path) -> String {
    let raw = path.display().to_string();
    if path.is_absolute() || raw.starts_with("./") || raw.starts_with("../") {
        raw
    } else {
        format!("./{raw}")
    }
}

fn shell_single_quote(input: &str) -> String {
    let escaped = input.replace('\'', "'\\''");
    format!("'{escaped}'")
}

/// Outcome returned by executing or pre-flighting a `PackageAction`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionOutcome {
    pub succeeded: bool,
    pub needs_manual_run: bool,
    pub summary: String,
    pub command_preview: String,
    pub output_tail: String,
}

/// Pure preflight planner deciding whether `pkexec apt-get ...` can run directly
/// or should return a clean, copyable manual command preview.
pub fn evaluate_action_plan(
    action: &PackageAction,
    backends: &PackageBackends,
    interactive_session: bool,
) -> Result<Vec<String>, ActionOutcome> {
    let preview = action.preview_command();
    let args = match action.apt_args() {
        Ok(args) => args,
        Err(err) => {
            return Err(ActionOutcome {
                succeeded: false,
                needs_manual_run: false,
                summary: err,
                command_preview: String::new(),
                output_tail: String::new(),
            });
        }
    };
    if !backends.apt_get {
        return Err(ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: "未检测到 apt-get，已生成命令预览（可复制到终端执行）".into(),
            command_preview: preview,
            output_tail: String::new(),
        });
    }
    if !backends.pkexec {
        return Err(ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: "未检测到 pkexec 提权工具，请复制命令并在终端执行".into(),
            command_preview: preview,
            output_tail: String::new(),
        });
    }
    if !interactive_session {
        return Err(ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: "当前为非图形/非交互会话，无法弹出授权提示，请在终端执行命令".into(),
            command_preview: preview,
            output_tail: String::new(),
        });
    }
    Ok(args)
}

/// Execute a package action via `pkexec apt-get -y ...`, never panicking and
/// gracefully falling back to an actionable command preview when `pkexec` is
/// unavailable, non-interactive, or authorization is dismissed.
pub fn run_package_action(action: &PackageAction, backends: &PackageBackends) -> ActionOutcome {
    if let PackageAction::InstallLocalDeb(path) = action
        && !path.is_file()
    {
        return ActionOutcome {
            succeeded: false,
            needs_manual_run: false,
            summary: format!("找不到本地 DEB 文件：{}", path.display()),
            command_preview: action.preview_command(),
            output_tail: String::new(),
        };
    }

    let interactive = env::var_os("WAYLAND_DISPLAY").is_some() || env::var_os("DISPLAY").is_some();
    let args = match evaluate_action_plan(action, backends, interactive) {
        Ok(args) => args,
        Err(outcome) => return outcome,
    };

    let preview = action.preview_command();
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    match run_bounded_command(
        "pkexec",
        &arg_refs,
        APT_ACTION_TIMEOUT,
        APT_ACTION_TAIL_BYTES,
        true,
    ) {
        Ok(output) => {
            let tail = last_nonempty_lines(&output.stdout, &output.stderr, 3);
            ActionOutcome {
                succeeded: true,
                needs_manual_run: false,
                summary: format!("已完成：{}", action.label()),
                command_preview: preview,
                output_tail: tail,
            }
        }
        Err(CommandError::Unavailable(_)) => ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: "pkexec 不可用，请复制命令并在终端中执行".into(),
            command_preview: preview,
            output_tail: String::new(),
        },
        Err(CommandError::Timeout(_)) => ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: format!("执行超时：{}，请在终端中继续处理", action.label()),
            command_preview: preview,
            output_tail: String::new(),
        },
        Err(CommandError::Failed {
            code: Some(126 | 127),
            stderr,
            ..
        }) => ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: "桌面授权已取消或未运行 Polkit 认证代理，请复制命令在终端运行".into(),
            command_preview: preview,
            output_tail: last_nonempty_lines("", &stderr, 2),
        },
        Err(CommandError::Failed { code, stderr, .. }) => ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: format!(
                "执行失败（退出码 {}）：{}",
                code.map_or_else(|| "未知".to_string(), |c| c.to_string()),
                action.label()
            ),
            command_preview: preview,
            output_tail: last_nonempty_lines("", &stderr, 3),
        },
        Err(err) => ActionOutcome {
            succeeded: false,
            needs_manual_run: true,
            summary: format!("无法启动提权命令：{err}"),
            command_preview: preview,
            output_tail: String::new(),
        },
    }
}

fn last_nonempty_lines(stdout: &str, stderr: &str, max_lines: usize) -> String {
    let mut lines: Vec<&str> = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() > max_lines {
        lines = lines.split_off(lines.len() - max_lines);
    }
    lines.join(" · ")
}

/// Complete async snapshot loaded by Software Center on startup / refresh.
#[derive(Clone, Debug, Default)]
pub struct SoftwareSnapshot {
    pub backends: PackageBackends,
    pub installed: Vec<InstalledPackage>,
    pub upgradable: Vec<UpgradablePackage>,
    pub featured: Vec<CatalogPackage>,
    pub flatpak_app_count: usize,
    pub discovered_debs: Vec<PathBuf>,
    pub notes: Vec<String>,
}

impl SoftwareSnapshot {
    /// Load live system package information (blocking — run on background executor).
    pub fn load() -> Self {
        let backends = detect_backends();
        let mut notes = Vec::new();

        let installed = if backends.dpkg_query {
            match run_bounded_command(
                "dpkg-query",
                &[
                    "-W",
                    "-f=${Package}\\t${Version}\\t${Installed-Size}\\t${Status}\\t${Description}\\n",
                ],
                DPKG_QUERY_TIMEOUT,
                DPKG_QUERY_MAX_OUTPUT,
                false,
            ) {
                Ok(out) => parse_dpkg_query(&out.stdout),
                Err(err) => {
                    notes.push(format!("dpkg-query 读取失败：{err}"));
                    Vec::new()
                }
            }
        } else {
            notes.push("未检测到 dpkg-query，已跳过已安装软件包扫描".into());
            Vec::new()
        };

        let upgradable = if backends.apt {
            match run_bounded_command(
                "apt",
                &["list", "--upgradable"],
                APT_LIST_TIMEOUT,
                APT_LIST_MAX_OUTPUT,
                false,
            ) {
                Ok(out) => parse_upgradable(&out.stdout),
                Err(err) => {
                    notes.push(format!("检查可更新列表失败：{err}"));
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };

        let flatpak_app_count = if backends.flatpak {
            command_with_timeout(
                "flatpak",
                &["list", "--app", "--columns=application"],
                Duration::from_secs(4),
            )
            .map_or(0, |out| {
                out.stdout.lines().filter(|l| !l.trim().is_empty()).count()
            })
        } else {
            0
        };

        let featured = build_featured_catalog(&installed, &upgradable);
        let discovered_debs = discover_local_deb_files(&default_deb_search_dirs(), 24);

        Self {
            backends,
            installed,
            upgradable,
            featured,
            flatpak_app_count,
            discovered_debs,
            notes,
        }
    }

    pub fn total_installed_bytes(&self) -> u64 {
        self.installed
            .iter()
            .fold(0_u64, |acc, p| acc.saturating_add(p.size_bytes()))
    }

    pub fn find_installed(&self, package: &str) -> Option<&InstalledPackage> {
        self.installed.iter().find(|p| p.name == package)
    }
}

/// Persisted lightweight user history for Software Center (recent searches & `.deb` paths).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoftwareHistory {
    pub recent_searches: Vec<String>,
    pub recent_deb_paths: Vec<PathBuf>,
    pub last_refresh_epoch_secs: Option<u64>,
}

impl SoftwareHistory {
    pub fn default_path() -> PathBuf {
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local/state"))
            .join("tandem-os")
            .join("software-history.json")
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("无法创建状态目录 {}: {e}", parent.display()))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("序列化软件中心记录失败：{e}"))?;
        fs::write(path, body).map_err(|e| format!("写入 {} 失败：{e}", path.display()))
    }

    pub fn record_search(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_searches
            .retain(|existing| !existing.eq_ignore_ascii_case(trimmed));
        self.recent_searches.insert(0, trimmed.to_string());
        self.recent_searches.truncate(MAX_HISTORY_ITEMS);
    }

    pub fn record_deb_path(&mut self, path: PathBuf) {
        if path.as_os_str().is_empty() {
            return;
        }
        self.recent_deb_paths.retain(|p| p != &path);
        self.recent_deb_paths.insert(0, path);
        self.recent_deb_paths.truncate(MAX_HISTORY_ITEMS);
    }

    pub fn touch_refresh(&mut self) {
        self.last_refresh_epoch_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs());
    }
}

/// Safe, non-shell subprocess runner with configurable timeout and output cap.
///
/// When `keep_tail_on_overflow` is `true`, verbose output from long-running package
/// operations is rolled into a bounded tail buffer instead of terminating the child
/// mid-transaction.
fn run_bounded_command(
    program: &str,
    args: &[&str],
    timeout: Duration,
    max_output: usize,
    keep_tail_on_overflow: bool,
) -> Result<CommandOutput, CommandError> {
    let io_error = |e: io::Error| CommandError::Io(format!("{program}: {e}"));
    let (mut stdout_reader, stdout_writer) = UnixStream::pair().map_err(io_error)?;
    let (mut stderr_reader, stderr_writer) = UnixStream::pair().map_err(io_error)?;
    stdout_reader.set_nonblocking(true).map_err(io_error)?;
    stderr_reader.set_nonblocking(true).map_err(io_error)?;

    let started = Instant::now();
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::from(OwnedFd::from(stdout_writer)))
        .stderr(Stdio::from(OwnedFd::from(stderr_writer)))
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                CommandError::Unavailable(program.into())
            } else {
                io_error(e)
            }
        })?;

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let outcome = loop {
        let drained = drain_stream(
            &mut stdout_reader,
            &mut stdout,
            stderr.len(),
            max_output,
            keep_tail_on_overflow,
            program,
        )
        .and_then(|_| {
            drain_stream(
                &mut stderr_reader,
                &mut stderr,
                stdout.len(),
                max_output,
                keep_tail_on_overflow,
                program,
            )
        });
        if let Err(err) = drained {
            break Err(err);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let drained = drain_stream(
                    &mut stdout_reader,
                    &mut stdout,
                    stderr.len(),
                    max_output,
                    keep_tail_on_overflow,
                    program,
                )
                .and_then(|_| {
                    drain_stream(
                        &mut stderr_reader,
                        &mut stderr,
                        stdout.len(),
                        max_output,
                        keep_tail_on_overflow,
                        program,
                    )
                });
                if let Err(err) = drained {
                    break Err(err);
                }
                let stdout = String::from_utf8_lossy(&stdout).into_owned();
                let stderr = String::from_utf8_lossy(&stderr).into_owned();
                break if status.success() {
                    Ok(CommandOutput { stdout, stderr })
                } else {
                    Err(CommandError::Failed {
                        program: program.into(),
                        code: status.code(),
                        stderr,
                    })
                };
            }
            Ok(None) => {}
            Err(err) => break Err(io_error(err)),
        }
        if started.elapsed() >= timeout {
            break Err(CommandError::Timeout(program.into()));
        }
        thread::sleep(Duration::from_millis(12).min(timeout.saturating_sub(started.elapsed())));
    };

    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    outcome
}

fn drain_stream(
    reader: &mut UnixStream,
    output: &mut Vec<u8>,
    other_len: usize,
    max_output: usize,
    keep_tail_on_overflow: bool,
    program: &str,
) -> Result<(), CommandError> {
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                if !keep_tail_on_overflow && output.len() + other_len + n > max_output {
                    return Err(CommandError::OutputLimit(program.into()));
                }
                output.extend_from_slice(&chunk[..n]);
                if keep_tail_on_overflow && output.len() > max_output {
                    let drop_count = output.len() - max_output;
                    output.drain(..drop_count);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(CommandError::Io(format!("{program}: {err}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dpkg_query_multiline_and_filters_non_installed() {
        let sample = "\
bash\t5.2.37-2+b10\t7196\tinstall ok installed\tGNU Bourne Again SHell
 Bash is an sh-compatible command language interpreter.
 .
 Extended paragraph line.
oldpkg\t1.0-1\t512\tdeinstall ok config-files\tRemoved package with leftover config
purgedpkg\t2.0\t0\tpurge ok not-installed\tShould not appear
foot\t1.21.0-1\t842\tinstall ok installed\tFast, lightweight Wayland terminal
meta-pkg\t1.0\t\tinstall ok installed\tMetapackage without size\twith tab
";
        let pkgs = parse_dpkg_query(sample);
        assert_eq!(pkgs.len(), 3);
        assert_eq!(pkgs[0].name, "bash");
        assert_eq!(pkgs[0].version, "5.2.37-2+b10");
        assert_eq!(pkgs[0].installed_size_kb, 7196);
        assert_eq!(pkgs[0].size_bytes(), 7196 * 1024);
        assert_eq!(pkgs[0].description, "GNU Bourne Again SHell");

        assert_eq!(pkgs[1].name, "foot");
        assert_eq!(pkgs[1].installed_size_kb, 842);

        assert_eq!(pkgs[2].name, "meta-pkg");
        assert_eq!(pkgs[2].installed_size_kb, 0);
        assert_eq!(pkgs[2].description, "Metapackage without size\twith tab");
    }

    #[test]
    fn parses_apt_upgradable_with_warning_and_brackets() {
        let sample = "\
WARNING: apt does not have a stable CLI interface. Use with caution in scripts.

Listing...
firefox-esr/stable-security,stable 128.8.0esr-1~deb13u1 amd64 [upgradable from: 128.7.0esr-1~deb13u1]
curl/stable-security 8.14.1-2+deb13u1 amd64 [upgradable from: 8.14.1-2]
malformed-line-without-slash 1.0 amd64
";
        let upgrades = parse_upgradable(sample);
        assert_eq!(upgrades.len(), 2);
        assert_eq!(upgrades[0].name, "curl");
        assert_eq!(upgrades[0].suite, "stable-security");
        assert_eq!(upgrades[0].new_version, "8.14.1-2+deb13u1");
        assert_eq!(upgrades[0].current_version, "8.14.1-2");
        assert_eq!(upgrades[0].arch, "amd64");

        assert_eq!(upgrades[1].name, "firefox-esr");
        assert_eq!(upgrades[1].current_version, "128.7.0esr-1~deb13u1");
    }

    #[test]
    fn parses_apt_search_and_enriches_with_installed_and_upgradable() {
        let sample = "\
vlc - multimedia player and streamer
vlc-bin - binaries from VLC - legacy helper
invalid line without separator
bad pkg name - should be ignored
";
        let mut results = parse_apt_search(sample);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].package, "vlc");
        assert_eq!(results[0].description, "multimedia player and streamer");
        assert_eq!(results[1].description, "binaries from VLC - legacy helper");

        let installed = vec![InstalledPackage {
            name: "vlc".into(),
            version: "3.0.21-1".into(),
            installed_size_kb: 4096,
            status: "install ok installed".into(),
            description: "multimedia player".into(),
        }];
        let upgradable = vec![UpgradablePackage {
            name: "vlc".into(),
            suite: "stable".into(),
            new_version: "3.0.21-2".into(),
            current_version: "3.0.21-1".into(),
            arch: "amd64".into(),
        }];
        enrich_catalog_packages(&mut results, &installed, &upgradable);
        assert!(results[0].installed);
        assert_eq!(results[0].installed_version.as_deref(), Some("3.0.21-1"));
        assert_eq!(results[0].upgradable_version.as_deref(), Some("3.0.21-2"));
        assert!(results[0].is_upgradable());
        assert_eq!(results[0].size_bytes(), Some(4096 * 1024));
        assert!(!results[1].installed);
    }

    #[test]
    fn builds_featured_catalog_with_alias_cross_reference() {
        let installed = vec![
            InstalledPackage {
                name: "firefox".into(),
                version: "136.0-1".into(),
                installed_size_kb: 245_000,
                status: "install ok installed".into(),
                description: "Mozilla Firefox".into(),
            },
            InstalledPackage {
                name: "foot".into(),
                version: "1.21.0-1".into(),
                installed_size_kb: 842,
                status: "install ok installed".into(),
                description: "Wayland terminal".into(),
            },
        ];
        let upgradable = vec![UpgradablePackage {
            name: "foot".into(),
            suite: "trixie".into(),
            new_version: "1.22.0-1".into(),
            current_version: "1.21.0-1".into(),
            arch: "amd64".into(),
        }];
        let featured = build_featured_catalog(&installed, &upgradable);
        assert!(featured.len() >= 12);

        let ff = featured
            .iter()
            .find(|p| p.display_name == "Firefox ESR")
            .unwrap();
        assert!(ff.installed);
        assert_eq!(ff.package, "firefox");
        assert_eq!(ff.installed_version.as_deref(), Some("136.0-1"));

        let foot = featured.iter().find(|p| p.package == "foot").unwrap();
        assert!(foot.installed);
        assert_eq!(foot.upgradable_version.as_deref(), Some("1.22.0-1"));

        let dev_only = filter_featured(&featured, "开发工具", "");
        assert!(dev_only.iter().all(|p| p.category == "开发工具"));
        assert!(dev_only.iter().any(|p| p.package == "foot"));
    }

    #[test]
    fn parses_deb_control_multiline_description_and_rejects_missing_package() {
        let control = "\
Package: tandem-demo
Version: 2.4.1-1
Architecture: amd64
Installed-Size: 1536
Description: TandemOS sample native desktop package
 First detail line about the app.
 .
 Second paragraph with more context.
";
        let info = parse_deb_control(control).unwrap();
        assert_eq!(info.package, "tandem-demo");
        assert_eq!(info.version, "2.4.1-1");
        assert_eq!(info.architecture, "amd64");
        assert_eq!(info.installed_size_kb, 1536);
        assert_eq!(info.installed_size_bytes(), 1536 * 1024);
        assert_eq!(info.summary, "TandemOS sample native desktop package");
        assert_eq!(
            info.long_description,
            "First detail line about the app.\n\nSecond paragraph with more context."
        );

        assert!(parse_deb_control("Version: 1.0\nArchitecture: all\n").is_err());
    }

    #[test]
    fn validates_actions_and_plans_pkexec_vs_manual_fallback() {
        assert!(validate_package_name("firefox-esr").is_ok());
        assert!(validate_package_name("libstdc++6:amd64").is_ok());
        assert!(validate_package_name("--force-yes").is_err());
        assert!(validate_package_name("vlc; rm -rf /").is_err());
        assert!(validate_package_name("").is_err());

        let full = PackageBackends {
            dpkg_query: true,
            dpkg_deb: true,
            apt_cache: true,
            apt: true,
            apt_get: true,
            flatpak: true,
            pkexec: true,
        };
        assert_eq!(full.summary_label(), "APT / dpkg / Flatpak");

        let install = PackageAction::Install("mpv".into());
        let args = evaluate_action_plan(&install, &full, true).unwrap();
        assert_eq!(args, vec!["apt-get", "-y", "install", "--", "mpv"]);
        assert_eq!(install.preview_command(), "sudo apt-get install -y mpv");

        // Non-interactive session cleanly returns manual preview
        let non_interactive = evaluate_action_plan(&install, &full, false).unwrap_err();
        assert!(non_interactive.needs_manual_run);
        assert_eq!(non_interactive.command_preview, "sudo apt-get install -y mpv");

        // Missing pkexec cleanly returns manual preview
        let no_pkexec = PackageBackends {
            pkexec: false,
            ..full
        };
        let fallback = evaluate_action_plan(&install, &no_pkexec, true).unwrap_err();
        assert!(fallback.needs_manual_run);
        assert!(fallback.summary.contains("pkexec"));

        // Local deb quoting & validation
        let deb = PackageAction::InstallLocalDeb(PathBuf::from("/tmp/my app's.deb"));
        assert_eq!(
            deb.preview_command(),
            "sudo apt-get install -y '/tmp/my app'\\''s.deb'"
        );
        let bad_ext = PackageAction::InstallLocalDeb(PathBuf::from("/tmp/archive.tar.gz"));
        assert!(bad_ext.validate().is_err());
    }

    #[test]
    fn detects_backends_discovers_debs_and_persists_history_in_tempdir() {
        let dir = tempfile::tempdir().unwrap();
        let bin_dir = dir.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();

        for tool in ["dpkg-query", "apt", "apt-cache", "flatpak"] {
            let p = bin_dir.join(tool);
            fs::write(&p, "#!/bin/sh\n").unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
        }
        // Non-executable file should NOT be detected
        let non_exec = bin_dir.join("pkexec");
        fs::write(&non_exec, "not executable").unwrap();
        let mut perms = fs::metadata(&non_exec).unwrap().permissions();
        perms.set_mode(0o644);
        fs::set_permissions(&non_exec, perms).unwrap();

        let detected = detect_backends_in_paths(&[bin_dir]);
        assert!(detected.dpkg_query);
        assert!(detected.apt);
        assert!(detected.apt_cache);
        assert!(detected.flatpak);
        assert!(detected.has_apt_stack());
        assert!(!PackageBackends::default().has_apt_stack());
        assert_eq!(PackageBackends::default().summary_label(), "未检测到包管理器");
        assert!(!detected.pkexec);
        assert!(!detected.apt_get);

        // Local .deb discovery
        let dl_dir = dir.path().join("Downloads");
        fs::create_dir_all(&dl_dir).unwrap();
        let deb_a = dl_dir.join("alpha_1.0_amd64.deb");
        let deb_b = dl_dir.join("beta_2.0_all.DEB");
        let ignored = dl_dir.join("readme.txt");
        fs::write(&deb_a, "deb").unwrap();
        fs::write(&deb_b, "deb").unwrap();
        fs::write(&ignored, "txt").unwrap();
        let found = discover_local_deb_files(&[dl_dir], 10);
        assert_eq!(found.len(), 2);
        assert!(found.contains(&deb_a));
        assert!(found.contains(&deb_b));

        // History persistence & deduplication
        let state_path = dir.path().join("state/software-history.json");
        let mut hist = SoftwareHistory::default();
        hist.record_search("firefox");
        hist.record_search("gimp");
        hist.record_search("FIREFOX");
        hist.record_deb_path(deb_a.clone());
        hist.record_deb_path(deb_b.clone());
        hist.record_deb_path(deb_a.clone());
        hist.touch_refresh();
        hist.save(&state_path).unwrap();

        let loaded = SoftwareHistory::load(&state_path);
        assert_eq!(loaded.recent_searches, vec!["FIREFOX", "gimp"]);
        assert_eq!(loaded.recent_deb_paths, vec![deb_a, deb_b]);
        assert!(loaded.last_refresh_epoch_secs.is_some());
    }

    #[test]
    fn filters_and_sorts_installed_packages_by_size() {
        let installed = vec![
            InstalledPackage {
                name: "alpha".into(),
                version: "1.0".into(),
                installed_size_kb: 200,
                status: "install ok installed".into(),
                description: "small tool".into(),
            },
            InstalledPackage {
                name: "beta".into(),
                version: "2.0".into(),
                installed_size_kb: 8000,
                status: "install ok installed".into(),
                description: "heavy suite".into(),
            },
            InstalledPackage {
                name: "gamma".into(),
                version: "3.0".into(),
                installed_size_kb: 1500,
                status: "install ok installed".into(),
                description: "medium tool".into(),
            },
        ];
        let by_size = filter_installed(&installed, "", true, 2);
        assert_eq!(by_size.len(), 2);
        assert_eq!(by_size[0].name, "beta");
        assert_eq!(by_size[1].name, "gamma");

        let by_query = filter_installed(&installed, "tool", false, 10);
        assert_eq!(by_query.len(), 2);
        assert_eq!(by_query[0].name, "alpha");
        assert_eq!(by_query[1].name, "gamma");
    }
}
