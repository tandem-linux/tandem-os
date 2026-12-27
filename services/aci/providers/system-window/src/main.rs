//! On-demand ACI provider for atomic X11 application discovery, launch, window query, and window control.
use aci_sdk::{Invocation, Manifest, Provider, public_error};
use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    env, fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn manifest() -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "org.tandem.Window",
        "name": "窗口与应用",
        "description": "Find and launch applications and manage windows.",
        "entities": [
            {
                "id": "AppEntry",
                "schema": {
                    "type": "object",
                    "properties": {
                        "desktop_id": {"type": "string", "title": "桌面入口 ID"},
                        "name": {"type": "string", "title": "应用名称"},
                        "path": {"type": "string", "title": "入口文件路径"}
                    },
                    "required": ["desktop_id", "name", "path"],
                    "additionalProperties": false
                }
            },
            {
                "id": "AppList",
                "schema": {
                    "type": "object",
                    "properties": {
                        "count": {"type": "integer", "title": "应用数量", "minimum": 0},
                        "apps": {
                            "type": "array",
                            "items": {"$ref": "AppEntry"}
                        }
                    },
                    "required": ["count", "apps"],
                    "additionalProperties": false
                }
            },
            {
                "id": "WindowInfo",
                "schema": {
                    "type": "object",
                    "properties": {
                        "window_id": {"type": "string", "title": "窗口 ID"},
                        "title": {"type": "string", "title": "窗口标题"},
                        "app_class": {"type": "string", "title": "应用类名"},
                        "pid": {"type": "integer", "title": "进程 ID", "minimum": 0},
                        "x": {"type": "integer", "title": "左上角 X"},
                        "y": {"type": "integer", "title": "左上角 Y"},
                        "width": {"type": "integer", "title": "宽度", "minimum": 0},
                        "height": {"type": "integer", "title": "高度", "minimum": 0}
                    },
                    "required": ["window_id", "title", "app_class", "pid", "x", "y", "width", "height"],
                    "additionalProperties": false
                }
            },
            {
                "id": "WindowList",
                "schema": {
                    "type": "object",
                    "properties": {
                        "count": {"type": "integer", "title": "窗口数量", "minimum": 0},
                        "windows": {
                            "type": "array",
                            "items": {"$ref": "WindowInfo"}
                        }
                    },
                    "required": ["count", "windows"],
                    "additionalProperties": false
                }
            },
            {
                "id": "LaunchResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "app": {"type": "string", "title": "应用标识"},
                        "launched": {"type": "boolean", "title": "是否已启动"},
                        "desktop_id": {"type": "string", "title": "桌面入口"},
                        "window_id": {"type": "string", "title": "新窗口 ID"},
                        "title": {"type": "string", "title": "新窗口标题"}
                    },
                    "required": ["app", "launched", "desktop_id", "window_id", "title"],
                    "additionalProperties": false
                }
            },
            {
                "id": "CloseResult",
                "schema": {
                    "type": "object",
                    "properties": {
                        "window_id": {"type": "string", "title": "窗口 ID"},
                        "closed": {"type": "boolean", "title": "已发送关闭请求"}
                    },
                    "required": ["window_id", "closed"],
                    "additionalProperties": false
                }
            }
        ],
        "actions": [
            {
                "id": "list_apps",
                "name": "列出已安装应用",
                "description": "列出当前桌面环境已安装的可见桌面应用入口及其显示名称与文件路径。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "AppList"}
            },
            {
                "id": "find_app",
                "name": "查找应用",
                "description": "按桌面入口 ID 或应用名称查找唯一匹配的已安装应用，返回精确 desktop_id；无匹配或存在歧义时报错。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "title": "应用名或入口 ID"}
                    },
                    "required": ["query"],
                    "additionalProperties": false
                },
                "output": {"$ref": "AppEntry"}
            },
            {
                "id": "list_windows",
                "name": "获取窗口列表",
                "description": "列出当前 X11 桌面上的可见窗口及其标题、应用类名、进程 ID 与精确坐标尺寸。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {},
                    "required": [],
                    "additionalProperties": false
                },
                "output": {"$ref": "WindowList"}
            },
            {
                "id": "find_window",
                "name": "查找窗口",
                "description": "按窗口标题或应用名查找唯一匹配的窗口，返回精确 window_id 与当前坐标尺寸；无匹配或存在歧义时报错。",
                "version": 1,
                "scope": "global",
                "effect": "read",
                "input": {
                    "type": "object",
                    "properties": {
                        "query": {"type": "string", "title": "窗口标题或应用名"}
                    },
                    "required": ["query"],
                    "additionalProperties": false
                },
                "output": {"$ref": "WindowInfo"}
            },
            {
                "id": "launch_app",
                "name": "打开应用",
                "description": "按桌面入口 ID（如 org.example.Calc.desktop）、应用名称或可执行程序名启动应用，并返回新打开窗口的 window_id。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "app": {"type": "string", "title": "应用标识或名称"}
                    },
                    "required": ["app"],
                    "additionalProperties": false
                },
                "output": {"$ref": "LaunchResult"}
            },
            {
                "id": "activate_window",
                "name": "激活窗口",
                "description": "仅按精确 window_id 将指定窗口前置并获取输入焦点，返回窗口当前坐标尺寸。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "window_id": {"type": "string", "title": "窗口 ID"}
                    },
                    "required": ["window_id"],
                    "additionalProperties": false
                },
                "output": {"$ref": "WindowInfo"}
            },
            {
                "id": "move_window",
                "name": "移动窗口位置",
                "description": "仅按精确 window_id 将指定窗口移动到屏幕坐标 (x, y)，左上角为 (0, 0)；width 和 height 填 0 表示保持原尺寸。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "window_id": {"type": "string", "title": "窗口 ID"},
                        "x": {"type": "integer", "title": "目标 X 坐标", "minimum": 0, "default": 0},
                        "y": {"type": "integer", "title": "目标 Y 坐标", "minimum": 0, "default": 0},
                        "width": {"type": "integer", "title": "目标宽度（0 保持原宽）", "minimum": 0, "default": 0},
                        "height": {"type": "integer", "title": "目标高度（0 保持原高）", "minimum": 0, "default": 0}
                    },
                    "required": ["window_id", "x", "y", "width", "height"],
                    "additionalProperties": false
                },
                "output": {"$ref": "WindowInfo"}
            },
            {
                "id": "close_window",
                "name": "关闭窗口",
                "description": "仅按精确 window_id 向指定窗口发送标准关闭请求（优雅关闭，不强制杀进程）。",
                "version": 1,
                "scope": "global",
                "effect": "write",
                "input": {
                    "type": "object",
                    "properties": {
                        "window_id": {"type": "string", "title": "窗口 ID"}
                    },
                    "required": ["window_id"],
                    "additionalProperties": false
                },
                "output": {"$ref": "CloseResult"}
            }
        ]
    }))?;
    manifest.validate()?;
    Ok(manifest)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DesktopApp {
    desktop_id: String,
    name: String,
    all_names: Vec<String>,
    path: String,
}

