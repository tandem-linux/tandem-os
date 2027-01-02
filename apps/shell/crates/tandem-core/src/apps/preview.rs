//! Backend domain service for TandemOS `preview` (`通用预览`) built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) providing:
//! - Extension-based file kind classification (`PreviewKind`)
//! - Poppler-backed PDF metadata (`pdfinfo`), page text extraction (`pdftotext`),
//!   optional PNG rasterization (`pdftoppm`), and multi-page text search
//! - Pure-Rust image header dimension/format parser (PNG/JPEG/GIF/WebP/BMP/ICO/SVG)
//! - Bounded UTF-8 lossy-safe Text/Markdown document loader (up to 512 KiB)
//! - Recent previewable file discovery across `~/Documents`, `~/Pictures`, `~/Downloads`
//! - Zoom scale state helper (`ZoomMode`)

use crate::{
    files,
    system_status::{CommandError, command_with_timeout},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

/// Maximum bytes loaded for built-in Text / Markdown preview (512 KiB).
pub const MAX_TEXT_PREVIEW_BYTES: usize = 512 * 1024;

/// Default rasterization DPI for PDF page preview via `pdftoppm`.
pub const PDF_RENDER_DPI: u32 = 130;

/// Discrete zoom percentages for interactive scaling (`25%` to `400%`).
pub const ZOOM_STEPS: &[f32] = &[0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

const IMAGE_HEADER_READ_BYTES: u64 = 64 * 1024;
const MAX_RECENT_SCAN_DIRS: usize = 80;
const MAX_RECENT_SCAN_DEPTH: usize = 2;
const MAX_PDF_SEARCH_PAGES: u32 = 30;

/// File kind supported by TandemOS Universal Preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewKind {
    Pdf,
    Image,
    Markdown,
    Text,
    Unsupported,
}

impl PreviewKind {
    /// Classify a file kind from an extension string (with or without leading `.`).
    pub fn from_extension(ext: &str) -> Self {
        let cleaned = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        match cleaned.as_str() {
            "pdf" => Self::Pdf,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => Self::Image,
            "md" | "markdown" | "mdx" => Self::Markdown,
            "txt" | "rs" | "toml" | "json" | "yaml" | "yml" | "xml" | "html" | "htm" | "css"
            | "js" | "ts" | "tsx" | "jsx" | "py" | "sh" | "bash" | "zsh" | "c" | "h" | "cpp"
            | "hpp" | "go" | "java" | "kt" | "sql" | "ini" | "cfg" | "conf" | "log" | "csv"
            | "env" | "desktop" | "service" | "lua" | "nix" => Self::Text,
            _ => Self::Unsupported,
        }
    }

    /// Classify a file kind from its filesystem path extension.
    pub fn from_path(path: &Path) -> Self {
        path.extension()
            .and_then(|e| e.to_str())
            .map_or(Self::Unsupported, Self::from_extension)
    }

    /// Compact uppercase badge text (`PDF` / `IMG` / `MD` / `TXT` / `FILE`).
    pub fn badge(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Image => "IMG",
            Self::Markdown => "MD",
            Self::Text => "TXT",
            Self::Unsupported => "FILE",
        }
    }

    /// Human-readable Chinese label for UI display.
    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF 文档",
            Self::Image => "图像",
            Self::Markdown => "Markdown",
            Self::Text => "纯文本",
            Self::Unsupported => "暂不支持",
        }
    }

    pub fn is_previewable(self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

/// Interactive zoom state for visual image and rendered PDF previews.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ZoomMode {
    #[default]
    Fit,
    Custom(f32),
}

impl ZoomMode {
    pub fn is_fit(self) -> bool {
        matches!(self, Self::Fit)
    }

    pub fn reset_actual() -> Self {
        Self::Custom(1.0)
    }

    /// Compute the effective scale factor given natural content size and viewport space.
    /// In `Fit` mode, large media scales down to fit without upscaling small images past `100%`.
    pub fn effective_scale(
        self,
        natural_w: f32,
        natural_h: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) -> f32 {
        match self {
            Self::Custom(scale) => scale.clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1]),
            Self::Fit => {
                if natural_w <= 0.0 || natural_h <= 0.0 || viewport_w <= 0.0 || viewport_h <= 0.0 {
                    return 1.0;
                }
                let fit = (viewport_w / natural_w).min(viewport_h / natural_h);
                fit.clamp(0.1, 1.0)
            }
        }
    }

    pub fn zoom_in(self, current_scale: f32) -> Self {
        let next = ZOOM_STEPS
            .iter()
            .copied()
            .find(|&step| step > current_scale + 0.01)
            .unwrap_or(ZOOM_STEPS[ZOOM_STEPS.len() - 1]);
        Self::Custom(next)
    }

    pub fn zoom_out(self, current_scale: f32) -> Self {
        let prev = ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&step| step < current_scale - 0.01)
            .unwrap_or(ZOOM_STEPS[0]);
        Self::Custom(prev)
    }

    pub fn percent_label(self, effective_scale: f32) -> String {
        format!("{}%", (effective_scale * 100.0).round() as u32)
    }
}

