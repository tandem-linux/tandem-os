//! Backend domain service for TandemOS `clock` built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) implementation covering:
//! - Civil date/time conversion from Unix timestamps via Howard Hinnant's algorithm
//! - Multi-timezone World Clock snapshots and relative offset / day-night labels
//! - Alarm model, deduplicated minute triggering, and atomic JSON persistence
//! - Pomodoro / Focus countdown timer state machine
//! - Stopwatch state machine with cumulative and per-lap delta calculations

use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A civil calendar date and wall-clock time at a fixed UTC offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// ISO weekday: `1` = Monday (周一) ..= `7` = Sunday (周日).
    pub weekday: u8,
    /// Fixed timezone offset from UTC in minutes (e.g. `+480` for UTC+8).
    pub offset_minutes: i32,
}

impl CivilDateTime {
    /// Convert Unix epoch seconds and a fixed UTC offset (in minutes) into a civil date/time.
    pub fn from_unix_secs(unix_secs: i64, offset_minutes: i32) -> Self {
        let shifted = unix_secs.saturating_add(i64::from(offset_minutes) * 60);
        let days = shifted.div_euclid(86_400);
        let sec_of_day = shifted.rem_euclid(86_400) as u32;
        let (year, month, day) = civil_from_days(days);
        let hour = (sec_of_day / 3600) as u8;
        let minute = ((sec_of_day % 3600) / 60) as u8;
        let second = (sec_of_day % 60) as u8;
        // 1970-01-01 (day 0) was Thursday (ISO weekday 4).
        let weekday = ((days + 3).rem_euclid(7) + 1) as u8;
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            weekday,
            offset_minutes,
        }
    }

    /// Returns `true` during daytime hours (`06:00..18:00`).
    pub fn is_daytime(&self) -> bool {
        (6..18).contains(&self.hour)
    }

    /// Monotonic minute tuple used to deduplicate alarm triggers within the same minute.
    pub fn minute_key(&self) -> (i32, u8, u8, u8, u8) {
        (self.year, self.month, self.day, self.hour, self.minute)
    }

    /// Full Chinese weekday label (`星期一` .. `星期日`).
    pub fn weekday_zh(&self) -> &'static str {
        match self.weekday {
            1 => "星期一",
            2 => "星期二",
            3 => "星期三",
            4 => "星期四",
            5 => "星期五",
            6 => "星期六",
            _ => "星期日",
        }
    }

    /// Format wall-clock time as `HH:MM:SS`.
    pub fn format_hms(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }

    /// Format wall-clock time as `HH:MM`.
    pub fn format_hm(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// Format full Chinese date with weekday (`2027 年 01 月 02 日 · 星期六`).
    pub fn format_date_zh(&self) -> String {
        format!(
            "{} 年 {:02} 月 {:02} 日 · {}",
            self.year,
            self.month,
            self.day,
            self.weekday_zh()
        )
    }
}

/// Howard Hinnant's civil-from-days algorithm: converts days since `1970-01-01`
/// (which may be negative) into proleptic Gregorian `(year, month, day)`.
pub fn civil_from_days(z: i64) -> (i32, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };
    (year as i32, m as u8, d as u8)
}

/// Returns current Unix timestamp in seconds from `SystemTime::now()`.
pub fn current_unix_secs() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => dur.as_secs() as i64,
        Err(err) => -(err.duration().as_secs() as i64),
    }
}

/// Parse an ISO-8601 numeric UTC offset such as `"+0800"`, `"-0500"`, `"+05:30"`, or `"Z"`.
pub fn parse_utc_offset_hhmm(raw: &str) -> Option<i32> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let (sign, rest) = if let Some(r) = s.strip_prefix('+') {
        (1, r)
    } else {
        let r = s.strip_prefix('-')?;
        (-1, r)
    };
    let clean: String = rest.chars().filter(|c| *c != ':').collect();
    if clean.len() != 4 || !clean.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = clean[0..2].parse().ok()?;
    let mins: i32 = clean[2..4].parse().ok()?;
    if hours > 14 || mins >= 60 {
        return None;
    }
    let total = sign * (hours * 60 + mins);
    (-14 * 60..=14 * 60).contains(&total).then_some(total)
}

