//! Backend domain service for TandemOS `capture` built-in application.
//!
//! Provides Wayland screenshot & screen-recording orchestration (`grim`, `slurp`,
//! `wf-recorder`, `wl-copy`, `ffmpeg`), pure calendar-math timestamped naming,
//! recording lifecycle management (`SIGINT` graceful MP4/MKV finalization),
//! and media library scanning for `~/Pictures/Screenshots` and `~/Videos/Recordings`.

use crate::{clipboard, files};
use serde::{Deserialize, Serialize};
use std::{
    env,
    ffi::OsString,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Available capture countdown delay options (in seconds).
pub const DELAY_OPTIONS: [u8; 3] = [0, 3, 5];

/// Recommended Debian/TandemOS apt install command for missing capture tools.
pub const INSTALL_HINT: &str = "sudo apt install grim slurp wf-recorder wl-clipboard ffmpeg";

/// Supported capture modes in TandemOS Capture Studio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
    #[default]
    FullScreen,
    Region,
    Window,
    ScreenRecord,
}

impl CaptureMode {
    pub const ALL: &'static [CaptureMode] = &[
        Self::FullScreen,
        Self::Region,
        Self::Window,
        Self::ScreenRecord,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FullScreen => "全屏截图",
            Self::Region => "选区截图",
            Self::Window => "窗口截图",
            Self::ScreenRecord => "桌面录屏",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::FullScreen => "全屏",
            Self::Region => "选区",
            Self::Window => "窗口",
            Self::ScreenRecord => "录屏",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::FullScreen => "截取当前显示输出完整画面，保存为无损 PNG",
            Self::Region => "使用 slurp 自由框选屏幕区域后截取为 PNG",
            Self::Window => "使用 slurp 选取目标窗口范围后截取为 PNG",
            Self::ScreenRecord => "使用 wf-recorder 录制 Wayland 桌面为 MP4 视频",
        }
    }

    pub fn is_recording(self) -> bool {
        matches!(self, Self::ScreenRecord)
    }

    pub fn action_verb(self) -> &'static str {
        if self.is_recording() {
            "开始录屏"
        } else {
            "开始截图"
        }
    }
}

/// Output directories for screenshots and screen recordings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureDirs {
    pub screenshots: PathBuf,
    pub recordings: PathBuf,
}

impl CaptureDirs {
    pub fn default_dirs() -> Self {
        Self {
            screenshots: default_screenshots_dir(),
            recordings: default_recordings_dir(),
        }
    }

    pub fn new(screenshots: PathBuf, recordings: PathBuf) -> Self {
        Self {
            screenshots,
            recordings,
        }
    }

    pub fn dir_for_mode(&self, mode: CaptureMode) -> &Path {
        if mode.is_recording() {
            &self.recordings
        } else {
            &self.screenshots
        }
    }
}

pub fn default_screenshots_dir() -> PathBuf {
    files::home_dir().join("Pictures/Screenshots")
}

pub fn default_recordings_dir() -> PathBuf {
    files::home_dir().join("Videos/Recordings")
}

/// Human-readable label for a capture delay option (`0` -> `"立即"`).
pub fn format_delay_label(delay_secs: u8) -> String {
    if delay_secs == 0 {
        "立即".to_string()
    } else {
        format!("{delay_secs} 秒")
    }
}

/// Format elapsed seconds as `MM:SS` for active recording display.
pub fn format_duration_mmss(total_secs: u64) -> String {
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

/// Individual CLI tool readiness detail for the Tools & Environment view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolStatus {
    pub binary: &'static str,
    pub role: &'static str,
    pub required_for: &'static str,
    pub available: bool,
    pub path: Option<PathBuf>,
}

/// Probe result for external Wayland capture toolchain binaries.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureTools {
    pub grim: bool,
    pub slurp: bool,
    pub wf_recorder: bool,
    pub wl_copy: bool,
    pub ffmpeg: bool,
    pub grim_path: Option<PathBuf>,
    pub slurp_path: Option<PathBuf>,
    pub wf_recorder_path: Option<PathBuf>,
    pub wl_copy_path: Option<PathBuf>,
    pub ffmpeg_path: Option<PathBuf>,
}

impl CaptureTools {
    /// Probe the current process `PATH` for capture dependencies.
    pub fn probe() -> Self {
        let dirs: Vec<PathBuf> = env::var_os("PATH")
            .map(|raw| env::split_paths(&raw).collect())
            .unwrap_or_default();
        Self::probe_in_paths(&dirs)
    }

