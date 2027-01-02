//! Native Wayland compositor IPC client (`TANDEM_COMP_SOCKET` primary,
//! `NIRI_SOCKET` compatible fallback).
//!
//! Zero Sway/X11 dependencies. Uses a declarative newline-delimited JSON
//! request/reply + `EventStream` protocol inspired by `niri`'s `NIRI_SOCKET`,
//! extended with TandemOS floating/tiling and true minimize/restore actions
//! served by `tandem-compositor` (`cosmic-comp` soft-fork).

use serde::{Deserialize, Serialize};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

const IO_TIMEOUT: Duration = Duration::from_millis(600);
const MAX_IPC_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CompositorKind {
    Tandem,
    Niri,
    #[default]
    Unavailable,
}

impl CompositorKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tandem => "Tandem Compositor",
            Self::Niri => "niri",
            Self::Unavailable => "Offline",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub id: u64,
    pub index: u32,
    pub name: String,
    pub output: String,
    pub focused: bool,
    pub active: bool,
    pub tiling_enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManagedWindow {
    pub id: u64,
    pub app_id: String,
    pub title: String,
    pub workspace_id: Option<u64>,
    pub pid: Option<u32>,
    pub focused: bool,
    pub floating: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub fullscreen: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CompositorSnapshot {
    pub kind: CompositorKind,
    pub available: bool,
    pub workspaces: Vec<WorkspaceInfo>,
    pub windows: Vec<ManagedWindow>,
    pub focused_window: Option<ManagedWindow>,
    pub error: Option<String>,
}

impl CompositorSnapshot {
    pub fn read() -> Self {
        if let Some((kind, sock)) = active_socket() {
            return read_from_socket(kind, &sock);
        }
        Self {
            kind: CompositorKind::Unavailable,
            error: Some("TANDEM_COMP_SOCKET is not set".into()),
            ..Self::default()
        }
    }

    pub fn request() -> Receiver<Self> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(Self::read());
        });
        rx
    }

    /// Active workspace's tiling state (true = auto-tiling, false = floating-first).
    pub fn active_tiling_enabled(&self) -> bool {
        self.workspaces
            .iter()
            .find(|w| w.focused || w.active)
            .is_some_and(|w| w.tiling_enabled)
    }

    /// Match running or minimized windows against an XDG desktop ID or executable stem.
    pub fn windows_for_app<'a>(&'a self, desktop_id: &'a str) -> Vec<&'a ManagedWindow> {
        let needle = desktop_id
            .strip_suffix(".desktop")
            .unwrap_or(desktop_id)
            .to_ascii_lowercase();
        let short = needle.rsplit('.').next().unwrap_or(&needle);
        self.windows
            .iter()
            .filter(|win| {
                let app = win.app_id.to_ascii_lowercase();
                !app.is_empty()
                    && (app == needle
                        || app == short
                        || app.rsplit('.').next() == Some(short)
                        || (needle.contains("chrome") && app.contains("chrome"))
                        || (needle.contains("antigravity") && app.contains("antigravity")))
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompositorAction {
    FocusWindow(u64),
    MinimizeWindow(u64),
    UnminimizeWindow(u64),
    ToggleMinimizeWindow(u64),
    FocusWorkspace { id: u64, index: u32 },
    CloseWindow(u64),
    ToggleTiling,
    Quit,
}

pub fn active_socket() -> Option<(CompositorKind, PathBuf)> {
    if let Some(sock) = env::var_os("TANDEM_COMP_SOCKET")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
    {
        return Some((CompositorKind::Tandem, sock));
    }
    if let Some(sock) = env::var_os("NIRI_SOCKET")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
    {
        return Some((CompositorKind::Niri, sock));
    }
    None
}

pub fn perform_action(action: CompositorAction) -> Result<(), String> {
    let Some((_, sock)) = active_socket() else {
        return Err("No active Wayland compositor IPC socket (TANDEM_COMP_SOCKET)".into());
    };
    send_action(&sock, action)
}

pub fn request_action(action: CompositorAction) -> Receiver<Result<(), String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(perform_action(action));
    });
    rx
}

