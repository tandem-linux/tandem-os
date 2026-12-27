//! Private Sway adapter. An anonymous channel per endpoint, no listener,
//! no arbitrary window selector and no command strings from Qt or MCP.
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    os::fd::{FromRawFd, OwnedFd},
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

type Result<T> = io::Result<T>;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn require(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid()) }
}

struct Ipc(UnixStream);
impl Ipc {
    fn call(&mut self, kind: u32, payload: &str) -> Result<Value> {
        let end = Instant::now() + Duration::from_millis(500);
        self.0.set_write_timeout(Some(Duration::from_millis(250)))?;
        let mut msg = b"i3-ipc".to_vec();
        msg.extend((payload.len() as u32).to_ne_bytes());
        msg.extend(kind.to_ne_bytes());
        msg.extend(payload.as_bytes());
        self.0.write_all(&msg)?;
        let mut receive = |mut rest: &mut [u8]| -> Result<()> {
            while !rest.is_empty() {
                let wait = end
                    .checked_duration_since(Instant::now())
                    .ok_or_else(invalid)?;
                self.0.set_read_timeout(Some(wait))?;
                let n = self.0.read(rest)?;
                require(n > 0)?;
                rest = &mut rest[n..];
            }
            Ok(())
        };
        let mut header = [0u8; 14];
        receive(&mut header)?;
        require(&header[..6] == b"i3-ipc" && header[10..] == kind.to_ne_bytes())?;
        let size = u32::from_ne_bytes(header[6..10].try_into().unwrap()) as usize;
        require((1..=1024 * 1024).contains(&size))?;
        let mut reply = vec![0; size];
        receive(&mut reply)?;
        Ok(serde_json::from_slice(&reply)?)
    }
    fn tree(&mut self) -> Result<Value> {
        self.call(4, "")
    }
    fn apply(&mut self, id: u64, cmd: String) -> Result<()> {
        let result = self.call(0, &format!("[con_id={id}] {cmd}"))?;
        let rows = result.as_array().ok_or_else(invalid)?;
        require(!rows.is_empty() && rows.iter().all(|r| r["success"] == true))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Rect {
    fn parse(v: &Value) -> Result<Self> {
        let num = |key: &str| {
            v[key]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or_else(invalid)
        };
        let r = Self {
            x: num("x")?,
            y: num("y")?,
            w: num("width")?,
            h: num("height")?,
        };
        require(
            r.x.abs_diff(0) <= 65535
                && r.y.abs_diff(0) <= 65535
                && (1..=16384).contains(&r.w)
                && (1..=16384).contains(&r.h),
        )?;
        Ok(r)
    }
    fn contains(self, r: Rect) -> bool {
        r.x >= self.x
            && r.y >= self.y
            && r.x + r.w <= self.x + self.w
            && r.y + r.h <= self.y + self.h
    }
    fn geometry(self) -> String {
        format!(
            "resize set width {} px height {} px, move absolute position {} px {} px",
            self.w, self.h, self.x, self.y
        )
    }
}
#[derive(Clone, Copy)]
struct Node<'a> {
    view: &'a Value,
    space: &'a Value,
    floating: bool,
}
fn lookup<'a>(tree: &'a Value, pid: i32, app: &str) -> Result<Node<'a>> {
    let mut found = None;
    let mut todo = vec![(tree, &Value::Null, false)];
    while let Some((node, parent, floating)) = todo.pop() {
        if node["pid"] == pid {
            require(
                found.is_none()
                    && parent["type"] == "workspace"
                    && ["nodes", "floating_nodes"].iter().all(|k| {
                        node[*k].is_null() || node[*k].as_array().is_some_and(Vec::is_empty)
                    })
                    && node["app_id"] == app
                    && node["shell"] == "xdg_shell"
                    && node["fullscreen_mode"] == 0
                    && node["id"].as_u64().is_some_and(|v| v > 0),
            )?;
            found = Some(Node {
                view: node,
                space: parent,
                floating,
            });
        }
        for (key, side) in [("nodes", false), ("floating_nodes", true)] {
            if let Some(nodes) = node[key].as_array() {
                for n in nodes {
                    todo.push((n, node, side));
                }
            }
        }
    }
    found.ok_or_else(invalid)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    current: Rect,
    original: Option<Rect>,
    hidden: bool,
}
impl Layout {
    fn state(&self) -> u8 {
        if self.hidden {
            b'M'
        } else if self.original.is_some() {
            b'Z'
        } else {
            b'N'
        }
    }
    fn step(
        mut self,
        from_dock: bool,
        op: u8,
        zoom: Rect,
        workspace: u32,
    ) -> Option<(Self, String)> {
        let cmd = match (from_dock, self.hidden, op) {
            (false, false, b'Z') => {
                self.current = self.original.take().unwrap_or_else(|| {
                    self.original = Some(self.current);
                    zoom
                });
                self.current.geometry()
            }
            (false, false, b'M') => {
                self.hidden = true;
                "move scratchpad".to_string()
            }
            (true, false, b'F') => "focus".to_string(),
            (true, true, b'R') => {
                self.hidden = false;
                format!(
                    "move container to workspace number {workspace}, {}, focus",
                    self.current.geometry()
                )
            }
            _ => return None,
        };
        Some((self, cmd))
    }
}