/// Parsed metadata emitted by Poppler's `pdfinfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub pages: u32,
    pub page_size: Option<String>,
    pub encrypted: bool,
    pub pdf_version: Option<String>,
}

/// High-level inspection result for a PDF file on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfDocumentInfo {
    pub path: PathBuf,
    pub file_size: u64,
    pub metadata: PdfMetadata,
    pub pdfinfo_available: bool,
}

/// Single line match returned by `search_text_matches`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMatchLine {
    /// 1-indexed line number within the document or page.
    pub line_number: usize,
    pub content: String,
    pub match_count: usize,
}

/// Page-level search summary across a multi-page PDF document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfPageHit {
    /// 1-indexed PDF page number.
    pub page: u32,
    pub match_count: usize,
    pub first_line: usize,
    pub preview_line: String,
}

/// Basic image inspection metadata parsed without unsafe code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub path: PathBuf,
    pub file_size: u64,
    pub format: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl ImageInfo {
    pub fn dimensions_label(&self) -> Option<String> {
        match (self.width, self.height) {
            (Some(w), Some(h)) => Some(format!("{w} × {h}")),
            _ => None,
        }
    }
}

/// Bounded UTF-8 safe Text / Markdown document loaded from disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextDocument {
    pub path: PathBuf,
    pub kind: PreviewKind,
    pub file_size: u64,
    pub content: String,
    pub truncated: bool,
    pub line_count: usize,
    pub word_count: usize,
    pub char_count: usize,
}

/// Entry discovered in the user's recent previewable directories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewFileItem {
    pub name: String,
    pub path: PathBuf,
    pub kind: PreviewKind,
    pub size: u64,
    pub modified_secs: u64,
    pub source_dir: String,
}

/// Resolve a user-typed path string, trimming quotes and expanding leading `~`.
pub fn resolve_input_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    let unquoted = if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    if unquoted == "~" {
        files::home_dir()
    } else if let Some(rest) = unquoted.strip_prefix("~/") {
        files::home_dir().join(rest)
    } else {
        PathBuf::from(unquoted)
    }
}

/// Parse key-value stdout emitted by Poppler's `pdfinfo`.
pub fn parse_pdfinfo(output: &str) -> PdfMetadata {
    let mut meta = PdfMetadata::default();
    for line in output.lines() {
        let Some((raw_key, raw_val)) = line.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim();
        match key.as_str() {
            "title" if !val.is_empty() => meta.title = Some(val.to_string()),
            "author" if !val.is_empty() => meta.author = Some(val.to_string()),
            "pages" => {
                if let Some(token) = val.split_whitespace().next()
                    && let Ok(pages) = token.parse::<u32>()
                {
                    meta.pages = pages;
                }
            }
            "page size" if !val.is_empty() => meta.page_size = Some(val.to_string()),
            "encrypted" => {
                meta.encrypted = val.to_ascii_lowercase().starts_with("yes");
            }
            "pdf version" if !val.is_empty() => meta.pdf_version = Some(val.to_string()),
            _ => {}
        }
    }
    meta
}

/// Inspect a PDF file using `pdfinfo` with a magic-header fallback if `pdfinfo` is unavailable.
pub fn inspect_pdf(path: &Path) -> Result<PdfDocumentInfo, String> {
    let fs_meta = fs::metadata(path).map_err(|e| format!("无法访问 PDF 文件：{e}"))?;
    if fs_meta.is_dir() {
        return Err("目标路径是目录，不是 PDF 文件".into());
    }
    let file_size = fs_meta.len();
    let path_str = path
        .to_str()
        .ok_or_else(|| "文件路径包含无效 UTF-8 字符".to_string())?;

    match command_with_timeout("pdfinfo", &[path_str], Duration::from_secs(3)) {
        Ok(out) => {
            let mut metadata = parse_pdfinfo(&out.stdout);
            if metadata.pages == 0 {
                metadata.pages = 1;
            }
            Ok(PdfDocumentInfo {
                path: path.to_path_buf(),
                file_size,
                metadata,
                pdfinfo_available: true,
            })
        }
        Err(CommandError::Unavailable(_)) => {
            let mut header = [0u8; 64];
            let mut f = File::open(path).map_err(|e| format!("无法打开 PDF 文件：{e}"))?;
            let n = f
                .read(&mut header)
                .map_err(|e| format!("读取 PDF 文件头失败：{e}"))?;
            let slice = &header[..n];
            if !slice.starts_with(b"%PDF-") {
                return Err("文件内容不是有效的 PDF 文档".into());
            }
            let version = std::str::from_utf8(&slice[5..])
                .ok()
                .and_then(|s| s.lines().next())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            Ok(PdfDocumentInfo {
                path: path.to_path_buf(),
                file_size,
                metadata: PdfMetadata {
                    pages: 1,
                    pdf_version: version,
                    ..Default::default()
                },
                pdfinfo_available: false,
            })
        }
        Err(err) => Err(format!("读取 PDF 元数据失败：{err}")),
    }
}