/// Detect the system's current local UTC offset in minutes via GLib, defaulting to UTC+8.
pub fn detect_local_utc_offset_minutes() -> i32 {
    gio::glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%z").ok())
        .and_then(|s| parse_utc_offset_hhmm(s.as_str()))
        .unwrap_or(8 * 60)
}

/// Format a UTC offset in minutes as `"UTC+8"`, `"UTC+0"`, `"UTC-5"`, or `"UTC+5:30"`.
pub fn format_utc_offset(offset_minutes: i32) -> String {
    if offset_minutes == 0 {
        return "UTC+0".to_string();
    }
    let sign = if offset_minutes > 0 { '+' } else { '-' };
    let abs = offset_minutes.abs();
    let hours = abs / 60;
    let mins = abs % 60;
    if mins == 0 {
        format!("UTC{sign}{hours}")
    } else {
        format!("UTC{sign}{hours}:{mins:02}")
    }
}

/// Format a city's timezone difference relative to local time in idiomatic Chinese
/// (e.g. `"与本地同步"`, `"+1 小时"`, `"-13 小时"`).
pub fn format_relative_offset_zh(city_offset_minutes: i32, local_offset_minutes: i32) -> String {
    let diff = city_offset_minutes - local_offset_minutes;
    if diff == 0 {
        return "与本地同步".to_string();
    }
    let sign = if diff > 0 { "+" } else { "-" };
    let abs = diff.abs();
    let hours = abs / 60;
    let mins = abs % 60;
    if mins == 0 {
        format!("{sign}{hours} 小时")
    } else if hours == 0 {
        format!("{sign}{mins} 分钟")
    } else {
        format!("{sign}{hours} 小时 {mins} 分")
    }
}

/// Compare calendar dates between a remote city and local time (`"今日"` / `"明日"` / `"昨日"`).
pub fn format_day_relation_zh(city: &CivilDateTime, local: &CivilDateTime) -> &'static str {
    match (city.year, city.month, city.day).cmp(&(local.year, local.month, local.day)) {
        Ordering::Equal => "今日",
        Ordering::Greater => "明日",
        Ordering::Less => "昨日",
    }
}

/// Short Chinese weekday name for ISO day `1..=7` (`周一` .. `周日`).
pub fn weekday_short_zh(day: u8) -> &'static str {
    match day {
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        6 => "周六",
        _ => "周日",
    }
}

/// Curated world city timezone entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldCity {
    pub id: &'static str,
    pub name: &'static str,
    pub region: &'static str,
    pub offset_minutes: i32,
}

/// Built-in global cities displayed in TandemOS World Clock.
pub const DEFAULT_WORLD_CITIES: &[WorldCity] = &[
    WorldCity {
        id: "shanghai",
        name: "上海",
        region: "中国 · 东八区",
        offset_minutes: 8 * 60,
    },
    WorldCity {
        id: "tokyo",
        name: "东京",
        region: "日本 · 东九区",
        offset_minutes: 9 * 60,
    },
    WorldCity {
        id: "singapore",
        name: "新加坡",
        region: "新加坡 · 东八区",
        offset_minutes: 8 * 60,
    },
    WorldCity {
        id: "sydney",
        name: "悉尼",
        region: "澳大利亚 · 东十一区",
        offset_minutes: 11 * 60,
    },
    WorldCity {
        id: "london",
        name: "伦敦",
        region: "英国 · 零时区",
        offset_minutes: 0,
    },
    WorldCity {
        id: "paris",
        name: "巴黎",
        region: "法国 · 东一区",
        offset_minutes: 60,
    },
    WorldCity {
        id: "new_york",
        name: "纽约",
        region: "美国 · 西五区",
        offset_minutes: -5 * 60,
    },
    WorldCity {
        id: "san_francisco",
        name: "旧金山",
        region: "美国 · 西八区",
        offset_minutes: -8 * 60,
    },
];