// Capture both window IDs and the original workspace *once*. Do not silently
// retarget a later surface of the same process, even if app_id has not changed.
struct Pair {
    target_pid: i32,
    dock_pid: i32,
    id: u64,
    dock_id: u64,
    space_id: u64,
    number: u32,
    screen: Rect,
    zoom: Rect,
}
impl Pair {
    fn nodes(tree: &Value, viewer: i32, desktop: i32) -> Result<(Node<'_>, Node<'_>)> {
        let view = lookup(tree, viewer, "org.tandem.LabOwn")?;
        let dock = lookup(tree, desktop, "org.tandem.Desktop")?;
        require(view.floating && !dock.floating && dock.view["visible"] == true)?;
        Ok((view, dock))
    }
    fn bind(tree: &Value, target_pid: i32, dock_pid: i32, night: bool) -> Result<Self> {
        let (view, dock) = Self::nodes(tree, target_pid, dock_pid)?;
        let screen = Rect::parse(&dock.view["rect"])?;
        let number = dock.space["name"]
            .as_str()
            .and_then(|n| n.parse::<u32>().ok())
            .ok_or_else(invalid)?;
        require(number > 0 && number <= 999 && screen.w >= 1024 && screen.h >= 680)?;
        // Same logical sizes as Main.qml. Leave the bar, Dock and a small
        // gutter visible. Fullscreen remains a distinct xdg-shell operation.
        let round = |v: f64, a, b| (v.round() as i32).clamp(a, b);
        let top = round(screen.w as f64 * 0.0262, 33, 42) + 10;
        let bottom = round(
            screen.w as f64 * if night { 0.0625 } else { 0.0543 },
            66,
            99,
        ) + round(screen.h as f64 * if night { 0.0275 } else { 0.035 }, 16, 38)
            + 10;
        let zoom = Rect {
            x: screen.x + 12,
            y: screen.y + top,
            w: screen.w - 24,
            h: screen.h - top - bottom,
        };
        let pair = Self {
            target_pid,
            dock_pid,
            id: view.view["id"].as_u64().ok_or_else(invalid)?,
            dock_id: dock.view["id"].as_u64().ok_or_else(invalid)?,
            space_id: dock.space["id"].as_u64().ok_or_else(invalid)?,
            number,
            screen,
            zoom,
        };
        pair.inspect(tree, false)?;
        Ok(pair)
    }
    fn inspect(&self, tree: &Value, hidden: bool) -> Result<Option<Rect>> {
        let (rect, worker, _) = self.observe(tree, hidden)?;
        require(hidden || worker)?;
        Ok(rect)
    }
    // A sibling may take focus after Sway processes a command. The reply
    // describes only geometry and visibility. Focus is mandatory at bind and
    // dispatch, never promised to remain with the viewer afterwards.
    fn matches_layout(&self, tree: &Value, state: &Layout) -> bool {
        self.observe(tree, state.hidden)
            .is_ok_and(|(rect, _, _)| rect == (!state.hidden).then_some(state.current))
    }
    fn observe(&self, tree: &Value, hidden: bool) -> Result<(Option<Rect>, bool, bool)> {
        let (v, d) = Self::nodes(tree, self.target_pid, self.dock_pid)?;
        require(
            d.view["id"] == self.dock_id
                && v.view["id"] == self.id
                && d.space["id"] == self.space_id
                && d.space["name"].as_str() == Some(self.number.to_string().as_str())
                && Rect::parse(&d.view["rect"])? == self.screen,
        )?;
        let viewer = v.view["focused"].as_bool().ok_or_else(invalid)?;
        let desktop = d.view["focused"].as_bool().ok_or_else(invalid)?;
        require(!(viewer && desktop))?;
        if hidden {
            require(v.space["name"] == "__i3_scratch" && v.view["visible"] == false && !viewer)?;
            Ok((None, viewer, desktop))
        } else {
            require(v.space["id"] == self.space_id && v.view["visible"] == true)?;
            let r = Rect::parse(&v.view["rect"])?;
            require(self.screen.contains(r))?;
            Ok((Some(r), viewer, desktop))
        }
    }
}

