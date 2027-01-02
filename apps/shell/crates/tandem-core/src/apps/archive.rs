//! Backend domain service for TandemOS `archive` (`归档管理器`) built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`), decoupled from GPUI:
//! - Archive format detection (`.tar.gz`/`.tgz`, `.tar.xz`/`.txz`, `.tar.bz2`/`.tbz2`,
//!   `.tar.zst`/`.tzst`, `.tar`, `.zip`, `.7z`)
//! - CLI tool availability probing (`tar`, `unzip`, `zip`, `7z`)
//! - Pure output parsers for `tar -tv`, `unzip -l`, and `7z l -slt`
//! - Path-traversal sanity validation before extraction
//! - Listing, safe extraction, `.tar.gz`/`.zip` archive creation, and recent-archive scanning.

use crate::files::home_dir;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const ACTION_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_LIST_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_ACTION_OUTPUT_BYTES: usize = 1024 * 1024;

/// Supported archive container & compression formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArchiveFormat {
    TarGz,
    TarXz,
    TarBz2,
    TarZst,
    Tar,
    Zip,
    SevenZ,
}

impl ArchiveFormat {
    /// Detect format from a file path's filename extension (case-insensitive).
    pub fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        Self::from_filename(name)
    }

    /// Detect format from a filename or path string (case-insensitive).
    pub fn from_filename(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            Some(Self::TarGz)
        } else if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
            Some(Self::TarXz)
        } else if lower.ends_with(".tar.bz2")
            || lower.ends_with(".tbz2")
            || lower.ends_with(".tbz")
        {
            Some(Self::TarBz2)
        } else if lower.ends_with(".tar.zst") || lower.ends_with(".tzst") {
            Some(Self::TarZst)
        } else if lower.ends_with(".tar") {
            Some(Self::Tar)
        } else if lower.ends_with(".zip") {
            Some(Self::Zip)
        } else if lower.ends_with(".7z") {
            Some(Self::SevenZ)
        } else {
            None
        }
    }

    /// Short uppercase badge label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::TarGz => "TAR.GZ",
            Self::TarXz => "TAR.XZ",
            Self::TarBz2 => "TAR.BZ2",
            Self::TarZst => "TAR.ZST",
            Self::Tar => "TAR",
            Self::Zip => "ZIP",
            Self::SevenZ => "7Z",
        }
    }

    /// Strip compound or single archive suffixes to compute a clean folder stem
    /// (e.g. `demo.tar.gz` -> `demo`, `docs.zip` -> `docs`).
    pub fn strip_extension(filename: &str) -> String {
        const SUFFIXES: &[&str] = &[
            ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".txz", ".tbz2", ".tbz",
            ".tzst", ".tar", ".zip", ".7z",
        ];
        let trimmed = filename.trim();
        let lower = trimmed.to_ascii_lowercase();
        for suffix in SUFFIXES {
            if lower.ends_with(suffix) {
                // ASCII suffix length matches byte length on the original UTF-8 string.
                let stem = &trimmed[..trimmed.len() - suffix.len()];
                return if stem.is_empty() {
                    "extracted".to_string()
                } else {
                    stem.to_string()
                };
            }
        }
        if trimmed.is_empty() {
            "extracted".to_string()
        } else {
            trimmed.to_string()
        }
    }
}

/// Supported target formats for creating new archives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateFormat {
    TarGz,
    Zip,
}

impl CreateFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::TarGz => ".tar.gz",
            Self::Zip => ".zip",
        }
    }

    pub fn extension(self) -> &'static str {
        self.label()
    }

    /// Append the format extension if `output` does not already carry a matching suffix.
    pub fn ensure_extension(self, output: &Path) -> PathBuf {
        let lower = output
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let already_matches = match self {
            Self::TarGz => lower.ends_with(".tar.gz") || lower.ends_with(".tgz"),
            Self::Zip => lower.ends_with(".zip"),
        };
        if already_matches {
            return output.to_path_buf();
        }
        let mut os = output.as_os_str().to_os_string();
        os.push(self.extension());
        PathBuf::from(os)
    }
}

/// Availability of underlying system archive CLI utilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArchiveTools {
    pub tar: bool,
    pub unzip: bool,
    pub zip: bool,
    pub seven_z: bool,
}

impl ArchiveTools {
    pub fn supports_format(self, format: ArchiveFormat) -> bool {
        match format {
            ArchiveFormat::TarGz
            | ArchiveFormat::TarXz
            | ArchiveFormat::TarBz2
            | ArchiveFormat::TarZst
            | ArchiveFormat::Tar => self.tar,
            ArchiveFormat::Zip => self.unzip,
            ArchiveFormat::SevenZ => self.seven_z,
        }
    }