/// Computed live snapshot for a single world city at a given Unix timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldCitySnapshot {
    pub city: WorldCity,
    pub time: CivilDateTime,
    pub utc_label: String,
    pub relative_offset: String,
    pub day_relation: &'static str,
    pub is_daytime: bool,
}

/// Compute world clock snapshots for all default cities at `unix_secs` relative to `local_offset_minutes`.
pub fn snapshot_world_cities(unix_secs: i64, local_offset_minutes: i32) -> Vec<WorldCitySnapshot> {
    let local = CivilDateTime::from_unix_secs(unix_secs, local_offset_minutes);
    DEFAULT_WORLD_CITIES
        .iter()
        .copied()
        .map(|city| {
            let time = CivilDateTime::from_unix_secs(unix_secs, city.offset_minutes);
            WorldCitySnapshot {
                city,
                utc_label: format_utc_offset(city.offset_minutes),
                relative_offset: format_relative_offset_zh(
                    city.offset_minutes,
                    local_offset_minutes,
                ),
                day_relation: format_day_relation_zh(&time, &local),
                is_daytime: time.is_daytime(),
                time,
            }
        })
        .collect()
}

/// Persisted alarm item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlarmItem {
    pub id: u64,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    pub enabled: bool,
    /// Active ISO weekdays (`1` = Monday ..= `7` = Sunday). Empty means one-shot.
    #[serde(default)]
    pub repeat_days: Vec<u8>,
}

impl AlarmItem {
    /// Formatted `HH:MM` wall-clock target.
    pub fn time_label(&self) -> String {
        format!("{:02}:{:02}", self.hour % 24, self.minute % 60)
    }

    /// Idiomatic Chinese repetition summary (`仅一次`, `每天`, `工作日`, `周末`, or day list).
    pub fn repeat_label(&self) -> String {
        let days = normalize_repeat_days(&self.repeat_days);
        if days.is_empty() {
            return "仅一次".to_string();
        }
        if days == [1, 2, 3, 4, 5, 6, 7] {
            return "每天".to_string();
        }
        if days == [1, 2, 3, 4, 5] {
            return "工作日".to_string();
        }
        if days == [6, 7] {
            return "周末".to_string();
        }
        days.into_iter()
            .map(weekday_short_zh)
            .collect::<Vec<_>>()
            .join("、")
    }

    /// Returns `true` if this alarm is enabled and scheduled for `now`'s weekday/hour/minute.
    pub fn matches_time(&self, now: &CivilDateTime) -> bool {
        self.enabled
            && self.hour == now.hour
            && self.minute == now.minute
            && (self.repeat_days.is_empty() || self.repeat_days.contains(&now.weekday))
    }
}

fn normalize_repeat_days(days: &[u8]) -> Vec<u8> {
    let mut clean: Vec<u8> = days
        .iter()
        .copied()
        .filter(|d| (1..=7).contains(d))
        .collect();
    clean.sort_unstable();
    clean.dedup();
    clean
}

/// Default JSON storage path (`~/.local/share/tandem/clock-alarms.json`).
pub fn alarms_storage_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::files::home_dir().join(".local/share"));
    base.join("tandem/clock-alarms.json")
}

/// In-memory alarm collection with persistence and same-minute trigger deduplication.
#[derive(Clone, Debug, Default)]
pub struct AlarmStore {
    pub alarms: Vec<AlarmItem>,
    next_id: u64,
    last_triggered: HashMap<u64, (i32, u8, u8, u8, u8)>,
}

