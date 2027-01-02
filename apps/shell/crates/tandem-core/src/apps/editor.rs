//! Backend domain service for TandemOS `editor` built-in application.
//!
//! Provides a pure, safe (`#![forbid(unsafe_code)]`) multi-tab text document
//! model, binary-guarded 2 MiB file open, atomic temp-file save, language
//! detection, bounded 64-step undo/redo, document statistics, case-insensitive
//! UTF-8 search, recent-files persistence, and home quick-open discovery.

use crate::files;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

/// Maximum file size permitted for safe opening in the built-in editor (2 MiB).
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum number of content snapshots kept in undo / redo history.
pub const MAX_UNDO_SNAPSHOTS: usize = 64;
/// Maximum number of recently opened files persisted on disk.
pub const MAX_RECENT_FILES: usize = 12;

/// Detected language / file type for syntax badges and subtle line tinting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileLanguage {
    Rust,
    TypeScript,
    Python,
    Shell,
    Markdown,
    Json,
    Toml,
    Config,
    #[default]
    PlainText,
}

impl FileLanguage {
    pub fn from_path(path: &Path) -> Self {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            match ext.to_ascii_lowercase().as_str() {
                "rs" => return Self::Rust,
                "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => {
                    return Self::TypeScript;
                }
                "py" | "pyi" | "pyw" => return Self::Python,
                "sh" | "bash" | "zsh" | "fish" | "ksh" => return Self::Shell,
                "md" | "markdown" | "mdx" => return Self::Markdown,
                "json" | "jsonc" | "jsonl" => return Self::Json,
                "toml" => return Self::Toml,
                "conf" | "cfg" | "ini" | "yaml" | "yml" | "env" | "desktop" | "service"
                | "kdl" | "nix" => return Self::Config,
                _ => {}
            }
        }

        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            match name.to_ascii_lowercase().as_str() {
                ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | ".zprofile" => {
                    return Self::Shell;
                }
                ".gitconfig" | ".editorconfig" | ".env" | "hosts" | "fstab" | "makefile"
                | "dockerfile" => return Self::Config,
                "cargo.lock" => return Self::Toml,
                _ => {}
            }
        }

        Self::PlainText
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::Shell => "Shell",
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
            Self::Toml => "TOML",
            Self::Config => "配置文件",
            Self::PlainText => "纯文本",
        }
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Rust => "RS",
            Self::TypeScript => "TS",
            Self::Python => "PY",
            Self::Shell => "SH",
            Self::Markdown => "MD",
            Self::Json => "JSON",
            Self::Toml => "TOML",
            Self::Config => "CFG",
            Self::PlainText => "TXT",
        }
    }

    /// Returns `(background_rgba, foreground_rgba)` for language badge pills.
    pub fn badge_tint(self, dark: bool) -> (u32, u32) {
        match (self, dark) {
            (Self::Rust, false) => (0xEA580C1F, 0xC2410CFF),
            (Self::Rust, true) => (0xEA580C38, 0xFDBA74FF),
            (Self::TypeScript, false) => (0x2563EB1F, 0x1D4ED8FF),
            (Self::TypeScript, true) => (0x3B82F638, 0x93C5FDFF),
            (Self::Python, false) => (0x0596691F, 0x047857FF),
            (Self::Python, true) => (0x10B98138, 0x6EE7B7FF),
            (Self::Shell, false) => (0x0D94881F, 0x0F766EFF),
            (Self::Shell, true) => (0x14B8A638, 0x5EEAD4FF),
            (Self::Markdown, false) => (0x7C3AED1F, 0x6D28D9FF),
            (Self::Markdown, true) => (0x8B5CF638, 0xC4B5FDFF),
            (Self::Json, false) => (0xD977061F, 0xB45309FF),
            (Self::Json, true) => (0xF59E0B38, 0xFCD34DFF),
            (Self::Toml, false) => (0x4F46E51F, 0x4338CAFF),
            (Self::Toml, true) => (0x6366F138, 0xA5B4FCFF),
            (Self::Config, false) => (0x0284C71F, 0x0369A1FF),
            (Self::Config, true) => (0x0EA5E938, 0x7DD3FCFF),
            (Self::PlainText, false) => (0x64748B1F, 0x475569FF),
            (Self::PlainText, true) => (0x94A3B82E, 0xCBD5E1FF),
        }
    }
}

