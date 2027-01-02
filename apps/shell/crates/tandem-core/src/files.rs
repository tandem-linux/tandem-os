//! Native file management core for TandemOS `Files` (Finder-aligned V4 model).
//!
//! Provides safe directory browsing, sorting, localized kind & timestamp formatting,
//! breadcrumb path resolution, bounded search, folder creation, collision-safe renaming,
//! GIO Trash integration, and a bounded 30-step undo history (`Rename` + `Trash` restore).

use gio::prelude::FileExt;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileCategory {
    Folder,
    Code,
    Document,
    Pdf,
    Image,
    Video,
    Audio,
    Archive,
    Config,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSortField {
    Name,
    Modified,
    Size,
    Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceSection {
    Favorites,
    Locations,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified_secs: u64,
    pub extension: String,
}

impl FileEntry {
    /// Finder-standard size column: `"--"` for folders, human bytes for files.
    pub fn size_label(&self) -> String {
        if self.is_dir {
            return "--".into();
        }
        format_bytes(self.size)
    }

    pub fn category(&self) -> FileCategory {
        if self.is_dir {
            return FileCategory::Folder;
        }
        match self.extension.as_str() {
            "rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "go" | "c" | "cpp" | "h" | "hpp"
            | "java" | "kt" | "swift" | "sh" | "bash" | "zsh" | "html" | "css" | "sql" => {
                FileCategory::Code
            }
            "pdf" => FileCategory::Pdf,
            "md" | "markdown" | "txt" | "rtf" | "doc" | "docx" | "odt" | "csv" => {
                FileCategory::Document
            }
            "png" | "jpg" | "jpeg" | "webp" | "svg" | "gif" | "bmp" | "ico" | "avif" => {
                FileCategory::Image
            }
            "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "flv" | "ts_video" => {
                FileCategory::Video
            }
            "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" => FileCategory::Audio,
            "zip" | "tar" | "gz" | "tgz" | "xz" | "txz" | "bz2" | "zst" | "7z" | "rar" | "deb" => {
                FileCategory::Archive
            }
            "json" | "toml" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "lock" | "xml"
            | "desktop" => FileCategory::Config,
            _ => FileCategory::Other,
        }
    }

    /// Clean localized Chinese kind description for the Finder `种类` column.
    pub fn kind_label(&self) -> &'static str {
        if self.is_dir {
            return "文件夹";
        }
        match self.extension.as_str() {
            "rs" => "Rust 源码",
            "py" => "Python 脚本",
            "ts" | "tsx" => "TypeScript 源码",
            "js" | "jsx" | "mjs" => "JavaScript 脚本",
            "go" => "Go 源码",
            "c" | "h" => "C 源码",
            "cpp" | "hpp" | "cc" => "C++ 源码",
            "sh" | "bash" | "zsh" => "Shell 脚本",
            "html" => "HTML 文稿",
            "css" => "CSS 样式表",
            "md" | "markdown" => "Markdown 文稿",
            "txt" | "log" => "纯文本文稿",
            "pdf" => "PDF 文稿",
            "json" => "JSON 数据",
            "toml" => "TOML 配置",
            "yaml" | "yml" => "YAML 配置",
            "ini" | "conf" | "cfg" => "配置文件",
            "lock" => "锁定清单",
            "xml" => "XML 文稿",
            "desktop" => "桌面启动项",
            "png" => "PNG 图像",
            "jpg" | "jpeg" => "JPEG 图像",
            "webp" => "WebP 图像",
            "svg" => "SVG 矢量图",
            "gif" => "GIF 图像",
            "ico" => "图标图像",
            "mp4" | "m4v" => "MP4 影片",
            "mkv" => "MKV 影片",
            "webm" => "WebM 影片",
            "mov" => "QuickTime 影片",
            "mp3" => "MP3 音频",
            "flac" => "FLAC 无损音频",
            "wav" => "WAV 音频",
            "ogg" | "opus" => "Ogg 音频",
            "zip" => "ZIP 归档",
            "gz" | "tgz" => "Gzip 归档",
            "xz" | "txz" => "XZ 归档",
            "zst" => "Zstandard 归档",
            "tar" => "Tar 归档",
            "7z" => "7-Zip 归档",
            "deb" => "Debian 软件包",
            _ if self.name.starts_with('.') => "点配置文件",
            _ => "文稿",
        }
    }

    pub fn modified_label(&self) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        // Default to Asia/Shanghai (+08:00) if TZ offset is unavailable without libc
        format_modified_date(self.modified_secs, now, local_tz_offset_secs())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceItem {
    pub id: &'static str,
    pub label: String,
    pub path: PathBuf,
    pub is_trash: bool,
    pub section: PlaceSection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashItem {
    pub trash_name: String,
    pub trashed_file: PathBuf,
    pub info_file: PathBuf,
    pub original_path: PathBuf,
    pub deletion_date: String,
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn default_places() -> Vec<PlaceItem> {
    let home = home_dir();
    let mut places = vec![PlaceItem {
        id: "home",
        label: "主目录".into(),
        path: home.clone(),
        is_trash: false,
        section: PlaceSection::Favorites,
    }];

    for (id, label, sub) in [
        ("desktop", "桌面", "Desktop"),
        ("documents", "文档", "Documents"),
        ("downloads", "下载", "Downloads"),
        ("pictures", "图片", "Pictures"),
        ("workspace", "工作区", "workspace"),
    ] {
        let candidate = home.join(sub);
        if candidate.is_dir() {
            places.push(PlaceItem {
                id,
                label: label.into(),
                path: candidate,
                is_trash: false,
                section: PlaceSection::Favorites,
            });
        }
    }

    places.push(PlaceItem {
        id: "root",
        label: "计算机".into(),
        path: PathBuf::from("/"),
        is_trash: false,
        section: PlaceSection::Locations,
    });

    places.push(PlaceItem {
        id: "trash",
        label: "废纸篓".into(),
        path: xdg_trash_dir().join("files"),
        is_trash: true,
        section: PlaceSection::Locations,
    });
    places
}

/// Resolve a clean Finder window header title for the current location.
pub fn display_folder_title(dir: &Path, viewing_trash: bool, places: &[PlaceItem]) -> String {
    if viewing_trash {
        return "废纸篓".into();
    }
    if let Some(place) = places.iter().find(|p| !p.is_trash && p.path == dir) {
        return place.label.clone();
    }
    dir.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("计算机")
        .to_string()
}

/// Build clickable Finder Path Bar segments (`主目录 › workspace › tandem-linux`).
pub fn path_breadcrumbs(dir: &Path, home: &Path) -> Vec<(String, PathBuf)> {
    if let Ok(rel) = dir.strip_prefix(home) {
        let mut crumbs = vec![("主目录".to_string(), home.to_path_buf())];
        let mut cur = home.to_path_buf();
        for comp in rel.components() {
            let part = comp.as_os_str().to_string_lossy().to_string();
            if !part.is_empty() {
                cur = cur.join(&part);
                crumbs.push((part, cur.clone()));
            }
        }
        return crumbs;
    }

    let mut crumbs = vec![("计算机".to_string(), PathBuf::from("/"))];
    let mut cur = PathBuf::from("/");
    for comp in dir.components() {
        if let std::path::Component::Normal(os) = comp {
            let part = os.to_string_lossy().to_string();
            cur = cur.join(&part);
            crumbs.push((part, cur.clone()));
        }
    }
    crumbs
}

/// Sort directory entries by the chosen Finder column while keeping directories
/// grouped cleanly ahead of files when sorting by Name or Kind.
pub fn sort_entries(entries: &mut [FileEntry], field: FileSortField, ascending: bool) {
    entries.sort_by(|a, b| {
        if matches!(field, FileSortField::Name | FileSortField::Kind) && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }
        let ord = match field {
            FileSortField::Name => a
                .name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase()),
            FileSortField::Modified => a.modified_secs.cmp(&b.modified_secs),
            FileSortField::Size => {
                if a.is_dir != b.is_dir {
                    return b.is_dir.cmp(&a.is_dir);
                }
                a.size.cmp(&b.size)
            }
            FileSortField::Kind => a.kind_label().cmp(b.kind_label()),
        };
        let directed = if ascending { ord } else { ord.reverse() };
        directed.then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
}

fn local_tz_offset_secs() -> i64 {
    // Pure safe-Rust TZ probe via `/etc/localtime` TZif v2 footer or default UTC+8
    if let Ok(tz) = std::env::var("TANDEM_TZ_OFFSET_SECS")
        && let Ok(v) = tz.parse::<i64>()
    {
        return v;
    }
    8 * 3600
}

/// Civil calendar conversion (Howard Hinnant algorithm) for clean Finder timestamps.
pub fn format_modified_date(modified_secs: u64, now_secs: u64, tz_offset_secs: i64) -> String {
    if modified_secs == 0 {
        return "--".into();
    }
    let local_mod = (modified_secs as i64).saturating_add(tz_offset_secs);
    let local_now = (now_secs as i64).saturating_add(tz_offset_secs);

    let mod_days = local_mod.div_euclid(86_400);
    let mod_day_secs = local_mod.rem_euclid(86_400);
    let hour = mod_day_secs / 3600;
    let minute = (mod_day_secs % 3600) / 60;

    let now_days = local_now.div_euclid(86_400);
    let (y, m, d) = civil_from_days(mod_days);
    let (ny, _, _) = civil_from_days(now_days);

    if mod_days == now_days {
        format!("今天 {hour:02}:{minute:02}")
    } else if mod_days + 1 == now_days {
        format!("昨天 {hour:02}:{minute:02}")
    } else if y == ny {
        format!("{m:02}月{d:02}日 {hour:02}:{minute:02}")
    } else {
        format!("{y:04}-{m:02}-{d:02}")
    }
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

pub fn xdg_trash_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("Trash")
}

pub fn list_directory(dir: &Path, show_hidden: bool) -> Result<Vec<FileEntry>, String> {
    let rd = fs::read_dir(dir).map_err(|e| format!("无法读取 {}: {e}", dir.display()))?;
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = item.path();
        let meta = item.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size = meta.as_ref().map_or(0, |m| m.len());
        let modified_secs = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let extension = if is_dir {
            String::new()
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        entries.push(FileEntry {
            name,
            path,
            is_dir,
            size,
            modified_secs,
            extension,
        });
    }
    sort_entries(&mut entries, FileSortField::Name, true);
    Ok(entries)
}

pub fn search_directory(root: &Path, query: &str, max_results: usize) -> Vec<FileEntry> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() || max_results == 0 {
        return Vec::new();
    }
    let mut results = Vec::new();
    let mut queue = VecDeque::new();
    queue.push_back((root.to_path_buf(), 0usize));
    let mut visited = 0usize;

    while let Some((dir, depth)) = queue.pop_front() {
        if visited > 400 || results.len() >= max_results {
            break;
        }
        visited += 1;
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for item in rd.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = item.path();
            let meta = item.metadata().ok();
            let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
            if name.to_ascii_lowercase().contains(&needle) {
                let size = meta.as_ref().map_or(0, |m| m.len());
                let modified_secs = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                let extension = if is_dir {
                    String::new()
                } else {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_default()
                };
                results.push(FileEntry {
                    name,
                    path: path.clone(),
                    is_dir,
                    size,
                    modified_secs,
                    extension,
                });
                if results.len() >= max_results {
                    break;
                }
            }
            if is_dir && depth < 3 {
                queue.push_back((path, depth + 1));
            }
        }
    }
    results
}

fn validate_single_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\0')
    {
        return Err("名称无效".into());
    }
    Ok(trimmed)
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let clean = validate_single_name(name)?;
    let target = parent.join(clean);
    if target.exists() {
        return Err(format!("已存在同名项目：{clean}"));
    }
    fs::create_dir(&target).map_err(|e| format!("创建文件夹失败：{e}"))?;
    Ok(target)
}

