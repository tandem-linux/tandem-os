//! Backend domain service for TandemOS `videos` built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) video library scanner, `ffprobe`
//! JSON metadata parser, native player backend detection & launcher (`mpv`,
//! `vlc`, `ffplay`, `xdg-open`), and persistent playlist / watch-history store
//! at `~/.local/share/tandem/videos-state.json`.

use crate::{
    files::{home_dir, open_with_default_app},
    system_status::command_with_timeout,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    env,
    ffi::{OsStr, OsString},
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Supported video file extensions (lowercase, without leading dot).
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "m4v", "flv", "ts"];

/// Supported external subtitle sidecar extensions (lowercase, without leading dot).
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub"];

/// Quick-select toolbar playback speed presets.
pub const TOOLBAR_SPEED_PRESETS: &[f32] = &[0.75, 1.0, 1.25, 1.5, 2.0];

/// Full playback speed presets exposed in Playback Settings (`0.5x..=2.0x`).
pub const ALL_SPEED_PRESETS: &[f32] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

const MAX_SCAN_DEPTH: usize = 4;
const MAX_SCAN_DIRS: usize = 512;
const MAX_SCAN_ITEMS: usize = 500;
const MAX_WATCH_HISTORY: usize = 60;
const FFPROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Returns `true` if `ext` (with or without a leading `.`) is a supported video extension.
pub fn is_video_extension(ext: &str) -> bool {
    let normalized = ext.trim().trim_start_matches('.');
    VIDEO_EXTENSIONS
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(normalized))
}

/// Returns `true` if `path` has a supported video extension.
pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_video_extension)
}

/// Returns `true` if `path` has a supported external subtitle extension.
pub fn is_subtitle_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            SUBTITLE_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
}

/// Discover matching sidecar subtitle files in the same directory as `video_path`
/// (e.g. `movie.srt`, `movie.zh.ass`, `movie.en.vtt`).
pub fn discover_sidecar_subtitles(video_path: &Path) -> Vec<PathBuf> {
    let Some(parent) = video_path.parent() else {
        return Vec::new();
    };
    let Some(stem) = video_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let stem_lower = stem.to_ascii_lowercase();
    let prefix = format!("{stem_lower}.");
    let Ok(rd) = fs::read_dir(parent) else {
        return Vec::new();
    };

    let mut matches = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !is_subtitle_file(&path) {
            continue;
        }
        let Some(sub_stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let sub_lower = sub_stem.to_ascii_lowercase();
        if sub_lower == stem_lower || sub_lower.starts_with(&prefix) {
            matches.push(path);
        }
    }
    matches.sort();
    matches
}

/// Probed container and stream metadata extracted from `ffprobe` JSON output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoMetadata {
    pub duration_sec: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub bitrate: Option<u64>,
}

impl VideoMetadata {
    /// Human-friendly resolution tier pill (e.g. `4K`, `2K`, `1080p`, `720p`).
    pub fn resolution_badge(&self) -> Option<String> {
        let (w, h) = (self.width.unwrap_or(0), self.height.unwrap_or(0));
        if w == 0 && h == 0 {
            return None;
        }
        let label = if h >= 2160 || w >= 3840 {
            "4K".to_string()
        } else if h >= 1440 || w >= 2560 {
            "2K".to_string()
        } else if h >= 1080 || w >= 1920 {
            "1080p".to_string()
        } else if h >= 720 || w >= 1280 {
            "720p".to_string()
        } else if h >= 480 {
            "480p".to_string()
        } else if h > 0 {
            format!("{h}p")
        } else {
            format!("{w}px")
        };
        Some(label)
    }

    /// Exact pixel dimensions label (e.g. `1920×1080`).
    pub fn resolution_dimensions(&self) -> Option<String> {
        match (self.width, self.height) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w}×{h}")),
            _ => None,
        }
    }

    /// Concise codec pill combining video (and optional audio) codec names.
    pub fn codec_badge(&self) -> Option<String> {
        let video = self.video_codec.as_deref().map(format_codec_name);
        let audio = self.audio_codec.as_deref().map(format_codec_name);
        match (video, audio) {
            (Some(v), Some(a)) => Some(format!("{v} · {a}")),
            (Some(v), None) => Some(v),
            (None, Some(a)) => Some(a),
            (None, None) => None,
        }
    }

    /// Human-readable bitrate label (`Mbps` / `kbps`).
    pub fn bitrate_label(&self) -> Option<String> {
        let bps = self.bitrate?;
        if bps == 0 {
            return None;
        }
        if bps >= 1_000_000 {
            Some(format!("{:.1} Mbps", bps as f64 / 1_000_000.0))
        } else if bps >= 1_000 {
            Some(format!("{} kbps", bps / 1_000))
        } else {
            Some(format!("{bps} bps"))
        }
    }
}