/// Detect file language from its path extension or well-known filename.
pub fn detect_language(path: &Path) -> FileLanguage {
    FileLanguage::from_path(path)
}

/// Subtle visual tone for a single source line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineTone {
    Normal,
    Comment,
    Heading,
    Section,
}

/// Classify a single line for lightweight syntax tinting.
pub fn line_tone(lang: FileLanguage, line: &str) -> LineTone {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return LineTone::Normal;
    }
    match lang {
        FileLanguage::Rust | FileLanguage::TypeScript | FileLanguage::Json => {
            if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
                LineTone::Comment
            } else {
                LineTone::Normal
            }
        }
        FileLanguage::Python | FileLanguage::Shell => {
            if trimmed.starts_with("#!") {
                LineTone::Section
            } else if trimmed.starts_with('#') {
                LineTone::Comment
            } else {
                LineTone::Normal
            }
        }
        FileLanguage::Toml | FileLanguage::Config => {
            if trimmed.starts_with('#') || trimmed.starts_with(';') {
                LineTone::Comment
            } else if trimmed.starts_with('[') && trimmed.ends_with(']') {
                LineTone::Section
            } else {
                LineTone::Normal
            }
        }
        FileLanguage::Markdown => {
            if trimmed.starts_with('#') {
                LineTone::Heading
            } else if trimmed.starts_with('>') || trimmed.starts_with("```") {
                LineTone::Comment
            } else {
                LineTone::Normal
            }
        }
        FileLanguage::PlainText => LineTone::Normal,
    }
}

/// Summary statistics for a document buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocumentStats {
    pub lines: usize,
    pub words: usize,
    pub chars: usize,
    pub bytes: usize,
}

/// Compute line, word, character, and byte counts for `content`.
pub fn compute_stats(content: &str) -> DocumentStats {
    DocumentStats {
        lines: content.bytes().filter(|&b| b == b'\n').count() + 1,
        words: content.split_whitespace().count(),
        chars: content.chars().count(),
        bytes: content.len(),
    }
}

/// A single case-insensitive match within a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// 0-indexed line number.
    pub line: usize,
    /// 0-indexed character column within `line`.
    pub col: usize,
    /// Match length in characters.
    pub len: usize,
    /// Full text of the matching line.
    pub line_text: String,
}

/// Find all non-overlapping case-insensitive matches of `query` in `content`.
pub fn find_matches(content: &str, query: &str) -> Vec<SearchMatch> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }

    let mut matches = Vec::new();
    for (line_idx, line) in content.split('\n').enumerate() {
        let mut folded: Vec<(usize, char)> = Vec::with_capacity(line.len());
        for (orig_col, ch) in line.chars().enumerate() {
            for lc in ch.to_lowercase() {
                folded.push((orig_col, lc));
            }
        }
        let mut i = 0;
        while i + needle.len() <= folded.len() {
            let matched = folded[i..i + needle.len()]
                .iter()
                .zip(&needle)
                .all(|(&(_, a), &b)| a == b);
            if matched {
                let start_col = folded[i].0;
                let end_col = folded[i + needle.len() - 1].0 + 1;
                matches.push(SearchMatch {
                    line: line_idx,
                    col: start_col,
                    len: end_col.saturating_sub(start_col),
                    line_text: line.to_string(),
                });
                i += needle.len();
            } else {
                i += 1;
            }
        }
    }
    matches
}

/// A single open buffer / tab inside the text editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorDocument {
    pub id: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    pub content: String,
    pub dirty: bool,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub undo_stack: Vec<String>,
    pub redo_stack: Vec<String>,
    undo_cursors: Vec<(usize, usize)>,
    redo_cursors: Vec<(usize, usize)>,
}