impl AlarmStore {
    pub fn new(alarms: Vec<AlarmItem>) -> Self {
        let mut normalized: Vec<AlarmItem> = alarms
            .into_iter()
            .map(|mut item| {
                item.hour %= 24;
                item.minute %= 60;
                item.repeat_days = normalize_repeat_days(&item.repeat_days);
                if item.label.trim().is_empty() {
                    item.label = "闹钟".to_string();
                }
                item
            })
            .collect();
        let next_id = normalized
            .iter()
            .map(|a| a.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
            .max(1);
        normalized.sort_by_key(|a| (a.hour, a.minute, a.id));
        Self {
            alarms: normalized,
            next_id,
            last_triggered: HashMap::new(),
        }
    }

    /// Starter alarms displayed before the user has created a persisted alarm file.
    pub fn with_defaults() -> Self {
        Self::new(vec![
            AlarmItem {
                id: 1,
                hour: 8,
                minute: 0,
                label: "晨间起床".to_string(),
                enabled: false,
                repeat_days: vec![1, 2, 3, 4, 5],
            },
            AlarmItem {
                id: 2,
                hour: 14,
                minute: 0,
                label: "午后专注提醒".to_string(),
                enabled: false,
                repeat_days: vec![1, 2, 3, 4, 5],
            },
        ])
    }

    /// Load alarms from `path`, falling back to `with_defaults()` if the file does not exist.
    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Vec<AlarmItem>>(&raw) {
                Ok(list) => Self::new(list),
                Err(_) => Self::with_defaults(),
            },
            Err(_) => Self::with_defaults(),
        }
    }

    /// Atomically persist alarms to `path` as pretty-printed JSON.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建闹钟目录失败: {e}"))?;
        }
        let json =
            serde_json::to_string_pretty(&self.alarms).map_err(|e| format!("序列化闹钟失败: {e}"))?;
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, json).map_err(|e| format!("写入临时闹钟文件失败: {e}"))?;
        fs::rename(&tmp_path, path).map_err(|e| format!("保存闹钟文件失败: {e}"))?;
        Ok(())
    }

    /// Create, enable, and insert a new alarm.
    pub fn add_alarm(
        &mut self,
        hour: u8,
        minute: u8,
        label: String,
        repeat_days: Vec<u8>,
    ) -> AlarmItem {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let trimmed = label.trim();
        let item = AlarmItem {
            id,
            hour: hour % 24,
            minute: minute % 60,
            label: if trimmed.is_empty() {
                "闹钟".to_string()
            } else {
                trimmed.to_string()
            },
            enabled: true,
            repeat_days: normalize_repeat_days(&repeat_days),
        };
        self.alarms.push(item.clone());
        self.alarms.sort_by_key(|a| (a.hour, a.minute, a.id));
        item
    }

    /// Toggle an alarm's enabled state, returning the new state if found.
    pub fn toggle_alarm(&mut self, id: u64) -> Option<bool> {
        let alarm = self.alarms.iter_mut().find(|a| a.id == id)?;
        alarm.enabled = !alarm.enabled;
        Some(alarm.enabled)
    }

    /// Delete an alarm by ID.
    pub fn remove_alarm(&mut self, id: u64) -> bool {
        let before = self.alarms.len();
        self.alarms.retain(|a| a.id != id);
        self.last_triggered.remove(&id);
        self.alarms.len() != before
    }

    /// Number of currently enabled alarms.
    pub fn active_count(&self) -> usize {
        self.alarms.iter().filter(|a| a.enabled).count()
    }

    /// Check which alarms are due at `now` without ever re-firing the same alarm
    /// within the same calendar minute. One-shot alarms (`repeat_days.is_empty()`)
    /// are automatically disabled once triggered.
    pub fn check_due(&mut self, now: &CivilDateTime) -> Vec<AlarmItem> {
        let key = now.minute_key();
        let mut due = Vec::new();
        for alarm in &mut self.alarms {
            if !alarm.matches_time(now) {
                continue;
            }
            if self.last_triggered.get(&alarm.id) == Some(&key) {
                continue;
            }
            self.last_triggered.insert(alarm.id, key);
            due.push(alarm.clone());
            if alarm.repeat_days.is_empty() {
                alarm.enabled = false;
            }
        }
        due
    }
}

/// Pomodoro / Focus countdown preset modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusMode {
    Focus25,
    ShortBreak5,
    LongBreak15,
    Custom(u64),
}