fn format_codec_name(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "h264" | "avc" | "avc1" => "H.264".into(),
        "hevc" | "h265" | "hvc1" | "hev1" => "HEVC".into(),
        "av1" | "av01" => "AV1".into(),
        "vp9" => "VP9".into(),
        "vp8" => "VP8".into(),
        "mpeg4" => "MPEG-4".into(),
        "mpeg2video" => "MPEG-2".into(),
        "aac" => "AAC".into(),
        "opus" => "Opus".into(),
        "flac" => "FLAC".into(),
        "mp3" => "MP3".into(),
        "ac3" => "AC-3".into(),
        "eac3" => "E-AC-3".into(),
        "dts" => "DTS".into(),
        other => other.to_ascii_uppercase(),
    }
}

fn parse_json_f64(value: &Value) -> Option<f64> {
    let parsed = match value {
        Value::Number(num) => num.as_f64(),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("n/a") {
                None
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        _ => None,
    }?;
    (parsed.is_finite() && parsed >= 0.0).then_some(parsed)
}

fn parse_json_u64(value: &Value) -> Option<u64> {
    let parsed = match value {
        Value::Number(num) => num
            .as_u64()
            .or_else(|| num.as_f64().filter(|f| f.is_finite() && *f >= 0.0).map(|f| f as u64)),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("n/a") {
                None
            } else {
                trimmed.parse::<u64>().ok()
            }
        }
        _ => None,
    }?;
    (parsed > 0).then_some(parsed)
}

fn parse_json_u32(value: &Value) -> Option<u32> {
    let val = parse_json_u64(value)?;
    u32::try_from(val).ok().filter(|v| *v > 0)
}

fn parse_non_empty_str(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unknown"))
        .map(ToString::to_string)
}

fn is_attached_pic(stream: &Value) -> bool {
    stream
        .get("disposition")
        .and_then(|d| d.get("attached_pic"))
        .and_then(Value::as_i64)
        == Some(1)
}

/// Parse `ffprobe -v quiet -print_format json -show_format -show_streams` JSON output.
pub fn parse_ffprobe_json(raw: &str) -> Option<VideoMetadata> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let streams = root.get("streams").and_then(Value::as_array);
    let format = root.get("format");

    let video_stream = streams.and_then(|list| {
        list.iter()
            .find(|s| {
                s.get("codec_type").and_then(Value::as_str) == Some("video") && !is_attached_pic(s)
            })
            .or_else(|| {
                list.iter()
                    .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("video"))
            })
    });

    let audio_stream = streams.and_then(|list| {
        list.iter()
            .find(|s| s.get("codec_type").and_then(Value::as_str) == Some("audio"))
    });

    let duration_sec = format
        .and_then(|f| f.get("duration"))
        .and_then(parse_json_f64)
        .or_else(|| video_stream.and_then(|s| s.get("duration")).and_then(parse_json_f64))
        .or_else(|| {
            streams.and_then(|list| {
                list.iter()
                    .find_map(|s| s.get("duration").and_then(parse_json_f64))
            })
        });

    let width = video_stream.and_then(|s| s.get("width")).and_then(parse_json_u32);
    let height = video_stream.and_then(|s| s.get("height")).and_then(parse_json_u32);
    let video_codec = video_stream
        .and_then(|s| s.get("codec_name"))
        .and_then(parse_non_empty_str);
    let audio_codec = audio_stream
        .and_then(|s| s.get("codec_name"))
        .and_then(parse_non_empty_str);

    let bitrate = format
        .and_then(|f| f.get("bit_rate"))
        .and_then(parse_json_u64)
        .or_else(|| video_stream.and_then(|s| s.get("bit_rate")).and_then(parse_json_u64));

    let meta = VideoMetadata {
        duration_sec,
        width,
        height,
        video_codec,
        audio_codec,
        bitrate,
    };

    if meta.duration_sec.is_none()
        && meta.width.is_none()
        && meta.height.is_none()
        && meta.video_codec.is_none()
        && meta.audio_codec.is_none()
        && meta.bitrate.is_none()
    {
        return None;
    }

    Some(meta)
}

/// Probe a local video file using `ffprobe` with a strict timeout.
pub fn probe_video_metadata(path: &Path) -> Option<VideoMetadata> {
    let path_str = path.to_str()?;
    let output = command_with_timeout(
        "ffprobe",
        &[
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            path_str,
        ],
        FFPROBE_TIMEOUT,
    )
    .ok()?;
    parse_ffprobe_json(&output.stdout)
}

/// Returns `true` if `ffprobe` is available in `PATH`.
pub fn ffprobe_available() -> bool {
    env::var_os("PATH")
        .as_deref()
        .is_some_and(|p| executable_in_path(p, "ffprobe"))
}

/// A discovered local video entry in the library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoItem {
    pub path: PathBuf,
    pub title: String,
    pub file_name: String,
    pub extension: String,
    pub source_label: String,
    pub size_bytes: u64,
    pub modified_secs: u64,
    pub metadata: Option<VideoMetadata>,
    pub subtitles: Vec<PathBuf>,
}