impl EditorDocument {
    pub fn new_untitled(id: u64, index: usize) -> Self {
        let title = if index <= 1 {
            "未命名".to_string()
        } else {
            format!("未命名 {index}")
        };
        Self {
            id,
            title,
            path: None,
            content: String::new(),
            dirty: false,
            cursor_line: 0,
            cursor_col: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_cursors: Vec::new(),
            redo_cursors: Vec::new(),
        }
    }

    pub fn from_file(id: u64, path: PathBuf, content: String) -> Self {
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| path.display().to_string());
        Self {
            id,
            title,
            path: Some(path),
            content: normalize_line_endings(&content),
            dirty: false,
            cursor_line: 0,
            cursor_col: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_cursors: Vec::new(),
            redo_cursors: Vec::new(),
        }
    }

    pub fn language(&self) -> FileLanguage {
        self.path
            .as_deref()
            .map_or(FileLanguage::PlainText, detect_language)
    }

    pub fn stats(&self) -> DocumentStats {
        compute_stats(&self.content)
    }

    pub fn lines(&self) -> Vec<&str> {
        self.content.split('\n').collect()
    }

    pub fn line_count(&self) -> usize {
        self.content.bytes().filter(|&b| b == b'\n').count() + 1
    }

    pub fn current_line_text(&self) -> &str {
        self.content
            .split('\n')
            .nth(self.cursor_line)
            .unwrap_or("")
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Push the current buffer content onto the bounded undo stack and clear redo history.
    pub fn push_undo(&mut self) {
        if self
            .undo_stack
            .last()
            .is_none_or(|last| last != &self.content)
        {
            self.undo_stack.push(self.content.clone());
            self.undo_cursors.push((self.cursor_line, self.cursor_col));
            if self.undo_stack.len() > MAX_UNDO_SNAPSHOTS {
                let overflow = self.undo_stack.len() - MAX_UNDO_SNAPSHOTS;
                self.undo_stack.drain(0..overflow);
                self.undo_cursors.drain(0..overflow);
            }
        }
        self.redo_stack.clear();
        self.redo_cursors.clear();
    }

    /// Restore the most recent undo snapshot, pushing current content to `redo_stack`.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let prev_cursor = self.undo_cursors.pop();
        self.redo_stack.push(self.content.clone());
        self.redo_cursors.push((self.cursor_line, self.cursor_col));
        if self.redo_stack.len() > MAX_UNDO_SNAPSHOTS {
            let overflow = self.redo_stack.len() - MAX_UNDO_SNAPSHOTS;
            self.redo_stack.drain(0..overflow);
            self.redo_cursors.drain(0..overflow);
        }
        self.content = prev;
        self.dirty = true;
        if let Some((line, col)) = prev_cursor {
            self.cursor_line = line;
            self.cursor_col = col;
        }
        self.clamp_cursor();
        true
    }

    /// Re-apply the most recent redo snapshot, pushing current content back to `undo_stack`.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let next_cursor = self.redo_cursors.pop();
        self.undo_stack.push(self.content.clone());
        self.undo_cursors.push((self.cursor_line, self.cursor_col));
        if self.undo_stack.len() > MAX_UNDO_SNAPSHOTS {
            let overflow = self.undo_stack.len() - MAX_UNDO_SNAPSHOTS;
            self.undo_stack.drain(0..overflow);
            self.undo_cursors.drain(0..overflow);
        }
        self.content = next;
        self.dirty = true;
        if let Some((line, col)) = next_cursor {
            self.cursor_line = line;
            self.cursor_col = col;
        }
        self.clamp_cursor();
        true
    }

    pub fn clamp_cursor(&mut self) {
        let max_line = self.line_count().saturating_sub(1);
        self.cursor_line = self.cursor_line.min(max_line);
        let line_len = self.line_char_len(self.cursor_line);
        self.cursor_col = self.cursor_col.min(line_len);
    }

    pub fn set_cursor(&mut self, line: usize, col: usize) {
        self.cursor_line = line;
        self.cursor_col = col;
        self.clamp_cursor();
    }

    /// Move cursor to the end of `line` (clamped to valid range).
    pub fn select_line(&mut self, line: usize) {
        let max_line = self.line_count().saturating_sub(1);
        self.cursor_line = line.min(max_line);
        self.cursor_col = self.line_char_len(self.cursor_line);
    }

    /// Insert arbitrary UTF-8 text (single character, Tab spaces, or multi-line paste) at cursor.
    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = normalize_line_endings(text);
        self.clamp_cursor();
        self.push_undo();
        let offset = self.cursor_byte_offset();
        self.content.insert_str(offset, &normalized);
        if normalized.contains('\n') {
            let added_newlines = normalized.bytes().filter(|&b| b == b'\n').count();
            self.cursor_line += added_newlines;
            let tail = normalized.rsplit('\n').next().unwrap_or("");
            self.cursor_col = tail.chars().count();
        } else {
            self.cursor_col += normalized.chars().count();
        }
        self.dirty = true;
    }

    /// Insert a newline at the cursor position.
    pub fn insert_newline(&mut self) {
        self.insert_text("\n");
    }

    /// Delete one character before the cursor (joining lines if at column 0).
    pub fn backspace(&mut self) -> bool {
        self.clamp_cursor();
        let offset = self.cursor_byte_offset();
        if offset == 0 {
            return false;
        }
        let Some((prev_start, prev_ch)) = self.content[..offset].char_indices().next_back() else {
            return false;
        };
        self.push_undo();
        if prev_ch == '\n' {
            let target_line = self.cursor_line.saturating_sub(1);
            let prev_line_len = self.line_char_len(target_line);
            self.content.remove(prev_start);
            self.cursor_line = target_line;
            self.cursor_col = prev_line_len;
        } else {
            self.content.remove(prev_start);
            self.cursor_col = self.cursor_col.saturating_sub(1);
        }
        self.dirty = true;
        true
    }

    /// Delete one character after the cursor (joining the next line if at end of line).
    pub fn delete_forward(&mut self) -> bool {
        self.clamp_cursor();
        let offset = self.cursor_byte_offset();
        if offset >= self.content.len() {
            return false;
        }
        self.push_undo();
        self.content.remove(offset);
        self.dirty = true;
        self.clamp_cursor();
        true
    }

    pub fn move_up(&mut self) {
        self.cursor_line = self.cursor_line.saturating_sub(1);
        self.clamp_cursor();
    }

    pub fn move_down(&mut self) {
        let max_line = self.line_count().saturating_sub(1);
        if self.cursor_line < max_line {
            self.cursor_line += 1;
        }
        self.clamp_cursor();
    }

    pub fn move_left(&mut self) {
        self.clamp_cursor();
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.line_char_len(self.cursor_line);
        }
    }

    pub fn move_right(&mut self) {
        self.clamp_cursor();
        let line_len = self.line_char_len(self.cursor_line);
        if self.cursor_col < line_len {
            self.cursor_col += 1;
        } else if self.cursor_line + 1 < self.line_count() {
            self.cursor_line += 1;
            self.cursor_col = 0;
        }
    }

    pub fn move_line_start(&mut self) {
        self.cursor_col = 0;
    }

    pub fn move_line_end(&mut self) {
        self.clamp_cursor();
        self.cursor_col = self.line_char_len(self.cursor_line);
    }

    pub fn move_page_up(&mut self, step: usize) {
        self.cursor_line = self.cursor_line.saturating_sub(step);
        self.clamp_cursor();
    }

    pub fn move_page_down(&mut self, step: usize) {
        let max_line = self.line_count().saturating_sub(1);
        self.cursor_line = (self.cursor_line + step).min(max_line);
        self.clamp_cursor();
    }

    pub fn mark_saved(&mut self, path: PathBuf) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            self.title = name.to_string();
        }
        self.path = Some(path);
        self.dirty = false;
    }

    fn line_char_len(&self, line_idx: usize) -> usize {
        self.content
            .split('\n')
            .nth(line_idx)
            .map_or(0, |l| l.chars().count())
    }

    fn cursor_byte_offset(&self) -> usize {
        let mut byte_offset = 0;
        for (idx, line) in self.content.split('\n').enumerate() {
            if idx == self.cursor_line {
                let col_bytes = line
                    .char_indices()
                    .nth(self.cursor_col)
                    .map_or(line.len(), |(b, _)| b);
                return byte_offset + col_bytes;
            }
            byte_offset += line.len() + 1;
        }
        self.content.len()
    }
}