impl FocusMode {
    pub fn default_duration_secs(self) -> u64 {
        match self {
            Self::Focus25 => 25 * 60,
            Self::ShortBreak5 => 5 * 60,
            Self::LongBreak15 => 15 * 60,
            Self::Custom(secs) => secs.max(1),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Focus25 => "25 分钟专注",
            Self::ShortBreak5 => "5 分钟短休",
            Self::LongBreak15 => "15 分钟长休",
            Self::Custom(60) => "1 分钟测试",
            Self::Custom(_) => "自定义专注",
        }
    }

    pub fn is_focus_session(self) -> bool {
        matches!(self, Self::Focus25 | Self::Custom(_))
    }
}

/// Result of advancing a [`FocusTimer`] by one or more seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTickOutcome {
    Idle,
    Running,
    Completed {
        mode: FocusMode,
        completed_sessions: u32,
    },
}

/// Pomodoro / Focus countdown state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusTimer {
    pub duration_secs: u64,
    pub remaining_secs: u64,
    pub running: bool,
    pub mode: FocusMode,
    pub completed_sessions: u32,
}

impl Default for FocusTimer {
    fn default() -> Self {
        Self::new(FocusMode::Focus25)
    }
}

impl FocusTimer {
    pub fn new(mode: FocusMode) -> Self {
        let duration_secs = mode.default_duration_secs();
        Self {
            duration_secs,
            remaining_secs: duration_secs,
            running: false,
            mode,
            completed_sessions: 0,
        }
    }

    pub fn select_preset(&mut self, mode: FocusMode) {
        let duration_secs = mode.default_duration_secs();
        self.mode = mode;
        self.duration_secs = duration_secs;
        self.remaining_secs = duration_secs;
        self.running = false;
    }

    pub fn start(&mut self) {
        if self.remaining_secs == 0 {
            self.remaining_secs = self.duration_secs;
        }
        self.running = true;
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    pub fn toggle(&mut self) {
        if self.running {
            self.pause();
        } else {
            self.start();
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining_secs = self.duration_secs;
    }

    /// Advance the countdown by `elapsed_secs`. Returns [`FocusTickOutcome::Completed`]
    /// on the exact tick when `remaining_secs` reaches zero.
    pub fn tick(&mut self, elapsed_secs: u64) -> FocusTickOutcome {
        if !self.running {
            return FocusTickOutcome::Idle;
        }
        if elapsed_secs == 0 {
            return FocusTickOutcome::Running;
        }
        self.remaining_secs = self.remaining_secs.saturating_sub(elapsed_secs);
        if self.remaining_secs == 0 {
            self.running = false;
            if self.mode.is_focus_session() {
                self.completed_sessions = self.completed_sessions.saturating_add(1);
            }
            FocusTickOutcome::Completed {
                mode: self.mode,
                completed_sessions: self.completed_sessions,
            }
        } else {
            FocusTickOutcome::Running
        }
    }

    /// Completion fraction in `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        if self.duration_secs == 0 {
            return 1.0;
        }
        let elapsed = self.duration_secs.saturating_sub(self.remaining_secs);
        (elapsed as f32 / self.duration_secs as f32).clamp(0.0, 1.0)
    }
}

/// Computed lap entry with both cumulative time and incremental delta from the previous lap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopwatchLap {
    pub index: usize,
    pub total_ms: u64,
    pub delta_ms: u64,
}

/// High-precision stopwatch state machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stopwatch {
    pub elapsed_ms: u64,
    pub running: bool,
    /// Cumulative elapsed milliseconds captured at each lap.
    pub laps: Vec<u64>,
}