/// Default local video library directories (`~/Videos` and `~/Downloads`).
pub fn default_video_dirs() -> Vec<PathBuf> {
    let home = home_dir();
    let mut dirs = Vec::new();
    for candidate in [
        home.join("Videos"),
        home.join("Downloads"),
        home.join("视频"),
        home.join("下载"),
    ] {
        if candidate.is_dir() && !dirs.contains(&candidate) {
            dirs.push(candidate);
        }
    }
    dirs
}

fn friendly_root_label(root: &Path) -> String {
    let raw = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("本地目录");
    match raw {
        "Videos" => "视频 (Videos)".into(),
        "Downloads" => "下载 (Downloads)".into(),
        other => other.to_string(),
    }
}

/// Scan `dirs` recursively (bounded depth, skipping hidden entries and directory symlinks)
/// and return discovered videos sorted by most recently modified first.
pub fn scan_video_library(dirs: &[PathBuf]) -> Vec<VideoItem> {
    let mut items = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut visited_dirs = 0usize;

    for root in dirs {
        if !root.is_dir() {
            continue;
        }
        let root_label = friendly_root_label(root);
        let mut queue = VecDeque::new();
        queue.push_back((root.clone(), 0usize));

        while let Some((dir, depth)) = queue.pop_front() {
            if visited_dirs >= MAX_SCAN_DIRS || items.len() >= MAX_SCAN_ITEMS {
                break;
            }
            visited_dirs += 1;

            let Ok(rd) = fs::read_dir(dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_dir() {
                    if depth < MAX_SCAN_DEPTH {
                        queue.push_back((path, depth + 1));
                    }
                    continue;
                }
                if !ft.is_file() && !(ft.is_symlink() && path.is_file()) {
                    continue;
                }
                if !is_video_file(&path) {
                    continue;
                }

                let dedup_key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if !seen_paths.insert(dedup_key) {
                    continue;
                }

                let meta = fs::metadata(&path).ok();
                let size_bytes = meta.as_ref().map_or(0, |m| m.len());
                let modified_secs = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());

                let title = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&name)
                    .to_string();
                let extension = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();

                let source_label = match path.parent().and_then(|p| p.strip_prefix(root).ok()) {
                    Some(rel) if !rel.as_os_str().is_empty() => {
                        format!("{root_label} / {}", rel.display())
                    }
                    _ => root_label.clone(),
                };

                let subtitles = discover_sidecar_subtitles(&path);
                items.push(VideoItem {
                    path,
                    title,
                    file_name: name,
                    extension,
                    source_label,
                    size_bytes,
                    modified_secs,
                    metadata: None,
                    subtitles,
                });

                if items.len() >= MAX_SCAN_ITEMS {
                    break;
                }
            }
        }
    }

    items.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| a.file_name.to_ascii_lowercase().cmp(&b.file_name.to_ascii_lowercase()))
    });
    items
}

/// Supported external video playback engines ordered by preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerBackend {
    Mpv,
    Vlc,
    Ffplay,
    XdgOpen,
}

impl PlayerBackend {
    pub const ALL: &'static [PlayerBackend] = &[
        Self::Mpv,
        Self::Vlc,
        Self::Ffplay,
        Self::XdgOpen,
    ];

    pub fn command_name(self) -> &'static str {
        match self {
            Self::Mpv => "mpv",
            Self::Vlc => "vlc",
            Self::Ffplay => "ffplay",
            Self::XdgOpen => "xdg-open",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mpv => "mpv（硬件解码 · 推荐）",
            Self::Vlc => "VLC 媒体播放器",
            Self::Ffplay => "ffplay（轻量）",
            Self::XdgOpen => "系统默认 (xdg-open)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Mpv => "mpv",
            Self::Vlc => "VLC",
            Self::Ffplay => "ffplay",
            Self::XdgOpen => "xdg-open",
        }
    }
}

fn executable_in_path(path_env: &OsStr, binary: &str) -> bool {
    env::split_paths(path_env).any(|dir| {
        let candidate = dir.join(binary);
        fs::metadata(candidate)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    })
}

/// Detect available playback backends within a given `PATH`-formatted string.
pub fn detect_backends_in_path(path_env: &OsStr) -> Vec<PlayerBackend> {
    PlayerBackend::ALL
        .iter()
        .copied()
        .filter(|b| executable_in_path(path_env, b.command_name()))
        .collect()
}

/// Detect installed playback backends (`mpv`, `vlc`, `ffplay`, `xdg-open`) in current `PATH`.
pub fn detect_available_backends() -> Vec<PlayerBackend> {
    env::var_os("PATH")
        .as_deref()
        .map(detect_backends_in_path)
        .unwrap_or_default()
}