    /// Deterministic probe over explicit directories (used by unit tests).
    pub fn probe_in_paths(dirs: &[PathBuf]) -> Self {
        let grim_path = find_executable_in_paths("grim", dirs);
        let slurp_path = find_executable_in_paths("slurp", dirs);
        let wf_recorder_path = find_executable_in_paths("wf-recorder", dirs);
        let wl_copy_path = find_executable_in_paths("wl-copy", dirs);
        let ffmpeg_path = find_executable_in_paths("ffmpeg", dirs);
        Self {
            grim: grim_path.is_some(),
            slurp: slurp_path.is_some(),
            wf_recorder: wf_recorder_path.is_some(),
            wl_copy: wl_copy_path.is_some(),
            ffmpeg: ffmpeg_path.is_some(),
            grim_path,
            slurp_path,
            wf_recorder_path,
            wl_copy_path,
            ffmpeg_path,
        }
    }

    pub fn available_count(&self) -> usize {
        [
            self.grim,
            self.slurp,
            self.wf_recorder,
            self.wl_copy,
            self.ffmpeg,
        ]
        .into_iter()
        .filter(|&ok| ok)
        .count()
    }

    pub fn total_count(&self) -> usize {
        5
    }

    pub fn missing_for_mode(&self, mode: CaptureMode) -> Vec<&'static str> {
        let mut missing = Vec::new();
        match mode {
            CaptureMode::FullScreen => {
                if !self.grim {
                    missing.push("grim");
                }
            }
            CaptureMode::Region | CaptureMode::Window => {
                if !self.grim {
                    missing.push("grim");
                }
                if !self.slurp {
                    missing.push("slurp");
                }
            }
            CaptureMode::ScreenRecord => {
                if !self.wf_recorder {
                    missing.push("wf-recorder");
                }
            }
        }
        missing
    }

    pub fn is_mode_ready(&self, mode: CaptureMode) -> bool {
        self.missing_for_mode(mode).is_empty()
    }

    pub fn status_items(&self) -> Vec<ToolStatus> {
        vec![
            ToolStatus {
                binary: "grim",
                role: "Wayland 截图引擎",
                required_for: "全屏、选区、窗口截图",
                available: self.grim,
                path: self.grim_path.clone(),
            },
            ToolStatus {
                binary: "slurp",
                role: "交互式区域选择工具",
                required_for: "选区与窗口范围框选",
                available: self.slurp,
                path: self.slurp_path.clone(),
            },
            ToolStatus {
                binary: "wf-recorder",
                role: "Wayland 屏幕录制器",
                required_for: "桌面录屏输出 MP4/MKV",
                available: self.wf_recorder,
                path: self.wf_recorder_path.clone(),
            },
            ToolStatus {
                binary: "wl-copy",
                role: "Wayland 剪贴板工具",
                required_for: "完成后自动复制保存路径",
                available: self.wl_copy,
                path: self.wl_copy_path.clone(),
            },
            ToolStatus {
                binary: "ffmpeg",
                role: "多媒体封装与编解码库",
                required_for: "录屏编码与媒体处理支持",
                available: self.ffmpeg,
                path: self.ffmpeg_path.clone(),
            },
        ]
    }
}

fn find_executable_in_paths(binary: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(binary);
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && (meta.permissions().mode() & 0o111 != 0)
        {
            return Some(candidate);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Pure Gregorian calendar math & collision-safe timestamped filenames
// ---------------------------------------------------------------------------

/// Decomposed Gregorian calendar date and wall-clock time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarDateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Convert Unix epoch seconds + signed UTC offset seconds into Gregorian date-time
/// using Howard Hinnant's civil-from-days algorithm (pure integer math).
pub fn civil_from_unix_secs(unix_secs: u64, tz_offset_secs: i64) -> CalendarDateTime {
    let adjusted = i128::from(unix_secs) + i128::from(tz_offset_secs);
    let days = adjusted.div_euclid(86_400) as i64;
    let day_secs = adjusted.rem_euclid(86_400) as u64;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (y + i64::from(month <= 2)) as i32;

    let hour = (day_secs / 3600) as u32;
    let minute = ((day_secs % 3600) / 60) as u32;
    let second = (day_secs % 60) as u32;

    CalendarDateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }
}

/// Parse an ISO-8601 / strftime `%z` UTC offset (`"+0800"`, `"-0530"`, `"+08:00"`, `"Z"`).
pub fn parse_tz_offset_secs(spec: &str) -> Option<i64> {
    let trimmed = spec.trim();
    if trimmed.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let (sign, rest) = if let Some(r) = trimmed.strip_prefix('+') {
        (1_i64, r)
    } else {
        let r = trimmed.strip_prefix('-')?;
        (-1_i64, r)
    };
    let clean: String = rest.chars().filter(|&c| c != ':').collect();
    if clean.len() != 4 || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i64 = clean[0..2].parse().ok()?;
    let mins: i64 = clean[2..4].parse().ok()?;
    if hours > 23 || mins > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + mins * 60))
}

