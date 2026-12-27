//! On-demand ACI provider for display brightness and screen resolution.
use aci_sdk::{Invocation, Manifest, Provider, public_error};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn manifest() -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "org.tandem.Display",
        "name": "显示与亮度",
        "description": "Manage display brightness and inspect screen resolution.",
        "entities": [
            {
                "id": "Brightness",
                "schema": {
                    "type": "object",
                    "properties": {
                        "device": {"type": "string", "title": "背光设备"},
                        "percent": {"type": "integer", "title": "亮度百分比", "minimum": 0, "maximum": 100},
                        "current": {"type": "integer", "title": "当前原始值", "minimum": 0},
                        "max": {"type": "integer", "title": "最大原始值", "minimum": 1}
                    },
                    "required": ["device", "percent", "current", "max"],
                    "additionalProperties": false
                }
            },
            {
                "id": "Monitor",
                "schema": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "title": "显示器名称"},
                        "width": {"type": "integer", "title": "宽度", "minimum": 1},
                        "height": {"type": "integer", "title": "高度", "minimum": 1},
                        "x": {"type": "integer", "title": "左上角 X"},
                        "y": {"type": "integer", "title": "左上角 Y"},
                        "primary": {"type": "boolean", "title": "是否主屏"}
                    },
                    "required": ["name", "width", "height", "x", "y", "primary"],
                    "additionalProperties": false
                }
            },
            {
                "id": "ResolutionInfo",
                "schema": {
                    "type": "object",
                    "properties": {
                        "width": {"type": "integer", "title": "主屏宽度", "minimum": 1},
                        "height": {"type": "integer", "title": "主屏高度", "minimum": 1},
                        "monitors": {
                            "type": "array",
                            "items": {"$ref": "Monitor"}
                        }
                    },
                    "required": ["width", "height", "monitors"],
                    "additionalProperties": false
                }
            }
        ],
        "actions": [
            {
                "id": "get_brightness",
                "name": "获取屏幕亮度",
                "description": "读取当前背光设备的屏幕亮度百分比与原始数值。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "Brightness"}
            },
            {
                "id": "set_brightness",
                "name": "设置屏幕亮度",
                "description": "按 0 到 100 的百分比设置当前屏幕亮度，并返回更新后的亮度状态。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "percent": {
                            "type": "integer",
                            "title": "亮度百分比",
                            "minimum": 0,
                            "maximum": 100,
                            "default": 50
                        }
                    },
                    "required": ["percent"],
                    "additionalProperties": false
                },
                "output": {"$ref": "Brightness"}
            },
            {
                "id": "get_resolution",
                "name": "获取屏幕分辨率",
                "description": "获取当前主显示器及所有已连接显示器的精确分辨率和坐标偏移。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "ResolutionInfo"}
            }
        ]
    }))?;
    manifest.validate()?;
    Ok(manifest)
}

fn run_stdout(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("Could not run {program}."))?;
    ensure!(output.status.success(), "{program} failed.");
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_brightnessctl_csv(raw: &str) -> Result<Value> {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .context("brightnessctl returned no brightness data.")?;
    let parts: Vec<&str> = line.split(',').collect();
    ensure!(parts.len() >= 5, "Invalid brightnessctl output.");
    let device = parts[0].trim();
    let current: u64 = parts[2]
        .trim()
        .parse()
        .context("Invalid current brightness.")?;
    let percent: u64 = parts[3]
        .trim()
        .trim_end_matches('%')
        .parse()
        .context("Invalid brightness percentage.")?;
    let max: u64 = parts[4]
        .trim()
        .parse()
        .context("Invalid maximum brightness.")?;
    ensure!(
        !device.is_empty() && max > 0 && percent <= 100,
        "Brightness is out of range."
    );
    Ok(json!({
        "device": device,
        "percent": percent,
        "current": current,
        "max": max
    }))
}

fn read_sysfs_brightness(root: &Path) -> Result<Value> {
    let mut entries: Vec<_> = fs::read_dir(root)
        .map_err(|_| public_error("Cannot access the system backlight directory."))?
        .filter_map(|e| e.ok())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let dir = entry.path();
        let Ok(cur_raw) = fs::read_to_string(dir.join("brightness")) else {
            continue;
        };
        let Ok(max_raw) = fs::read_to_string(dir.join("max_brightness")) else {
            continue;
        };
        let current: u64 = cur_raw
            .trim()
            .parse()
            .context("Invalid current brightness in sysfs.")?;
        let max: u64 = max_raw
            .trim()
            .parse()
            .context("Invalid maximum brightness in sysfs.")?;
        if max == 0 {
            continue;
        }
        let percent = ((current.saturating_mul(100) + max / 2) / max).min(100);
        return Ok(json!({
            "device": entry.file_name().to_string_lossy(),
            "percent": percent,
            "current": current,
            "max": max
        }));
    }
    Err(public_error(
        "No usable backlight device was found. Check that the display supports brightness control.",
    ))
}