impl Stopwatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self) {
        self.running = true;
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.elapsed_ms = 0;
        self.laps.clear();
    }

    pub fn tick_ms(&mut self, delta_ms: u64) {
        if self.running {
            self.elapsed_ms = self.elapsed_ms.saturating_add(delta_ms);
        }
    }

    /// Record a lap if the stopwatch is running or has non-zero elapsed time.
    pub fn record_lap(&mut self) -> Option<StopwatchLap> {
        if !self.running && self.elapsed_ms == 0 {
            return None;
        }
        let prev = self.laps.last().copied().unwrap_or(0);
        let total_ms = self.elapsed_ms;
        let delta_ms = total_ms.saturating_sub(prev);
        self.laps.push(total_ms);
        Some(StopwatchLap {
            index: self.laps.len(),
            total_ms,
            delta_ms,
        })
    }

    /// Materialize all recorded laps with their incremental lap deltas.
    pub fn lap_entries(&self) -> Vec<StopwatchLap> {
        let mut prev = 0_u64;
        self.laps
            .iter()
            .copied()
            .enumerate()
            .map(|(i, total_ms)| {
                let delta_ms = total_ms.saturating_sub(prev);
                prev = total_ms;
                StopwatchLap {
                    index: i + 1,
                    total_ms,
                    delta_ms,
                }
            })
            .collect()
    }
}