/// Resolve the active playback backend, honoring user preference if installed.
pub fn select_backend(
    available: &[PlayerBackend],
    preferred: Option<PlayerBackend>,
) -> Option<PlayerBackend> {
    if let Some(pref) = preferred
        && available.contains(&pref)
    {
        return Some(pref);
    }
    PlayerBackend::ALL
        .iter()
        .copied()
        .find(|candidate| available.contains(candidate))
}

/// Playback configuration passed when launching a local video player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackOptions {
    pub speed: f32,
    pub hwdec: bool,
    pub loop_file: bool,
    pub subtitles_enabled: bool,
    pub subtitle_file: Option<PathBuf>,
    pub subtitle_track: Option<u32>,
    pub preferred_backend: Option<PlayerBackend>,
}

impl Default for PlaybackOptions {
    fn default() -> Self {
        Self {
            speed: 1.0,
            hwdec: true,
            loop_file: false,
            subtitles_enabled: true,
            subtitle_file: None,
            subtitle_track: None,
            preferred_backend: None,
        }
    }
}

impl PlaybackOptions {
    /// Returns playback speed clamped safely within `0.5..=2.0`.
    pub fn clamped_speed(&self) -> f32 {
        if self.speed.is_finite() {
            self.speed.clamp(0.5, 2.0)
        } else {
            1.0
        }
    }
}

/// Construct command-line arguments for launching a single video with `backend`.
pub fn build_player_args(
    backend: PlayerBackend,
    path: &Path,
    opts: &PlaybackOptions,
) -> Vec<String> {
    build_queue_args(backend, &[path.to_path_buf()], opts)
}

/// Construct command-line arguments for launching one or more videos with `backend`.
pub fn build_queue_args(
    backend: PlayerBackend,
    paths: &[PathBuf],
    opts: &PlaybackOptions,
) -> Vec<String> {
    let speed = opts.clamped_speed();
    let mut args = Vec::new();
    match backend {
        PlayerBackend::Mpv => {
            args.push(format!("--speed={speed:.2}"));
            args.push(if opts.hwdec {
                "--hwdec=auto".to_string()
            } else {
                "--hwdec=no".to_string()
            });
            if opts.loop_file {
                if paths.len() > 1 {
                    args.push("--loop-playlist=inf".to_string());
                } else {
                    args.push("--loop-file=inf".to_string());
                }
            }
            if !opts.subtitles_enabled {
                args.push("--sid=no".to_string());
            } else {
                if let Some(sub) = opts.subtitle_file.as_ref().filter(|p| !p.as_os_str().is_empty())
                {
                    args.push(format!("--sub-file={}", sub.display()));
                }
                if let Some(track) = opts.subtitle_track {
                    args.push(format!("--sid={track}"));
                }
            }
            args.push("--".to_string());
            for path in paths {
                args.push(path.to_string_lossy().into_owned());
            }
        }
        PlayerBackend::Vlc => {
            args.push(format!("--rate={speed:.2}"));
            if opts.loop_file {
                args.push("--loop".to_string());
            }
            if !opts.subtitles_enabled {
                args.push("--no-sub-autodetect-file".to_string());
            } else if let Some(sub) =
                opts.subtitle_file.as_ref().filter(|p| !p.as_os_str().is_empty())
            {
                args.push(format!("--sub-file={}", sub.display()));
            }
            for path in paths {
                args.push(path.to_string_lossy().into_owned());
            }
        }
        PlayerBackend::Ffplay => {
            if opts.loop_file {
                args.push("-loop".to_string());
                args.push("0".to_string());
            }
            if !opts.subtitles_enabled {
                args.push("-sn".to_string());
            }
            if let Some(first) = paths.first() {
                args.push(first.to_string_lossy().into_owned());
            }
        }
        PlayerBackend::XdgOpen => {
            if let Some(first) = paths.first() {
                args.push(first.to_string_lossy().into_owned());
            }
        }
    }
    args
}

/// Launch a local video file with the best detected playback backend (`mpv` -> `vlc` -> `ffplay` -> `xdg-open`).
pub fn launch_video_player(path: &Path, opts: PlaybackOptions) -> Result<String, String> {
    if !path.is_file() {
        return Err(format!("视频文件不存在：{}", path.display()));
    }
    let available = detect_available_backends();
    let Some(backend) = select_backend(&available, opts.preferred_backend) else {
        open_with_default_app(path)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("视频");
        return Ok(format!("已通过系统默认应用打开：{name}"));
    };

    let args = build_player_args(backend, path, &opts);
    Command::new(backend.command_name())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动 {} 失败：{e}", backend.command_name()))?;

    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("视频");
    Ok(format!("已使用 {} 播放：{name}", backend.short_label()))
}

