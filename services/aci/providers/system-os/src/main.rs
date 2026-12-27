//! On-demand ACI provider for system metrics, audio volume, Wi-Fi radio, clipboard, and desktop notifications.
use aci_sdk::{Invocation, Manifest, Provider, public_error};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn manifest() -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "org.tandem.System",
        "name": "系统与通知",
        "description": "Inspect system metrics, manage audio, Wi-Fi and the clipboard, and send notifications.",
        "entities": [
            {
                "id": "SystemMetrics",
                "schema": {
                    "type": "object",
                    "properties": {
                        "battery_percent": {"type": "integer", "title": "电池电量（无电池为 -1）", "minimum": -1, "maximum": 100},
                        "cpu_count": {"type": "integer", "title": "逻辑处理器", "minimum": 1},
                        "cpu_load_1min": {"type": "number", "title": "1 分钟负载", "minimum": 0},
                        "memory_mb": {"type": "integer", "title": "总内存 (MiB)", "minimum": 0},
                        "available_mb": {"type": "integer", "title": "可用内存 (MiB)", "minimum": 0},
                        "cached_mb": {"type": "integer", "title": "缓存 (MiB)", "minimum": 0}
                    },
                    "required": ["battery_percent", "cpu_count", "cpu_load_1min", "memory_mb", "available_mb", "cached_mb"],
                    "additionalProperties": false
                }
            },
            {
                "id": "VolumeState",
                "schema": {
                    "type": "object",
                    "properties": {
                        "percent": {"type": "integer", "title": "音量百分比", "minimum": 0, "maximum": 150},
                        "muted": {"type": "boolean", "title": "已静音"}
                    },
                    "required": ["percent", "muted"],
                    "additionalProperties": false
                }
            },
            {
                "id": "WifiState",
                "schema": {
                    "type": "object",
                    "properties": {
                        "enabled": {"type": "boolean", "title": "Wi-Fi 已开启"}
                    },
                    "required": ["enabled"],
                    "additionalProperties": false
                }
            },
            {
                "id": "ClipboardData",
                "schema": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "剪贴板文本"},
                        "length": {"type": "integer", "title": "字符长度", "minimum": 0}
                    },
                    "required": ["text", "length"],
                    "additionalProperties": false
                }
            },
            {
                "id": "NotificationResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "sent": {"type": "boolean", "title": "已发送"},
                        "title": {"type": "string", "title": "通知标题"},
                        "body": {"type": "string", "title": "通知正文"}
                    },
                    "required": ["sent", "title", "body"],
                    "additionalProperties": false
                }
            }
        ],
        "actions": [
            {
                "id": "get_metrics",
                "name": "获取系统状态",
                "description": "读取当前系统的电池电量、CPU 核心数、1 分钟负载及内存与缓存占用。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "SystemMetrics"}
            },
            {
                "id": "get_volume",
                "name": "获取系统音量",
                "description": "读取默认音频输出设备的当前音量百分比与静音状态。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "VolumeState"}
            },
            {
                "id": "set_volume",
                "name": "设置系统音量",
                "description": "将默认音频输出设备音量设置为 0 到 100 的百分比，并返回更新后的音量状态。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "percent": {
                            "type": "integer",
                            "title": "音量百分比",
                            "minimum": 0,
                            "maximum": 100,
                            "default": 50
                        }
                    },
                    "required": ["percent"],
                    "additionalProperties": false
                },
                "output": {"$ref": "VolumeState"}
            },
            {
                "id": "get_wifi",
                "name": "获取 Wi-Fi 状态",
                "description": "读取当前系统无线网络（Wi-Fi）开关状态。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "WifiState"}
            },
            {
                "id": "set_wifi",
                "name": "设置 Wi-Fi 开关",
                "description": "开启或关闭系统无线网络（Wi-Fi），并返回更新后的状态。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "enabled": {"type": "boolean", "title": "开关", "default": true}
                    },
                    "required": ["enabled"],
                    "additionalProperties": false
                },
                "output": {"$ref": "WifiState"}
            },
            {
                "id": "get_clipboard",
                "name": "读取剪贴板",
                "description": "读取当前桌面会话剪贴板中的文本内容与长度。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "ClipboardData"}
            },
            {
                "id": "set_clipboard",
                "name": "写入剪贴板",
                "description": "将指定文本写入当前桌面会话剪贴板，并返回已写入的文本与长度。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "text": {"type": "string", "title": "文本内容", "default": ""}
                    },
                    "required": ["text"],
                    "additionalProperties": false
                },
                "output": {"$ref": "ClipboardData"}
            },
            {
                "id": "send_notification",
                "name": "发送系统通知",
                "description": "向当前桌面会话发送一条通知横幅，并返回发送结果与文案。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "title": {"type": "string", "title": "通知标题", "default": "系统通知"},
                        "body": {"type": "string", "title": "通知正文", "default": "已完成"}
                    },
                    "required": ["title", "body"],
                    "additionalProperties": false
                },
                "output": {"$ref": "NotificationResult"}
            }
        ]
    }))?;
    manifest.validate()?;
    Ok(manifest)
}