/// Resolve the local timezone UTC offset in seconds (falls back to 0 / UTC).
pub fn local_utc_offset_secs() -> i64 {
    gio::glib::DateTime::now_local()
        .and_then(|dt| dt.format("%z"))
        .ok()
        .and_then(|s| parse_tz_offset_secs(s.as_str()))
        .unwrap_or(0)
}

/// Current Unix timestamp in seconds from `SystemTime::now()`.
pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Format as `YYYYMMDD-HHMMSS`.
pub fn format_timestamp_compact(unix_secs: u64, tz_offset_secs: i64) -> String {
    let dt = civil_from_unix_secs(unix_secs, tz_offset_secs);
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

/// Format as `YYYY-MM-DD HH:MM:SS` for history rows.
pub fn format_timestamp_display(unix_secs: u64, tz_offset_secs: i64) -> String {
    let dt = civil_from_unix_secs(unix_secs, tz_offset_secs);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

/// Generate a screenshot filename (`tandem-shot-YYYYMMDD-HHMMSS.png`).
pub fn screenshot_filename_at(unix_secs: u64, tz_offset_secs: i64) -> String {
    format!(
        "tandem-shot-{}.png",
        format_timestamp_compact(unix_secs, tz_offset_secs)
    )
}

/// Generate a recording filename (`tandem-rec-YYYYMMDD-HHMMSS.mp4`).
pub fn recording_filename_at(unix_secs: u64, tz_offset_secs: i64) -> String {
    format!(
        "tandem-rec-{}.mp4",
        format_timestamp_compact(unix_secs, tz_offset_secs)
    )
}

/// Compute a collision-safe target path inside `dir` (`stem.ext`, `stem-1.ext`, ...).
pub fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for idx in 1..1000_u32 {
        let candidate = dir.join(format!("{stem}-{idx}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.{}", current_unix_secs(), ext))
}

/// Compute the next collision-safe screenshot output path using local clock.
pub fn next_screenshot_path(dir: &Path) -> PathBuf {
    let stamp = format_timestamp_compact(current_unix_secs(), local_utc_offset_secs());
    unique_output_path(dir, &format!("tandem-shot-{stamp}"), "png")
}

/// Compute the next collision-safe screen-recording output path using local clock.
pub fn next_recording_path(dir: &Path) -> PathBuf {
    let stamp = format_timestamp_compact(current_unix_secs(), local_utc_offset_secs());
    unique_output_path(dir, &format!("tandem-rec-{stamp}"), "mp4")
}

// ---------------------------------------------------------------------------
// Screenshot execution (`grim` + `slurp`)
// ---------------------------------------------------------------------------

/// Validate and normalize a `slurp` geometry string (`"X,Y WxH"`).
pub fn validate_slurp_geometry(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("已取消选区".into());
    }
    let mut parts = trimmed.split_whitespace();
    let Some(pos) = parts.next() else {
        return Err("选区坐标格式无效".into());
    };
    let Some(dims) = parts.next() else {
        return Err("选区尺寸格式无效".into());
    };
    if parts.next().is_some() {
        return Err("选区格式包含多余字段".into());
    }
    let (x_str, y_str) = pos
        .split_once(',')
        .ok_or_else(|| "选区坐标缺少逗号分隔".to_string())?;
    let (w_str, h_str) = dims
        .split_once('x')
        .ok_or_else(|| "选区尺寸缺少 x 分隔".to_string())?;
    let x: i32 = x_str
        .parse()
        .map_err(|_| "选区 X 坐标无效".to_string())?;
    let y: i32 = y_str
        .parse()
        .map_err(|_| "选区 Y 坐标无效".to_string())?;
    let w: u32 = w_str
        .parse()
        .map_err(|_| "选区宽度无效".to_string())?;
    let h: u32 = h_str
        .parse()
        .map_err(|_| "选区高度无效".to_string())?;
    if w == 0 || h == 0 {
        return Err("选区宽高必须大于 0".into());
    }
    Ok(format!("{x},{y} {w}x{h}"))
}

/// Build CLI argument list for `grim`.
pub fn build_grim_args(geometry: Option<&str>, output: &Path) -> Vec<OsString> {
    let mut args = Vec::new();
    if let Some(geom) = geometry {
        args.push(OsString::from("-g"));
        args.push(OsString::from(geom));
    }
    args.push(output.as_os_str().to_os_string());
    args
}

/// Run interactive `slurp` selection and return validated `"X,Y WxH"` geometry.
pub fn select_region_with_slurp() -> Result<String, String> {
    let output = Command::new("slurp")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "未找到 slurp，请先安装 slurp（sudo apt install slurp）".to_string()
            } else {
                format!("启动 slurp 失败: {e}")
            }
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() || stderr.to_ascii_lowercase().contains("cancel") {
            return Err("已取消选区".into());
        }
        return Err(format!("slurp 选区失败: {stderr}"));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    validate_slurp_geometry(&stdout)
}