fn get_brightness() -> Result<Value> {
    if let Ok(raw) = run_stdout("brightnessctl", &["-m", "info"])
        && let Ok(parsed) = parse_brightnessctl_csv(&raw)
    {
        return Ok(parsed);
    }
    read_sysfs_brightness(Path::new("/sys/class/backlight"))
}

fn parse_busctl_object_path(raw: &str) -> Option<String> {
    let (_, quoted) = raw.split_once('"')?;
    let (path, _) = quoted.split_once('"')?;
    path.starts_with('/').then(|| path.to_owned())
}

fn find_logind_session_path() -> String {
    let current_user = std::env::var("USER").unwrap_or_default();
    let mut candidates = Vec::new();
    if let Ok(sid) = std::env::var("XDG_SESSION_ID")
        && !sid.trim().is_empty()
    {
        candidates.push(sid.trim().to_owned());
    }
    if let Ok(list) = run_stdout("loginctl", &["list-sessions", "--no-legend"]) {
        for line in list.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 3 && (current_user.is_empty() || cols[2] == current_user) {
                let sid = cols[0];
                let stype = run_stdout("loginctl", &["show-session", sid, "-p", "Type", "--value"])
                    .unwrap_or_default();
                let stype = stype.trim();
                if matches!(stype, "x11" | "wayland") && !candidates.iter().any(|c| c == sid) {
                    candidates.push(sid.to_owned());
                }
            }
        }
    }
    for sid in candidates {
        if let Ok(raw) = run_stdout(
            "busctl",
            &[
                "call",
                "org.freedesktop.login1",
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "GetSession",
                "s",
                &sid,
            ],
        ) && let Some(path) = parse_busctl_object_path(&raw)
        {
            return path;
        }
    }
    "/org/freedesktop/login1/session/auto".to_owned()
}

fn set_brightness_logind(device: &str, raw_value: u64) -> Result<()> {
    let session = find_logind_session_path();
    let value = raw_value.to_string();
    let _ = run_stdout(
        "busctl",
        &[
            "call",
            "org.freedesktop.login1",
            &session,
            "org.freedesktop.login1.Session",
            "SetBrightness",
            "ssu",
            "backlight",
            device,
            &value,
        ],
    )?;
    Ok(())
}

fn set_brightness(percent: u64) -> Result<Value> {
    ensure!(
        percent <= 100,
        public_error("Set 'percent' to an integer from 0 to 100.")
    );
    let target = format!("{percent}%");
    if let Ok(raw) = run_stdout("brightnessctl", &["-m", "set", &target]) {
        return parse_brightnessctl_csv(&raw).or_else(|_| get_brightness());
    }
    let current = read_sysfs_brightness(Path::new("/sys/class/backlight"))?;
    let device = current["device"]
        .as_str()
        .context("Invalid backlight device name.")?;
    let max = current["max"]
        .as_u64()
        .context("Invalid maximum brightness.")?;
    let raw_target = ((percent.saturating_mul(max) + 50) / 100).min(max);
    if set_brightness_logind(device, raw_target).is_err() {
        let sysfs_path = Path::new("/sys/class/backlight")
            .join(device)
            .join("brightness");
        fs::write(&sysfs_path, format!("{raw_target}\n")).map_err(|_| {
            public_error("Could not set the brightness. Check permission to control the backlight.")
        })?;
    }
    get_brightness()
}

fn parse_geometry_token(token: &str) -> Option<(i64, i64, i64, i64)> {
    let (size, rest) = token.split_once('+')?;
    let (w, h) = size.split_once('x')?;
    let (x, y) = rest.split_once('+')?;
    let width: i64 = w.parse().ok()?;
    let height: i64 = h.parse().ok()?;
    let x: i64 = x.parse().ok()?;
    let y: i64 = y.parse().ok()?;
    (width > 0 && height > 0).then_some((width, height, x, y))
}