fn require_x11() -> Result<()> {
    ensure!(
        env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()),
        public_error("Window control requires an X11 session. Check that DISPLAY is set.")
    );
    Ok(())
}

fn parse_window_id(raw: &str) -> Result<u64> {
    let trimmed = raw.trim();
    let invalid = || public_error("Invalid window ID. Use a 'window_id' returned by list_windows.");
    let id = if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        ensure!(
            !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()),
            invalid()
        );
        u64::from_str_radix(hex, 16).map_err(|_| invalid())?
    } else {
        ensure!(trimmed.bytes().all(|b| b.is_ascii_digit()), invalid());
        trimmed.parse::<u64>().map_err(|_| invalid())?
    };
    ensure!(id > 0, invalid());
    Ok(id)
}

fn format_window_id(id: u64) -> String {
    format!("0x{id:08x}")
}

fn parse_wmctrl_line(line: &str) -> Option<Value> {
    let mut rest = line.trim_start();
    let mut fields = Vec::with_capacity(9);
    for _ in 0..9 {
        let end = rest.find(char::is_whitespace)?;
        fields.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    let id = parse_window_id(fields[0]).ok()?;
    let desktop: i64 = fields[1].parse().ok()?;
    if desktop < 0 {
        return None;
    }
    let pid: u64 = fields[2].parse().ok()?;
    let x: i64 = fields[3].parse().ok()?;
    let y: i64 = fields[4].parse().ok()?;
    let width: i64 = fields[5].parse().ok()?;
    let height: i64 = fields[6].parse().ok()?;
    let app_class = fields[7];
    let title = rest.trim_end();
    Some(json!({
        "window_id": format_window_id(id),
        "title": title,
        "app_class": app_class,
        "pid": pid,
        "x": x,
        "y": y,
        "width": width.max(0),
        "height": height.max(0)
    }))
}

fn parse_xdotool_geometry(raw: &str) -> Result<(i64, i64, i64, i64)> {
    let mut x = None;
    let mut y = None;
    let mut width = None;
    let mut height = None;
    for line in raw.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k {
                "X" => x = v.parse().ok(),
                "Y" => y = v.parse().ok(),
                "WIDTH" => width = v.parse().ok(),
                "HEIGHT" => height = v.parse().ok(),
                _ => {}
            }
        }
    }
    Ok((
        x.context("Missing X coordinate.")?,
        y.context("Missing Y coordinate.")?,
        width.context("Missing window width.")?,
        height.context("Missing window height.")?,
    ))
}