/// Capture a screenshot into `dir` using `grim` (plus `slurp` for Region/Window).
/// Automatically creates `dir` if it does not yet exist.
pub fn take_screenshot(mode: CaptureMode, dir: &Path) -> Result<PathBuf, String> {
    if mode.is_recording() {
        return Err("录屏模式请通过录屏控制器启动".into());
    }
    fs::create_dir_all(dir)
        .map_err(|e| format!("无法创建截图目录 {}: {e}", dir.display()))?;

    let geometry = match mode {
        CaptureMode::FullScreen => None,
        CaptureMode::Region | CaptureMode::Window => Some(select_region_with_slurp()?),
        CaptureMode::ScreenRecord => unreachable!(),
    };

    let out_path = next_screenshot_path(dir);
    let args = build_grim_args(geometry.as_deref(), &out_path);
    let output = Command::new("grim")
        .args(&args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "未找到 grim，请先安装 grim（sudo apt install grim）".to_string()
            } else {
                format!("启动 grim 失败: {e}")
            }
        })?;

    if !output.status.success() {
        let _ = fs::remove_file(&out_path);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.is_empty() {
            return Err(format!("grim 截图失败（退出码 {:?}）", output.status.code()));
        }
        return Err(format!("grim 截图失败: {stderr}"));
    }

    if !out_path.is_file() {
        return Err("grim 执行完成但未生成截图文件".into());
    }
    Ok(out_path)
}

// ---------------------------------------------------------------------------
// Screen recording session controller (`wf-recorder` + `kill -INT`)
// ---------------------------------------------------------------------------

/// Build CLI argument list for `wf-recorder`.
pub fn build_wf_recorder_args(output: &Path, region: Option<&str>) -> Vec<OsString> {
    let mut args = Vec::new();
    if let Some(geom) = region {
        args.push(OsString::from("-g"));
        args.push(OsString::from(geom));
    }
    args.push(OsString::from("-f"));
    args.push(output.as_os_str().to_os_string());
    args
}

/// Summary returned after a recording stops and its video container finalizes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordingSummary {
    pub path: PathBuf,
    pub duration_secs: u64,
    pub size_bytes: u64,
}

/// Non-blocking liveness poll result for an active recording session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordingPoll {
    Idle,
    Running {
        path: PathBuf,
        elapsed_secs: u64,
    },
    ExitedUnexpectedly {
        path: PathBuf,
        exit_code: Option<i32>,
    },
}

/// Running screen-recording subprocess handle.
#[derive(Debug)]
pub struct ActiveRecording {
    child: Child,
    output_path: PathBuf,
    started_at: Instant,
    region: Option<String>,
}

impl ActiveRecording {
    pub fn output_path(&self) -> &Path {
        &self.output_path
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }
}

/// Controller owning the active `wf-recorder` child process.
#[derive(Debug, Default)]
pub struct RecordingController {
    active: Option<ActiveRecording>,
}

impl RecordingController {
    pub fn new() -> Self {
        Self { active: None }
    }

    pub fn is_recording(&self) -> bool {
        self.active.is_some()
    }

    pub fn active_path(&self) -> Option<&Path> {
        self.active.as_ref().map(|r| r.output_path.as_path())
    }

    pub fn elapsed_secs(&self) -> u64 {
        self.active
            .as_ref()
            .map_or(0, |r| r.started_at.elapsed().as_secs())
    }