/// Subscribe to compositor `EventStream` notifications in a background thread.
/// Sends a fresh `CompositorSnapshot` whenever the compositor pushes an event,
/// avoiding polling latency when windows or workspaces change.
pub fn spawn_event_stream() -> Option<Receiver<CompositorSnapshot>> {
    let (kind, sock) = active_socket()?;
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("tandem-ipc-events".into())
        .spawn(move || {
            loop {
                let Ok(mut stream) = UnixStream::connect(&sock) else {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                };
                if stream.write_all(b"\"EventStream\"\n").is_err() {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
                let reader = BufReader::new(stream);
                for line in reader.lines() {
                    match line {
                        Ok(text) if !text.trim().is_empty() => {
                            let snap = read_from_socket(kind, &sock);
                            if tx.send(snap).is_err() {
                                return;
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                thread::sleep(Duration::from_millis(250));
            }
        })
        .ok()?;
    Some(rx)
}

// ---------------------------------------------------------------------------
// Declarative JSON IPC protocol (niri-style, served by tandem-compositor)
// ---------------------------------------------------------------------------

#[derive(Deserialize, Serialize)]
enum WireReply {
    Ok(WireResponse),
    Err(String),
}

#[derive(Deserialize, Serialize)]
enum WireResponse {
    Workspaces(Vec<WireWorkspace>),
    Windows(Vec<WireWindow>),
    FocusedWindow(Option<WireWindow>),
    Handled,
}

#[derive(Deserialize, Serialize)]
struct WireWorkspace {
    id: u64,
    idx: u8,
    name: Option<String>,
    #[serde(default)]
    output: Option<String>,
    is_focused: bool,
    is_active: bool,
    #[serde(default)]
    tiling_enabled: bool,
}

#[derive(Deserialize, Serialize)]
struct WireWindow {
    id: u64,
    title: Option<String>,
    app_id: Option<String>,
    workspace_id: Option<u64>,
    #[serde(default)]
    pid: Option<u32>,
    is_focused: bool,
    #[serde(default)]
    is_floating: bool,
    #[serde(default)]
    is_minimized: bool,
    #[serde(default)]
    is_maximized: bool,
    #[serde(default)]
    is_fullscreen: bool,
}

fn ipc_exchange(sock: &Path, req_json: &str) -> Result<WireResponse, String> {
    let mut stream = UnixStream::connect(sock).map_err(|e| format!("ipc connect: {e}"))?;
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok();
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok();
    stream
        .write_all(req_json.as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .map_err(|e| format!("ipc write: {e}"))?;
    let mut reader = BufReader::new(stream.take(MAX_IPC_BYTES as u64));
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("ipc read: {e}"))?;
    match serde_json::from_str::<WireReply>(&line).map_err(|e| format!("ipc json: {e}"))? {
        WireReply::Ok(resp) => Ok(resp),
        WireReply::Err(msg) => Err(format!("compositor error: {msg}")),
    }
}

pub fn read_from_socket(kind: CompositorKind, sock: &Path) -> CompositorSnapshot {
    let mut snap = CompositorSnapshot {
        kind,
        ..Default::default()
    };
    match ipc_exchange(sock, "\"Workspaces\"") {
        Ok(WireResponse::Workspaces(ws)) => {
            snap.available = true;
            snap.workspaces = parse_workspaces(ws);
        }
        Ok(_) => snap.error = Some("Unexpected Workspaces response".into()),
        Err(err) => {
            snap.error = Some(err);
            return snap;
        }
    }
    match ipc_exchange(sock, "\"Windows\"") {
        Ok(WireResponse::Windows(wins)) => {
            snap.windows = parse_windows(wins);
            snap.focused_window = snap
                .windows
                .iter()
                .find(|w| w.focused && !w.minimized)
                .cloned();
        }
        Ok(_) => {}
        Err(err) => snap.error = Some(err),
    }
    snap
}

pub fn send_action(sock: &Path, action: CompositorAction) -> Result<(), String> {
    let payload = match action {
        CompositorAction::FocusWindow(id) => {
            format!(r#"{{"Action":{{"FocusWindow":{{"id":{id}}}}}}}"#)
        }
        CompositorAction::MinimizeWindow(id) => {
            format!(r#"{{"Action":{{"MinimizeWindow":{{"id":{id}}}}}}}"#)
        }
        CompositorAction::UnminimizeWindow(id) => {
            format!(r#"{{"Action":{{"UnminimizeWindow":{{"id":{id}}}}}}}"#)
        }
        CompositorAction::ToggleMinimizeWindow(id) => {
            format!(r#"{{"Action":{{"ToggleMinimizeWindow":{{"id":{id}}}}}}}"#)
        }
        CompositorAction::FocusWorkspace { id, .. } => {
            format!(r#"{{"Action":{{"FocusWorkspace":{{"reference":{{"Id":{id}}}}}}}}}"#)
        }
        CompositorAction::CloseWindow(id) => {
            format!(r#"{{"Action":{{"CloseWindow":{{"id":{id}}}}}}}"#)
        }
        CompositorAction::ToggleTiling => r#"{"Action":{"ToggleTiling":{}}}"#.to_string(),
        CompositorAction::Quit => r#"{"Action":{"Quit":{}}}"#.to_string(),
    };
    match ipc_exchange(sock, &payload)? {
        WireResponse::Handled => Ok(()),
        _ => Ok(()),
    }
}

fn parse_workspaces(mut ws: Vec<WireWorkspace>) -> Vec<WorkspaceInfo> {
    ws.sort_by_key(|w| (w.idx, w.id));
    ws.into_iter()
        .map(|w| WorkspaceInfo {
            id: w.id,
            index: u32::from(w.idx),
            name: w.name.unwrap_or_else(|| format!("{:02}", w.idx)),
            output: w.output.unwrap_or_default(),
            focused: w.is_focused,
            active: w.is_active,
            tiling_enabled: w.tiling_enabled,
        })
        .collect()
}

fn parse_windows(wins: Vec<WireWindow>) -> Vec<ManagedWindow> {
    wins.into_iter()
        .map(|w| ManagedWindow {
            id: w.id,
            app_id: w.app_id.unwrap_or_default(),
            title: w.title.unwrap_or_default(),
            workspace_id: w.workspace_id,
            pid: w.pid,
            focused: w.is_focused,
            floating: w.is_floating,
            minimized: w.is_minimized,
            maximized: w.is_maximized,
            fullscreen: w.is_fullscreen,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn parses_tandem_workspaces_windows_and_minimized_state() {
        let ws_json = r#"{"Ok":{"Workspaces":[{"id":10,"idx":2,"name":null,"output":"eDP-1","is_focused":true,"is_active":true,"tiling_enabled":true},{"id":9,"idx":1,"name":"Studio","output":"eDP-1","is_focused":false,"is_active":false,"tiling_enabled":false}]}}"#;
        let WireReply::Ok(WireResponse::Workspaces(ws)) = serde_json::from_str(ws_json).unwrap()
        else {
            panic!("expected workspaces");
        };
        let parsed = parse_workspaces(ws);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "Studio");
        assert_eq!(parsed[1].name, "02");
        assert!(parsed[1].focused);
        assert!(parsed[1].tiling_enabled);

        let win_json = r#"{"Ok":{"Windows":[{"id":42,"title":"glass.frag","app_id":"code","workspace_id":10,"pid":1234,"is_focused":false,"is_floating":true,"is_minimized":true,"is_maximized":false,"is_fullscreen":false}]}}"#;
        let WireReply::Ok(WireResponse::Windows(wins)) = serde_json::from_str(win_json).unwrap()
        else {
            panic!("expected windows");
        };
        let snap = CompositorSnapshot {
            kind: CompositorKind::Tandem,
            available: true,
            workspaces: parsed,
            windows: parse_windows(wins),
            focused_window: None,
            error: None,
        };
        assert!(snap.active_tiling_enabled());
        let matches = snap.windows_for_app("code.desktop");
        assert_eq!(matches.len(), 1);
        assert!(matches[0].minimized);
        assert!(matches[0].floating);
        assert_eq!(matches[0].pid, Some(1234));
    }

    #[test]
    fn round_trips_requests_over_unix_socket() {
        let dir = tempfile::tempdir().unwrap();
        let sock_path = dir.path().join("tandem-comp.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();

        let server = thread::spawn(move || {
            for _ in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req = String::new();
                reader.read_line(&mut req).unwrap();
                let resp = if req.contains("Workspaces") {
                    r#"{"Ok":{"Workspaces":[{"id":1,"idx":1,"name":"01","output":"eDP-1","is_focused":true,"is_active":true,"tiling_enabled":false}]}}"#
                } else if req.contains("Windows") {
                    r#"{"Ok":{"Windows":[{"id":7,"title":"Terminal","app_id":"foot","workspace_id":1,"pid":99,"is_focused":true,"is_floating":true,"is_minimized":false}]}}"#
                } else {
                    r#"{"Ok":"Handled"}"#
                };
                stream.write_all(resp.as_bytes()).unwrap();
                stream.write_all(b"\n").unwrap();
            }
        });

        let snap = read_from_socket(CompositorKind::Tandem, &sock_path);
        assert!(snap.available);
        assert_eq!(snap.workspaces.len(), 1);
        assert_eq!(snap.windows.len(), 1);
        assert_eq!(snap.focused_window.as_ref().unwrap().id, 7);
        send_action(&sock_path, CompositorAction::ToggleMinimizeWindow(7)).unwrap();
        server.join().unwrap();
    }
}