fn parse_xprop_wm_class(raw: &str) -> String {
    let Some((_, rhs)) = raw.split_once('=') else {
        return String::new();
    };
    let parts: Vec<&str> = rhs
        .split('"')
        .enumerate()
        .filter_map(|(i, s)| (i % 2 == 1 && !s.is_empty()).then_some(s))
        .collect();
    parts.last().copied().unwrap_or("").to_owned()
}

fn inspect_window_xdotool(id: u64) -> Result<Value> {
    let dec = id.to_string();
    let hex = format_window_id(id);
    let geom_out = Command::new("xdotool")
        .args(["getwindowgeometry", "--shell", &dec])
        .output()
        .map_err(|_| public_error("Could not run xdotool to inspect the window."))?;
    ensure!(
        geom_out.status.success(),
        public_error(
            "Could not inspect the window. Use list_windows to check that the window ID is current."
        )
    );
    let (x, y, width, height) = parse_xdotool_geometry(&String::from_utf8_lossy(&geom_out.stdout))?;

    let title = Command::new("xdotool")
        .args(["getwindowname", &dec])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();

    let mut app_class = Command::new("xdotool")
        .args(["getwindowclassname", &dec])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    if app_class.is_empty()
        && let Ok(out) = Command::new("xprop")
            .args(["-id", &hex, "WM_CLASS"])
            .output()
        && out.status.success()
    {
        app_class = parse_xprop_wm_class(&String::from_utf8_lossy(&out.stdout));
    }

    let pid = Command::new("xdotool")
        .args(["getwindowpid", &dec])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0);

    Ok(json!({
        "window_id": hex,
        "title": title,
        "app_class": app_class,
        "pid": pid,
        "x": x,
        "y": y,
        "width": width.max(0),
        "height": height.max(0)
    }))
}

fn wmctrl_windows() -> Option<Vec<Value>> {
    let output = Command::new("wmctrl").arg("-lGpx").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Some(stdout.lines().filter_map(parse_wmctrl_line).collect())
}

fn parse_xprop_client_list(raw: &str) -> Option<Vec<u64>> {
    let (_, tail) = raw.split_once('#')?;
    let ids = tail
        .split(',')
        .filter_map(|item| parse_window_id(item).ok())
        .collect();
    Some(ids)
}