    pub fn supports_create(self, format: CreateFormat) -> bool {
        match format {
            CreateFormat::TarGz => self.tar,
            CreateFormat::Zip => self.zip,
        }
    }
}

/// Single entry inside an archive container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: String,
}

fn find_in_path(binary: &str) -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| {
        let candidate = dir.join(binary);
        fs::metadata(&candidate)
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

fn seven_z_binary() -> Option<&'static str> {
    ["7z", "7zz", "7za"]
        .into_iter()
        .find(|bin| find_in_path(bin))
}

/// Probe availability of `tar`, `unzip`, `zip`, and `7z` in `PATH`.
pub fn probe_tools() -> ArchiveTools {
    ArchiveTools {
        tar: find_in_path("tar"),
        unzip: find_in_path("unzip"),
        zip: find_in_path("zip"),
        seven_z: seven_z_binary().is_some(),
    }
}

/// Reject absolute paths, drive-letter prefixes, NUL bytes, and `..` parent traversal
/// segments (for both POSIX `/` and Windows `\` separators).
pub fn validate_archive_entry_path(entry_path: &str) -> bool {
    let trimmed = entry_path.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    for part in trimmed.split(['/', '\\']) {
        if part == ".." {
            return false;
        }
    }
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Prefix(_) | Component::RootDir | Component::ParentDir => return false,
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    true
}

/// Validate every entry in a slice against path-traversal attacks before extracting.
pub fn validate_archive_entries(entries: &[ArchiveEntry]) -> Result<(), String> {
    for entry in entries {
        if !validate_archive_entry_path(&entry.path) {
            return Err(format!(
                "已拦截不安全路径（存在绝对路径或上级目录穿越）: {}",
                entry.path
            ));
        }
    }
    Ok(())
}

fn split_tokens_with_offsets(line: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        out.push((start, i, &line[start..i]));
    }
    out
}

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

fn is_unzip_date(s: &str) -> bool {
    if is_iso_date(s) {
        return true;
    }
    let b = s.as_bytes();
    if b.len() == 10 && b[2] == b'-' && b[5] == b'-' {
        return b[0..2].iter().all(u8::is_ascii_digit)
            && b[3..5].iter().all(u8::is_ascii_digit)
            && b[6..10].iter().all(u8::is_ascii_digit);
    }
    if b.len() == 8 && b[2] == b'-' && b[5] == b'-' {
        return b[0..2].iter().all(u8::is_ascii_digit)
            && b[3..5].iter().all(u8::is_ascii_digit)
            && b[6..8].iter().all(u8::is_ascii_digit);
    }
    false
}

fn is_clock_time(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() == 5 && b[2] == b':' {
        return b[0..2].iter().all(u8::is_ascii_digit)
            && b[3..5].iter().all(u8::is_ascii_digit);
    }
    if b.len() == 8 && b[2] == b':' && b[5] == b':' {
        return b[0..2].iter().all(u8::is_ascii_digit)
            && b[3..5].iter().all(u8::is_ascii_digit)
            && b[6..8].iter().all(u8::is_ascii_digit);
    }
    false
}

fn is_short_month(s: &str) -> bool {
    matches!(
        s,
        "Jan"
            | "Feb"
            | "Mar"
            | "Apr"
            | "May"
            | "Jun"
            | "Jul"
            | "Aug"
            | "Sep"
            | "Oct"
            | "Nov"
            | "Dec"
    )
}

fn is_tar_mode(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && matches!(
            b[0],
            b'-' | b'd' | b'l' | b'h' | b'c' | b'b' | b'p' | b's'
        )
        && matches!(b[1], b'r' | b'-')
}

fn strip_tar_link_target<'a>(perms: &str, raw_path: &'a str) -> &'a str {
    if perms.starts_with('l')
        && let Some((name, _)) = raw_path.split_once(" -> ")
    {
        return name;
    }
    if perms.starts_with('h')
        && let Some((name, _)) = raw_path.split_once(" link to ")
    {
        return name;
    }
    raw_path
}

