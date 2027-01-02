//! Real Linux session status: Wi-Fi (nmcli), Bluetooth (bluetoothctl), Audio
//! (pactl), Battery (sysfs power_supply with real Charging/Discharging state),
//! IME (fcitx5-remote), and lightweight CPU/Memory telemetry (/proc).
//!
//! Hardware helpers extracted from WacOS `system_status.rs` and extended for
//! TandemOS V4 topbar & telemetry drawer requirements.

use std::{
    fmt, fs,
    io::{self, Read},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const STATUS_TIMEOUT: Duration = Duration::from_millis(1200);
const MAX_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_COMMAND_OUTPUT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryState {
    Charging,
    Discharging,
    Full,
    NotCharging,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatteryStatus {
    pub percent: u8,
    pub state: BatteryState,
    pub ac_online: bool,
}

impl BatteryStatus {
    pub fn short_label(&self) -> String {
        match self.state {
            BatteryState::Charging => format!("⚡{}%", self.percent),
            BatteryState::Full if self.ac_online => format!("⚡{}%", self.percent),
            _ => format!("{}%", self.percent),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImeState {
    /// Chinese / active input method (fcitx5-remote == 2).
    Active,
    /// Direct Latin / inactive input method (fcitx5-remote == 1).
    Inactive,
}

impl ImeState {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Active => "中",
            Self::Inactive => "EN",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TelemetrySnapshot {
    pub cpu_percent: Option<u8>,
    pub mem_used_gib: Option<f32>,
    pub mem_total_gib: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct SystemStatus {
    pub wifi: Option<bool>,
    pub wifi_name: String,
    pub bluetooth: Option<bool>,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
    pub battery: Option<BatteryStatus>,
    pub ime: Option<ImeState>,
    pub telemetry: TelemetrySnapshot,
    pub unavailable: Vec<String>,
}

impl SystemStatus {
    /// Read actual session state on a worker thread (never on the UI thread).
    pub fn read() -> Self {
        let (
            (wifi, wifi_name, wifi_errors),
            (bluetooth, bluetooth_error),
            (volume, muted, audio_errors),
            ime,
        ) = thread::scope(|scope| {
            let wifi = scope.spawn(read_wifi);
            let bluetooth = scope.spawn(read_bluetooth);
            let audio = scope.spawn(read_audio);
            let ime = scope.spawn(read_ime);
            (
                wifi.join()
                    .unwrap_or_else(|_| (None, String::new(), vec!["Wi-Fi worker failed".into()])),
                bluetooth
                    .join()
                    .unwrap_or_else(|_| (None, Some("Bluetooth worker failed".into()))),
                audio
                    .join()
                    .unwrap_or_else(|_| (None, None, vec!["Audio worker failed".into()])),
                ime.join().unwrap_or(None),
            )
        });
        let battery = read_battery_from(Path::new("/sys/class/power_supply"));
        let telemetry = read_telemetry();
        let mut unavailable = wifi_errors;
        unavailable.extend(bluetooth_error);
        unavailable.extend(audio_errors);
        Self {
            wifi,
            wifi_name,
            bluetooth,
            volume,
            muted,
            battery,
            ime,
            telemetry,
            unavailable,
        }
    }

    pub fn request() -> Receiver<Self> {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(Self::read());
        });
        receiver
    }
}

#[derive(Debug)]
pub enum CommandError {
    Unavailable(String),
    Io(String),
    Timeout(String),
    OutputLimit(String),
    Failed {
        program: String,
        code: Option<i32>,
        stderr: String,
    },
    InvalidValue(String),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(p) => write!(f, "{p}: command unavailable"),
            Self::Io(message) | Self::InvalidValue(message) => f.write_str(message),
            Self::Timeout(p) => write!(f, "{p}: command timed out"),
            Self::OutputLimit(p) => write!(f, "{p}: command exceeded output limit"),
            Self::Failed {
                program,
                code,
                stderr,
            } => write!(f, "{program}: exit {code:?}: {}", stderr.trim()),
        }
    }
}

impl std::error::Error for CommandError {}

#[derive(Debug)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
}

/// Execute directly (no shell), with a deadline and a bounded combined output.
pub fn command_with_timeout(
    program: &str,
    args: &[&str],
    timeout: Duration,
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
    let deadline = timeout.min(MAX_COMMAND_TIMEOUT);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let outcome = loop {
        let drained = drain(&mut stdout_reader, &mut stdout, stderr.len(), program)
            .and_then(|_| drain(&mut stderr_reader, &mut stderr, stdout.len(), program));
        if let Err(error) = drained {
            break Err(error);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let drained = drain(&mut stdout_reader, &mut stdout, stderr.len(), program)
                    .and_then(|_| drain(&mut stderr_reader, &mut stderr, stdout.len(), program));
                if let Err(error) = drained {
                    break Err(error);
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
            Err(error) => break Err(io_error(error)),
        }
        if started.elapsed() >= deadline {
            break Err(CommandError::Timeout(program.into()));
        }
        thread::sleep(Duration::from_millis(8).min(deadline.saturating_sub(started.elapsed())));
    };
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    outcome
}

fn drain(
    reader: &mut UnixStream,
    output: &mut Vec<u8>,
    other_len: usize,
    program: &str,
) -> Result<(), CommandError> {
    let mut chunk = [0u8; 2048];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                if output.len() + other_len + n > MAX_COMMAND_OUTPUT {
                    return Err(CommandError::OutputLimit(program.into()));
                }
                output.extend_from_slice(&chunk[..n]);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(CommandError::Io(format!("{program}: {error}"))),
        }
    }
}

fn read_wifi() -> (Option<bool>, String, Vec<String>) {
    let mut errors = Vec::new();
    let enabled = match command_with_timeout("nmcli", &["radio", "wifi"], STATUS_TIMEOUT) {
        Ok(output) => match output.stdout.trim() {
            "enabled" => Some(true),
            "disabled" => Some(false),
            _ => {
                errors.push("Wi-Fi: unrecognized radio state".into());
                None
            }
        },
        Err(error) => {
            errors.push(format!("Wi-Fi: {error}"));
            None
        }
    };
    let mut name = String::new();
    if enabled == Some(true) {
        match command_with_timeout(
            "nmcli",
            &[
                "-t",
                "--escape",
                "yes",
                "-f",
                "ACTIVE,SSID",
                "device",
                "wifi",
                "list",
                "--rescan",
                "no",
            ],
            STATUS_TIMEOUT,
        ) {
            Ok(output) => name = active_ssid(&output.stdout).unwrap_or_default(),
            Err(error) => errors.push(format!("Wi-Fi connection: {error}")),
        }
    }
    (enabled, name, errors)
}

fn active_ssid(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (active, ssid) = line.split_once(':')?;
        if active != "yes" {
            return None;
        }
        let mut name = String::new();
        let mut escaped = false;
        for ch in ssid.chars() {
            if ch == '\\' && !escaped {
                escaped = true;
            } else {
                name.push(ch);
                escaped = false;
            }
        }
        if escaped {
            name.push('\\');
        }
        Some(name)
    })
}