fn is_desktop_or_dock(hex_id: &str) -> bool {
    Command::new("xprop")
        .args(["-id", hex_id, "_NET_WM_WINDOW_TYPE"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| {
            let text = String::from_utf8_lossy(&o.stdout);
            text.contains("_NET_WM_WINDOW_TYPE_DESKTOP")
                || text.contains("_NET_WM_WINDOW_TYPE_DOCK")
        })
}

fn xprop_windows() -> Option<Vec<Value>> {
    let output = Command::new("xprop")
        .args(["-root", "_NET_CLIENT_LIST"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let ids = parse_xprop_client_list(&String::from_utf8_lossy(&output.stdout))?;
    let mut items = Vec::new();
    for id in ids {
        let hex = format_window_id(id);
        if is_desktop_or_dock(&hex) {
            continue;
        }
        if let Ok(info) = inspect_window_xdotool(id) {
            items.push(info);
        }
    }
    Some(items)
}

fn collect_windows() -> Result<Vec<Value>> {
    require_x11()?;
    let windows = if let Some(list) = wmctrl_windows() {
        list
    } else if let Some(list) = xprop_windows() {
        list
    } else {
        let out = Command::new("xdotool")
            .args(["search", "--onlyvisible", "--name", ""])
            .output()
            .map_err(|_| {
                public_error("Could not list windows. Check that wmctrl or xdotool is installed.")
            })?;
        let mut items = Vec::new();
        if out.status.success() {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Ok(id) = parse_window_id(line)
                    && let Ok(info) = inspect_window_xdotool(id)
                {
                    items.push(info);
                }
            }
        }
        items
    };
    Ok(windows)
}

fn list_windows() -> Result<Value> {
    let windows = collect_windows()?;
    Ok(json!({
        "count": windows.len(),
        "windows": windows
    }))
}

fn match_unique_window(query: &str, windows: &[Value]) -> Result<Value> {
    let q = query.trim();
    ensure!(
        !q.is_empty(),
        public_error("Enter a window title, application class or window ID in 'query'.")
    );
    let q_lower = q.to_lowercase();

    if let Ok(id) = parse_window_id(q) {
        let hex = format_window_id(id);
        if let Some(found) = windows.iter().find(|w| w["window_id"] == hex) {
            return Ok(found.clone());
        }
    }

    let exact: Vec<&Value> = windows
        .iter()
        .filter(|w| {
            let title = w["title"].as_str().unwrap_or("").trim().to_lowercase();
            let class = w["app_class"].as_str().unwrap_or("").trim().to_lowercase();
            title == q_lower || class == q_lower
        })
        .collect();
    if exact.len() == 1 {
        return Ok(exact[0].clone());
    }

    let partial: Vec<&Value> = windows
        .iter()
        .filter(|w| {
            let title = w["title"].as_str().unwrap_or("").to_lowercase();
            let class = w["app_class"].as_str().unwrap_or("").to_lowercase();
            title.contains(&q_lower) || class.contains(&q_lower)
        })
        .collect();

    match partial.len() {
        0 => Err(public_error(
            "No window matched. Check list_windows for current window IDs.",
        )),
        1 => Ok(partial[0].clone()),
        _ => Err(public_error(
            "Multiple windows matched. Use a more specific title or an exact window ID from list_windows.",
        )),
    }
}

fn find_window(query: &str) -> Result<Value> {
    let windows = collect_windows()?;
    match_unique_window(query, &windows)
}

fn inspect_window(id: u64) -> Result<Value> {
    let target_hex = format_window_id(id);
    if let Some(list) = wmctrl_windows()
        && let Some(found) = list.into_iter().find(|w| w["window_id"] == target_hex)
    {
        return Ok(found);
    }
    inspect_window_xdotool(id)
}

fn activate_window(raw_id: &str) -> Result<Value> {
    require_x11()?;
    let id = parse_window_id(raw_id)?;
    inspect_window(id)?;
    let hex = format_window_id(id);
    let dec = id.to_string();

    if wmctrl_windows().is_some() {
        let out = Command::new("wmctrl")
            .args(["-i", "-a", &hex])
            .output()
            .map_err(|_| public_error("Could not run wmctrl to activate the window."))?;
        ensure!(
            out.status.success(),
            public_error("Could not activate the window.")
        );
    } else {
        let act = Command::new("xdotool")
            .args(["windowactivate", &dec])
            .output()
            .map_err(|_| public_error("Could not run xdotool to activate the window."))?;
        if !act.status.success() {
            let raise = Command::new("xdotool")
                .args(["windowraise", &dec])
                .output()
                .map_err(|_| public_error("Could not run xdotool to raise the window."))?;
            ensure!(
                raise.status.success(),
                public_error("Could not raise the window.")
            );
            let _ = Command::new("xdotool").args(["windowfocus", &dec]).output();
        }
    }
    thread::sleep(Duration::from_millis(60));
    inspect_window(id)
}

fn move_window(raw_id: &str, x: i64, y: i64, width: i64, height: i64) -> Result<Value> {
    require_x11()?;
    ensure!(
        x >= 0 && y >= 0 && width >= 0 && height >= 0,
        public_error("Window coordinates and dimensions must be non-negative.")
    );
    let id = parse_window_id(raw_id)?;
    inspect_window(id)?;
    let hex = format_window_id(id);
    let dec = id.to_string();

    if wmctrl_windows().is_some() {
        let _ = Command::new("wmctrl")
            .args([
                "-i",
                "-r",
                &hex,
                "-b",
                "remove,maximized_vert,maximized_horz",
            ])
            .output();
        let w = if width > 0 { width } else { -1 };
        let h = if height > 0 { height } else { -1 };
        let geom = format!("0,{x},{y},{w},{h}");
        let out = Command::new("wmctrl")
            .args(["-i", "-r", &hex, "-e", &geom])
            .output()
            .map_err(|_| public_error("Could not run wmctrl to move the window."))?;
        ensure!(
            out.status.success(),
            public_error("Could not move the window.")
        );
        thread::sleep(Duration::from_millis(80));
    } else {
        if width > 0 && height > 0 {
            let sz = Command::new("xdotool")
                .args(["windowsize", &dec, &width.to_string(), &height.to_string()])
                .output()
                .map_err(|_| public_error("Could not run xdotool to resize the window."))?;
            ensure!(
                sz.status.success(),
                public_error("Could not resize the window.")
            );
        }
        let mv = Command::new("xdotool")
            .args(["windowmove", &dec, &x.to_string(), &y.to_string()])
            .output()
            .map_err(|_| public_error("Could not run xdotool to move the window."))?;
        ensure!(
            mv.status.success(),
            public_error("Could not move the window.")
        );
        thread::sleep(Duration::from_millis(80));
    }

    inspect_window(id)
}

fn close_window(raw_id: &str) -> Result<Value> {
    require_x11()?;
    let id = parse_window_id(raw_id)?;
    inspect_window(id)?;
    let hex = format_window_id(id);
    let dec = id.to_string();

    if wmctrl_windows().is_some() {
        let out = Command::new("wmctrl")
            .args(["-i", "-c", &hex])
            .output()
            .map_err(|_| public_error("Could not run wmctrl to close the window."))?;
        ensure!(
            out.status.success(),
            public_error("Could not send the window close request.")
        );
    } else {
        let out = Command::new("xdotool")
            .args(["windowclose", &dec])
            .output()
            .map_err(|_| public_error("Could not run xdotool to close the window."))?;
        ensure!(
            out.status.success(),
            public_error("Could not send the window close request.")
        );
    }

    Ok(json!({
        "window_id": hex,
        "closed": true
    }))
}

fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(xdg) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(xdg).join("applications"));
    } else if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(home).join(".local/share/applications"));
    }
    dirs.push(PathBuf::from("/usr/local/share/applications"));
    dirs.push(PathBuf::from("/usr/share/applications"));
    dirs
}