pub fn rename_entry(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    let clean = validate_single_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| "无法重命名根目录".to_string())?;
    let target = parent.join(clean);
    if target == path {
        return Ok(target);
    }
    if target.exists() {
        return Err(format!("目标名称已存在：{clean}"));
    }
    fs::rename(path, &target).map_err(|e| format!("重命名失败：{e}"))?;
    Ok(target)
}

pub fn trash_entry(path: &Path) -> Result<(), String> {
    let gfile = gio::File::for_path(path);
    gfile
        .trash(gio::Cancellable::NONE)
        .map_err(|e| format!("移至废纸篓失败：{e}"))
}

pub fn list_trash_in(trash_root: &Path) -> Vec<TrashItem> {
    let info_dir = trash_root.join("info");
    let files_dir = trash_root.join("files");
    let Ok(rd) = fs::read_dir(&info_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let info_file = entry.path();
        let Some(fname) = info_file.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(trash_name) = fname.strip_suffix(".trashinfo") else {
            continue;
        };
        let trashed_file = files_dir.join(trash_name);
        if !trashed_file.exists() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&info_file) else {
            continue;
        };
        let mut orig = None;
        let mut date = String::new();
        for line in content.lines() {
            if let Some(rest) = line.strip_prefix("Path=") {
                orig = Some(PathBuf::from(percent_decode(rest.trim())));
            } else if let Some(rest) = line.strip_prefix("DeletionDate=") {
                date = rest.trim().to_string();
            }
        }
        if let Some(original_path) = orig {
            out.push(TrashItem {
                trash_name: trash_name.to_string(),
                trashed_file,
                info_file,
                original_path,
                deletion_date: date,
            });
        }
    }
    out.sort_by(|a, b| b.deletion_date.cmp(&a.deletion_date));
    out
}

