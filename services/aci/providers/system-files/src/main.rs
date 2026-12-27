//! On-demand ACI provider for atomic file search, read, write, non-clobbering move, and XDG Trash deletion.
use aci_sdk::{Invocation, Manifest, Provider, public_error};
use anyhow::{Result, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, ErrorKind, Write},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

fn manifest() -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "org.tandem.Files",
        "name": "文件管理",
        "description": "Search, read, write, move and trash files.",
        "entities": [
            {
                "id": "FileSearchResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "count": {"type": "integer", "title": "匹配数量", "minimum": 0},
                        "first_path": {"type": "string", "title": "首个匹配路径"},
                        "files": {
                            "type": "array",
                            "items": {"type": "string"}
                        }
                    },
                    "required": ["count", "first_path", "files"],
                    "additionalProperties": false
                }
            },
            {
                "id": "FileContent",
                "schema": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "title": "文件路径"},
                        "text": {"type": "string", "title": "文本内容"},
                        "bytes": {"type": "integer", "title": "字节数", "minimum": 0}
                    },
                    "required": ["path", "text", "bytes"],
                    "additionalProperties": false
                }
            },
            {
                "id": "WriteResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "title": "文件路径"},
                        "bytes": {"type": "integer", "title": "写入字节数", "minimum": 0}
                    },
                    "required": ["path", "bytes"],
                    "additionalProperties": false
                }
            },
            {
                "id": "MoveResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "source": {"type": "string", "title": "原路径"},
                        "destination": {"type": "string", "title": "目标路径"}
                    },
                    "required": ["source", "destination"],
                    "additionalProperties": false
                }
            },
            {
                "id": "TrashResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "title": "原路径"},
                        "trashed": {"type": "boolean", "title": "已移至回收站"},
                        "trash_path": {"type": "string", "title": "回收站路径"}
                    },
                    "required": ["path", "trashed", "trash_path"],
                    "additionalProperties": false
                }
            }
        ],
        "actions": [
            {
                "id": "search_files",
                "name": "查找文件",
                "description": "在指定目录中递归查找文件名包含关键词的普通文件，返回文件列表与首个匹配路径。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "folder": {"type": "string", "title": "搜索目录", "default": "~/Downloads"},
                        "query": {"type": "string", "title": "文件名关键词", "default": ""}
                    },
                    "required": ["folder", "query"],
                    "additionalProperties": false
                },
                "output": {"$ref": "FileSearchResult"}
            },
            {
                "id": "read_text",
                "name": "读取文本文件",
                "description": "读取指定普通文本文件（上限 16 MiB）的内容与字节数。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "title": "文件路径"}
                    },
                    "required": ["path"],
                    "additionalProperties": false
                },
                "output": {"$ref": "FileContent"}
            },
            {
                "id": "write_text",
                "name": "写入文本文件",
                "description": "以原子方式将文本内容写入指定文件路径（权限 0600，不跟随目标符号链接）。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "title": "文件路径"},
                        "text": {"type": "string", "title": "文本内容", "default": ""}
                    },
                    "required": ["path", "text"],
                    "additionalProperties": false
                },
                "output": {"$ref": "WriteResult"}
            },
            {
                "id": "move_file",
                "name": "移动或重命名文件",
                "description": "使用不覆盖的原子重命名将普通文件移动到目标路径或目标目录；若目标已存在则拒绝覆盖。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "source": {"type": "string", "title": "原文件路径"},
                        "destination": {"type": "string", "title": "目标路径或目录"}
                    },
                    "required": ["source", "destination"],
                    "additionalProperties": false
                },
                "output": {"$ref": "MoveResult"}
            },
            {
                "id": "trash_file",
                "name": "移到回收站",
                "description": "按 XDG 回收站规范将普通文件移至用户回收站并写入恢复元数据，绝不直接永久删除。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string", "title": "文件路径"}
                    },
                    "required": ["path"],
                    "additionalProperties": false
                },
                "output": {"$ref": "TrashResult"}
            }
        ]
    }))?;
    manifest.validate()?;
    Ok(manifest)
}

fn home_dir() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}

fn file_error(err: io::Error) -> anyhow::Error {
    match err.kind() {
        ErrorKind::NotFound => public_error("File or folder not found. Check the path."),
        ErrorKind::NotADirectory => {
            public_error("A path component is not a directory. Check the parent folder.")
        }
        ErrorKind::PermissionDenied => {
            public_error("Permission denied. Check access to the file and its parent folder.")
        }
        ErrorKind::StorageFull => {
            public_error("The filesystem is full. Free up space before continuing.")
        }
        _ => err.into(),
    }
}

fn expand_path(raw: &str) -> Result<PathBuf> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty(),
        public_error("Provide a nonempty path.")
    );
    let path = match trimmed.strip_prefix("~/") {
        Some(rest) => home_dir().join(rest),
        None if trimmed == "~" => home_dir(),
        _ => PathBuf::from(trimmed),
    };
    ensure!(
        !path.components().any(|c| matches!(c, Component::ParentDir)),
        public_error("Use a path without '..' components.")
    );
    Ok(path)
}