/// Extract text for a single 1-indexed PDF page via `pdftotext -f <page> -l <page> <path> -`.
pub fn extract_pdf_page_text(path: &Path, page: u32) -> Result<String, String> {
    let page = page.max(1);
    let page_s = page.to_string();
    let path_str = path
        .to_str()
        .ok_or_else(|| "文件路径包含无效 UTF-8 字符".to_string())?;
    match command_with_timeout(
        "pdftotext",
        &["-f", &page_s, "-l", &page_s, path_str, "-"],
        Duration::from_secs(4),
    ) {
        Ok(out) => {
            let cleaned = out
                .stdout
                .replace("\r\n", "\n")
                .trim_end_matches('\u{000C}')
                .to_string();
            Ok(cleaned)
        }
        Err(CommandError::Unavailable(_)) => {
            Err("未检测到 pdftotext（poppler-utils），无法提取 PDF 文本".into())
        }
        Err(err) => Err(format!("提取第 {page} 页文本失败：{err}")),
    }
}

/// Rasterize a single 1-indexed PDF page to PNG inside `output_dir` via `pdftoppm`.
pub fn render_pdf_page_png(path: &Path, page: u32, output_dir: &Path) -> Result<PathBuf, String> {
    let page = page.max(1);
    let page_s = page.to_string();
    let dpi_s = PDF_RENDER_DPI.to_string();
    let path_str = path
        .to_str()
        .ok_or_else(|| "文件路径包含无效 UTF-8 字符".to_string())?;
    let prefix = output_dir.join(format!("page_{page}"));
    let prefix_str = prefix
        .to_str()
        .ok_or_else(|| "临时渲染目录路径无效".to_string())?;

    match command_with_timeout(
        "pdftoppm",
        &[
            "-png",
            "-r",
            &dpi_s,
            "-f",
            &page_s,
            "-l",
            &page_s,
            "-singlefile",
            path_str,
            prefix_str,
        ],
        Duration::from_secs(5),
    ) {
        Ok(_) => {
            let png_path = output_dir.join(format!("page_{page}.png"));
            if png_path.is_file() {
                Ok(png_path)
            } else {
                Err(format!("pdftoppm 未生成第 {page} 页图像"))
            }
        }
        Err(CommandError::Unavailable(_)) => Err("未检测到 pdftoppm（poppler-utils）".into()),
        Err(err) => Err(format!("渲染第 {page} 页失败：{err}")),
    }
}

/// Rasterize a PDF page into in-memory PNG bytes using an auto-cleaned temporary directory.
pub fn render_pdf_page_to_png_bytes(path: &Path, page: u32) -> Result<Vec<u8>, String> {
    let dir = tempfile::tempdir().map_err(|e| format!("创建临时目录失败：{e}"))?;
    let png_path = render_pdf_page_png(path, page, dir.path())?;
    fs::read(&png_path).map_err(|e| format!("读取渲染页面图像失败：{e}"))
}

/// Search `content` line-by-line (case-insensitive) and return all matching lines with counts.
pub fn search_text_matches(content: &str, query: &str) -> Vec<TextMatchLine> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let count = line.to_lowercase().matches(&needle).count();
        if count > 0 {
            matches.push(TextMatchLine {
                line_number: idx + 1,
                content: line.to_string(),
                match_count: count,
            });
        }
    }
    matches
}

/// Sum total keyword occurrences across all matched lines.
pub fn count_total_matches(matches: &[TextMatchLine]) -> usize {
    matches.iter().map(|m| m.match_count).sum()
}