fn read_bluetooth() -> (Option<bool>, Option<String>) {
    match command_with_timeout("bluetoothctl", &["--timeout", "1", "show"], STATUS_TIMEOUT) {
        Ok(output) => match bool_property(&output.stdout, "Powered") {
            Some(powered) => (Some(powered), None),
            None => (
                None,
                Some("Bluetooth: no controller power state available".into()),
            ),
        },
        Err(error) => (None, Some(format!("Bluetooth: {error}"))),
    }
}

fn bool_property(text: &str, key: &str) -> Option<bool> {
    text.lines().find_map(|line| {
        let (name, value) = line.trim().split_once(':')?;
        if name != key {
            return None;
        }
        match value.trim() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        }
    })
}

fn read_audio() -> (Option<f32>, Option<bool>, Vec<String>) {
    let mut errors = Vec::new();
    let volume = match command_with_timeout(
        "pactl",
        &["get-sink-volume", "@DEFAULT_SINK@"],
        STATUS_TIMEOUT,
    ) {
        Ok(output) => {
            let value = parse_volume(&output.stdout);
            if value.is_none() {
                errors.push("Volume: no sink channel values available".into());
            }
            value
        }
        Err(error) => {
            errors.push(format!("Volume: {error}"));
            None
        }
    };
    let muted = match command_with_timeout(
        "pactl",
        &["get-sink-mute", "@DEFAULT_SINK@"],
        STATUS_TIMEOUT,
    ) {
        Ok(output) => {
            let value = bool_property(&output.stdout, "Mute");
            if value.is_none() {
                errors.push("Mute: no sink mute state available".into());
            }
            value
        }
        Err(error) => {
            errors.push(format!("Mute: {error}"));
            None
        }
    };
    (volume, muted, errors)
}