/// Normalize CRLF and stray CR line endings to LF.
fn normalize_line_endings(raw: &str) -> String {
    if raw.contains('\r') {
        raw.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        raw.to_string()
    }
}

fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.contains(&0) {
        return true;
    }
    let sample = &bytes[..bytes.len().min(8192)];
    if sample.is_empty() {
        return false;
    }
    let suspicious = sample
        .iter()
        .filter(|&&b| b < 0x09 || ((0x0E..0x20).contains(&b) && b != 0x1B))
        .count();
    suspicious * 10 > sample.len()
}

/// Safely open a UTF-8 text file from disk, capped at 2 MiB and guarded against binary bytes.
pub fn open_file(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法访问 {}: {e}", path.display()))?;
    if meta.is_dir() {
        return Err(format!("无法直接打开目录: {}", path.display()));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "文件过大（{}），文本编辑器安全上限为 2 MB",
            files::format_bytes(meta.len())
        ));
    }

    let bytes = fs::read(path).map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!(
            "文件过大（{}），文本编辑器安全上限为 2 MB",
            files::format_bytes(bytes.len() as u64)
        ));
    }
    if looks_binary(&bytes) {
        return Err(format!("检测到二进制内容，已阻止打开: {}", path.display()));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("文件不是有效的 UTF-8 文本: {}", path.display()))?;
    Ok(normalize_line_endings(&text))
}