/// Pure parser for GNU `tar -tv` (and BSD `tar -tv`) verbose listings.
pub fn parse_tar_tv_output(output: &str) -> Vec<ArchiveEntry> {
    let mut entries = Vec::new();
    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let tokens = split_tokens_with_offsets(line);
        if tokens.len() < 6 {
            continue;
        }
        let perms = tokens[0].2;
        if !is_tar_mode(perms) {
            continue;
        }
        let is_dir_mode = perms.starts_with('d');

        // GNU tar format: <perms> <owner/group> <size> <YYYY-MM-DD> <HH:MM[:SS]> <path...>
        let mut matched = false;
        for i in 2..tokens.len().saturating_sub(2) {
            if is_iso_date(tokens[i].2) && is_clock_time(tokens[i + 1].2) {
                let size_tok = tokens[i - 1].2;
                let size = size_tok.parse::<u64>().unwrap_or(0);
                let modified = format!("{} {}", tokens[i].2, tokens[i + 1].2);
                let raw_path = &line[tokens[i + 2].0..];
                let path = strip_tar_link_target(perms, raw_path).to_string();
                let is_dir = is_dir_mode || path.ends_with('/');
                if !path.is_empty() {
                    entries.push(ArchiveEntry {
                        path,
                        is_dir,
                        size,
                        modified,
                    });
                }
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }

        // BSD tar fallback: <perms> <links> <user> <group> <size> <Mon> <DD> <HH:MM|YYYY> <path...>
        if tokens.len() >= 9
            && is_short_month(tokens[5].2)
            && tokens[6].2.as_bytes().iter().all(u8::is_ascii_digit)
            && let Ok(size) = tokens[4].2.parse::<u64>()
        {
            let modified = format!("{} {} {}", tokens[5].2, tokens[6].2, tokens[7].2);
            let raw_path = &line[tokens[8].0..];
            let path = strip_tar_link_target(perms, raw_path).to_string();
            let is_dir = is_dir_mode || path.ends_with('/');
            if !path.is_empty() {
                entries.push(ArchiveEntry {
                    path,
                    is_dir,
                    size,
                    modified,
                });
            }
        }
    }
    entries
}

fn is_dash_separator(line: &str) -> bool {
    let mut dashes = 0usize;
    for ch in line.chars() {
        if ch == '-' {
            dashes += 1;
        } else if !ch.is_ascii_whitespace() {
            return false;
        }
    }
    dashes >= 3
}

/// Pure parser for `unzip -l` tabular archive listings.
pub fn parse_unzip_l_output(output: &str) -> Vec<ArchiveEntry> {
    let has_separators = output.lines().any(is_dash_separator);
    let mut sep_count = 0usize;
    let mut entries = Vec::new();

    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if is_dash_separator(line) {
            sep_count += 1;
            continue;
        }
        if has_separators && sep_count != 1 {
            continue;
        }
        let tokens = split_tokens_with_offsets(line);
        if tokens.len() < 4 {
            continue;
        }
        let Ok(size) = tokens[0].2.parse::<u64>() else {
            continue;
        };
        if !is_unzip_date(tokens[1].2) || !is_clock_time(tokens[2].2) {
            continue;
        }
        let path = line[tokens[3].0..].to_string();
        if path.is_empty() {
            continue;
        }
        let is_dir = path.ends_with('/');
        let modified = format!("{} {}", tokens[1].2, tokens[2].2);
        entries.push(ArchiveEntry {
            path,
            is_dir,
            size,
            modified,
        });
    }
    entries
}

/// Pure parser for `7z l -slt` technical key-value listings.
pub fn parse_7z_slt_output(output: &str) -> Vec<ArchiveEntry> {
    let mut entries = Vec::new();
    let mut in_entries = false;
    let mut path = String::new();
    let mut size: u64 = 0;
    let mut is_dir = false;
    let mut modified = String::new();

    let flush = |entries: &mut Vec<ArchiveEntry>,
                 path: &mut String,
                 size: &mut u64,
                 is_dir: &mut bool,
                 modified: &mut String| {
        if !path.is_empty() {
            let final_dir = *is_dir || path.ends_with('/');
            entries.push(ArchiveEntry {
                path: std::mem::take(path),
                is_dir: final_dir,
                size: *size,
                modified: std::mem::take(modified),
            });
        }
        *size = 0;
        *is_dir = false;
    };

    for raw_line in output.lines() {
        let line = raw_line.trim_end_matches('\r');
        if !in_entries {
            if is_dash_separator(line) {
                in_entries = true;
            }
            continue;
        }
        if line.trim().is_empty() {
            flush(&mut entries, &mut path, &mut size, &mut is_dir, &mut modified);
            continue;
        }
        if let Some(val) = line.strip_prefix("Path = ") {
            path = val.to_string();
        } else if let Some(val) = line.strip_prefix("Size = ") {
            size = val.trim().parse::<u64>().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("Modified = ") {
            modified = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("Folder = ")
            && val.trim() == "+"
        {
            is_dir = true;
        } else if let Some(val) = line.strip_prefix("Attributes = ")
            && val.trim().starts_with('D')
        {
            is_dir = true;
        }
    }
    flush(&mut entries, &mut path, &mut size, &mut is_dir, &mut modified);
    entries
}

fn read_bounded_pipe<R: Read>(mut reader: R, limit: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if buf.len() < limit {
                    let take = n.min(limit - buf.len());
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    buf
}

fn run_archive_command(
    program: &str,
    args: &[OsString],
    cwd: Option<&Path>,
    timeout: Duration,
    max_stdout_bytes: usize,
) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("LC_ALL", "C.UTF-8")
        .env("LANG", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("未找到系统工具 `{program}`，请先安装对应软件包")
        } else {
            format!("启动 `{program}` 失败: {e}")
        }
    })?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = thread::spawn(move || {
        stdout_pipe
            .map(|p| read_bounded_pipe(p, max_stdout_bytes))
            .unwrap_or_default()
    });
    let err_handle = thread::spawn(move || {
        stderr_pipe
            .map(|p| read_bounded_pipe(p, 256 * 1024))
            .unwrap_or_default()
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!(
                        "执行 `{program}` 超时（超过 {} 秒）",
                        timeout.as_secs()
                    ));
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("等待 `{program}` 进程失败: {e}"));
            }
        }
    };

    let stdout = String::from_utf8_lossy(&out_handle.join().unwrap_or_default()).into_owned();
    let stderr = String::from_utf8_lossy(&err_handle.join().unwrap_or_default()).into_owned();

    let status = status?;
    if status.success() {
        Ok(stdout)
    } else {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("退出码 {:?}", status.code())
        };
        Err(format!("`{program}` 执行失败: {detail}"))
    }
}