fn run_stdout(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program).args(args).output().map_err(|_| {
        public_error(format!(
            "Could not run {program}. Check that it is installed."
        ))
    })?;
    // Only the program name is fixed here. Arguments and command output can contain user data.
    ensure!(
        output.status.success(),
        public_error(format!("{program} failed."))
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn has_command(program: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| {
        let p = dir.join(program);
        p.is_file()
    })
}

fn get_metrics() -> Result<Value> {
    let mem = fs::read_to_string("/proc/meminfo")
        .map_err(|_| public_error("Could not read system memory statistics."))?;
    let get_mb = |key: &str| -> u64 {
        mem.lines()
            .find(|line| line.starts_with(key))
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|val| val.parse::<u64>().ok())
            .unwrap_or_default()
            / 1024
    };
    let load_raw = fs::read_to_string("/proc/loadavg")
        .map_err(|_| public_error("Could not read the system load average."))?;
    let cpu_load_1min = load_raw
        .split_whitespace()
        .next()
        .context("Missing load average.")?
        .parse::<f64>()
        .context("Invalid load average.")?;
    let cpu_count = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1);
    let battery_percent = fs::read_dir("/sys/class/power_supply")
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|entry| {
            fs::read_to_string(entry.path().join("capacity"))
                .ok()?
                .trim()
                .parse::<i64>()
                .ok()
        })
        .map(|v| v.clamp(0, 100))
        .unwrap_or(-1);

    Ok(json!({
        "battery_percent": battery_percent,
        "cpu_count": cpu_count,
        "cpu_load_1min": cpu_load_1min,
        "memory_mb": get_mb("MemTotal:"),
        "available_mb": get_mb("MemAvailable:"),
        "cached_mb": get_mb("Cached:")
    }))
}

fn parse_pactl_volume(raw: &str) -> Result<u64> {
    for token in raw.split_whitespace() {
        if let Some(num) = token.strip_suffix('%')
            && let Ok(val) = num.parse::<u64>()
        {
            return Ok(val.min(150));
        }
    }
    bail!("Invalid volume reported by pactl.")
}

fn parse_pactl_mute(raw: &str) -> bool {
    raw.to_ascii_lowercase().contains("yes")
}

fn parse_wpctl_volume(raw: &str) -> Result<(u64, bool)> {
    let muted = raw.contains("[MUTED]");
    for token in raw.split_whitespace() {
        if let Ok(val) = token.parse::<f64>() {
            let pct = (val * 100.0).round().clamp(0.0, 150.0) as u64;
            return Ok((pct, muted));
        }
    }
    bail!("Invalid volume reported by wpctl.")
}

fn parse_amixer_volume(raw: &str) -> Result<(u64, bool)> {
    let mut percent = None;
    let mut muted = false;
    for part in raw.split('[') {
        if let Some((inside, _)) = part.split_once(']') {
            if let Some(num) = inside.strip_suffix('%')
                && let Ok(val) = num.parse::<u64>()
            {
                percent = Some(val.min(150));
            } else if inside.eq_ignore_ascii_case("off") {
                muted = true;
            }
        }
    }
    Ok((
        percent.ok_or_else(|| public_error("Could not read the volume from amixer."))?,
        muted,
    ))
}