    /// Start a new Wayland screen recording with `wf-recorder -f <path>`.
    pub fn start(&mut self, dir: &Path, region: Option<&str>) -> Result<PathBuf, String> {
        if self.active.is_some() {
            return Err("已有录屏正在进行中".into());
        }
        let validated_region = match region {
            Some(raw) => Some(validate_slurp_geometry(raw)?),
            None => None,
        };
        fs::create_dir_all(dir)
            .map_err(|e| format!("无法创建录屏目录 {}: {e}", dir.display()))?;

        let output_path = next_recording_path(dir);
        let args = build_wf_recorder_args(&output_path, validated_region.as_deref());
        let mut child = Command::new("wf-recorder")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    "未找到 wf-recorder，请先安装 wf-recorder（sudo apt install wf-recorder）"
                        .to_string()
                } else {
                    format!("启动 wf-recorder 失败: {e}")
                }
            })?;

        // Catch immediate failures (e.g., compositor lacking screencopy or invalid output).
        thread::sleep(Duration::from_millis(120));
        match child.try_wait() {
            Ok(Some(status)) => {
                if fs::metadata(&output_path).ok().is_some_and(|m| m.len() == 0) {
                    let _ = fs::remove_file(&output_path);
                }
                return Err(format!(
                    "wf-recorder 启动后立即退出（退出码 {:?}），请确认合成器已启用 screencopy",
                    status.code()
                ));
            }
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("检查 wf-recorder 状态失败: {err}"));
            }
        }

        self.active = Some(ActiveRecording {
            child,
            output_path: output_path.clone(),
            started_at: Instant::now(),
            region: validated_region,
        });
        Ok(output_path)
    }

    /// Take ownership of the running `ActiveRecording` so callers can finalize it
    /// without holding a mutex across the graceful wait loop.
    pub fn take_active(&mut self) -> Option<ActiveRecording> {
        self.active.take()
    }

    /// Stop the current recording via `kill -INT <pid>` so MP4/MKV finalizes cleanly.
    pub fn stop(&mut self) -> Result<RecordingSummary, String> {
        let rec = self
            .active
            .take()
            .ok_or_else(|| "当前没有正在进行的录屏".to_string())?;
        finalize_recording(rec)
    }

    /// Poll child liveness without blocking.
    pub fn poll_status(&mut self) -> RecordingPoll {
        let wait_result = match self.active.as_mut() {
            Some(rec) => rec.child.try_wait(),
            None => return RecordingPoll::Idle,
        };
        match wait_result {
            Ok(None) => {
                let Some(rec) = self.active.as_ref() else {
                    return RecordingPoll::Idle;
                };
                RecordingPoll::Running {
                    path: rec.output_path.clone(),
                    elapsed_secs: rec.started_at.elapsed().as_secs(),
                }
            }
            Ok(Some(status)) => {
                let path = self
                    .active
                    .take()
                    .map(|r| r.output_path)
                    .unwrap_or_default();
                RecordingPoll::ExitedUnexpectedly {
                    path,
                    exit_code: status.code(),
                }
            }
            Err(_) => {
                let path = self
                    .active
                    .take()
                    .map(|r| r.output_path)
                    .unwrap_or_default();
                RecordingPoll::ExitedUnexpectedly {
                    path,
                    exit_code: None,
                }
            }
        }
    }

    #[cfg(test)]
    fn start_test_process(&mut self, output_path: PathBuf, child: Child) {
        self.active = Some(ActiveRecording {
            child,
            output_path,
            started_at: Instant::now(),
            region: None,
        });
    }
}

impl Drop for RecordingController {
    fn drop(&mut self) {
        if let Some(mut rec) = self.active.take() {
            terminate_with_sigint(&mut rec.child, Duration::from_millis(1500));
        }
    }
}

/// Gracefully stop a running `ActiveRecording` via `kill -INT <pid>` and inspect
/// the finalized media file on disk.
pub fn finalize_recording(mut rec: ActiveRecording) -> Result<RecordingSummary, String> {
    let duration_secs = rec.started_at.elapsed().as_secs();
    terminate_with_sigint(&mut rec.child, Duration::from_secs(4));

    let meta = fs::metadata(&rec.output_path)
        .map_err(|_| format!("录屏已停止，但未找到输出文件: {}", rec.output_path.display()))?;
    if meta.len() == 0 {
        let _ = fs::remove_file(&rec.output_path);
        return Err("录屏已停止，但输出视频为空文件".into());
    }
    Ok(RecordingSummary {
        path: rec.output_path,
        duration_secs,
        size_bytes: meta.len(),
    })
}

fn terminate_with_sigint(child: &mut Child, grace: Duration) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    let pid = child.id().to_string();
    let _ = Command::new("kill")
        .args(["-INT", &pid])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => return,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

// ---------------------------------------------------------------------------
// Media library scanner & file helpers
// ---------------------------------------------------------------------------

/// Media kind for scanned capture items.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureKind {
    Image,
    Video,
}

impl CaptureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "截图",
            Self::Video => "录屏",
        }
    }
}

/// Scanned screenshot or recording media entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureEntry {
    pub name: String,
    pub path: PathBuf,
    pub kind: CaptureKind,
    pub size_bytes: u64,
    pub modified_secs: u64,
}

impl CaptureEntry {
    pub fn size_label(&self) -> String {
        files::format_bytes(self.size_bytes)
    }

    pub fn time_label(&self, tz_offset_secs: i64) -> String {
        if self.modified_secs == 0 {
            "未知时间".into()
        } else {
            format_timestamp_display(self.modified_secs, tz_offset_secs)
        }
    }