fn parse_volume(text: &str) -> Option<f32> {
    let values: Vec<f32> = text
        .split_whitespace()
        .filter_map(|token| {
            token
                .trim_end_matches(',')
                .strip_suffix('%')?
                .parse::<f32>()
                .ok()
        })
        .filter(|value| value.is_finite() && *value >= 0.0)
        .collect();
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f32>() / values.len() as f32 / 100.0)
    }
}

fn read_ime() -> Option<ImeState> {
    let out = command_with_timeout("fcitx5-remote", &[], Duration::from_millis(400)).ok()?;
    match out.stdout.trim() {
        "2" => Some(ImeState::Active),
        "1" => Some(ImeState::Inactive),
        _ => None,
    }
}

pub fn toggle_ime() -> Result<(), CommandError> {
    command_with_timeout("fcitx5-remote", &["-t"], Duration::from_millis(500)).map(|_| ())
}

/// Reads Linux `/sys/class/power_supply` accurately across AC/Charging/Not charging/Discharging.
pub fn read_battery_from(root: &Path) -> Option<BatteryStatus> {
    let entries = fs::read_dir(root).ok()?;
    let mut ac_online = false;
    let mut battery: Option<(u8, BatteryState)> = None;
    let mut names: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    names.sort_by_key(|e| e.file_name());
    for entry in names {
        let dir = entry.path();
        let kind = fs::read_to_string(dir.join("type")).ok();
        match kind.as_deref().map(str::trim) {
            Some("Mains") => {
                if fs::read_to_string(dir.join("online"))
                    .ok()
                    .is_some_and(|v| v.trim() == "1")
                {
                    ac_online = true;
                }
            }
            Some("Battery") if battery.is_none() => {
                let cap = fs::read_to_string(dir.join("capacity"))
                    .ok()
                    .and_then(|v| v.trim().parse::<u8>().ok())
                    .map(|v| v.min(100));
                if let Some(percent) = cap {
                    let state = match fs::read_to_string(dir.join("status"))
                        .ok()
                        .as_deref()
                        .map(str::trim)
                    {
                        Some("Charging") => BatteryState::Charging,
                        Some("Discharging") => BatteryState::Discharging,
                        Some("Full") => BatteryState::Full,
                        Some("Not charging") => BatteryState::NotCharging,
                        _ => BatteryState::Unknown,
                    };
                    battery = Some((percent, state));
                }
            }
            _ => {}
        }
    }
    battery.map(|(percent, state)| BatteryStatus {
        percent,
        state,
        ac_online,
    })
}

fn read_telemetry() -> TelemetrySnapshot {
    let mem = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| parse_meminfo(&text));
    let cpu = sample_cpu_percent();
    TelemetrySnapshot {
        cpu_percent: cpu,
        mem_used_gib: mem.map(|(used, _)| used),
        mem_total_gib: mem.map(|(_, total)| total),
    }
}

fn parse_meminfo(text: &str) -> Option<(f32, f32)> {
    let mut total_kib = None;
    let mut avail_kib = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kib = rest.split_whitespace().next()?.parse::<f64>().ok();
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kib = rest.split_whitespace().next()?.parse::<f64>().ok();
        }
    }
    let total = total_kib?;
    let avail = avail_kib?;
    let used = (total - avail).max(0.0);
    const KIB_PER_GIB: f64 = 1024.0 * 1024.0;
    Some(((used / KIB_PER_GIB) as f32, (total / KIB_PER_GIB) as f32))
}