/// Atomically save UTF-8 text to `path` via a same-directory temporary file and rename.
pub fn save_file(path: &Path, content: &str) -> Result<(), String> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if parent != Path::new(".") && !parent.exists() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("无法创建目录 {}: {e}", parent.display()))?;
    }

    let mut temp = NamedTempFile::new_in(parent)
        .map_err(|e| format!("无法创建临时文件 {}: {e}", parent.display()))?;
    temp.write_all(content.as_bytes())
        .map_err(|e| format!("写入文件失败 {}: {e}", path.display()))?;
    temp.flush()
        .map_err(|e| format!("刷新写入缓冲失败 {}: {e}", path.display()))?;
    temp.persist(path)
        .map_err(|e| format!("原子保存失败 {}: {}", path.display(), e.error))?;
    Ok(())
}

/// Default persistence file for recently opened documents (`~/.local/share/tandem/editor-recent.json`).
pub fn recent_files_path() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| files::home_dir().join(".local/share"))
        .join("tandem")
        .join("editor-recent.json")
}

/// Load recently opened file paths from a JSON file, deduplicated and capped.
pub fn load_recent_from(path: &Path) -> Vec<PathBuf> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<Vec<PathBuf>>(&raw) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in parsed {
        if !item.as_os_str().is_empty() && seen.insert(item.clone()) {
            out.push(item);
            if out.len() >= MAX_RECENT_FILES {
                break;
            }
        }
    }
    out
}

/// Persist recently opened file paths atomically as JSON.
pub fn save_recent_to(path: &Path, items: &[PathBuf]) -> Result<(), String> {
    let capped: Vec<&PathBuf> = items.iter().take(MAX_RECENT_FILES).collect();
    let json = serde_json::to_string_pretty(&capped)
        .map_err(|e| format!("序列化最近文件列表失败: {e}"))?;
    save_file(path, &json)
}