    pub fn extension_upper(&self) -> String {
        self.path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_uppercase())
            .unwrap_or_else(|| self.kind.label().to_string())
    }
}

/// Classify a file extension (case-insensitive) into Image or Video.
pub fn classify_capture_extension(ext: &str) -> Option<CaptureKind> {
    match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" => Some(CaptureKind::Image),
        "mp4" | "mkv" | "webm" | "mov" | "avi" => Some(CaptureKind::Video),
        _ => None,
    }
}

/// Scan screenshot and recording directories and return all media sorted newest first.
pub fn scan_captures(shots_dir: &Path, recs_dir: &Path) -> Vec<CaptureEntry> {
    let mut entries = Vec::new();
    if shots_dir == recs_dir {
        scan_dir_filtered(shots_dir, None, &mut entries);
    } else {
        scan_dir_filtered(shots_dir, Some(CaptureKind::Image), &mut entries);
        scan_dir_filtered(recs_dir, Some(CaptureKind::Video), &mut entries);
    }
    entries.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| b.name.cmp(&a.name))
    });
    entries
}

fn scan_dir_filtered(
    dir: &Path,
    expected_kind: Option<CaptureKind>,
    out: &mut Vec<CaptureEntry>,
) {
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
        if !meta.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let Some(kind) = classify_capture_extension(ext) else {
            continue;
        };
        if expected_kind.is_some_and(|want| want != kind) {
            continue;
        }
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        out.push(CaptureEntry {
            name,
            path,
            kind,
            size_bytes: meta.len(),
            modified_secs,
        });
    }
}

/// Copy a capture file path into the Wayland clipboard via `wl-copy`.
pub fn copy_capture_path(path: &Path) -> Result<(), String> {
    clipboard::write_wayland_clipboard(&path.display().to_string())
}

/// Copy arbitrary helper text (such as install commands) to Wayland clipboard.
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    clipboard::write_wayland_clipboard(text)
}

/// Move a capture file safely into the XDG Trash via GIO.
pub fn trash_capture(path: &Path) -> Result<(), String> {
    files::trash_entry(path)
}

/// Open a capture file with the system default handler.
pub fn open_capture(path: &Path) -> Result<(), String> {
    files::open_with_default_app(path)
}