fn parse_desktop_entry(desktop_id: &str, path: &str, content: &str) -> Option<DesktopApp> {
    let mut in_entry = false;
    let mut entry_type = String::new();
    let mut hidden = false;
    let mut no_display = false;
    let mut default_name = String::new();
    let mut zh_cn_name = String::new();
    let mut zh_name = String::new();
    let mut all_names = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            let value = value.trim();
            match key {
                "Type" => entry_type = value.to_owned(),
                "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
                "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
                "Name" => {
                    default_name = value.to_owned();
                    all_names.push(value.to_owned());
                }
                "Name[zh_CN]" => {
                    zh_cn_name = value.to_owned();
                    all_names.push(value.to_owned());
                }
                "Name[zh]" => {
                    zh_name = value.to_owned();
                    all_names.push(value.to_owned());
                }
                k if k.starts_with("Name[") => all_names.push(value.to_owned()),
                _ => {}
            }
        }
    }

    if (!entry_type.is_empty() && entry_type != "Application") || hidden || no_display {
        return None;
    }

    let name = if !zh_cn_name.is_empty() {
        zh_cn_name
    } else if !zh_name.is_empty() {
        zh_name
    } else if !default_name.is_empty() {
        default_name
    } else {
        desktop_id
            .strip_suffix(".desktop")
            .unwrap_or(desktop_id)
            .to_owned()
    };

    Some(DesktopApp {
        desktop_id: desktop_id.to_owned(),
        name,
        all_names,
        path: path.to_owned(),
    })
}