fn xdg_trash_dir() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("Trash")
}

fn resolve_regular_file(path: &Path) -> Result<PathBuf> {
    let meta = path.symlink_metadata().map_err(file_error)?;
    ensure!(
        meta.file_type().is_file(),
        public_error("Select a regular file. Directories and symbolic links are unsupported.")
    );
    path.canonicalize().map_err(file_error)
}

fn atomic_move_no_clobber(src: &Path, dst: &Path) -> io::Result<()> {
    if !src.symlink_metadata()?.file_type().is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    renameat_with(CWD, src, CWD, dst, RenameFlags::NOREPLACE).map_err(io::Error::from)
}

fn url_encode_path(path: &Path) -> String {
    let mut out = String::new();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/._-~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn search_files(folder: &str, query: &str) -> Result<Value> {
    let root = expand_path(folder)?;
    ensure!(
        root.is_dir(),
        public_error("Choose an existing, accessible folder to search.")
    );
    let q = query.trim().to_lowercase();
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(root)
        .max_depth(12)
        .sort_by_file_name()
    {
        let Ok(entry) = entry else {
            continue;
        };
        if entry.file_type().is_file() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if q.is_empty() || name.contains(&q) {
                files.push(entry.path().to_string_lossy().into_owned());
                if files.len() >= 4096 {
                    break;
                }
            }
        }
    }
    let first_path = files.first().cloned().unwrap_or_default();
    Ok(json!({
        "count": files.len(),
        "first_path": first_path,
        "files": files
    }))
}

fn read_text(raw_path: &str) -> Result<Value> {
    let path = resolve_regular_file(&expand_path(raw_path)?)?;
    let len = path.metadata().map_err(file_error)?.len();
    ensure!(
        len <= 16 * 1024 * 1024,
        public_error("The file exceeds 16 MiB. Select a smaller text file.")
    );
    let text = fs::read_to_string(&path).map_err(|err| match err.kind() {
        ErrorKind::InvalidData => public_error("Invalid UTF-8. Select a UTF-8 text file."),
        _ => file_error(err),
    })?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "text": text,
        "bytes": len
    }))
}

fn write_text(raw_path: &str, text: &str) -> Result<Value> {
    let dst = expand_path(raw_path)?;
    if let Ok(meta) = dst.symlink_metadata() {
        ensure!(
            meta.file_type().is_file(),
            public_error("The destination is not a regular file. Choose a different file path.")
        );
    }
    let parent = dst
        .parent()
        .ok_or_else(|| public_error("Provide a destination file path with a parent directory."))?;
    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(file_error)?;
    }
    let parent_dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let tmp = tempfile::Builder::new()
        .prefix(".aci-write-")
        .tempfile_in(parent_dir)
        .map_err(file_error)?;
    tmp.as_file()
        .write_all(text.as_bytes())
        .map_err(file_error)?;
    tmp.as_file().sync_all().map_err(file_error)?;
    let bytes = text.len() as u64;
    tmp.persist(&dst).map_err(|e| file_error(e.error))?;
    Ok(json!({
        "path": dst.canonicalize().unwrap_or(dst).to_string_lossy(),
        "bytes": bytes
    }))
}

fn move_file(raw_src: &str, raw_dst: &str) -> Result<Value> {
    let src = resolve_regular_file(&expand_path(raw_src)?)?;
    let dst_input = expand_path(raw_dst)?;
    let dst = if dst_input.is_dir() {
        let name = src
            .file_name()
            .ok_or_else(|| public_error("Provide a source path with a file name."))?;
        dst_input.canonicalize().map_err(file_error)?.join(name)
    } else {
        let parent = dst_input.parent().ok_or_else(|| {
            public_error("Provide a destination file path with a parent directory.")
        })?;
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(file_error)?;
        }
        let name = dst_input
            .file_name()
            .ok_or_else(|| public_error("Provide a destination path with a file name."))?;
        let canonical_parent = if parent.as_os_str().is_empty() {
            env::current_dir()?
        } else {
            parent.canonicalize().map_err(file_error)?
        };
        canonical_parent.join(name)
    };
    atomic_move_no_clobber(&src, &dst).map_err(|err| match err.kind() {
        ErrorKind::AlreadyExists => public_error(json!({
            "reason": "DestinationExists",
            "message": "The destination already exists.",
            "suggestion": "Choose a different file name or destination folder."
        })),
        ErrorKind::CrossesDevices => public_error("Moving across filesystems is unsupported. Choose a destination on the same filesystem."),
        _ => file_error(err),
    })?;
    Ok(json!({
        "source": src.to_string_lossy(),
        "destination": dst.to_string_lossy()
    }))
}