fn parse_xrandr_output(raw: &str) -> Result<Value> {
    let mut monitors = Vec::new();
    let mut screen_size: Option<(i64, i64)> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Screen ")
            && let Some(idx) = trimmed.find("current ")
        {
            let rest = &trimmed[idx + "current ".len()..];
            let segment = rest.split(',').next().unwrap_or(rest).trim();
            let parts: Vec<&str> = segment.split_whitespace().collect();
            if parts.len() >= 3
                && parts[1] == "x"
                && let (Ok(w), Ok(h)) = (parts[0].parse::<i64>(), parts[2].parse::<i64>())
                && w > 0
                && h > 0
            {
                screen_size = Some((w, h));
            }
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 3 || tokens[1] != "connected" {
            continue;
        }
        let name = tokens[0];
        let mut primary = false;
        let mut geom = None;
        for &tok in &tokens[2..] {
            if tok == "primary" {
                primary = true;
            } else if let Some(parsed) = parse_geometry_token(tok) {
                geom = Some(parsed);
                break;
            }
        }
        if let Some((width, height, x, y)) = geom {
            monitors.push(json!({
                "name": name,
                "width": width,
                "height": height,
                "x": x,
                "y": y,
                "primary": primary
            }));
        }
    }

    if monitors.is_empty()
        && let Some((w, h)) = screen_size
    {
        monitors.push(json!({
            "name": "default",
            "width": w,
            "height": h,
            "x": 0,
            "y": 0,
            "primary": true
        }));
    }
    ensure!(
        !monitors.is_empty(),
        public_error("No connected display was detected.")
    );

    if !monitors.iter().any(|m| m["primary"] == true) {
        monitors[0]["primary"] = json!(true);
    }
    let primary = monitors
        .iter()
        .find(|m| m["primary"] == true)
        .unwrap_or(&monitors[0]);
    Ok(json!({
        "width": primary["width"],
        "height": primary["height"],
        "monitors": monitors
    }))
}

fn get_resolution() -> Result<Value> {
    let raw = run_stdout("xrandr", &["--query"])
        .map_err(|_| public_error("Could not query displays. Check that xrandr is installed and can access the X11 session."))?;
    parse_xrandr_output(&raw)
}

fn handle(call: Invocation) -> Result<Value> {
    match call.action.as_str() {
        "get_brightness" => get_brightness(),
        "set_brightness" => {
            let percent = call.args["percent"]
                .as_u64()
                .context("Expected an integer from 0 to 100 for 'percent'.")?;
            set_brightness(percent)
        }
        "get_resolution" => get_resolution(),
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
    fn manifest_is_valid_and_rejects_out_of_range_brightness() {
        let m = manifest().unwrap();
        let req = Invocation {
            request_id: "r1".into(),
            app: "org.tandem.Display".into(),
            action: "set_brightness".into(),
            version: 1,
            args: json!({"percent": 101}),
            instance: None,
            revision: None,
            generation: "g1".into(),
            timeout_ms: 5000,
        };
        assert!(m.validate_request(&req).is_err());
    }

    #[test]
    fn parses_brightnessctl_csv_output() {
        let val = parse_brightnessctl_csv("intel_backlight,backlight,101281,84%,120000\n").unwrap();
        assert_eq!(
            val,
            json!({
                "device": "intel_backlight",
                "percent": 84,
                "current": 101281,
                "max": 120000
            })
        );
    }

    #[test]
    fn parses_busctl_session_object_path() {
        assert_eq!(
            parse_busctl_object_path("o \"/org/freedesktop/login1/session/_32\"\n").as_deref(),
            Some("/org/freedesktop/login1/session/_32")
        );
        assert_eq!(parse_busctl_object_path("invalid"), None);
    }

    #[test]
    fn parses_single_and_dual_monitor_xrandr_outputs() {
        let missing = parse_xrandr_output("no output").unwrap_err();
        assert_eq!(
            aci_sdk::public_detail(&missing),
            Some(&json!("No connected display was detected."))
        );
        let xvfb = "\
Screen 0: minimum 1 x 1, current 1280 x 800, maximum 1280 x 800
screen connected 1280x800+0+0 0mm x 0mm
   1280x800       0.00*
";
        let single = parse_xrandr_output(xvfb).unwrap();
        assert_eq!(single["width"], 1280);
        assert_eq!(single["height"], 800);
        assert_eq!(single["monitors"].as_array().unwrap().len(), 1);
        assert_eq!(single["monitors"][0]["primary"], true);

        let dual = "\
Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384
eDP-1 connected 1920x1080+0+360 (normal left inverted right) 344mm x 194mm
HDMI-1 connected primary 2560x1440+1920+0 (normal left inverted right) 597mm x 336mm
DP-1 disconnected (normal left inverted right)
";
        let res = parse_xrandr_output(dual).unwrap();
        assert_eq!(res["width"], 2560);
        assert_eq!(res["height"], 1440);
        assert_eq!(res["monitors"].as_array().unwrap().len(), 2);
        assert_eq!(res["monitors"][1]["name"], "HDMI-1");
        assert_eq!(res["monitors"][1]["x"], 1920);
    }
}