fn collect_apps(dirs: &[PathBuf]) -> Vec<DesktopApp> {
    let mut by_id: BTreeMap<String, DesktopApp> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") || !path.is_file() {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if by_id.contains_key(file_name) {
                continue;
            }
            if let Ok(content) = fs::read_to_string(&path)
                && let Some(app) = parse_desktop_entry(file_name, &path.to_string_lossy(), &content)
            {
                by_id.insert(file_name.to_owned(), app);
            }
        }
    }
    by_id.into_values().collect()
}

fn app_to_json(app: &DesktopApp) -> Value {
    json!({
        "desktop_id": app.desktop_id,
        "name": app.name,
        "path": app.path
    })
}

fn list_apps() -> Result<Value> {
    let apps: Vec<Value> = collect_apps(&desktop_dirs())
        .iter()
        .map(app_to_json)
        .collect();
    Ok(json!({
        "count": apps.len(),
        "apps": apps
    }))
}

fn match_unique_app(query: &str, apps: &[DesktopApp]) -> Result<DesktopApp> {
    let q = query.trim();
    ensure!(
        !q.is_empty(),
        public_error("Enter an application name or desktop ID in 'query'.")
    );
    let q_lower = q.to_lowercase();
    let q_desktop = if q_lower.ends_with(".desktop") {
        q_lower.clone()
    } else {
        format!("{q_lower}.desktop")
    };

    let exact: Vec<&DesktopApp> = apps
        .iter()
        .filter(|app| {
            app.desktop_id.to_lowercase() == q_desktop
                || app.name.to_lowercase() == q_lower
                || app.all_names.iter().any(|n| n.to_lowercase() == q_lower)
        })
        .collect();
    if exact.len() == 1 {
        return Ok(exact[0].clone());
    }

    let partial: Vec<&DesktopApp> = apps
        .iter()
        .filter(|app| {
            app.desktop_id.to_lowercase().contains(&q_lower)
                || app.name.to_lowercase().contains(&q_lower)
                || app
                    .all_names
                    .iter()
                    .any(|n| n.to_lowercase().contains(&q_lower))
        })
        .collect();

    match partial.len() {
        0 => Err(public_error(
            "No application matched. Check list_apps for installed applications.",
        )),
        1 => Ok(partial[0].clone()),
        _ => Err(public_error(
            "Multiple applications matched. Use the exact desktop ID from list_apps.",
        )),
    }
}

fn find_app(query: &str) -> Result<Value> {
    let apps = collect_apps(&desktop_dirs());
    let app = match_unique_app(query, &apps)?;
    Ok(app_to_json(&app))
}

fn desktop_entry_names(content: &str) -> Vec<String> {
    let mut in_entry = false;
    let mut names = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=')
            && (key == "Name" || key.starts_with("Name["))
        {
            names.push(value.trim().to_owned());
        }
    }
    names
}

fn find_desktop_id(query: &str, dirs: &[PathBuf]) -> Option<String> {
    let want = query.trim();
    let want_desktop = if want.ends_with(".desktop") {
        want.to_owned()
    } else {
        format!("{want}.desktop")
    };
    let mut name_match = None;

    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if file_name.eq_ignore_ascii_case(&want_desktop) {
                return Some(file_name.to_owned());
            }
            if name_match.is_none()
                && let Ok(content) = fs::read_to_string(&path)
                && desktop_entry_names(&content)
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(want))
            {
                name_match = Some(file_name.to_owned());
            }
        }
    }
    name_match
}

fn resolve_command_in_path(name: &str) -> Option<PathBuf> {
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return None;
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if let Ok(meta) = fs::metadata(&candidate)
            && meta.is_file()
            && meta.permissions().mode() & 0o111 != 0
        {
            return Some(candidate);
        }
    }
    None
}

fn wait_for_new_window(before: &HashSet<String>, timeout: Duration) -> (String, String) {
    let deadline = Instant::now() + timeout;
    let mut fallback: Option<(String, String)> = None;
    while Instant::now() < deadline {
        if let Ok(windows) = collect_windows() {
            let fresh: Vec<&Value> = windows
                .iter()
                .filter(|w| {
                    w["window_id"]
                        .as_str()
                        .is_some_and(|id| !before.contains(id))
                })
                .collect();
            if let Some(named) = fresh
                .iter()
                .rev()
                .find(|w| !w["title"].as_str().unwrap_or("").trim().is_empty())
            {
                return (
                    named["window_id"].as_str().unwrap_or("").to_owned(),
                    named["title"].as_str().unwrap_or("").to_owned(),
                );
            }
            if fallback.is_none()
                && let Some(first) = fresh.last()
            {
                fallback = Some((
                    first["window_id"].as_str().unwrap_or("").to_owned(),
                    first["title"].as_str().unwrap_or("").to_owned(),
                ));
            }
        }
        thread::sleep(Duration::from_millis(120));
    }
    fallback.unwrap_or_default()
}