fn trash_file_in(raw_path: &str, trash_base: &Path) -> Result<Value> {
    let src = resolve_regular_file(&expand_path(raw_path)?)?;
    let files_dir = trash_base.join("files");
    let info_dir = trash_base.join("info");
    fs::create_dir_all(&files_dir).map_err(file_error)?;
    fs::create_dir_all(&info_dir).map_err(file_error)?;

    let name = uuid::Uuid::new_v4().to_string();
    let dst = files_dir.join(&name);
    let info_path = info_dir.join(format!("{name}.trashinfo"));
    let mut info_file = fs::OpenOptions::new()
        .mode(0o600)
        .write(true)
        .create_new(true)
        .open(&info_path)
        .map_err(file_error)?;
    let metadata = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        url_encode_path(&src),
        jiff::Zoned::now().strftime("%Y-%m-%dT%H:%M:%S")
    );
    if let Err(err) = info_file
        .write_all(metadata.as_bytes())
        .and_then(|_| info_file.sync_all())
        .and_then(|_| atomic_move_no_clobber(&src, &dst))
    {
        let _ = fs::remove_file(&info_path);
        return Err(match err.kind() {
            ErrorKind::CrossesDevices => public_error(
                "The trash folder is on another filesystem. Use a trash folder on the same filesystem as the file.",
            ),
            _ => file_error(err),
        });
    }

    Ok(json!({
        "path": src.to_string_lossy(),
        "trashed": true,
        "trash_path": dst.to_string_lossy()
    }))
}

fn handle(call: Invocation) -> Result<Value> {
    let field = |key: &str| {
        call.args[key]
            .as_str()
            .ok_or_else(|| public_error(format!("Provide a string for '{key}'.")))
    };
    match call.action.as_str() {
        "search_files" => search_files(field("folder")?, field("query")?),
        "read_text" => read_text(field("path")?),
        "write_text" => write_text(field("path")?, field("text")?),
        "move_file" => move_file(field("source")?, field("destination")?),
        "trash_file" => trash_file_in(field("path")?, &xdg_trash_dir()),
        _ => Err(public_error(
            "Unknown file action. Check the available actions.",
        )),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    Provider::new(manifest()?, handle).cli().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid() {
        assert!(manifest().is_ok());
    }

    #[test]
    fn read_errors_do_not_disclose_paths_or_contents() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("private.txt");
        let name = path.to_str().unwrap();
        let missing = read_text(name).unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&missing),
            Some(&json!("File or folder not found. Check the path."))
        );
        fs::write(&path, b"private data\xff")?;
        let invalid = read_text(name).unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&invalid),
            Some(&json!("Invalid UTF-8. Select a UTF-8 text file."))
        );
        Ok(())
    }

    #[test]
    fn search_write_read_move_and_trash_roundtrip() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("报 销.txt");
        let w = write_text(file.to_str().unwrap(), "hello aci")?;
        assert_eq!(w["bytes"], 9);

        let found = search_files(tmp.path().to_str().unwrap(), "销")?;
        assert_eq!(found["count"], 1);
        assert_eq!(found["first_path"], file.to_string_lossy().as_ref());

        let content = read_text(file.to_str().unwrap())?;
        assert_eq!(content["text"], "hello aci");

        // Non-clobbering move rejects existing destination.
        let existing = tmp.path().join("keep.txt");
        fs::write(&existing, "keep")?;
        let err = move_file(file.to_str().unwrap(), existing.to_str().unwrap()).unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&err),
            Some(&json!({
                "reason": "DestinationExists",
                "message": "The destination already exists.",
                "suggestion": "Choose a different file name or destination folder."
            }))
        );
        assert_eq!(fs::read_to_string(&file)?, "hello aci");
        assert_eq!(fs::read_to_string(&existing)?, "keep");

        // Move to fresh path succeeds.
        let moved_path = tmp.path().join("renamed.txt");
        let mv = move_file(file.to_str().unwrap(), moved_path.to_str().unwrap())?;
        assert!(!file.exists() && moved_path.exists());
        assert_eq!(
            mv["destination"],
            moved_path.canonicalize()?.to_string_lossy().as_ref()
        );

        // Trash follows XDG Trash spec with .trashinfo.
        let trash_root = tmp.path().join("Trash");
        let trashed = trash_file_in(moved_path.to_str().unwrap(), &trash_root)?;
        assert_eq!(trashed["trashed"], true);
        assert!(!moved_path.exists());
        let trash_file = PathBuf::from(trashed["trash_path"].as_str().unwrap());
        assert!(trash_file.exists());
        let info = trash_root.join("info").join(format!(
            "{}.trashinfo",
            trash_file.file_name().unwrap().to_string_lossy()
        ));
        let info_text = fs::read_to_string(&info)?;
        assert!(info_text.contains("[Trash Info]") && info_text.contains("renamed.txt"));
        Ok(())
    }
}