/// Format countdown seconds as `MM:SS`.
pub fn format_mm_ss(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

/// Format stopwatch milliseconds as `MM:SS.d` (tenths of a second).
pub fn format_stopwatch_ms(ms: u64) -> String {
    let total_tenths = ms / 100;
    let tenths = total_tenths % 10;
    let total_secs = total_tenths / 10;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("{mins:02}:{secs:02}.{tenths}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_days_handles_epoch_leap_and_century_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        // 2000-02-29 (divisible by 400 -> leap year)
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        // 2024-02-29 (leap day)
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        // 2027-01-02 (Saturday)
        assert_eq!(civil_from_days(20_820), (2027, 1, 2));

        let dt = CivilDateTime::from_unix_secs(19_782 * 86_400 + 8 * 3600 + 5 * 60 + 9, 0);
        assert_eq!(dt.year, 2024);
        assert_eq!(dt.month, 2);
        assert_eq!(dt.day, 29);
        assert_eq!(dt.weekday, 4); // Thursday
        assert_eq!(dt.format_hms(), "08:05:09");
        assert_eq!(dt.format_date_zh(), "2024 年 02 月 29 日 · 星期四");
    }

    #[test]
    fn world_clock_offset_formatting_and_snapshots() {
        // 2027-01-02 01:30:00 UTC -> Shanghai 09:30 (day), Tokyo 10:30 (+1h), New York 20:30 prev day (-13h, night)
        let unix_secs = 20_820 * 86_400 + 3600 + 30 * 60;
        let snaps = snapshot_world_cities(unix_secs, 8 * 60);
        assert_eq!(snaps.len(), 8);

        let shanghai = snaps.iter().find(|s| s.city.id == "shanghai").unwrap();
        assert_eq!(shanghai.time.format_hm(), "09:30");
        assert_eq!(shanghai.utc_label, "UTC+8");
        assert_eq!(shanghai.relative_offset, "与本地同步");
        assert_eq!(shanghai.day_relation, "今日");
        assert!(shanghai.is_daytime);

        let tokyo = snaps.iter().find(|s| s.city.id == "tokyo").unwrap();
        assert_eq!(tokyo.time.format_hm(), "10:30");
        assert_eq!(tokyo.utc_label, "UTC+9");
        assert_eq!(tokyo.relative_offset, "+1 小时");

        let london = snaps.iter().find(|s| s.city.id == "london").unwrap();
        assert_eq!(london.time.format_hm(), "01:30");
        assert_eq!(london.utc_label, "UTC+0");
        assert_eq!(london.relative_offset, "-8 小时");
        assert!(!london.is_daytime);

        let ny = snaps.iter().find(|s| s.city.id == "new_york").unwrap();
        assert_eq!(ny.time.format_hm(), "20:30");
        assert_eq!(ny.utc_label, "UTC-5");
        assert_eq!(ny.relative_offset, "-13 小时");
        assert_eq!(ny.day_relation, "昨日");
        assert!(!ny.is_daytime);

        assert_eq!(format_utc_offset(5 * 60 + 30), "UTC+5:30");
        assert_eq!(format_relative_offset_zh(5 * 60 + 30, 8 * 60), "-2 小时 30 分");
    }

    #[test]
    fn parse_utc_offset_supports_standard_formats() {
        assert_eq!(parse_utc_offset_hhmm("+0800"), Some(480));
        assert_eq!(parse_utc_offset_hhmm("-0500"), Some(-300));
        assert_eq!(parse_utc_offset_hhmm("+05:30"), Some(330));
        assert_eq!(parse_utc_offset_hhmm("Z"), Some(0));
        assert_eq!(parse_utc_offset_hhmm("invalid"), None);
        assert_eq!(parse_utc_offset_hhmm("+2500"), None);
    }

    #[test]
    fn alarm_trigger_deduplicates_same_minute_and_respects_repeat_days() {
        let mut store = AlarmStore::new(vec![]);
        let mon_alarm = store.add_alarm(8, 30, "晨会".into(), vec![1]);
        let oneshot = store.add_alarm(8, 30, "单次提醒".into(), vec![]);
        let disabled = store.add_alarm(8, 30, "关闭项".into(), vec![1]);
        store.toggle_alarm(disabled.id);
        assert_eq!(store.active_count(), 2);

        // 2027-01-04 is Monday (day 20822)
        let mon_0830_00 = CivilDateTime::from_unix_secs(20_822 * 86_400 + 8 * 3600 + 30 * 60, 0);
        assert_eq!(mon_0830_00.weekday, 1);
        let fired = store.check_due(&mon_0830_00);
        assert_eq!(fired.len(), 2);
        assert!(fired.iter().any(|a| a.id == mon_alarm.id));
        assert!(fired.iter().any(|a| a.id == oneshot.id));

        // Same minute (30 seconds later): must NOT re-fire!
        let mon_0830_30 =
            CivilDateTime::from_unix_secs(20_822 * 86_400 + 8 * 3600 + 30 * 60 + 30, 0);
        assert!(store.check_due(&mon_0830_30).is_empty());

        // One-shot alarm auto-disabled after firing once
        assert_eq!(store.active_count(), 1);
        assert!(!store.alarms.iter().find(|a| a.id == oneshot.id).unwrap().enabled);

        // Tuesday at 08:30: Monday-only alarm must NOT fire
        let tue_0830 = CivilDateTime::from_unix_secs(20_823 * 86_400 + 8 * 3600 + 30 * 60, 0);
        assert_eq!(tue_0830.weekday, 2);
        assert!(store.check_due(&tue_0830).is_empty());

        // Next Monday at 08:30: repeating alarm fires again!
        let next_mon_0830 = CivilDateTime::from_unix_secs(20_829 * 86_400 + 8 * 3600 + 30 * 60, 0);
        assert_eq!(next_mon_0830.weekday, 1);
        let fired_next = store.check_due(&next_mon_0830);
        assert_eq!(fired_next.len(), 1);
        assert_eq!(fired_next[0].id, mon_alarm.id);
    }

    #[test]
    fn alarm_json_persistence_roundtrip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested/clock-alarms.json");

        // Missing file falls back to curated defaults
        let defaults = AlarmStore::load_from(&file);
        assert_eq!(defaults.alarms.len(), 2);
        assert_eq!(defaults.active_count(), 0);

        let mut store = AlarmStore::new(vec![]);
        let added = store.add_alarm(7, 15, "早起跑步".into(), vec![1, 3, 5]);
        assert_eq!(added.time_label(), "07:15");
        assert_eq!(added.repeat_label(), "周一、周三、周五");
        store.save_to(&file).unwrap();

        let reloaded = AlarmStore::load_from(&file);
        assert_eq!(reloaded.alarms.len(), 1);
        assert_eq!(reloaded.alarms[0].label, "早起跑步");
        assert_eq!(reloaded.alarms[0].repeat_days, vec![1, 3, 5]);
        assert!(reloaded.alarms[0].enabled);

        // Removing all alarms and saving persists empty list (not defaults)
        let mut empty = reloaded;
        assert!(empty.remove_alarm(added.id));
        empty.save_to(&file).unwrap();
        let reloaded_empty = AlarmStore::load_from(&file);
        assert!(reloaded_empty.alarms.is_empty());
    }

    #[test]
    fn focus_timer_presets_tick_progress_and_completion() {
        let mut timer = FocusTimer::default();
        assert_eq!(timer.mode, FocusMode::Focus25);
        assert_eq!(timer.duration_secs, 1500);
        assert_eq!(timer.remaining_secs, 1500);
        assert_eq!(timer.tick(5), FocusTickOutcome::Idle);

        // Switch to 1-minute custom test preset
        timer.select_preset(FocusMode::Custom(60));
        assert_eq!(timer.duration_secs, 60);
        assert_eq!(timer.mode.label(), "1 分钟测试");

        timer.start();
        assert_eq!(timer.tick(15), FocusTickOutcome::Running);
        assert_eq!(timer.remaining_secs, 45);
        assert!((timer.progress() - 0.25).abs() < 0.001);

        timer.pause();
        assert_eq!(timer.tick(10), FocusTickOutcome::Idle);
        assert_eq!(timer.remaining_secs, 45);

        timer.start();
        assert_eq!(
            timer.tick(45),
            FocusTickOutcome::Completed {
                mode: FocusMode::Custom(60),
                completed_sessions: 1,
            }
        );
        assert!(!timer.running);
        assert_eq!(timer.remaining_secs, 0);
        assert_eq!(timer.completed_sessions, 1);

        // Restarting from 0 refills full duration automatically
        timer.start();
        assert_eq!(timer.remaining_secs, 60);
        assert!(timer.running);

        // Short break completion does not increment focus session counter
        timer.select_preset(FocusMode::ShortBreak5);
        assert_eq!(timer.duration_secs, 300);
        timer.start();
        assert_eq!(
            timer.tick(300),
            FocusTickOutcome::Completed {
                mode: FocusMode::ShortBreak5,
                completed_sessions: 1,
            }
        );
        assert_eq!(timer.completed_sessions, 1);

        timer.select_preset(FocusMode::LongBreak15);
        assert_eq!(timer.duration_secs, 900);
        timer.start();
        timer.tick(100);
        timer.reset();
        assert!(!timer.running);
        assert_eq!(timer.remaining_secs, 900);
    }

    #[test]
    fn stopwatch_laps_deltas_and_formatters() {
        assert_eq!(format_mm_ss(0), "00:00");
        assert_eq!(format_mm_ss(65), "01:05");
        assert_eq!(format_mm_ss(1500), "25:00");
        assert_eq!(format_stopwatch_ms(0), "00:00.0");
        assert_eq!(format_stopwatch_ms(1_250), "00:01.2");
        assert_eq!(format_stopwatch_ms(65_490), "01:05.4");

        let mut sw = Stopwatch::new();
        assert!(sw.record_lap().is_none());
        sw.tick_ms(500);
        assert_eq!(sw.elapsed_ms, 0);

        sw.start();
        sw.tick_ms(12_300);
        let lap1 = sw.record_lap().unwrap();
        assert_eq!(lap1.index, 1);
        assert_eq!(lap1.total_ms, 12_300);
        assert_eq!(lap1.delta_ms, 12_300);

        sw.tick_ms(8_700);
        let lap2 = sw.record_lap().unwrap();
        assert_eq!(lap2.index, 2);
        assert_eq!(lap2.total_ms, 21_000);
        assert_eq!(lap2.delta_ms, 8_700);

        sw.pause();
        sw.tick_ms(5_000);
        assert_eq!(sw.elapsed_ms, 21_000);

        let entries = sw.lap_entries();
        assert_eq!(entries, vec![lap1, lap2]);

        sw.reset();
        assert!(!sw.running);
        assert_eq!(sw.elapsed_ms, 0);
        assert!(sw.laps.is_empty());
    }
}