fn get_volume() -> Result<Value> {
    if let Ok(vol_raw) = run_stdout("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])
        && let Ok(percent) = parse_pactl_volume(&vol_raw)
    {
        let muted = run_stdout("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
            .map(|m| parse_pactl_mute(&m))
            .unwrap_or(false);
        return Ok(json!({ "percent": percent, "muted": muted }));
    }
    if let Ok(wp_raw) = run_stdout("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
        && let Ok((percent, muted)) = parse_wpctl_volume(&wp_raw)
    {
        return Ok(json!({ "percent": percent, "muted": muted }));
    }
    let am_raw = run_stdout("amixer", &["sget", "Master"])?;
    let (percent, muted) = parse_amixer_volume(&am_raw)?;
    Ok(json!({ "percent": percent, "muted": muted }))
}

fn set_volume(percent: u64) -> Result<Value> {
    ensure!(
        percent <= 100,
        public_error("Set 'percent' to an integer from 0 to 100.")
    );
    let target = format!("{percent}%");
    let applied = run_stdout("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &target]).is_ok()
        || run_stdout("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &target]).is_ok()
        || run_stdout("amixer", &["sset", "Master", &target]).is_ok();
    ensure!(
        applied,
        public_error("Could not set the system volume. Check that the audio service is running.")
    );
    get_volume().or_else(|_| Ok(json!({ "percent": percent, "muted": false })))
}

fn parse_nmcli_wifi(raw: &str) -> Result<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "enabled" => Ok(true),
        "disabled" => Ok(false),
        _ => Err(public_error(
            "NetworkManager returned an unknown Wi-Fi state.",
        )),
    }
}

fn get_wifi() -> Result<Value> {
    let raw = run_stdout("nmcli", &["-t", "radio", "wifi"])?;
    Ok(json!({ "enabled": parse_nmcli_wifi(&raw)? }))
}

fn set_wifi(enabled: bool) -> Result<Value> {
    run_stdout(
        "nmcli",
        &["radio", "wifi", if enabled { "on" } else { "off" }],
    )?;
    get_wifi()
}

fn clipboard_result(text: String) -> Value {
    let length = text.chars().count();
    json!({ "text": text, "length": length })
}

const GTK_CLIPBOARD_READ: &str = r#"
import sys
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk

cb = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
text = cb.wait_for_text()
if text:
    sys.stdout.write(text)
"#;

const GTK_CLIPBOARD_OWN: &str = r#"
import sys
from pathlib import Path
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk, GLib

ready_path = Path(sys.argv[1])
text = sys.stdin.read()
cb = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
armed = {"ready": False}

def on_owner_change(_clipboard, _event):
    if armed["ready"]:
        Gtk.main_quit()

cb.connect("owner-change", on_owner_change)
cb.set_text(text, -1)
cb.store()

def mark_ready():
    armed["ready"] = True
    ready_path.write_text("ok", encoding="utf-8")
    return False

GLib.idle_add(mark_ready)
GLib.timeout_add_seconds(300, Gtk.main_quit)
Gtk.main()
"#;

fn run_clipboard_writer(program: &str, args: &[&str], text: &str) -> Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| {
            public_error(format!(
                "Could not run {program}. Check that it is installed."
            ))
        })?;
    {
        let mut stdin = child
            .stdin
            .take()
            .context("Could not open the clipboard input stream.")?;
        stdin.write_all(text.as_bytes())?;
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                public_error(format!("{program} could not write to the clipboard."))
            );
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(public_error(format!(
                "{program} timed out while writing to the clipboard."
            )));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn spawn_gtk_clipboard_owner(text: &str) -> Result<()> {
    let ready = tempfile::NamedTempFile::new()
        .context("Could not create a clipboard synchronization file.")?;
    let ready_path = ready.path().to_path_buf();
    let mut child = Command::new("python3")
        .args(["-I", "-c", GTK_CLIPBOARD_OWN])
        .arg(&ready_path)
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| public_error("Could not start the GTK clipboard process. Check that Python and GTK are available."))?;
    {
        let mut stdin = child
            .stdin
            .take()
            .context("Could not open the clipboard input stream.")?;
        stdin.write_all(text.as_bytes())?;
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if let Ok(content) = fs::read_to_string(&ready_path)
            && content.trim() == "ok"
        {
            return Ok(());
        }
        if child.try_wait()?.is_some() {
            return Err(public_error(
                "The GTK clipboard process exited before it could set the clipboard.",
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(public_error(
        "Timed out while writing to the X11 clipboard.",
    ))
}

fn get_clipboard() -> Result<Value> {
    if env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        let output = Command::new("wl-paste")
            .arg("--no-newline")
            .output()
            .map_err(|_| {
                public_error("Could not run wl-paste. Check that wl-clipboard is installed.")
            })?;
        if output.status.success() {
            return Ok(clipboard_result(
                String::from_utf8_lossy(&output.stdout).into_owned(),
            ));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("Nothing is copied") || stderr.contains("No selection") {
            return Ok(clipboard_result(String::new()));
        }
        return Err(public_error("wl-paste could not read the clipboard."));
    }

    ensure!(
        env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()),
        public_error(
            "Clipboard access requires a desktop session. Check DISPLAY or WAYLAND_DISPLAY."
        )
    );

    if has_command("xclip") {
        let output = Command::new("xclip")
            .args(["-selection", "clipboard", "-out"])
            .output()
            .map_err(|_| public_error("Could not run xclip to read the clipboard."))?;
        if output.status.success() {
            return Ok(clipboard_result(
                String::from_utf8_lossy(&output.stdout).into_owned(),
            ));
        }
    }
    if has_command("xsel") {
        let output = Command::new("xsel")
            .args(["--clipboard", "--output"])
            .output()
            .map_err(|_| public_error("Could not run xsel to read the clipboard."))?;
        if output.status.success() {
            return Ok(clipboard_result(
                String::from_utf8_lossy(&output.stdout).into_owned(),
            ));
        }
    }
    let text = run_stdout("python3", &["-I", "-c", GTK_CLIPBOARD_READ])
        .map_err(|_| public_error("Could not read the X11 clipboard. Check xclip, xsel or GTK."))?;
    Ok(clipboard_result(text))
}

fn set_clipboard(text: &str) -> Result<Value> {
    if env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        run_clipboard_writer("wl-copy", &[], text)?;
        return Ok(clipboard_result(text.to_owned()));
    }

    ensure!(
        env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()),
        public_error(
            "Clipboard access requires a desktop session. Check DISPLAY or WAYLAND_DISPLAY."
        )
    );

    if has_command("xclip") {
        run_clipboard_writer("xclip", &["-selection", "clipboard", "-in"], text)?;
        return Ok(clipboard_result(text.to_owned()));
    }
    if has_command("xsel") {
        run_clipboard_writer("xsel", &["--clipboard", "--input"], text)?;
        return Ok(clipboard_result(text.to_owned()));
    }
    spawn_gtk_clipboard_owner(text)?;
    Ok(clipboard_result(text.to_owned()))
}

fn send_notification(title: &str, body: &str) -> Result<Value> {
    if has_command("notify-send") {
        run_stdout("notify-send", &["--", title, body])?;
    } else if Path::new("/usr/bin/gdbus").exists() || has_command("gdbus") {
        run_stdout(
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.freedesktop.Notifications",
                "--object-path",
                "/org/freedesktop/Notifications",
                "--method",
                "org.freedesktop.Notifications.Notify",
                "org.tandem.System",
                "0",
                "",
                title,
                body,
                "[]",
                "{}",
                "5000",
            ],
        )?;
    } else {
        return Err(public_error(
            "Notifications require notify-send or gdbus. Neither is available.",
        ));
    }
    Ok(json!({
        "sent": true,
        "title": title,
        "body": body
    }))
}

fn handle(call: Invocation) -> Result<Value> {
    match call.action.as_str() {
        "get_metrics" => get_metrics(),
        "get_volume" => get_volume(),
        "set_volume" => {
            let percent = call.args["percent"]
                .as_u64()
                .context("Expected an integer from 0 to 100 for 'percent'.")?;
            set_volume(percent)
        }
        "get_wifi" => get_wifi(),
        "set_wifi" => {
            let enabled = call.args["enabled"]
                .as_bool()
                .context("Expected a boolean for 'enabled'.")?;
            set_wifi(enabled)
        }
        "get_clipboard" => get_clipboard(),
        "set_clipboard" => {
            let text = call.args["text"]
                .as_str()
                .context("Expected clipboard text.")?;
            set_clipboard(text)
        }
        "send_notification" => {
            let title = call.args["title"]
                .as_str()
                .context("Expected a notification title.")?;
            let body = call.args["body"]
                .as_str()
                .context("Expected a notification body.")?;
            send_notification(title, body)
        }
        other => bail!("Unsupported action: {other}"),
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
    fn reads_local_system_metrics() {
        let m = get_metrics().unwrap();
        assert!(m["memory_mb"].as_u64().unwrap() > 0);
        assert!(m["cpu_count"].as_u64().unwrap() >= 1);
        assert!(m["battery_percent"].as_i64().unwrap() >= -1);
    }

    #[test]
    fn parses_volume_and_wifi_outputs() {
        let pactl = "Volume: front-left: 42598 /  65% / -11.22 dB,   front-right: 42598 /  65%";
        assert_eq!(parse_pactl_volume(pactl).unwrap(), 65);
        assert!(parse_pactl_mute("Mute: yes\n"));
        assert!(!parse_pactl_mute("Mute: no\n"));

        assert_eq!(parse_wpctl_volume("Volume: 0.42\n").unwrap(), (42, false));
        assert_eq!(
            parse_wpctl_volume("Volume: 0.80 [MUTED]\n").unwrap(),
            (80, true)
        );

        let amixer = "  Front Left: Playback 45 [70%] [off]\n";
        assert_eq!(parse_amixer_volume(amixer).unwrap(), (70, true));

        assert!(parse_nmcli_wifi("enabled\n").unwrap());
        assert!(!parse_nmcli_wifi("disabled\n").unwrap());
        let error = parse_nmcli_wifi("private output").unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&error),
            Some(&json!("NetworkManager returned an unknown Wi-Fi state."))
        );
    }
}