/// Search form-feed (`\x0c`) delimited paginated PDF text and summarize hits per page.
pub fn search_paginated_text(pages_text: &str, query: &str) -> Vec<PdfPageHit> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (idx, page_body) in pages_text.split('\u{000C}').enumerate() {
        let line_hits = search_text_matches(page_body, query);
        if let Some(first) = line_hits.first() {
            hits.push(PdfPageHit {
                page: (idx + 1) as u32,
                match_count: count_total_matches(&line_hits),
                first_line: first.line_number,
                preview_line: first.content.trim().to_string(),
            });
        }
    }
    hits
}

/// Search across up to `MAX_PDF_SEARCH_PAGES` pages of a PDF via `pdftotext`.
pub fn search_pdf_pages(
    path: &Path,
    total_pages: u32,
    query: &str,
) -> Result<Vec<PdfPageHit>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let last_page = total_pages.clamp(1, MAX_PDF_SEARCH_PAGES);
    let last_s = last_page.to_string();
    let path_str = path
        .to_str()
        .ok_or_else(|| "文件路径包含无效 UTF-8 字符".to_string())?;

    match command_with_timeout(
        "pdftotext",
        &["-f", "1", "-l", &last_s, path_str, "-"],
        Duration::from_secs(4),
    ) {
        Ok(out) => Ok(search_paginated_text(&out.stdout, query)),
        Err(CommandError::OutputLimit(_)) => {
            // Dense PDF exceeded single-shot stdout cap: fall back to scanning first 12 pages individually.
            let mut hits = Vec::new();
            for page in 1..=last_page.min(12) {
                if let Ok(text) = extract_pdf_page_text(path, page) {
                    let line_hits = search_text_matches(&text, query);
                    if let Some(first) = line_hits.first() {
                        hits.push(PdfPageHit {
                            page,
                            match_count: count_total_matches(&line_hits),
                            first_line: first.line_number,
                            preview_line: first.content.trim().to_string(),
                        });
                    }
                }
            }
            Ok(hits)
        }
        Err(CommandError::Unavailable(_)) => Err("未检测到 pdftotext，无法全文检索 PDF".into()),
        Err(err) => Err(format!("全文检索 PDF 失败：{err}")),
    }
}

/// Inspect image metadata (file size, format, and dimensions via pure header parsing).
pub fn inspect_image(path: &Path) -> Result<ImageInfo, String> {
    let fs_meta = fs::metadata(path).map_err(|e| format!("无法访问图像文件：{e}"))?;
    if fs_meta.is_dir() {
        return Err("目标路径是目录，不是图像文件".into());
    }
    let file_size = fs_meta.len();
    let mut header = Vec::new();
    let file = File::open(path).map_err(|e| format!("无法打开图像文件：{e}"))?;
    file.take(IMAGE_HEADER_READ_BYTES)
        .read_to_end(&mut header)
        .map_err(|e| format!("读取图像文件头失败：{e}"))?;

    if let Some((format, width, height)) = parse_image_header(&header) {
        return Ok(ImageInfo {
            path: path.to_path_buf(),
            file_size,
            format,
            width: Some(width),
            height: Some(height),
        });
    }

    let ext_upper = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_uppercase())
        .unwrap_or_else(|| "IMAGE".into());

    if ext_upper == "SVG" || String::from_utf8_lossy(&header).contains("<svg") {
        let dims = parse_svg_viewbox(&String::from_utf8_lossy(&header));
        return Ok(ImageInfo {
            path: path.to_path_buf(),
            file_size,
            format: "SVG".into(),
            width: dims.map(|(w, _)| w),
            height: dims.map(|(_, h)| h),
        });
    }

    Ok(ImageInfo {
        path: path.to_path_buf(),
        file_size,
        format: ext_upper,
        width: None,
        height: None,
    })
}