/// Inspect and list entries inside an archive without extracting it.
pub fn list_archive_entries(path: &Path) -> Result<Vec<ArchiveEntry>, String> {
    if !path.is_file() {
        return Err(format!("归档文件不存在: {}", path.display()));
    }
    let format = ArchiveFormat::from_path(path)
        .ok_or_else(|| format!("不支持的归档格式: {}", path.display()))?;
    let path_arg = path.as_os_str().to_os_string();

    match format {
        ArchiveFormat::TarGz => {
            let out = run_archive_command(
                "tar",
                &[OsString::from("-tzvf"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_tar_tv_output(&out))
        }
        ArchiveFormat::TarXz => {
            let out = run_archive_command(
                "tar",
                &[OsString::from("-tJvf"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_tar_tv_output(&out))
        }
        ArchiveFormat::TarBz2 => {
            let out = run_archive_command(
                "tar",
                &[OsString::from("-tjvf"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_tar_tv_output(&out))
        }
        ArchiveFormat::TarZst => {
            let out = run_archive_command(
                "tar",
                &[OsString::from("--zstd"), OsString::from("-tvf"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_tar_tv_output(&out))
        }
        ArchiveFormat::Tar => {
            let out = run_archive_command(
                "tar",
                &[OsString::from("-tvf"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_tar_tv_output(&out))
        }
        ArchiveFormat::Zip => {
            let out = run_archive_command(
                "unzip",
                &[OsString::from("-l"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_unzip_l_output(&out))
        }
        ArchiveFormat::SevenZ => {
            let bin =
                seven_z_binary().ok_or_else(|| "未安装 7z 工具（7z / 7zz / 7za）".to_string())?;
            let out = run_archive_command(
                bin,
                &[OsString::from("l"), OsString::from("-slt"), path_arg],
                None,
                LIST_TIMEOUT,
                MAX_LIST_OUTPUT_BYTES,
            )?;
            Ok(parse_7z_slt_output(&out))
        }
    }
}

/// Safely extract `archive` into `dest_dir` after validating all entry paths against
/// absolute-path and `..` traversal attacks.
pub fn extract_archive(archive: &Path, dest_dir: &Path) -> Result<String, String> {
    if !archive.is_file() {
        return Err(format!("归档文件不存在: {}", archive.display()));
    }
    let format = ArchiveFormat::from_path(archive)
        .ok_or_else(|| format!("不支持的归档格式: {}", archive.display()))?;

    let entries = list_archive_entries(archive)?;
    validate_archive_entries(&entries)?;

    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("无法创建解压目录 {}: {e}", dest_dir.display()))?;

    let archive_arg = archive.as_os_str().to_os_string();
    let dest_arg = dest_dir.as_os_str().to_os_string();

    match format {
        ArchiveFormat::TarGz => {
            run_archive_command(
                "tar",
                &[
                    OsString::from("-xzf"),
                    archive_arg,
                    OsString::from("-C"),
                    dest_arg,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
        ArchiveFormat::TarXz => {
            run_archive_command(
                "tar",
                &[
                    OsString::from("-xJf"),
                    archive_arg,
                    OsString::from("-C"),
                    dest_arg,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
        ArchiveFormat::TarBz2 => {
            run_archive_command(
                "tar",
                &[
                    OsString::from("-xjf"),
                    archive_arg,
                    OsString::from("-C"),
                    dest_arg,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
        ArchiveFormat::TarZst => {
            run_archive_command(
                "tar",
                &[
                    OsString::from("--zstd"),
                    OsString::from("-xf"),
                    archive_arg,
                    OsString::from("-C"),
                    dest_arg,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
        ArchiveFormat::Tar => {
            run_archive_command(
                "tar",
                &[
                    OsString::from("-xf"),
                    archive_arg,
                    OsString::from("-C"),
                    dest_arg,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
        ArchiveFormat::Zip => {
            run_archive_command(
                "unzip",
                &[
                    OsString::from("-o"),
                    OsString::from("-q"),
                    archive_arg,
                    OsString::from("-d"),
                    dest_arg,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
        ArchiveFormat::SevenZ => {
            let bin =
                seven_z_binary().ok_or_else(|| "未安装 7z 工具（7z / 7zz / 7za）".to_string())?;
            let mut out_flag = OsString::from("-o");
            out_flag.push(dest_dir.as_os_str());
            run_archive_command(
                bin,
                &[
                    OsString::from("x"),
                    OsString::from("-y"),
                    archive_arg,
                    out_flag,
                ],
                None,
                ACTION_TIMEOUT,
                MAX_ACTION_OUTPUT_BYTES,
            )?;
        }
    }

    Ok(format!(
        "已解压 {} 项到 {}",
        entries.len(),
        dest_dir.display()
    ))
}

/// Create a `.tar.gz` or `.zip` archive from `sources`, storing clean relative entry paths.
pub fn create_archive(
    sources: &[PathBuf],
    output: &Path,
    format: CreateFormat,
) -> Result<PathBuf, String> {
    if sources.is_empty() {
        return Err("请至少选择一个源文件或目录".into());
    }
    let cwd = std::env::current_dir().map_err(|e| format!("无法获取当前工作目录: {e}"))?;
    let mut prepared: Vec<(PathBuf, OsString)> = Vec::with_capacity(sources.len());
    for src in sources {
        if !src.exists() {
            return Err(format!("源路径不存在: {}", src.display()));
        }
        let abs = if src.is_absolute() {
            src.clone()
        } else {
            cwd.join(src)
        };
        let name = abs
            .file_name()
            .ok_or_else(|| format!("不支持直接打包该路径: {}", src.display()))?
            .to_os_string();
        let parent = abs
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| format!("无法确定父目录: {}", src.display()))?
            .to_path_buf();
        prepared.push((parent, name));
    }

    let final_output = format.ensure_extension(output);
    let final_output_abs = if final_output.is_absolute() {
        final_output.clone()
    } else {
        cwd.join(&final_output)
    };
    if let Some(parent) = final_output_abs.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("无法创建输出目录 {}: {e}", parent.display()))?;
    }

    match format {
        CreateFormat::TarGz => {
            let mut args = vec![
                OsString::from("-czf"),
                final_output_abs.as_os_str().to_os_string(),
            ];
            for (parent, name) in &prepared {
                args.push(OsString::from("-C"));
                args.push(parent.as_os_str().to_os_string());
                args.push(name.clone());
            }
            run_archive_command("tar", &args, None, ACTION_TIMEOUT, MAX_ACTION_OUTPUT_BYTES)?;
        }
        CreateFormat::Zip => {
            if final_output_abs.is_file() {
                let _ = fs::remove_file(&final_output_abs);
            }
            let mut by_parent: BTreeMap<PathBuf, Vec<OsString>> = BTreeMap::new();
            for (parent, name) in prepared {
                by_parent.entry(parent).or_default().push(name);
            }
            for (parent, names) in by_parent {
                let mut args = vec![
                    OsString::from("-r"),
                    OsString::from("-q"),
                    final_output_abs.as_os_str().to_os_string(),
                ];
                args.extend(names);
                run_archive_command(
                    "zip",
                    &args,
                    Some(&parent),
                    ACTION_TIMEOUT,
                    MAX_ACTION_OUTPUT_BYTES,
                )?;
            }
        }
    }

    Ok(final_output)
}

/// Scan `~/Downloads`, `~/Desktop`, and `~/Documents` for recent archive files.
pub fn scan_recent_archives() -> Vec<PathBuf> {
    let home = home_dir();
    let dirs = [
        home.join("Downloads"),
        home.join("Desktop"),
        home.join("Documents"),
    ];
    scan_archives_in_dirs(&dirs, 40)
}

/// Bounded scanner across the specified directories, sorted by modification time descending.
pub fn scan_archives_in_dirs(dirs: &[PathBuf], limit: usize) -> Vec<PathBuf> {
    if limit == 0 {
        return Vec::new();
    }
    let mut found: Vec<(u64, PathBuf)> = Vec::new();
    let mut dirs_visited = 0usize;
    for root in dirs {
        if !root.is_dir() {
            continue;
        }
        collect_archives_bounded(root, 0, &mut dirs_visited, &mut found);
    }
    found.sort_by(|a, b| {
        b.0.cmp(&a.0).then_with(|| {
            let an = a
                .1
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let bn = b
                .1
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            an.cmp(&bn)
        })
    });
    found.truncate(limit);
    found.into_iter().map(|(_, p)| p).collect()
}

fn collect_archives_bounded(
    dir: &Path,
    depth: usize,
    dirs_visited: &mut usize,
    found: &mut Vec<(u64, PathBuf)>,
) {
    if *dirs_visited >= 64 || found.len() >= 256 {
        return;
    }
    *dirs_visited += 1;
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = item.path();
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if meta.is_file() {
            if ArchiveFormat::from_path(&path).is_some()
                && !found.iter().any(|(_, existing)| existing == &path)
            {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                found.push((mtime, path));
                if found.len() >= 256 {
                    return;
                }
            }
        } else if meta.is_dir() && depth < 1 {
            collect_archives_bounded(&path, depth + 1, dirs_visited, found);
        }
    }
}

/// Default destination folder (`<archive_stem>` alongside the archive file).
pub fn default_extract_dir(archive: &Path) -> PathBuf {
    let name = archive
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");
    let stem = ArchiveFormat::strip_extension(name);
    archive
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(stem)
}

/// Suggested default output archive path when creating a new archive.
pub fn default_output_archive_path(sources: &[PathBuf], format: CreateFormat) -> PathBuf {
    if let Some(first) = sources.first() {
        let parent = first
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(home_dir);
        let stem = if sources.len() == 1 {
            first
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("archive")
                .to_string()
        } else {
            "archive".to_string()
        };
        parent.join(format!("{stem}{}", format.extension()))
    } else {
        let downloads = home_dir().join("Downloads");
        let base = if downloads.is_dir() {
            downloads
        } else {
            home_dir()
        };
        base.join(format!("archive{}", format.extension()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_archive_formats_case_insensitively() {
        let cases = [
            ("release.tar.gz", Some(ArchiveFormat::TarGz)),
            ("RELEASE.TGZ", Some(ArchiveFormat::TarGz)),
            ("kernel.tar.xz", Some(ArchiveFormat::TarXz)),
            ("pkg.TXZ", Some(ArchiveFormat::TarXz)),
            ("backup.tar.bz2", Some(ArchiveFormat::TarBz2)),
            ("backup.tbz2", Some(ArchiveFormat::TarBz2)),
            ("backup.tbz", Some(ArchiveFormat::TarBz2)),
            ("snapshot.tar.zst", Some(ArchiveFormat::TarZst)),
            ("snapshot.TZST", Some(ArchiveFormat::TarZst)),
            ("bundle.tar", Some(ArchiveFormat::Tar)),
            ("photos.ZIP", Some(ArchiveFormat::Zip)),
            ("dataset.7z", Some(ArchiveFormat::SevenZ)),
            ("notes.txt", None),
            ("single.gz", None),
            ("Makefile", None),
        ];
        for (name, expected) in cases {
            assert_eq!(
                ArchiveFormat::from_path(Path::new(name)),
                expected,
                "format mismatch for {name}"
            );
        }
    }

    #[test]
    fn strips_compound_extensions_for_default_extract_dir() {
        assert_eq!(ArchiveFormat::strip_extension("project.tar.gz"), "project");
        assert_eq!(ArchiveFormat::strip_extension("中文归档.TAR.XZ"), "中文归档");
        assert_eq!(ArchiveFormat::strip_extension("assets.zip"), "assets");
        assert_eq!(ArchiveFormat::strip_extension(".tar.gz"), "extracted");
        assert_eq!(
            default_extract_dir(Path::new("/tmp/downloads/tandem-v4.tar.zst")),
            PathBuf::from("/tmp/downloads/tandem-v4")
        );
    }

    #[test]
    fn ensures_create_format_extension_preserving_dots_in_stem() {
        assert_eq!(
            CreateFormat::TarGz.ensure_extension(Path::new("/tmp/release-v1.2")),
            PathBuf::from("/tmp/release-v1.2.tar.gz")
        );
        assert_eq!(
            CreateFormat::TarGz.ensure_extension(Path::new("/tmp/release.tar.gz")),
            PathBuf::from("/tmp/release.tar.gz")
        );
        assert_eq!(
            CreateFormat::Zip.ensure_extension(Path::new("/tmp/build-2026.01")),
            PathBuf::from("/tmp/build-2026.01.zip")
        );
        assert_eq!(
            CreateFormat::Zip.ensure_extension(Path::new("/tmp/build.ZIP")),
            PathBuf::from("/tmp/build.ZIP")
        );
    }

    #[test]
    fn parses_gnu_and_bsd_tar_tv_output_with_spaces_and_links() {
        let sample = "\
drwxr-xr-x coder/coder         0 2026-01-02 09:30 project/
-rw-r--r-- coder/coder      1234 2026-01-02 09:31 project/README.md
-rw-r--r-- coder/coder     54321 2026-01-02 09:32 project/my folder/hello world.txt
lrwxrwxrwx coder/coder         0 2026-01-02 09:33 project/latest -> README.md
hrw-r--r-- coder/coder         0 2026-01-02 09:33 project/hard link to project/README.md
-rw-r--r--  0 staff wheel   4096 Jan  2 09:35 bsd/sub dir/item.bin
";
        let entries = parse_tar_tv_output(sample);
        assert_eq!(entries.len(), 6);

        assert_eq!(entries[0].path, "project/");
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].size, 0);

        assert_eq!(entries[1].path, "project/README.md");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size, 1234);
        assert_eq!(entries[1].modified, "2026-01-02 09:31");

        assert_eq!(entries[2].path, "project/my folder/hello world.txt");
        assert_eq!(entries[2].size, 54321);

        assert_eq!(entries[3].path, "project/latest");
        assert_eq!(entries[4].path, "project/hard");

        assert_eq!(entries[5].path, "bsd/sub dir/item.bin");
        assert_eq!(entries[5].size, 4096);
    }

    #[test]
    fn parses_unzip_l_output_standard_and_mmddyyyy() {
        let sample = "\
Archive:  /home/user/Downloads/sample.zip
  Length      Date    Time    Name
---------  ---------- -----   ----
        0  2026-01-02 10:15   docs/
     2048  2026-01-02 10:15   docs/guide.md
    16384  01-02-2026 10:16   docs/my assets/logo v2.png
---------                     -------
    18432                     3 files
";
        let entries = parse_unzip_l_output(sample);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].path, "docs/");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].path, "docs/guide.md");
        assert_eq!(entries[1].size, 2048);
        assert_eq!(entries[1].modified, "2026-01-02 10:15");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[2].path, "docs/my assets/logo v2.png");
        assert_eq!(entries[2].size, 16384);
    }

    #[test]
    fn parses_7z_slt_output_dirs_and_files() {
        let sample = "\
7-Zip 24.09
Path = demo.7z
Type = 7z

----------
Path = demo
Size = 0
Modified = 2026-01-02 10:00:00
Attributes = D_
Folder = +

Path = demo/data file.json
Size = 512
Modified = 2026-01-02 10:01:00
Attributes = _
Folder = -
";
        let entries = parse_7z_slt_output(sample);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "demo");
        assert!(entries[0].is_dir);
        assert_eq!(entries[1].path, "demo/data file.json");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size, 512);
    }

    #[test]
    fn validates_archive_entry_paths_and_blocks_traversal() {
        // Safe relative entries
        assert!(validate_archive_entry_path("README.md"));
        assert!(validate_archive_entry_path("project/"));
        assert!(validate_archive_entry_path("./project/src/main.rs"));
        assert!(validate_archive_entry_path("folder/file..v2.txt"));
        assert!(validate_archive_entry_path("中文目录/说明 文档.md"));

        // Unsafe traversal / absolute paths
        assert!(!validate_archive_entry_path(""));
        assert!(!validate_archive_entry_path(".."));
        assert!(!validate_archive_entry_path("../etc/passwd"));
        assert!(!validate_archive_entry_path("a/b/../../../etc/shadow"));
        assert!(!validate_archive_entry_path("a\\..\\b"));
        assert!(!validate_archive_entry_path("/etc/passwd"));
        assert!(!validate_archive_entry_path("\\Windows\\System32\\cmd.exe"));
        assert!(!validate_archive_entry_path("C:\\evil.dll"));
        assert!(!validate_archive_entry_path("C:/evil.dll"));
        assert!(!validate_archive_entry_path("bad\0name.txt"));
    }

    #[test]
    fn validate_archive_entries_rejects_malicious_batch() {
        let entries = vec![
            ArchiveEntry {
                path: "ok/file.txt".into(),
                is_dir: false,
                size: 10,
                modified: String::new(),
            },
            ArchiveEntry {
                path: "ok/../../escape.sh".into(),
                is_dir: false,
                size: 20,
                modified: String::new(),
            },
        ];
        assert!(validate_archive_entries(&entries).is_err());
    }

    #[test]
    fn scans_archives_in_dirs_and_ignores_non_archives_and_hidden() {
        let tmp = tempfile::tempdir().unwrap();
        let d1 = tmp.path().join("Downloads");
        let d2 = tmp.path().join("Desktop");
        let nested = d1.join("sub");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&d2).unwrap();

        let a1 = d1.join("alpha.tar.gz");
        let a2 = nested.join("beta.zip");
        let a3 = d2.join("gamma.7z");
        let hidden = d1.join(".secret.tar.gz");
        let plain = d1.join("readme.txt");

        fs::write(&a1, b"stub1").unwrap();
        fs::write(&a2, b"stub2").unwrap();
        fs::write(&a3, b"stub3").unwrap();
        fs::write(&hidden, b"hidden").unwrap();
        fs::write(&plain, b"text").unwrap();

        let found = scan_archives_in_dirs(&[d1, d2], 10);
        assert_eq!(found.len(), 3);
        assert!(found.contains(&a1));
        assert!(found.contains(&a2));
        assert!(found.contains(&a3));
        assert!(!found.contains(&hidden));
        assert!(!found.contains(&plain));
    }

    #[test]
    fn probes_tools_and_validates_create_errors() {
        let tools = probe_tools();
        assert!(tools.tar, "tar should be available on Linux hosts");
        assert!(tools.supports_format(ArchiveFormat::TarGz));
        assert!(tools.supports_create(CreateFormat::TarGz));

        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("empty.tar.gz");
        assert!(create_archive(&[], &out, CreateFormat::TarGz).is_err());
        assert!(
            create_archive(
                &[tmp.path().join("does-not-exist.txt")],
                &out,
                CreateFormat::TarGz
            )
            .is_err()
        );
    }

    #[test]
    fn round_trip_tar_gz_create_list_and_extract() {
        let src_tmp = tempfile::tempdir().unwrap();
        let out_tmp = tempfile::tempdir().unwrap();
        let ext_tmp = tempfile::tempdir().unwrap();

        let root_file = src_tmp.path().join("hello.txt");
        let nested_dir = src_tmp.path().join("docs");
        fs::create_dir_all(&nested_dir).unwrap();
        let nested_file = nested_dir.join("tandem note.md");

        fs::write(&root_file, "TandemOS Archive Round-Trip\n").unwrap();
        fs::write(&nested_file, "# Liquid Glass\nUTF-8 中文内容\n").unwrap();

        let archive_base = out_tmp.path().join("bundle-v1.0");
        let created = create_archive(
            &[root_file.clone(), nested_dir.clone()],
            &archive_base,
            CreateFormat::TarGz,
        )
        .unwrap();
        assert_eq!(created, out_tmp.path().join("bundle-v1.0.tar.gz"));
        assert!(created.is_file());

        let entries = list_archive_entries(&created).unwrap();
        assert!(entries.iter().any(|e| e.path == "hello.txt" && !e.is_dir));
        assert!(entries.iter().any(|e| e.path == "docs/tandem note.md" && !e.is_dir));
        assert!(entries.iter().all(|e| validate_archive_entry_path(&e.path)));

        let summary = extract_archive(&created, ext_tmp.path()).unwrap();
        assert!(summary.contains("已解压"));

        assert_eq!(
            fs::read_to_string(ext_tmp.path().join("hello.txt")).unwrap(),
            "TandemOS Archive Round-Trip\n"
        );
        assert_eq!(
            fs::read_to_string(ext_tmp.path().join("docs/tandem note.md")).unwrap(),
            "# Liquid Glass\nUTF-8 中文内容\n"
        );
    }

    #[test]
    fn round_trip_zip_when_zip_and_unzip_available() {
        let tools = probe_tools();
        if !tools.zip || !tools.unzip {
            return;
        }
        let src_tmp = tempfile::tempdir().unwrap();
        let out_tmp = tempfile::tempdir().unwrap();
        let ext_tmp = tempfile::tempdir().unwrap();

        let sample = src_tmp.path().join("report.txt");
        fs::write(&sample, "zip payload 42").unwrap();

        let created =
            create_archive(&[sample], &out_tmp.path().join("pack"), CreateFormat::Zip).unwrap();
        assert_eq!(created, out_tmp.path().join("pack.zip"));

        let entries = list_archive_entries(&created).unwrap();
        assert!(entries.iter().any(|e| e.path == "report.txt"));

        extract_archive(&created, ext_tmp.path()).unwrap();
        assert_eq!(
            fs::read_to_string(ext_tmp.path().join("report.txt")).unwrap(),
            "zip payload 42"
        );
    }
}