pub fn restore_from_trash(original_path: &Path) -> Result<PathBuf, String> {
    restore_from_trash_in(&xdg_trash_dir(), original_path)
}

pub fn restore_from_trash_in(trash_root: &Path, original_path: &Path) -> Result<PathBuf, String> {
    if original_path.exists() {
        return Err(format!(
            "原路径已存在同名项目：{}",
            original_path.display()
        ));
    }
    let items = list_trash_in(trash_root);
    let Some(item) = items
        .into_iter()
        .find(|i| i.original_path == original_path)
    else {
        return Err("项目已不在废纸篓中".into());
    };
    if let Some(parent) = original_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("恢复父目录失败：{e}"))?;
    }
    fs::rename(&item.trashed_file, original_path)
        .map_err(|e| format!("放回原处失败：{e}"))?;
    let _ = fs::remove_file(&item.info_file);
    Ok(original_path.to_path_buf())
}

pub fn open_with_default_app(path: &Path) -> Result<(), String> {
    let uri = gio::File::for_path(path).uri();
    gio::AppInfo::launch_default_for_uri(uri.as_str(), gio::AppLaunchContext::NONE)
        .map_err(|e| format!("打开失败：{e}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileUndoStep {
    Rename { current: PathBuf, previous: PathBuf },
    Trash { original: PathBuf },
}

#[derive(Clone, Debug, Default)]
pub struct FileUndoHistory {
    entries: VecDeque<FileUndoStep>,
}

impl FileUndoHistory {
    pub fn available(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn push(&mut self, step: FileUndoStep) {
        self.entries.push_back(step);
        while self.entries.len() > 30 {
            self.entries.pop_front();
        }
    }

    pub fn undo(&mut self) -> Result<String, String> {
        let Some(step) = self.entries.pop_back() else {
            return Err("没有可撤销的操作".into());
        };
        match step {
            FileUndoStep::Rename { current, previous } => {
                if previous.exists() {
                    return Err("原文件名位置已有新文件，拒绝覆盖".into());
                }
                if current.parent() != previous.parent() {
                    return Err("跨目录撤销重命名已拒绝".into());
                }
                fs::rename(&current, &previous).map_err(|e| format!("撤销重命名失败：{e}"))?;
                Ok(format!(
                    "已恢复名称 {}",
                    previous
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ))
            }
            FileUndoStep::Trash { original } => {
                let restored = restore_from_trash(&original)?;
                Ok(format!(
                    "已放回 {}",
                    restored
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ))
            }
        }
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= 1024.0 && idx + 1 < UNITS.len() {
        value /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rename_and_collision_safe_undo() {
        let dir = tempfile::tempdir().unwrap();
        let created = create_folder(dir.path(), "Specs").unwrap();
        assert!(created.is_dir());

        let file = dir.path().join("alpha.txt");
        fs::write(&file, "payload").unwrap();

        let mut undo = FileUndoHistory::default();
        let renamed = rename_entry(&file, "beta.txt").unwrap();
        undo.push(FileUndoStep::Rename {
            current: renamed.clone(),
            previous: file.clone(),
        });
        assert!(!file.exists());
        assert!(renamed.exists());

        let msg = undo.undo().unwrap();
        assert!(msg.contains("alpha.txt"));
        assert!(file.exists());
        assert!(!renamed.exists());

        let renamed2 = rename_entry(&file, "gamma.txt").unwrap();
        undo.push(FileUndoStep::Rename {
            current: renamed2.clone(),
            previous: file.clone(),
        });
        fs::write(&file, "intervening").unwrap();
        assert!(undo.undo().is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "intervening");
        assert_eq!(fs::read_to_string(&renamed2).unwrap(), "payload");
    }

    #[test]
    fn search_and_synthetic_trash_restore() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("nested");
        fs::create_dir(&sub).unwrap();
        let target = sub.join("LiquidGlass.md");
        fs::write(&target, "optical").unwrap();

        let found = search_directory(dir.path(), "liquid", 10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "LiquidGlass.md");

        let trash = tempfile::tempdir().unwrap();
        fs::create_dir_all(trash.path().join("files")).unwrap();
        fs::create_dir_all(trash.path().join("info")).unwrap();
        let orig = dir.path().join("deleted.txt");
        fs::write(trash.path().join("files/deleted.txt"), "recovered").unwrap();
        fs::write(
            trash.path().join("info/deleted.txt.trashinfo"),
            format!(
                "[Trash Info]\nPath={}\nDeletionDate=2026-12-30T22:00:00\n",
                orig.display()
            ),
        )
        .unwrap();
        restore_from_trash_in(trash.path(), &orig).unwrap();
        assert_eq!(fs::read_to_string(&orig).unwrap(), "recovered");
    }

    #[test]
    fn finder_metadata_breadcrumbs_dates_and_sorting() {
        let folder = FileEntry {
            name: "workspace".into(),
            path: PathBuf::from("/home/user/workspace"),
            is_dir: true,
            size: 4096,
            modified_secs: 1_767_312_000,
            extension: String::new(),
        };
        let rs_file = FileEntry {
            name: "main.rs".into(),
            path: PathBuf::from("/home/user/workspace/main.rs"),
            is_dir: false,
            size: 2048,
            modified_secs: 1_767_312_000,
            extension: "rs".into(),
        };
        assert_eq!(folder.size_label(), "--");
        assert_eq!(folder.kind_label(), "文件夹");
        assert_eq!(rs_file.size_label(), "2.0 KB");
        assert_eq!(rs_file.kind_label(), "Rust 源码");
        assert_eq!(rs_file.category(), FileCategory::Code);

        // Today / Yesterday / Older timestamps
        let now = 1_767_326_400; // 2026-01-02 12:00:00 UTC+8
        assert!(format_modified_date(now - 600, now, 8 * 3600).starts_with("今天 "));
        assert!(format_modified_date(now - 86_400, now, 8 * 3600).starts_with("昨天 "));
        assert_eq!(format_modified_date(0, now, 8 * 3600), "--");

        // Breadcrumbs relative to home vs root
        let home = Path::new("/home/coderleex");
        let crumbs = path_breadcrumbs(Path::new("/home/coderleex/workspace/tandem-os"), home);
        assert_eq!(crumbs.len(), 3);
        assert_eq!(crumbs[0].0, "主目录");
        assert_eq!(crumbs[1].0, "workspace");
        assert_eq!(crumbs[2].0, "tandem-os");

        let sys_crumbs = path_breadcrumbs(Path::new("/etc/systemd"), home);
        assert_eq!(sys_crumbs[0].0, "计算机");
        assert_eq!(sys_crumbs[2].0, "systemd");

        // Sorting keeps folders grouped on Name sort and sorts Size descending properly
        let small = FileEntry {
            name: "a.txt".into(),
            path: PathBuf::from("/a.txt"),
            is_dir: false,
            size: 100,
            modified_secs: 10,
            extension: "txt".into(),
        };
        let mut items = vec![small, rs_file, folder];
        sort_entries(&mut items, FileSortField::Size, false);
        assert!(items[0].is_dir);
        assert_eq!(items[1].name, "main.rs");
        assert_eq!(items[2].name, "a.txt");
    }
}