/// Launch an ordered playback queue (`mpv`/`vlc` receive the full list; simpler backends open the first item).
pub fn launch_video_queue(paths: &[PathBuf], opts: PlaybackOptions) -> Result<String, String> {
    let existing: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
    if existing.is_empty() {
        return Err("播放队列中没有可用的视频文件".into());
    }
    if existing.len() == 1 {
        return launch_video_player(&existing[0], opts);
    }

    let available = detect_available_backends();
    let Some(backend) = select_backend(&available, opts.preferred_backend) else {
        open_with_default_app(&existing[0])?;
        return Ok("已通过系统默认应用打开队列首个视频".into());
    };

    let args = build_queue_args(backend, &existing, &opts);
    Command::new(backend.command_name())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动 {} 播放队列失败：{e}", backend.command_name()))?;

    let count = match backend {
        PlayerBackend::Mpv | PlayerBackend::Vlc => existing.len(),
        PlayerBackend::Ffplay | PlayerBackend::XdgOpen => 1,
    };
    Ok(format!(
        "已使用 {} 开始播放队列（{} 个视频）",
        backend.short_label(),
        count
    ))
}

/// Persistent watch history record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchHistoryEntry {
    pub path: PathBuf,
    pub title: String,
    pub watched_at_secs: u64,
    pub play_count: u32,
}

/// Persistent user playlists (favorites + playback queue), watch history, and playback options.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideosState {
    pub favorites: Vec<PathBuf>,
    pub queue: Vec<PathBuf>,
    pub history: Vec<WatchHistoryEntry>,
    pub options: PlaybackOptions,
}

impl VideosState {
    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|p| p == path)
    }

    /// Toggle favorite membership for `path`; returns `true` if now favorited.
    pub fn toggle_favorite(&mut self, path: &Path) -> bool {
        if let Some(pos) = self.favorites.iter().position(|p| p == path) {
            self.favorites.remove(pos);
            false
        } else {
            self.favorites.push(path.to_path_buf());
            true
        }
    }

    pub fn is_in_queue(&self, path: &Path) -> bool {
        self.queue.iter().any(|p| p == path)
    }

    /// Toggle playback queue membership for `path`; returns `true` if now queued.
    pub fn toggle_queue(&mut self, path: &Path) -> bool {
        if let Some(pos) = self.queue.iter().position(|p| p == path) {
            self.queue.remove(pos);
            false
        } else {
            self.queue.push(path.to_path_buf());
            true
        }
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    /// Record a playback event for `path`, bumping it to the top of watch history.
    pub fn record_watch(&mut self, path: &Path, title: &str, now_secs: u64) {
        let clean_title = if title.trim().is_empty() {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("未命名视频")
                .to_string()
        } else {
            title.trim().to_string()
        };

        let next_count = if let Some(pos) = self.history.iter().position(|e| e.path == path) {
            let prev = self.history.remove(pos);
            prev.play_count.saturating_add(1)
        } else {
            1
        };

        self.history.insert(
            0,
            WatchHistoryEntry {
                path: path.to_path_buf(),
                title: clean_title,
                watched_at_secs: now_secs,
                play_count: next_count,
            },
        );
        self.history.truncate(MAX_WATCH_HISTORY);
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    fn sanitize(&mut self) {
        self.options.speed = self.options.clamped_speed();
        let mut fav_seen = HashSet::new();
        self.favorites.retain(|p| fav_seen.insert(p.clone()));
        let mut q_seen = HashSet::new();
        self.queue.retain(|p| q_seen.insert(p.clone()));
        self.history.truncate(MAX_WATCH_HISTORY);
    }
}

/// Default persistent state path (`~/.local/share/tandem/videos-state.json`).
pub fn default_state_path() -> PathBuf {
    env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("tandem")
        .join("videos-state.json")
}

/// Load persistent video state from `path`, falling back cleanly to defaults if missing or corrupt.
pub fn load_state_from(path: &Path) -> VideosState {
    let Ok(raw) = fs::read_to_string(path) else {
        return VideosState::default();
    };
    let mut state: VideosState = serde_json::from_str(&raw).unwrap_or_default();
    state.sanitize();
    state
}

/// Atomically serialize `state` as pretty JSON into `path`.
pub fn save_state_to(path: &Path, state: &VideosState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("序列化视频播放器状态失败：{e}"))?;

    let mut tmp_name = path
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_else(|| OsString::from("videos-state.json"));
    tmp_name.push(".tmp");
    let tmp_path = path.with_file_name(tmp_name);

    fs::write(&tmp_path, json).map_err(|e| format!("写入临时状态文件失败：{e}"))?;
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("保存状态文件失败：{e}")
    })
}

/// Load state from `~/.local/share/tandem/videos-state.json`.
pub fn load_state() -> VideosState {
    load_state_from(&default_state_path())
}

/// Save state to `~/.local/share/tandem/videos-state.json`.
pub fn save_state(state: &VideosState) -> Result<(), String> {
    save_state_to(&default_state_path(), state)
}

/// Format a duration in seconds as `MM:SS` (under 1 hour) or `HH:MM:SS` (1 hour and above).
pub fn format_duration(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "00:00".to_string();
    }
    let total = secs.round() as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let rem = total % 60;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{rem:02}")
    } else {
        format!("{mins:02}:{rem:02}")
    }
}