fn launch_app(raw_app: &str) -> Result<Value> {
    let app = raw_app.trim();
    ensure!(
        !app.is_empty()
            && app.len() <= 256
            && !app.starts_with('-')
            && !app.contains('/')
            && !app.contains("..")
            && !app.chars().any(char::is_control),
        public_error(
            "Invalid application identifier. Enter an application name or a desktop ID from list_apps."
        )
    );

    let before: HashSet<String> = collect_windows()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|w| w["window_id"].as_str().map(str::to_owned))
        .collect();

    let desktop_id = if let Some(found) = find_desktop_id(app, &desktop_dirs()) {
        Command::new("gtk-launch")
            .arg(&found)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| public_error("Could not run gtk-launch. Check that it is installed."))?;
        found
    } else if let Some(executable) = resolve_command_in_path(app) {
        Command::new(&executable)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| {
                public_error(
                    "Could not start the application. Check its executable and permissions.",
                )
            })?;
        executable
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(app)
            .to_owned()
    } else {
        return Err(public_error(
            "Application not found. Check list_apps for the correct desktop ID.",
        ));
    };

    let (window_id, title) = if env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
        wait_for_new_window(&before, Duration::from_millis(3500))
    } else {
        (String::new(), String::new())
    };

    Ok(json!({
        "app": app,
        "launched": true,
        "desktop_id": desktop_id,
        "window_id": window_id,
        "title": title
    }))
}