/// Pure safe Rust image header parser supporting PNG, GIF, JPEG, BMP, WebP, and ICO.
pub fn parse_image_header(bytes: &[u8]) -> Option<(String, u32, u32)> {
    // PNG: 8-byte signature + IHDR chunk (width at 16..20, height at 20..24)
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        if w > 0 && h > 0 {
            return Some(("PNG".into(), w, h));
        }
    }

    // GIF87a / GIF89a
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u32::from(u16::from_le_bytes(bytes[6..8].try_into().ok()?));
        let h = u32::from(u16::from_le_bytes(bytes[8..10].try_into().ok()?));
        if w > 0 && h > 0 {
            return Some(("GIF".into(), w, h));
        }
    }

    // JPEG: SOI (0xFF 0xD8) followed by marker segments until SOF0..SOF15
    if bytes.len() >= 4
        && bytes[0] == 0xFF
        && bytes[1] == 0xD8
        && let Some((w, h)) = parse_jpeg_dimensions(bytes)
    {
        return Some(("JPEG".into(), w, h));
    }

    // BMP: "BM" + BITMAPINFOHEADER (18..22 width, 22..26 height)
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?).unsigned_abs();
        let h = i32::from_le_bytes(bytes[22..26].try_into().ok()?).unsigned_abs();
        if w > 0 && h > 0 {
            return Some(("BMP".into(), w, h));
        }
    }

    // WebP: RIFF....WEBP + VP8 / VP8L / VP8X
    if bytes.len() >= 30
        && bytes.starts_with(b"RIFF")
        && &bytes[8..12] == b"WEBP"
        && let Some((w, h)) = parse_webp_dimensions(bytes)
    {
        return Some(("WebP".into(), w, h));
    }

    // ICO: 00 00 01 00 + image count >= 1
    if bytes.len() >= 10 && bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        let count = u16::from_le_bytes(bytes[4..6].try_into().ok()?);
        if count >= 1 {
            let w = if bytes[6] == 0 { 256 } else { u32::from(bytes[6]) };
            let h = if bytes[7] == 0 { 256 } else { u32::from(bytes[7]) };
            return Some(("ICO".into(), w, h));
        }
    }

    None
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 1 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;

        // Standalone markers without payload length (RST0..RST7, SOI, EOI, TEM)
        if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes(bytes[i..i + 2].try_into().ok()?));
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 && i + 7 <= bytes.len() {
            let h = u32::from(u16::from_be_bytes(bytes[i + 3..i + 5].try_into().ok()?));
            let w = u32::from(u16::from_be_bytes(bytes[i + 5..i + 7].try_into().ok()?));
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        i += seg_len;
    }
    None
}

fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let chunk = bytes.get(12..16)?;
    match chunk {
        b"VP8X" if bytes.len() >= 30 => {
            let w = (u32::from(bytes[24])
                | (u32::from(bytes[25]) << 8)
                | (u32::from(bytes[26]) << 16))
                + 1;
            let h = (u32::from(bytes[27])
                | (u32::from(bytes[28]) << 8)
                | (u32::from(bytes[29]) << 16))
                + 1;
            Some((w, h))
        }
        b"VP8L" if bytes.len() >= 25 && bytes[20] == 0x2F => {
            let bits = u32::from_le_bytes(bytes[21..25].try_into().ok()?);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Some((w, h))
        }
        b"VP8 " if bytes.len() >= 30 && bytes[23..26] == [0x9D, 0x01, 0x2A] => {
            let w = u32::from(u16::from_le_bytes(bytes[26..28].try_into().ok()?) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes(bytes[28..30].try_into().ok()?) & 0x3FFF);
            if w > 0 && h > 0 {
                Some((w, h))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn parse_svg_viewbox(svg_head: &str) -> Option<(u32, u32)> {
    let pos = svg_head.find("viewBox=")?;
    let rest = &svg_head[pos + 8..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = rest[1..].split(quote).next()?;
    let nums: Vec<f32> = inner
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
        Some((nums[2].round() as u32, nums[3].round() as u32))
    } else {
        None
    }
}

/// Read a Text or Markdown file bounded cleanly to `MAX_TEXT_PREVIEW_BYTES` (512 KiB),
/// using UTF-8 lossy decoding so binary or truncated multi-byte sequences never panic.
pub fn read_text_document(path: &Path) -> Result<TextDocument, String> {
    let fs_meta = fs::metadata(path).map_err(|e| format!("无法访问文本文件：{e}"))?;
    if fs_meta.is_dir() {
        return Err("目标路径是目录，无法作为文档打开".into());
    }
    let file_size = fs_meta.len();
    let file = File::open(path).map_err(|e| format!("无法打开文本文件：{e}"))?;
    let mut buf = Vec::new();
    file.take((MAX_TEXT_PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取文本内容失败：{e}"))?;

    let truncated = buf.len() > MAX_TEXT_PREVIEW_BYTES;
    if truncated {
        buf.truncate(MAX_TEXT_PREVIEW_BYTES);
    }

    let content = String::from_utf8_lossy(&buf).replace("\r\n", "\n");
    let line_count = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };
    let word_count = content.split_whitespace().count();
    let char_count = content.chars().count();
    let kind = PreviewKind::from_path(path);

    Ok(TextDocument {
        path: path.to_path_buf(),
        kind,
        file_size,
        content,
        truncated,
        line_count,
        word_count,
        char_count,
    })
}

/// Discover recent previewable PDFs, images, Markdown, and `.txt` files across
/// `~/Documents`, `~/Pictures`, and `~/Downloads`.
pub fn discover_recent_preview_files(max_results: usize) -> Vec<PreviewFileItem> {
    let home = files::home_dir();
    let roots = [
        ("文档", home.join("Documents")),
        ("图片", home.join("Pictures")),
        ("下载", home.join("Downloads")),
    ];
    discover_preview_files_in(&roots, max_results)
}

/// Discover previewable files within explicit `(label, root_dir)` pairs, sorted newest-first.
pub fn discover_preview_files_in(
    roots: &[(&str, PathBuf)],
    max_results: usize,
) -> Vec<PreviewFileItem> {
    if max_results == 0 {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let mut queue: VecDeque<(&str, PathBuf, usize)> = VecDeque::new();
    for (label, dir) in roots {
        if dir.is_dir() {
            queue.push_back((label, dir.clone(), 0));
        }
    }

    let mut visited_dirs = 0usize;
    while let Some((source_label, dir, depth)) = queue.pop_front() {
        if visited_dirs >= MAX_RECENT_SCAN_DIRS {
            break;
        }
        visited_dirs += 1;

        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                if depth < MAX_RECENT_SCAN_DEPTH {
                    queue.push_back((source_label, path, depth + 1));
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let kind = PreviewKind::from_path(&path);
            let is_recent_candidate = matches!(
                kind,
                PreviewKind::Pdf | PreviewKind::Image | PreviewKind::Markdown
            ) || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
            if !is_recent_candidate || !seen.insert(path.clone()) {
                continue;
            }
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            items.push(PreviewFileItem {
                name,
                path,
                kind,
                size: meta.len(),
                modified_secs,
                source_dir: source_label.to_string(),
            });
        }
    }

    items.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    items.truncate(max_results);
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_preview_kinds_from_extensions() {
        assert_eq!(
            PreviewKind::from_path(Path::new("/tmp/manual.pdf")),
            PreviewKind::Pdf
        );
        assert_eq!(PreviewKind::from_extension(".PDF"), PreviewKind::Pdf);
        assert_eq!(
            PreviewKind::from_path(Path::new("photo.JPG")),
            PreviewKind::Image
        );
        assert_eq!(PreviewKind::from_extension("png"), PreviewKind::Image);
        assert_eq!(PreviewKind::from_extension("webp"), PreviewKind::Image);
        assert_eq!(PreviewKind::from_extension("svg"), PreviewKind::Image);
        assert_eq!(
            PreviewKind::from_path(Path::new("README.md")),
            PreviewKind::Markdown
        );
        assert_eq!(
            PreviewKind::from_extension("MARKDOWN"),
            PreviewKind::Markdown
        );
        assert_eq!(
            PreviewKind::from_path(Path::new("notes.txt")),
            PreviewKind::Text
        );
        assert_eq!(
            PreviewKind::from_path(Path::new("main.rs")),
            PreviewKind::Text
        );
        assert_eq!(
            PreviewKind::from_path(Path::new("archive.tar.gz")),
            PreviewKind::Unsupported
        );
        assert_eq!(
            PreviewKind::from_path(Path::new("no_extension")),
            PreviewKind::Unsupported
        );
        assert_eq!(PreviewKind::Pdf.badge(), "PDF");
        assert_eq!(PreviewKind::Image.badge(), "IMG");
        assert_eq!(PreviewKind::Markdown.badge(), "MD");
        assert_eq!(PreviewKind::Text.badge(), "TXT");
        assert!(PreviewKind::Pdf.is_previewable());
        assert!(!PreviewKind::Unsupported.is_previewable());
    }

    #[test]
    fn parses_poppler_pdfinfo_output() {
        let sample = "\
Title:          TandemOS V4 架构白皮书
Author:         TandemOS Team
Creator:        Typst 0.12
Producer:       Typst
Pages:          28
Encrypted:      yes (print:yes copy:no change:no addNotes:no algorithm:AES)
Page size:      595.28 x 841.89 pts (A4)
File size:      1482910 bytes
PDF version:    1.7
";
        let meta = parse_pdfinfo(sample);
        assert_eq!(meta.title.as_deref(), Some("TandemOS V4 架构白皮书"));
        assert_eq!(meta.author.as_deref(), Some("TandemOS Team"));
        assert_eq!(meta.pages, 28);
        assert_eq!(
            meta.page_size.as_deref(),
            Some("595.28 x 841.89 pts (A4)")
        );
        assert!(meta.encrypted);
        assert_eq!(meta.pdf_version.as_deref(), Some("1.7"));
    }

    #[test]
    fn parses_unencrypted_and_sparse_pdfinfo_output() {
        let sample = "\
Title:
Author:
Pages:          4
Encrypted:      no
PDF version:    1.5
";
        let meta = parse_pdfinfo(sample);
        assert_eq!(meta.title, None);
        assert_eq!(meta.author, None);
        assert_eq!(meta.pages, 4);
        assert_eq!(meta.page_size, None);
        assert!(!meta.encrypted);
        assert_eq!(meta.pdf_version.as_deref(), Some("1.5"));
    }

    #[test]
    fn searches_text_matches_case_insensitively_and_counts_occurrences() {
        let content = "\
第一行：TandemOS Liquid Glass
第二行：glass 与 GLASS 双次出现
第三行：没有任何命中
第四行：liquid glass 设计规范
";
        let hits = search_text_matches(content, "Glass");
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].line_number, 1);
        assert_eq!(hits[0].match_count, 1);
        assert_eq!(hits[1].line_number, 2);
        assert_eq!(hits[1].match_count, 2);
        assert_eq!(hits[2].line_number, 4);
        assert_eq!(hits[2].match_count, 1);
        assert_eq!(count_total_matches(&hits), 4);

        let zh_hits = search_text_matches(content, "规范");
        assert_eq!(zh_hits.len(), 1);
        assert_eq!(zh_hits[0].line_number, 4);

        assert!(search_text_matches(content, "   ").is_empty());
        assert!(search_text_matches(content, "nonexistent").is_empty());
    }

    #[test]
    fn searches_paginated_pdf_text_across_form_feeds() {
        let pages = "Page one intro\nHello Tandem\u{000C}Page two empty\u{000C}Line A\nTandem tandem\n";
        let hits = search_paginated_text(pages, "tandem");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].page, 1);
        assert_eq!(hits[0].match_count, 1);
        assert_eq!(hits[0].first_line, 2);
        assert_eq!(hits[1].page, 3);
        assert_eq!(hits[1].match_count, 2);
        assert_eq!(hits[1].first_line, 2);
    }

    #[test]
    fn reads_bounded_text_document_and_truncates_over_512kb() {
        let dir = tempfile::tempdir().unwrap();

        // Standard Markdown document with CRLF normalization
        let md_path = dir.path().join("guide.md");
        fs::write(&md_path, "# 标题\r\nhello world\r\nthird line").unwrap();
        let doc = read_text_document(&md_path).unwrap();
        assert_eq!(doc.kind, PreviewKind::Markdown);
        assert!(!doc.truncated);
        assert_eq!(doc.line_count, 3);
        assert_eq!(doc.word_count, 6);
        assert!(!doc.content.contains('\r'));

        // Oversized file (> 512 KiB) including invalid UTF-8 tail bytes
        let big_path = dir.path().join("huge.txt");
        let mut payload = vec![b'a'; MAX_TEXT_PREVIEW_BYTES - 2];
        payload.extend_from_slice(&[0xE4, 0xB8, 0xAD, b'Z', b'Z', b'Z']);
        fs::write(&big_path, &payload).unwrap();

        let big_doc = read_text_document(&big_path).unwrap();
        assert!(big_doc.truncated);
        assert_eq!(big_doc.file_size, payload.len() as u64);
        assert_eq!(big_doc.kind, PreviewKind::Text);
        // Lossy decoding succeeds safely at truncated multi-byte boundary
        assert!(big_doc.content.ends_with('\u{FFFD}'));
    }

    #[test]
    fn parses_synthetic_image_headers_safely() {
        // PNG 1920x1080
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1920u32.to_be_bytes());
        png.extend_from_slice(&1080u32.to_be_bytes());
        assert_eq!(parse_image_header(&png), Some(("PNG".into(), 1920, 1080)));

        // GIF89a 640x480
        let mut gif = Vec::new();
        gif.extend_from_slice(b"GIF89a");
        gif.extend_from_slice(&640u16.to_le_bytes());
        gif.extend_from_slice(&480u16.to_le_bytes());
        assert_eq!(parse_image_header(&gif), Some(("GIF".into(), 640, 480)));

        // JPEG with APP0 + SOF0 (800x600)
        let jpeg: Vec<u8> = vec![
            0xFF, 0xD8, // SOI
            0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, // minimal APP0
            0xFF, 0xC0, 0x00, 0x0B, // SOF0 len=11
            0x08, // precision
            0x02, 0x58, // height = 600
            0x03, 0x20, // width = 800
            0x03, 0x01, 0x11, 0x00,
        ];
        assert_eq!(parse_image_header(&jpeg), Some(("JPEG".into(), 800, 600)));

        // BMP 320x240 (negative top-down height)
        let mut bmp = vec![0u8; 26];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[18..22].copy_from_slice(&320i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-240i32).to_le_bytes());
        assert_eq!(parse_image_header(&bmp), Some(("BMP".into(), 320, 240)));

        // ICO 0x0 => 256x256
        let ico = [0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(parse_image_header(&ico), Some(("ICO".into(), 256, 256)));

        // WebP VP8L 400x300
        let mut webp = vec![0u8; 30];
        webp[0..4].copy_from_slice(b"RIFF");
        webp[8..12].copy_from_slice(b"WEBP");
        webp[12..16].copy_from_slice(b"VP8L");
        webp[20] = 0x2F;
        let packed: u32 = (400 - 1) | ((300 - 1) << 14);
        webp[21..25].copy_from_slice(&packed.to_le_bytes());
        assert_eq!(parse_image_header(&webp), Some(("WebP".into(), 400, 300)));

        // Truncated / unknown bytes return None without panic
        assert_eq!(parse_image_header(b"not an image"), None);
        assert_eq!(parse_image_header(&[0xFF, 0xD8, 0xFF]), None);

        // End-to-end inspect_image on temp PNG & SVG
        let dir = tempfile::tempdir().unwrap();
        let img_path = dir.path().join("sample.png");
        fs::write(&img_path, &png).unwrap();
        let info = inspect_image(&img_path).unwrap();
        assert_eq!(info.format, "PNG");
        assert_eq!(info.width, Some(1920));
        assert_eq!(info.height, Some(1080));
        assert_eq!(info.dimensions_label().as_deref(), Some("1920 × 1080"));

        let svg_path = dir.path().join("diagram.svg");
        fs::write(
            &svg_path,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360"></svg>"#,
        )
        .unwrap();
        let svg_info = inspect_image(&svg_path).unwrap();
        assert_eq!(svg_info.format, "SVG");
        assert_eq!(svg_info.dimensions_label().as_deref(), Some("640 × 360"));
    }

    #[test]
    fn discovers_recent_preview_files_and_filters_hidden_or_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let docs = dir.path().join("Documents");
        let pics = dir.path().join("Pictures");
        let sub = docs.join("specs");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&pics).unwrap();

        fs::write(docs.join("report.pdf"), "%PDF-1.7\n").unwrap();
        fs::write(sub.join("notes.md"), "# Spec").unwrap();
        fs::write(docs.join(".hidden.pdf"), "%PDF-1.7\n").unwrap();
        fs::write(docs.join("archive.zip"), "PK").unwrap();
        fs::write(pics.join("wallpaper.png"), b"\x89PNG\r\n\x1a\n").unwrap();

        let roots = [("文档", docs), ("图片", pics)];
        let found = discover_preview_files_in(&roots, 10);
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(found.len(), 3);
        assert!(names.contains(&"report.pdf"));
        assert!(names.contains(&"notes.md"));
        assert!(names.contains(&"wallpaper.png"));
        assert!(!names.contains(&".hidden.pdf"));
        assert!(!names.contains(&"archive.zip"));

        let limited = discover_preview_files_in(&roots, 2);
        assert_eq!(limited.len(), 2);
    }

    #[test]
    fn zoom_mode_scaling_and_step_transitions() {
        let fit = ZoomMode::Fit;
        assert!(fit.is_fit());
        // Large 2000x1000 image in 1000x800 viewport -> 0.5
        let scale = fit.effective_scale(2000.0, 1000.0, 1000.0, 800.0);
        assert!((scale - 0.5).abs() < 1e-4);
        assert_eq!(fit.percent_label(scale), "50%");

        // Small 200x200 image in 1000x800 viewport stays capped at 100%
        let small = fit.effective_scale(200.0, 200.0, 1000.0, 800.0);
        assert!((small - 1.0).abs() < 1e-4);

        let zoomed_in = fit.zoom_in(0.5);
        assert_eq!(zoomed_in, ZoomMode::Custom(0.75));
        let zoomed_out = zoomed_in.zoom_out(0.75);
        assert_eq!(zoomed_out, ZoomMode::Custom(0.5));
        assert_eq!(ZoomMode::reset_actual(), ZoomMode::Custom(1.0));
    }

    #[test]
    fn resolves_tilde_and_quoted_input_paths() {
        let home = files::home_dir();
        assert_eq!(resolve_input_path("~"), home);
        assert_eq!(
            resolve_input_path("  ~/Documents/a.pdf  "),
            home.join("Documents/a.pdf")
        );
        assert_eq!(
            resolve_input_path("\"/tmp/hello world.md\""),
            PathBuf::from("/tmp/hello world.md")
        );
        assert_eq!(
            resolve_input_path("'~/Pictures/demo.png'"),
            home.join("Pictures/demo.png")
        );
    }
}