/// Ensure a capture directory exists and open it in the default file manager.
pub fn ensure_and_open_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("无法创建目录 {}: {e}", dir.display()))?;
    files::open_with_default_app(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_math_handles_epoch_leap_year_and_timezones() {
        // 1970-01-01 00:00:00 UTC
        assert_eq!(
            civil_from_unix_secs(0, 0),
            CalendarDateTime {
                year: 1970,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0,
                second: 0,
            }
        );

        // 2024-02-29 12:34:56 UTC (leap day)
        // 19782 days * 86400 + 12*3600 + 34*60 + 56 = 1_709_210_096
        let leap_ts = 19_782 * 86_400 + 12 * 3600 + 34 * 60 + 56;
        assert_eq!(
            format_timestamp_compact(leap_ts, 0),
            "20240229-123456"
        );
        assert_eq!(
            format_timestamp_display(leap_ts, 0),
            "2024-02-29 12:34:56"
        );

        // Timezone rollover: 2024-02-29 22:10:00 UTC + 08:00 -> 2024-03-01 06:10:00
        let late_leap_ts = 19_782 * 86_400 + 22 * 3600 + 10 * 60;
        assert_eq!(
            format_timestamp_compact(late_leap_ts, 8 * 3600),
            "20240301-061000"
        );

        // Negative timezone rollover: 2024-03-01 02:00:00 UTC - 05:00 -> 2024-02-29 21:00:00
        let march_first_ts = 19_783 * 86_400 + 2 * 3600;
        assert_eq!(
            format_timestamp_compact(march_first_ts, -5 * 3600),
            "20240229-210000"
        );

        assert_eq!(parse_tz_offset_secs("+0800"), Some(28_800));
        assert_eq!(parse_tz_offset_secs("-05:30"), Some(-19_800));
        assert_eq!(parse_tz_offset_secs("Z"), Some(0));
        assert_eq!(parse_tz_offset_secs("invalid"), None);
        assert_eq!(parse_tz_offset_secs("+2500"), None);
    }

    #[test]
    fn generates_timestamped_filenames_and_avoids_collisions() {
        let ts = 20_818 * 86_400 + 23 * 3600 + 59 * 60 + 59; // 2026-12-31 23:59:59 UTC
        assert_eq!(
            screenshot_filename_at(ts, 0),
            "tandem-shot-20261231-235959.png"
        );
        assert_eq!(
            recording_filename_at(ts, 0),
            "tandem-rec-20261231-235959.mp4"
        );

        let dir = tempfile::tempdir().unwrap();
        let first = unique_output_path(dir.path(), "tandem-shot-20261231-235959", "png");
        assert_eq!(
            first.file_name().unwrap().to_str().unwrap(),
            "tandem-shot-20261231-235959.png"
        );
        fs::write(&first, b"img1").unwrap();

        let second = unique_output_path(dir.path(), "tandem-shot-20261231-235959", "png");
        assert_eq!(
            second.file_name().unwrap().to_str().unwrap(),
            "tandem-shot-20261231-235959-1.png"
        );
        fs::write(&second, b"img2").unwrap();

        let third = unique_output_path(dir.path(), "tandem-shot-20261231-235959", "png");
        assert_eq!(
            third.file_name().unwrap().to_str().unwrap(),
            "tandem-shot-20261231-235959-2.png"
        );
    }

    #[test]
    fn validates_slurp_geometry_and_builds_cli_args() {
        assert_eq!(
            validate_slurp_geometry("120,80 1280x720\n").unwrap(),
            "120,80 1280x720"
        );
        assert_eq!(
            validate_slurp_geometry("-1920,0 1920x1080").unwrap(),
            "-1920,0 1920x1080"
        );
        assert!(validate_slurp_geometry("").is_err());
        assert!(validate_slurp_geometry("10,20 0x400").is_err());
        assert!(validate_slurp_geometry("10,20 400x0").is_err());
        assert!(validate_slurp_geometry("10,20 bad").is_err());
        assert!(validate_slurp_geometry("10,20 300x200 extra").is_err());

        let shot = Path::new("/tmp/tandem-shot.png");
        assert_eq!(build_grim_args(None, shot), vec![OsString::from("/tmp/tandem-shot.png")]);
        assert_eq!(
            build_grim_args(Some("10,20 300x200"), shot),
            vec![
                OsString::from("-g"),
                OsString::from("10,20 300x200"),
                OsString::from("/tmp/tandem-shot.png"),
            ]
        );

        let rec = Path::new("/tmp/tandem-rec.mp4");
        assert_eq!(
            build_wf_recorder_args(rec, None),
            vec![OsString::from("-f"), OsString::from("/tmp/tandem-rec.mp4")]
        );
        assert_eq!(
            build_wf_recorder_args(rec, Some("0,0 800x600")),
            vec![
                OsString::from("-g"),
                OsString::from("0,0 800x600"),
                OsString::from("-f"),
                OsString::from("/tmp/tandem-rec.mp4"),
            ]
        );
    }

    #[test]
    fn probes_executable_tools_and_ignores_non_executable_files() {
        let bin_dir = tempfile::tempdir().unwrap();
        let alt_dir = tempfile::tempdir().unwrap();

        let make_exec = |path: &Path| {
            fs::write(path, "#!/bin/sh\nexit 0\n").unwrap();
            let mut perms = fs::metadata(path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(path, perms).unwrap();
        };

        make_exec(&bin_dir.path().join("grim"));
        make_exec(&bin_dir.path().join("wl-copy"));
        make_exec(&alt_dir.path().join("wf-recorder"));

        // Non-executable slurp should NOT be treated as available.
        let non_exec = bin_dir.path().join("slurp");
        fs::write(&non_exec, "not executable").unwrap();
        let mut ro_perms = fs::metadata(&non_exec).unwrap().permissions();
        ro_perms.set_mode(0o644);
        fs::set_permissions(&non_exec, ro_perms).unwrap();

        let tools = CaptureTools::probe_in_paths(&[
            bin_dir.path().to_path_buf(),
            alt_dir.path().to_path_buf(),
        ]);
        assert!(tools.grim);
        assert!(!tools.slurp);
        assert!(tools.wf_recorder);
        assert!(tools.wl_copy);
        assert!(!tools.ffmpeg);
        assert_eq!(tools.available_count(), 3);
        assert_eq!(tools.total_count(), 5);
        assert!(tools.is_mode_ready(CaptureMode::FullScreen));
        assert!(!tools.is_mode_ready(CaptureMode::Region));
        assert_eq!(tools.missing_for_mode(CaptureMode::Region), vec!["slurp"]);
        assert!(tools.is_mode_ready(CaptureMode::ScreenRecord));
        assert_eq!(tools.status_items().len(), 5);
    }

    #[test]
    fn scans_filters_and_sorts_captures_newest_first() {
        let root = tempfile::tempdir().unwrap();
        let shots = root.path().join("Screenshots");
        let recs = root.path().join("Recordings");
        fs::create_dir(&shots).unwrap();
        fs::create_dir(&recs).unwrap();

        fs::write(shots.join("tandem-shot-20260101-100000.png"), vec![0_u8; 1024]).unwrap();
        fs::write(shots.join("tandem-shot-20260102-120000.PNG"), vec![0_u8; 2048]).unwrap();
        fs::write(shots.join(".hidden.png"), b"ignore").unwrap();
        fs::write(shots.join("notes.txt"), b"ignore").unwrap();
        fs::create_dir(shots.join("subdir.png")).unwrap();

        fs::write(recs.join("clip.mkv"), vec![0_u8; 512]).unwrap();
        fs::write(recs.join("tandem-rec-20260102-150000.mp4"), vec![0_u8; 4096]).unwrap();
        fs::write(recs.join("stray.png"), b"wrong dir kind").unwrap();

        let items = scan_captures(&shots, &recs);
        assert_eq!(items.len(), 4);

        let shot_items: Vec<&CaptureEntry> = items
            .iter()
            .filter(|e| e.kind == CaptureKind::Image)
            .collect();
        let rec_items: Vec<&CaptureEntry> = items
            .iter()
            .filter(|e| e.kind == CaptureKind::Video)
            .collect();
        assert_eq!(shot_items.len(), 2);
        assert_eq!(rec_items.len(), 2);

        // Verify deterministic newest-first (timestamp desc, then name desc tie-breaker).
        assert_eq!(shot_items[0].name, "tandem-shot-20260102-120000.PNG");
        assert_eq!(shot_items[0].extension_upper(), "PNG");
        assert_eq!(shot_items[0].size_label(), "2.0 KB");
        assert_eq!(rec_items[0].name, "tandem-rec-20260102-150000.mp4");
        assert_eq!(rec_items[0].size_bytes, 4096);

        // Missing directories return empty cleanly.
        let empty = scan_captures(&root.path().join("nope1"), &root.path().join("nope2"));
        assert!(empty.is_empty());

        // Scanning the same directory for both kinds yields each media file once.
        let combined = scan_captures(&recs, &recs);
        assert_eq!(combined.len(), 3); // clip.mkv, tandem-rec-*.mp4, stray.png
    }

    #[test]
    fn recording_controller_lifecycle_and_sigint_finalization() {
        let mut ctrl = RecordingController::new();
        assert!(!ctrl.is_recording());
        assert_eq!(ctrl.poll_status(), RecordingPoll::Idle);
        assert!(ctrl.stop().is_err());

        let dir = tempfile::tempdir().unwrap();
        assert!(take_screenshot(CaptureMode::ScreenRecord, dir.path()).is_err());

        // Spawn a harmless sleep process and verify graceful SIGINT termination.
        let out_file = dir.path().join("tandem-rec-test.mp4");
        fs::write(&out_file, b"fake-mp4-payload").unwrap();
        let child = Command::new("sleep")
            .arg("5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        ctrl.start_test_process(out_file.clone(), child);

        assert!(ctrl.is_recording());
        assert_eq!(ctrl.active_path(), Some(out_file.as_path()));
        assert!(matches!(ctrl.poll_status(), RecordingPoll::Running { .. }));

        let summary = ctrl.stop().unwrap();
        assert!(!ctrl.is_recording());
        assert_eq!(summary.path, out_file);
        assert_eq!(summary.size_bytes, 16);
        assert_eq!(ctrl.poll_status(), RecordingPoll::Idle);
    }

    #[test]
    fn formats_delays_and_recording_durations() {
        assert_eq!(format_delay_label(0), "立即");
        assert_eq!(format_delay_label(3), "3 秒");
        assert_eq!(format_delay_label(5), "5 秒");
        assert_eq!(format_duration_mmss(0), "00:00");
        assert_eq!(format_duration_mmss(59), "00:59");
        assert_eq!(format_duration_mmss(65), "01:05");
        assert_eq!(format_duration_mmss(3661), "61:01");

        let dirs = CaptureDirs::new(PathBuf::from("/tmp/shots"), PathBuf::from("/tmp/recs"));
        assert_eq!(dirs.dir_for_mode(CaptureMode::FullScreen), Path::new("/tmp/shots"));
        assert_eq!(dirs.dir_for_mode(CaptureMode::Region), Path::new("/tmp/shots"));
        assert_eq!(dirs.dir_for_mode(CaptureMode::Window), Path::new("/tmp/shots"));
        assert_eq!(dirs.dir_for_mode(CaptureMode::ScreenRecord), Path::new("/tmp/recs"));
        assert_eq!(CaptureMode::FullScreen.short_label(), "全屏");
        assert_eq!(CaptureMode::ScreenRecord.action_verb(), "开始录屏");
        assert_eq!(CaptureMode::Region.action_verb(), "开始截图");
    }
}