fn handle(call: Invocation) -> Result<Value> {
    match call.action.as_str() {
        "list_apps" => list_apps(),
        "find_app" => {
            let query = call.args["query"]
                .as_str()
                .context("Expected an application query.")?;
            find_app(query)
        }
        "list_windows" => list_windows(),
        "find_window" => {
            let query = call.args["query"]
                .as_str()
                .context("Expected a window query.")?;
            find_window(query)
        }
        "launch_app" => {
            let app = call.args["app"]
                .as_str()
                .context("Expected an application identifier.")?;
            launch_app(app)
        }
        "activate_window" => {
            let id = call.args["window_id"]
                .as_str()
                .context("Expected a window ID.")?;
            activate_window(id)
        }
        "move_window" => {
            let id = call.args["window_id"]
                .as_str()
                .context("Expected a window ID.")?;
            let x = call.args["x"]
                .as_i64()
                .context("Expected an integer X coordinate.")?;
            let y = call.args["y"]
                .as_i64()
                .context("Expected an integer Y coordinate.")?;
            let width = call.args["width"]
                .as_i64()
                .context("Expected an integer width.")?;
            let height = call.args["height"]
                .as_i64()
                .context("Expected an integer height.")?;
            move_window(id, x, y, width, height)
        }
        "close_window" => {
            let id = call.args["window_id"]
                .as_str()
                .context("Expected a window ID.")?;
            close_window(id)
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
    fn validates_and_formats_window_ids() {
        assert_eq!(parse_window_id("0x04a00003").unwrap(), 0x04a00003);
        assert_eq!(format_window_id(0x04a00003), "0x04a00003");
        assert_eq!(parse_window_id("12345").unwrap(), 12345);
        assert!(parse_window_id("-r").is_err());
        assert!(parse_window_id("0xZZZ").is_err());
        assert!(parse_window_id("0").is_err());
    }

    #[test]
    fn find_window_matches_unique_and_rejects_ambiguous() {
        let windows = vec![
            json!({"window_id": "0x00000001", "title": "计算器", "app_class": "Example-calculator", "pid": 1, "x": 0, "y": 0, "width": 300, "height": 400}),
            json!({"window_id": "0x00000002", "title": "工作邮件 - 收件箱", "app_class": "Mail", "pid": 2, "x": 10, "y": 10, "width": 800, "height": 600}),
            json!({"window_id": "0x00000003", "title": "个人邮件 - 草稿", "app_class": "Mail", "pid": 3, "x": 20, "y": 20, "width": 800, "height": 600}),
        ];
        assert_eq!(
            match_unique_window("计算器", &windows).unwrap()["window_id"],
            "0x00000001"
        );
        assert_eq!(
            match_unique_window("收件箱", &windows).unwrap()["window_id"],
            "0x00000002"
        );
        for query in ["邮件", "不存在"] {
            let error = match_unique_window(query, &windows).unwrap_err();
            let detail = aci_sdk::public_detail(&error).unwrap().as_str().unwrap();
            assert!(detail.contains("list_windows"));
            assert!(
                detail.is_ascii(),
                "User queries and window titles are private."
            );
        }
    }

    #[test]
    fn collects_and_finds_unique_desktop_apps() {
        let dir = PathBuf::from(format!("/tmp/aci-app-list-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("org.example.Calc.desktop"),
            "[Desktop Entry]\nType=Application\nName=Calculator\nName[zh_CN]=计算器\nExec=calc\n",
        )
        .unwrap();
        fs::write(
            dir.join("org.example.Hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden\nNoDisplay=true\nExec=hidden\n",
        )
        .unwrap();
        fs::write(
            dir.join("org.example.EditorA.desktop"),
            "[Desktop Entry]\nType=Application\nName=文本编辑器 A\nExec=ed-a\n",
        )
        .unwrap();
        fs::write(
            dir.join("org.example.EditorB.desktop"),
            "[Desktop Entry]\nType=Application\nName=文本编辑器 B\nExec=ed-b\n",
        )
        .unwrap();

        let apps = collect_apps(std::slice::from_ref(&dir));
        assert_eq!(apps.len(), 3);
        let calc = match_unique_app("计算器", &apps).unwrap();
        assert_eq!(calc.desktop_id, "org.example.Calc.desktop");
        assert_eq!(calc.name, "计算器");
        assert_eq!(
            match_unique_app("org.example.Calc", &apps)
                .unwrap()
                .desktop_id,
            "org.example.Calc.desktop"
        );
        assert!(match_unique_app("文本编辑器", &apps).is_err());
        assert!(match_unique_app("不存在", &apps).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_wmctrl_lines_and_skips_sticky_panels() {
        let app = "0x04200007  0 12345  120  80  960  640  Navigator.firefox  host  ACI 设计文档 - Firefox";
        let parsed = parse_wmctrl_line(app).unwrap();
        assert_eq!(
            parsed,
            json!({
                "window_id": "0x04200007",
                "title": "ACI 设计文档 - Firefox",
                "app_class": "Navigator.firefox",
                "pid": 12345,
                "x": 120,
                "y": 80,
                "width": 960,
                "height": 640
            })
        );

        let dock = "0x01000002 -1 1001 0 1030 1920 50 panel-dock.panel-dock host panel-dock";
        assert!(parse_wmctrl_line(dock).is_none());
    }

    #[test]
    fn parses_xprop_net_client_list_and_wm_class() {
        let raw = "_NET_CLIENT_LIST(WINDOW): window id # 0x4600014, 0x4400007\n";
        assert_eq!(
            parse_xprop_client_list(raw).unwrap(),
            vec![0x4600014, 0x4400007]
        );
        assert_eq!(
            parse_xprop_wm_class(
                "WM_CLASS(STRING) = \"example-calculator\", \"Example-calculator\"\n"
            ),
            "Example-calculator"
        );
    }

    #[test]
    fn parses_xdotool_shell_geometry() {
        let raw = "WINDOW=4194305\nX=0\nY=0\nWIDTH=640\nHEIGHT=480\nSCREEN=0\n";
        assert_eq!(parse_xdotool_geometry(raw).unwrap(), (0, 0, 640, 480));
    }

    #[test]
    fn finds_desktop_entry_by_id_or_localized_name() {
        let dir = PathBuf::from(format!("/tmp/aci-window-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("org.example.Calc.desktop"),
            "[Desktop Entry]\nType=Application\nName=Calculator\nName[zh_CN]=计算器\nExec=calc\n",
        )
        .unwrap();
        assert_eq!(
            find_desktop_id("org.example.Calc", std::slice::from_ref(&dir)).as_deref(),
            Some("org.example.Calc.desktop")
        );
        assert_eq!(
            find_desktop_id("计算器", std::slice::from_ref(&dir)).as_deref(),
            Some("org.example.Calc.desktop")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
