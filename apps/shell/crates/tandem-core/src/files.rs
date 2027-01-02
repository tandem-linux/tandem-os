//! De-Appled native file management core for TandemOS `Files`.
//!
//! Provides safe directory browsing, bounded search, folder creation,
//! collision-safe renaming, GIO Trash integration, and a bounded 30-step
//! undo history (`Rename` + `Trash` restore) without overwriting colliding paths.

use gio::prelude::FileExt;
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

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
    pub fn size_label(&self) -> String {
        if self.is_dir {
            return "Folder".into();
        }
        format_bytes(self.size)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceItem {
    pub id: &'static str,
    pub label: String,
    pub path: PathBuf,
    pub is_trash: bool,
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
            });
        }
    }

    places.push(PlaceItem {
        id: "trash",
        label: "废纸篓".into(),
        path: xdg_trash_dir().join("files"),
        is_trash: true,
    });
    places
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
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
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
        return Err(format!("已存在同名项目: {clean}"));
    }
    fs::create_dir(&target).map_err(|e| format!("创建文件夹失败: {e}"))?;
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
        return Err(format!("目标名称已存在，已拒绝覆盖: {clean}"));
    }
    fs::rename(path, &target).map_err(|e| format!("重命名失败: {e}"))?;
    Ok(target)
}

pub fn trash_entry(path: &Path) -> Result<(), String> {
    let gfile = gio::File::for_path(path);
    gfile
        .trash(gio::Cancellable::NONE)
        .map_err(|e| format!("移到废纸篓失败: {e}"))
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
            "原路径已存在同名文件，无法撤销覆盖: {}",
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
        fs::create_dir_all(parent).map_err(|e| format!("恢复父目录失败: {e}"))?;
    }
    fs::rename(&item.trashed_file, original_path)
        .map_err(|e| format!("从废纸篓恢复失败: {e}"))?;
    let _ = fs::remove_file(&item.info_file);
    Ok(original_path.to_path_buf())
}

pub fn open_with_default_app(path: &Path) -> Result<(), String> {
    let uri = gio::File::for_path(path).uri();
    gio::AppInfo::launch_default_for_uri(uri.as_str(), gio::AppLaunchContext::NONE)
        .map_err(|e| format!("打开文件失败: {e}"))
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

    pub fn label(&self) -> &'static str {
        match self.entries.back() {
            Some(FileUndoStep::Rename { .. }) => "撤销重命名",
            Some(FileUndoStep::Trash { .. }) => "撤销移到废纸篓",
            None => "无可撤销操作",
        }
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
                fs::rename(&current, &previous).map_err(|e| format!("撤销重命名失败: {e}"))?;
                Ok(format!(
                    "已恢复名称: {}",
                    previous
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                ))
            }
            FileUndoStep::Trash { original } => {
                let restored = restore_from_trash(&original)?;
                Ok(format!(
                    "已从废纸篓恢复: {}",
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

        // Undo succeeds cleanly
        let msg = undo.undo().unwrap();
        assert!(msg.contains("alpha.txt"));
        assert!(file.exists());
        assert!(!renamed.exists());

        // Collision protection: never overwrite an intervening file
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

        // Synthetic XDG trash restore test
        let trash = tempfile::tempdir().unwrap();
        fs::create_dir_all(trash.path().join("files")).unwrap();
        fs::create_dir_all(trash.path().join("info")).unwrap();
        let orig = dir.path().join("deleted.txt");
        fs::write(trash.path().join("files/deleted.txt"), "recovered").unwrap();
        fs::write(
            trash.path().join("info/deleted.txt.trashinfo"),
            format!("[Trash Info]\nPath={}\nDeletionDate=2026-12-30T22:00:00\n", orig.display()),
        )
        .unwrap();
        restore_from_trash_in(trash.path(), &orig).unwrap();
        assert_eq!(fs::read_to_string(&orig).unwrap(), "recovered");
    }
}