/// Move `path` to the front of `recent`, deduplicating and enforcing `MAX_RECENT_FILES`.
pub fn record_recent(recent: &mut Vec<PathBuf>, path: PathBuf) {
    recent.retain(|existing| existing != &path);
    recent.insert(0, path);
    recent.truncate(MAX_RECENT_FILES);
}

/// Expand leading `~` or `~/` against the current user's home directory.
pub fn expand_user_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return files::home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return files::home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

/// Render `path` compactly with leading `~/` when under `home`.
pub fn display_compact_path(path: &Path, home: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(home) {
        if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        }
    } else {
        path.display().to_string()
    }
}

fn is_quick_open_candidate(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return false;
    }
    if detect_language(path) != FileLanguage::PlainText {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "txt" | "log" | "csv"))
}

fn push_quick_open_if_valid(
    found: &mut Vec<PathBuf>,
    seen: &mut HashSet<PathBuf>,
    limit: usize,
    candidate: PathBuf,
) {
    if found.len() < limit
        && is_quick_open_candidate(&candidate)
        && seen.insert(candidate.clone())
    {
        found.push(candidate);
    }
}

/// Discover editable documents and common config files under `home` for quick access.
pub fn discover_quick_open_files(home: &Path, limit: usize) -> Vec<PathBuf> {
    if limit == 0 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut seen = HashSet::new();

    for dotfile in [
        ".bashrc",
        ".zshrc",
        ".profile",
        ".gitconfig",
        ".config/tandem/shell.json",
        ".config/niri/config.kdl",
    ] {
        push_quick_open_if_valid(&mut found, &mut seen, limit, home.join(dotfile));
    }

    for subdir in ["Documents", "Notes", "Desktop", ".config/tandem"] {
        if found.len() >= limit {
            break;
        }
        let dir = home.join(subdir);
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if found.len() >= limit {
                break;
            }
            push_quick_open_if_valid(&mut found, &mut seen, limit, child);
        }
    }

    if found.len() < limit && let Ok(entries) = fs::read_dir(home) {
        let mut top: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        top.sort();
        for child in top {
            if found.len() >= limit {
                break;
            }
            let hidden = child
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'));
            if !hidden {
                push_quick_open_if_valid(&mut found, &mut seen, limit, child);
            }
        }
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_save_round_trip_with_crlf_normalization() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("notes/sub/readme.md");
        let payload = "# TandemOS 文本编辑器\r\n第二行内容\r\n第三行";

        save_file(&nested, payload).unwrap();
        let opened = open_file(&nested).unwrap();
        assert_eq!(opened, "# TandemOS 文本编辑器\n第二行内容\n第三行");

        // Overwrite atomically and verify clean replacement
        save_file(&nested, "已更新内容\n").unwrap();
        assert_eq!(open_file(&nested).unwrap(), "已更新内容\n");
    }

    #[test]
    fn open_file_rejects_binary_oversized_and_directory() {
        let dir = tempfile::tempdir().unwrap();

        let bin_path = dir.path().join("binary.dat");
        fs::write(&bin_path, b"hello\0world").unwrap();
        let err = open_file(&bin_path).unwrap_err();
        assert!(err.contains("二进制"));

        let bad_utf8 = dir.path().join("invalid.txt");
        fs::write(&bad_utf8, [0xFF_u8, 0xFE, 0x80, 0x81]).unwrap();
        let err = open_file(&bad_utf8).unwrap_err();
        assert!(err.contains("UTF-8"));

        let big_path = dir.path().join("huge.txt");
        let big_bytes = vec![b'a'; (MAX_FILE_BYTES as usize) + 1];
        fs::write(&big_path, big_bytes).unwrap();
        let err = open_file(&big_path).unwrap_err();
        assert!(err.contains("2 MB"));

        let dir_err = open_file(dir.path()).unwrap_err();
        assert!(dir_err.contains("目录"));
    }

    #[test]
    fn undo_redo_and_64_snapshot_bound() {
        let mut doc = EditorDocument::new_untitled(1, 1);
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        doc.insert_text("第一段");
        doc.insert_newline();
        doc.insert_text("第二段");
        assert_eq!(doc.content, "第一段\n第二段");
        assert!(doc.dirty);
        assert!(doc.can_undo());

        assert!(doc.undo());
        assert_eq!(doc.content, "第一段\n");
        assert!(doc.can_redo());

        assert!(doc.undo());
        assert_eq!(doc.content, "第一段");

        assert!(doc.redo());
        assert_eq!(doc.content, "第一段\n");

        // Editing after undo clears redo history
        doc.insert_text("新分支");
        assert!(!doc.can_redo());
        assert_eq!(doc.content, "第一段\n新分支");

        // Bounded to MAX_UNDO_SNAPSHOTS (64)
        for i in 0..80 {
            doc.insert_text(&format!("{i}"));
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO_SNAPSHOTS);
    }

    #[test]
    fn editing_operations_multiline_utf8_and_cursor() {
        let mut doc = EditorDocument::new_untitled(2, 2);
        assert_eq!(doc.title, "未命名 2");

        doc.insert_text("你好世界");
        assert_eq!((doc.cursor_line, doc.cursor_col), (0, 4));

        doc.move_left();
        doc.move_left();
        assert_eq!((doc.cursor_line, doc.cursor_col), (0, 2));

        doc.insert_newline();
        assert_eq!(doc.content, "你好\n世界");
        assert_eq!((doc.cursor_line, doc.cursor_col), (1, 0));

        // Backspace at start of line 1 joins back onto line 0
        assert!(doc.backspace());
        assert_eq!(doc.content, "你好世界");
        assert_eq!((doc.cursor_line, doc.cursor_col), (0, 2));

        // Delete forward removes '世'
        assert!(doc.delete_forward());
        assert_eq!(doc.content, "你好界");

        doc.move_line_start();
        assert!(!doc.backspace());
        doc.move_line_end();
        assert!(!doc.delete_forward());

        doc.insert_text("\n第二行\n第三行");
        assert_eq!(doc.line_count(), 3);
        doc.move_up();
        assert_eq!(doc.cursor_line, 1);
        doc.move_down();
        assert_eq!(doc.cursor_line, 2);
        doc.move_page_up(10);
        assert_eq!(doc.cursor_line, 0);
        doc.move_page_down(10);
        assert_eq!(doc.cursor_line, 2);
    }

    #[test]
    fn find_matches_case_insensitive_and_unicode() {
        let text = "Hello TandemOS\nhello world HELLO\n你好 Tandem 编辑器\naaaa";
        assert!(find_matches(text, "").is_empty());

        let hits = find_matches(text, "hello");
        assert_eq!(hits.len(), 3);
        assert_eq!((hits[0].line, hits[0].col, hits[0].len), (0, 0, 5));
        assert_eq!((hits[1].line, hits[1].col, hits[1].len), (1, 0, 5));
        assert_eq!((hits[2].line, hits[2].col, hits[2].len), (1, 12, 5));

        let cjk = find_matches(text, "tandem");
        assert_eq!(cjk.len(), 2);
        assert_eq!((cjk[1].line, cjk[1].col, cjk[1].len), (2, 3, 6));

        // Non-overlapping scanning
        let non_overlap = find_matches(text, "aa");
        assert_eq!(non_overlap.len(), 2);
        assert_eq!((non_overlap[0].col, non_overlap[1].col), (0, 2));
    }

    #[test]
    fn language_detection_extensions_and_dotfiles() {
        assert_eq!(detect_language(Path::new("main.rs")), FileLanguage::Rust);
        assert_eq!(detect_language(Path::new("LIB.RS")), FileLanguage::Rust);
        assert_eq!(
            detect_language(Path::new("index.tsx")),
            FileLanguage::TypeScript
        );
        assert_eq!(detect_language(Path::new("script.py")), FileLanguage::Python);
        assert_eq!(detect_language(Path::new("deploy.sh")), FileLanguage::Shell);
        assert_eq!(detect_language(Path::new(".bashrc")), FileLanguage::Shell);
        assert_eq!(
            detect_language(Path::new("README.MD")),
            FileLanguage::Markdown
        );
        assert_eq!(detect_language(Path::new("data.json")), FileLanguage::Json);
        assert_eq!(detect_language(Path::new("Cargo.toml")), FileLanguage::Toml);
        assert_eq!(
            detect_language(Path::new("config.kdl")),
            FileLanguage::Config
        );
        assert_eq!(
            detect_language(Path::new(".gitconfig")),
            FileLanguage::Config
        );
        assert_eq!(
            detect_language(Path::new("notes.txt")),
            FileLanguage::PlainText
        );
    }

    #[test]
    fn document_stats_and_line_tones() {
        let empty = compute_stats("");
        assert_eq!(
            empty,
            DocumentStats {
                lines: 1,
                words: 0,
                chars: 0,
                bytes: 0,
            }
        );

        let sample = "hello 世界\n第二行 ok";
        let stats = compute_stats(sample);
        assert_eq!(stats.lines, 2);
        assert_eq!(stats.words, 4);
        assert_eq!(stats.chars, sample.chars().count());
        assert_eq!(stats.bytes, sample.len());

        assert_eq!(line_tone(FileLanguage::Rust, "  // comment"), LineTone::Comment);
        assert_eq!(line_tone(FileLanguage::Markdown, "## Title"), LineTone::Heading);
        assert_eq!(line_tone(FileLanguage::Toml, "[package]"), LineTone::Section);
        assert_eq!(line_tone(FileLanguage::Shell, "#!/bin/bash"), LineTone::Section);
        assert_eq!(line_tone(FileLanguage::Shell, "# note"), LineTone::Comment);
    }

    #[test]
    fn recent_files_persistence_dedup_and_cap() {
        let dir = tempfile::tempdir().unwrap();
        let store_path = dir.path().join("tandem/editor-recent.json");

        // Missing file loads cleanly as empty
        assert!(load_recent_from(&store_path).is_empty());

        let mut recent = Vec::new();
        for i in 0..15 {
            record_recent(&mut recent, PathBuf::from(format!("/tmp/file-{i}.rs")));
        }
        assert_eq!(recent.len(), MAX_RECENT_FILES);
        assert_eq!(recent[0], PathBuf::from("/tmp/file-14.rs"));

        // Re-recording an older entry moves it to front without duplicating
        record_recent(&mut recent, PathBuf::from("/tmp/file-10.rs"));
        assert_eq!(recent.len(), MAX_RECENT_FILES);
        assert_eq!(recent[0], PathBuf::from("/tmp/file-10.rs"));

        save_recent_to(&store_path, &recent).unwrap();
        let reloaded = load_recent_from(&store_path);
        assert_eq!(reloaded, recent);
    }

    #[test]
    fn quick_open_discovery_and_compact_paths() {
        let fake_home = tempfile::tempdir().unwrap();
        let bashrc = fake_home.path().join(".bashrc");
        let docs_dir = fake_home.path().join("Documents");
        fs::create_dir_all(&docs_dir).unwrap();
        let note = docs_dir.join("plan.md");
        let binary_img = docs_dir.join("photo.png");

        fs::write(&bashrc, "export PATH=$PATH\n").unwrap();
        fs::write(&note, "# Plan\n").unwrap();
        fs::write(&binary_img, [0x89, 0x50, 0x4E, 0x47]).unwrap();

        let discovered = discover_quick_open_files(fake_home.path(), 8);
        assert!(discovered.contains(&bashrc));
        assert!(discovered.contains(&note));
        assert!(!discovered.contains(&binary_img));

        assert_eq!(
            display_compact_path(&note, fake_home.path()),
            "~/Documents/plan.md"
        );
        assert_eq!(
            display_compact_path(Path::new("/etc/hosts"), fake_home.path()),
            "/etc/hosts"
        );
        assert_eq!(
            expand_user_path("~/demo.rs"),
            files::home_dir().join("demo.rs")
        );
    }
}