mod channel;
use channel::{Handles, receive, send};
fn run() -> Result<()> {
    let handles = Handles::open()?;
    let Handles {
        ipc,
        bar,
        dock,
        vp,
        dp,
        viewer,
        desk,
        theme,
    } = handles;
    let alive = || handles.alive();
    // All descriptors here were inherited from the trusted private parent,
    // checked above for distinct numbers, socket types and pinned peers.
    let mut sway = Ipc(UnixStream::from(unsafe { OwnedFd::from_raw_fd(ipc) }));
    let tree = sway.tree()?;
    let pair = Pair::bind(&tree, viewer, desk, theme == 1)?;
    let mut layout = Layout {
        current: pair.inspect(&tree, false)?.ok_or_else(invalid)?,
        original: None,
        hidden: false,
    };
    let notify = |s| -> Result<()> {
        send(dock, s)?;
        send(bar, s)
    };
    alive()?;
    notify(layout.state())?;
    let mut watch = [vp, dp, bar, dock].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    loop {
        // A wedged adapter keeps both sockets open even when a Dock request
        // times out. Only hidden, disposable viewers need a liveness check.
        let timeout = if layout.hidden { 900 } else { -1 };
        let ready = unsafe { libc::poll(watch.as_mut_ptr(), watch.len() as _, timeout) };
        if ready < 0 {
            return Err(io::Error::last_os_error());
        }
        if ready == 0 {
            alive()?;
            pair.observe(&sway.tree()?, true)?;
            send(bar, b'M')?;
            continue;
        }
        if watch[..2].iter().any(|p| p.revents != 0)
            || watch[2..].iter().any(|p| p.revents & !libc::POLLIN != 0)
        {
            return Ok(());
        }
        let from_dock = watch[3].revents != 0;
        let fd = if from_dock { dock } else { bar };
        let op = receive(fd)?;
        alive()?;
        let before = sway.tree()?;
        // Do not echo stale success after the workspace or surface changes.
        let (current, viewer_active, desktop_active) = pair.observe(&before, layout.hidden)?;
        if let Some(rect) = current.filter(|rect| *rect != layout.current) {
            layout = Layout {
                current: rect,
                original: None,
                hidden: false,
            };
        }
        let caller_focused = if from_dock {
            desktop_active
        } else {
            viewer_active
        };
        let Some((next, cmd)) = layout
            .step(from_dock, op, pair.zoom, pair.number)
            .filter(|_| caller_focused)
        else {
            // Focus changed while the client was animating. Reconcile the
            // visible state without dispatching a command or closing it.
            send(fd, layout.state())?;
            continue;
        };
        alive()?;
        sway.apply(pair.id, cmd)?;
        // A success reply means Sway accepted the commands. Confirm the
        // observed geometry/visibility independently before updating Qt.
        let end = Instant::now() + Duration::from_millis(650);
        loop {
            alive()?;
            let tree = sway.tree()?;
            if pair.matches_layout(&tree, &next) {
                break;
            }
            if Instant::now() >= end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        layout = next;
        alive()?;
        notify(layout.state())?;
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Frame channel stopped ({:?})", e.kind());
        std::process::exit(2)
    }
}

#[cfg(test)]
mod tests;