/// Format a playback speed multiplier cleanly (e.g. `0.75×`, `1.0×`, `1.25×`, `2.0×`).
pub fn format_speed(speed: f32) -> String {
    let clamped = if speed.is_finite() {
        speed.clamp(0.5, 2.0)
    } else {
        1.0
    };
    let hundredths = (clamped * 100.0).round() as u32;
    if hundredths.is_multiple_of(10) {
        format!("{:.1}×", f64::from(hundredths) / 100.0)
    } else {
        format!("{:.2}×", f64::from(hundredths) / 100.0)
    }
}

/// Current Unix timestamp in seconds.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Human-friendly Chinese relative watch timestamp.
pub fn format_relative_watch_time(watched_at_secs: u64, now_secs: u64) -> String {
    if watched_at_secs == 0 || now_secs <= watched_at_secs {
        return "刚刚".into();
    }
    let delta = now_secs - watched_at_secs;
    if delta < 60 {
        "刚刚".into()
    } else if delta < 3600 {
        format!("{} 分钟前", delta / 60)
    } else if delta < 86_400 {
        format!("{} 小时前", delta / 3600)
    } else {
        format!("{} 天前", delta / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_extension_detection_covers_all_supported_formats() {
        for ext in ["mp4", "mkv", "webm", "mov", "avi", "m4v", "flv", "ts"] {
            assert!(is_video_extension(ext), "missing ext: {ext}");
            assert!(is_video_extension(&format!(".{ext}")));
            assert!(is_video_extension(&ext.to_ascii_uppercase()));
            assert!(is_video_file(Path::new(&format!("/tmp/sample.{ext}"))));
            assert!(is_video_file(Path::new(&format!(
                "/tmp/SAMPLE.{}",
                ext.to_ascii_uppercase()
            ))));
        }

        for non_video in ["txt", "pdf", "png", "mp3", "flac", "srt", "zip", ""] {
            assert!(!is_video_extension(non_video));
            assert!(!is_video_file(Path::new(&format!("/tmp/file.{non_video}"))));
        }
        assert!(!is_video_file(Path::new("/tmp/README")));
    }

    #[test]
    fn format_duration_formats_mm_ss_hh_mm_ss_and_invalid_values() {
        assert_eq!(format_duration(0.0), "00:00");
        assert_eq!(format_duration(-12.5), "00:00");
        assert_eq!(format_duration(f64::NAN), "00:00");
        assert_eq!(format_duration(f64::INFINITY), "00:00");
        assert_eq!(format_duration(5.2), "00:05");
        assert_eq!(format_duration(65.0), "01:05");
        assert_eq!(format_duration(599.6), "10:00");
        assert_eq!(format_duration(3600.0), "01:00:00");
        assert_eq!(format_duration(3661.4), "01:01:01");
        assert_eq!(format_duration(36_005.0), "10:00:05");
    }

    #[test]
    fn parse_ffprobe_json_extracts_full_metadata_and_skips_attached_pic() {
        let sample = r#"{
            "streams": [
                {
                    "index": 0,
                    "codec_type": "video",
                    "codec_name": "mjpeg",
                    "width": 600,
                    "height": 600,
                    "disposition": { "attached_pic": 1 }
                },
                {
                    "index": 1,
                    "codec_type": "video",
                    "codec_name": "hevc",
                    "width": 3840,
                    "height": 2160,
                    "bit_rate": "14800000"
                },
                {
                    "index": 2,
                    "codec_type": "audio",
                    "codec_name": "opus",
                    "bit_rate": "192000"
                }
            ],
            "format": {
                "duration": "5425.750000",
                "bit_rate": "15200000"
            }
        }"#;

        let meta = parse_ffprobe_json(sample).expect("should parse valid ffprobe json");
        assert!((meta.duration_sec.unwrap() - 5425.75).abs() < 1e-6);
        assert_eq!(meta.width, Some(3840));
        assert_eq!(meta.height, Some(2160));
        assert_eq!(meta.video_codec.as_deref(), Some("hevc"));
        assert_eq!(meta.audio_codec.as_deref(), Some("opus"));
        assert_eq!(meta.bitrate, Some(15_200_000));
        assert_eq!(meta.resolution_badge().as_deref(), Some("4K"));
        assert_eq!(meta.resolution_dimensions().as_deref(), Some("3840×2160"));
        assert_eq!(meta.codec_badge().as_deref(), Some("HEVC · Opus"));
        assert_eq!(meta.bitrate_label().as_deref(), Some("15.2 Mbps"));
    }

    #[test]
    fn parse_ffprobe_json_handles_stream_fallback_and_malformed_input() {
        let partial = r#"{
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "width": 1920,
                    "height": 1080,
                    "duration": 124.5,
                    "bit_rate": "850000"
                }
            ],
            "format": {
                "duration": "N/A",
                "bit_rate": "N/A"
            }
        }"#;

        let meta = parse_ffprobe_json(partial).expect("should fall back to stream fields");
        assert!((meta.duration_sec.unwrap() - 124.5).abs() < 1e-6);
        assert_eq!(meta.resolution_badge().as_deref(), Some("1080p"));
        assert_eq!(meta.codec_badge().as_deref(), Some("H.264"));
        assert_eq!(meta.bitrate_label().as_deref(), Some("850 kbps"));

        assert!(parse_ffprobe_json("").is_none());
        assert!(parse_ffprobe_json("not json").is_none());
        assert!(parse_ffprobe_json("{}").is_none());
        assert!(parse_ffprobe_json(r#"{"streams":[],"format":{}}"#).is_none());
    }

    #[test]
    fn scan_video_library_finds_nested_videos_subtitles_and_skips_hidden() {
        let root = tempfile::tempdir().unwrap();
        let videos_dir = root.path().join("Videos");
        let nested_dir = videos_dir.join("Trips");
        let hidden_dir = videos_dir.join(".cache");
        let downloads_dir = root.path().join("Downloads");
        fs::create_dir_all(&nested_dir).unwrap();
        fs::create_dir_all(&hidden_dir).unwrap();
        fs::create_dir_all(&downloads_dir).unwrap();

        let movie = videos_dir.join("demo_clip.mp4");
        let sub_zh = videos_dir.join("demo_clip.zh.srt");
        let sub_en = videos_dir.join("demo_clip.vtt");
        let nested_mkv = nested_dir.join("kyoto.MKV");
        let dl_webm = downloads_dir.join("recording.webm");
        let ignored_hidden = hidden_dir.join("temp.mp4");
        let ignored_dot = videos_dir.join(".hidden.mkv");
        let ignored_txt = downloads_dir.join("notes.txt");

        fs::write(movie, b"mp4-bytes").unwrap();
        fs::write(sub_zh, b"1\n00:00:00,000 --> 00:00:02,000\nHello\n").unwrap();
        fs::write(sub_en, b"WEBVTT\n").unwrap();
        fs::write(nested_mkv, b"mkv-bytes").unwrap();
        fs::write(dl_webm, b"webm-bytes").unwrap();
        fs::write(ignored_hidden, b"hidden").unwrap();
        fs::write(ignored_dot, b"hidden").unwrap();
        fs::write(ignored_txt, b"text").unwrap();

        let scanned = scan_video_library(&[
            videos_dir.clone(),
            downloads_dir.clone(),
            videos_dir.clone(), // duplicate root should be deduplicated
        ]);
        assert_eq!(scanned.len(), 3);

        let demo = scanned.iter().find(|v| v.file_name == "demo_clip.mp4").unwrap();
        assert_eq!(demo.title, "demo_clip");
        assert_eq!(demo.extension, "mp4");
        assert_eq!(demo.source_label, "视频 (Videos)");
        assert_eq!(demo.subtitles.len(), 2);

        let kyoto = scanned.iter().find(|v| v.file_name == "kyoto.MKV").unwrap();
        assert_eq!(kyoto.extension, "mkv");
        assert_eq!(kyoto.source_label, "视频 (Videos) / Trips");

        let rec = scanned.iter().find(|v| v.file_name == "recording.webm").unwrap();
        assert_eq!(rec.source_label, "下载 (Downloads)");
    }

    #[test]
    fn backend_detection_and_mpv_vlc_ffplay_argument_builder() {
        let bin_dir = tempfile::tempdir().unwrap();
        for name in ["vlc", "mpv"] {
            let p = bin_dir.path().join(name);
            fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Non-executable file named ffplay should NOT be detected
        let non_exec = bin_dir.path().join("ffplay");
        fs::write(&non_exec, "not executable").unwrap();
        fs::set_permissions(non_exec, fs::Permissions::from_mode(0o644)).unwrap();

        let detected = detect_backends_in_path(bin_dir.path().as_os_str());
        assert_eq!(detected, vec![PlayerBackend::Mpv, PlayerBackend::Vlc]);
        assert_eq!(select_backend(&detected, None), Some(PlayerBackend::Mpv));
        assert_eq!(
            select_backend(&detected, Some(PlayerBackend::Vlc)),
            Some(PlayerBackend::Vlc)
        );
        assert_eq!(
            select_backend(&detected, Some(PlayerBackend::Ffplay)),
            Some(PlayerBackend::Mpv)
        );

        let opts = PlaybackOptions {
            speed: 3.5, // should clamp to 2.0
            hwdec: true,
            loop_file: true,
            subtitles_enabled: true,
            subtitle_file: Some(PathBuf::from("/tmp/demo.srt")),
            subtitle_track: Some(2),
            preferred_backend: None,
        };
        let video = Path::new("/tmp/-weird-name.mkv");
        let mpv_args = build_player_args(PlayerBackend::Mpv, video, &opts);
        assert_eq!(
            mpv_args,
            vec![
                "--speed=2.00",
                "--hwdec=auto",
                "--loop-file=inf",
                "--sub-file=/tmp/demo.srt",
                "--sid=2",
                "--",
                "/tmp/-weird-name.mkv",
            ]
        );

        let no_sub_opts = PlaybackOptions {
            speed: 0.2, // should clamp to 0.5
            hwdec: false,
            loop_file: false,
            subtitles_enabled: false,
            subtitle_file: Some(PathBuf::from("/tmp/ignored.srt")),
            subtitle_track: Some(1),
            preferred_backend: None,
        };
        let mpv_no_sub = build_player_args(PlayerBackend::Mpv, video, &no_sub_opts);
        assert_eq!(
            mpv_no_sub,
            vec!["--speed=0.50", "--hwdec=no", "--sid=no", "--", "/tmp/-weird-name.mkv"]
        );

        let vlc_args = build_player_args(PlayerBackend::Vlc, video, &opts);
        assert_eq!(
            vlc_args,
            vec![
                "--rate=2.00",
                "--loop",
                "--sub-file=/tmp/demo.srt",
                "/tmp/-weird-name.mkv",
            ]
        );

        let ffplay_args = build_player_args(PlayerBackend::Ffplay, video, &no_sub_opts);
        assert_eq!(ffplay_args, vec!["-sn", "/tmp/-weird-name.mkv"]);

        let queue_args = build_queue_args(
            PlayerBackend::Mpv,
            &[PathBuf::from("/tmp/a.mp4"), PathBuf::from("/tmp/b.mp4")],
            &opts,
        );
        assert!(queue_args.contains(&"--loop-playlist=inf".to_string()));
        assert!(queue_args.ends_with(&["/tmp/a.mp4".to_string(), "/tmp/b.mp4".to_string()]));
    }

    #[test]
    fn state_transitions_and_json_persistence_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("tandem/videos-state.json");

        // Missing file loads default state cleanly
        let mut state = load_state_from(&state_path);
        assert!(state.favorites.is_empty());
        assert!(state.queue.is_empty());
        assert!(state.history.is_empty());
        assert!(state.options.hwdec);
        assert!((state.options.speed - 1.0).abs() < 1e-6);

        let v1 = PathBuf::from("/home/demo/Videos/one.mp4");
        let v2 = PathBuf::from("/home/demo/Videos/two.mkv");

        assert!(state.toggle_favorite(&v1));
        assert!(state.is_favorite(&v1));
        assert!(!state.toggle_favorite(&v1));
        assert!(!state.is_favorite(&v1));
        assert!(state.toggle_favorite(&v2));

        assert!(state.toggle_queue(&v1));
        assert!(state.toggle_queue(&v2));
        assert!(state.is_in_queue(&v1));
        assert!(!state.toggle_queue(&v1));
        assert_eq!(state.queue, vec![v2.clone()]);

        state.record_watch(&v1, "One", 1000);
        state.record_watch(&v2, "Two", 1100);
        state.record_watch(&v1, "One", 1200);
        assert_eq!(state.history.len(), 2);
        assert_eq!(state.history[0].path, v1);
        assert_eq!(state.history[0].play_count, 2);
        assert_eq!(state.history[0].watched_at_secs, 1200);
        assert_eq!(state.history[1].path, v2);

        state.options.speed = 1.5;
        state.options.loop_file = true;
        state.options.subtitle_track = Some(1);
        save_state_to(&state_path, &state).unwrap();

        let reloaded = load_state_from(&state_path);
        assert_eq!(reloaded, state);

        // Corrupt JSON gracefully returns defaults instead of panicking
        fs::write(&state_path, "{corrupt").unwrap();
        let fallback = load_state_from(&state_path);
        assert_eq!(fallback, VideosState::default());

        // Out-of-range speed is sanitized on load
        fs::write(&state_path, r#"{"options":{"speed":9.5}}"#).unwrap();
        let sanitized = load_state_from(&state_path);
        assert!((sanitized.options.speed - 2.0).abs() < 1e-6);
    }

    #[test]
    fn launch_rejects_missing_file_and_relative_time_formats_properly() {
        let missing = Path::new("/nonexistent/tandem-videos-test-file.mp4");
        assert!(launch_video_player(missing, PlaybackOptions::default()).is_err());

        assert_eq!(format_relative_watch_time(1000, 1020), "刚刚");
        assert_eq!(format_relative_watch_time(1000, 1300), "5 分钟前");
        assert_eq!(format_relative_watch_time(1000, 8200), "2 小时前");
        assert_eq!(format_relative_watch_time(1000, 260_200), "3 天前");
        assert_eq!(format_speed(0.75), "0.75×");
        assert_eq!(format_speed(1.0), "1.0×");
        assert_eq!(format_speed(1.25), "1.25×");
        assert_eq!(format_speed(2.0), "2.0×");
    }
}