fn read_proc_stat_cpu() -> Option<(u64, u64)> {
    let line = fs::read_to_string("/proc/stat").ok()?;
    let first = line.lines().next()?.strip_prefix("cpu ")?;
    let nums: Vec<u64> = first
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some((idle, total))
}

fn sample_cpu_percent() -> Option<u8> {
    let (idle1, total1) = read_proc_stat_cpu()?;
    thread::sleep(Duration::from_millis(60));
    let (idle2, total2) = read_proc_stat_cpu()?;
    let dt = total2.saturating_sub(total1);
    let di = idle2.saturating_sub(idle1);
    if dt == 0 {
        return Some(0);
    }
    let busy = dt.saturating_sub(di) as f64 / dt as f64 * 100.0;
    Some(busy.round().clamp(0.0, 100.0) as u8)
}

pub fn set_wifi(enabled: bool) -> Result<(), CommandError> {
    command_with_timeout(
        "nmcli",
        &["radio", "wifi", if enabled { "on" } else { "off" }],
        STATUS_TIMEOUT,
    )
    .map(|_| ())
}

pub fn set_bluetooth_power(enabled: bool) -> Result<(), CommandError> {
    command_with_timeout(
        "bluetoothctl",
        &[
            "--timeout",
            "1",
            "power",
            if enabled { "on" } else { "off" },
        ],
        STATUS_TIMEOUT,
    )?;
    match read_bluetooth() {
        (Some(powered), _) if powered == enabled => Ok(()),
        (_, error) => Err(CommandError::Io(error.unwrap_or_else(|| {
            "Bluetooth power request was not reflected in the controller state".into()
        }))),
    }
}

pub fn set_volume(volume: f32) -> Result<(), CommandError> {
    if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
        return Err(CommandError::InvalidValue(
            "Volume must be finite and between 0 and 1".into(),
        ));
    }
    let percent = format!("{}%", (volume * 100.0).round() as u32);
    command_with_timeout(
        "pactl",
        &["set-sink-volume", "@DEFAULT_SINK@", &percent],
        STATUS_TIMEOUT,
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wifi_bluetooth_audio_and_meminfo() {
        assert_eq!(
            active_ssid("no:guest\nyes:Studio\\:5G\\\\Lab\n"),
            Some("Studio:5G\\Lab".into())
        );
        assert_eq!(bool_property("Powered: yes\n", "Powered"), Some(true));
        assert_eq!(
            parse_volume("Volume: front-left: 32768 / 50%, front-right: 65536 / 100%"),
            Some(0.75)
        );
        let (used, total) = parse_meminfo(
            "MemTotal:       16777216 kB\nMemFree:         2097152 kB\nMemAvailable:   10485760 kB\n",
        )
        .unwrap();
        assert!((total - 16.0).abs() < 0.01);
        assert!((used - 6.0).abs() < 0.01);
    }

    #[test]
    fn reads_battery_charging_and_discharging_states() {
        let dir = tempfile::tempdir().unwrap();
        let ac = dir.path().join("AC0");
        let bat = dir.path().join("BAT0");
        fs::create_dir(&ac).unwrap();
        fs::create_dir(&bat).unwrap();
        fs::write(ac.join("type"), "Mains\n").unwrap();
        fs::write(ac.join("online"), "1\n").unwrap();
        fs::write(bat.join("type"), "Battery\n").unwrap();
        fs::write(bat.join("capacity"), "92\n").unwrap();
        fs::write(bat.join("status"), "Charging\n").unwrap();

        let status = read_battery_from(dir.path()).unwrap();
        assert_eq!(status.percent, 92);
        assert_eq!(status.state, BatteryState::Charging);
        assert!(status.ac_online);
        assert_eq!(status.short_label(), "⚡92%");

        fs::write(bat.join("status"), "Not charging\n").unwrap();
        let paused = read_battery_from(dir.path()).unwrap();
        assert_eq!(paused.state, BatteryState::NotCharging);
        assert_eq!(paused.short_label(), "92%");
    }
}
