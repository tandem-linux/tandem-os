//! Minimal private niri adapter. Only a specific test desktop and one
//! read-only preview can ask for actions. No IPC commands come from Qt.
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
    time::{Duration, Instant},
};

type Result<T> = io::Result<T>;
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn require(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(invalid()) }
}
#[path = "../channel.rs"]
mod channel;
use channel::{Handles, receive, send};

struct Ipc(UnixStream);
const IPC_TIMEOUT: Duration = Duration::from_millis(450);
impl Ipc {
    fn call(&mut self, request: Value) -> Result<Value> {
        let end = Instant::now() + IPC_TIMEOUT;
        self.0.set_write_timeout(Some(Duration::from_millis(180)))?;
        let mut msg = serde_json::to_vec(&request)?;
        msg.push(b'\n');
        self.0.write_all(&msg)?;
        let mut line = Vec::new();
        // Exactly one outstanding request. Reject trailing frames, EOF and
        // oversized messages. Never echo IPC data or titles into diagnostics.
        loop {
            let timeout = end
                .checked_duration_since(Instant::now())
                .ok_or_else(invalid)?;
            self.0.set_read_timeout(Some(timeout))?;
            let mut buf = [0; 4096];
            let n = self.0.read(&mut buf)?;
            require(n != 0 && line.len() + n <= 131072)?;
            line.extend_from_slice(&buf[..n]);
            if let Some(i) = buf[..n].iter().position(|c| *c == b'\n') {
                require(i + 1 == n)?;
                let mut response: Value = serde_json::from_slice(&line)?;
                require(
                    response
                        .as_object()
                        .is_some_and(|o| o.len() == 1 && o.contains_key("Ok")),
                )?;
                return Ok(response["Ok"].take());
            }
        }
    }
    fn snapshot(&mut self, h: &Handles, screen: Screen) -> Result<Snapshot> {
        h.alive()?;
        let spaces = self.call(json!("Workspaces"))?;
        let windows = self.call(json!("Windows"))?;
        let snapshot = Snapshot::parse(
            &spaces["Workspaces"],
            &windows["Windows"],
            h.viewer,
            h.desk,
            screen,
        )?;
        h.alive()?;
        Ok(snapshot)
    }
    fn action(&mut self, cmd: Value) -> Result<()> {
        require(self.call(json!({"Action":cmd}))? == "Handled")
    }
}

// Only the private launcher may supply a second connection. The old
// single-connection protocol still aborts on any framing or transport error.
enum MenuRoute {
    Shared,
    Dedicated(Ipc),
    Failed,
}
impl MenuRoute {
    fn validate(h: &Handles, fd: RawFd) -> Result<()> {
        require(fd >= 3 && ![h.ipc, h.bar, h.dock, h.vp, h.dp].contains(&fd))?;
        // Handles::open has already pinned the primary IPC to the compositor.
        let pid = channel::peer_pid(h.ipc, libc::SOCK_STREAM)?;
        require(
            pid != h.viewer && pid != h.desk && channel::peer_pid(fd, libc::SOCK_STREAM)? == pid,
        )?;
        let identity = |n| {
            // SAFETY: fstat fills the provided stat buffer on success.
            let mut stat: libc::stat = unsafe { std::mem::zeroed() };
            require(unsafe { libc::fstat(n, &mut stat) } == 0)?;
            Ok::<_, io::Error>((stat.st_dev, stat.st_ino))
        };
        // Two different descriptor numbers can still refer to the same
        // socket and share a receive queue, e.g. after dup().
        require(identity(h.ipc)? != identity(fd)?)
    }

    fn inherited(h: &Handles, main: &Ipc) -> Result<Self> {
        let Some(raw) = std::env::var_os("TANDEM_MENU_FD") else {
            return Ok(Self::Shared);
        };
        let text = raw.to_str().ok_or_else(invalid)?;
        require(text.bytes().all(|b| b.is_ascii_digit()))?;
        let fd = text.parse().map_err(|_| invalid())?;
        Self::validate(h, fd)?;
        // SAFETY: the private launcher handed over this distinct, connected
        // Unix stream. It belongs to no other role in this process.
        let stream = unsafe { UnixStream::from_raw_fd(fd) };
        let addr = main.0.peer_addr()?;
        let path = addr.as_pathname().ok_or_else(invalid)?;
        require(stream.peer_addr()?.as_pathname() == Some(path))?;
        stream.set_nonblocking(false)?;
        Ok(Self::Dedicated(Ipc(stream)))
    }

    fn focused(&mut self, main: &mut Ipc) -> Result<Option<Value>> {
        match self {
            Self::Shared => main.call(json!("FocusedWindow")).map(Some),
            Self::Failed => Ok(None),
            Self::Dedicated(ipc) => {
                // Each request must start with a quiet socket. An unsolicited
                // or late line is never evidence of the current focus.
                let mut watch = libc::pollfd {
                    fd: ipc.0.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                let deadline = Instant::now() + IPC_TIMEOUT;
                // SAFETY: a single writable pollfd, no blocking wait.
                let quiet = unsafe { libc::poll(&mut watch, 1, 0) == 0 };
                let response = quiet
                    .then(|| ipc.call(json!("FocusedWindow")))
                    .and_then(Result::ok);
                if let Some(reply) = response.filter(|v| {
                    Instant::now() < deadline
                        && v.as_object().is_some_and(|obj| {
                            obj.len() == 1
                                && obj
                                    .get("FocusedWindow")
                                    .is_some_and(|v| v.is_null() || v.is_object())
                        })
                }) {
                    return Ok(Some(reply));
                }
                // Drop the socket permanently. No reconnect and no fallback
                // to the action channel, even on the next menu opening.
                *self = Self::Failed;
                Ok(None)
            }
        }
    }
}

// A launch-time constraint from the private harness. Never select a more
// permissive mode from a compositor response or a message from the desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Normal,
    CompactMenu,
}
impl Screen {
    fn from_flag(flag: Option<&std::ffi::OsStr>) -> Result<Self> {
        match flag {
            None => Ok(Self::Normal),
            Some(value) if value == "1" => Ok(Self::CompactMenu),
            _ => Err(invalid()),
        }
    }
    fn size(self) -> [i32; 2] {
        match self {
            Self::Normal => [1440, 900],
            Self::CompactMenu => [1024, 540],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    i: i32,
    j: i32,
    w: i32,
    h: i32,
}
impl Rect {
    fn read(layout: &Value, screen: Screen) -> Result<Self> {
        let coord = |k: &str, n: usize| -> Result<i32> {
            let v = layout[k][n].as_f64().ok_or_else(invalid)?;
            require(v.is_finite() && v.abs() <= 4096.0)?;
            Ok(v.round() as i32)
        };
        let r = Self {
            i: coord("tile_pos_in_workspace_view", 0)? + coord("window_offset_in_tile", 0)?,
            j: coord("tile_pos_in_workspace_view", 1)? + coord("window_offset_in_tile", 1)?,
            w: coord("window_size", 0)?,
            h: coord("window_size", 1)?,
        };
        let [width, height] = screen.size();
        require(r.w > 0 && r.h > 0 && r.w <= width && r.h <= height)?;
        Ok(r)
    }
    fn fits(self, screen: Screen) -> bool {
        let [width, height] = screen.size();
        self.i >= 0 && self.j >= 0 && self.i + self.w <= width && self.j + self.h <= height
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    viewer: u64,
    desktop: u64,
    home: u64,
    shelf: u64,
    screen: Screen,
}
#[derive(Clone, Copy, Debug)]
struct Snapshot {
    id: Identity,
    hidden: bool,
    geom: Rect,
    viewer_focus: bool,
    desktop_focus: bool,
}
fn one<'a>(v: &'a Value, key: &str, expected: Value) -> Result<&'a Value> {
    let mut rows = v
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|r| r[key] == expected);
    let row = rows.next().ok_or_else(invalid)?;
    require(rows.next().is_none())?;
    Ok(row)
}
fn id(r: &Value) -> Result<u64> {
    r["id"].as_u64().ok_or_else(invalid)
}
impl Snapshot {
    fn parse(
        spaces: &Value,
        windows: &Value,
        viewer: i32,
        desk: i32,
        screen: Screen,
    ) -> Result<Self> {
        let home = one(spaces, "name", json!("TandemDesk"))?;
        let shelf = one(spaces, "name", json!("TandemShelf"))?;
        require(
            home["is_active"] == true
                && home["is_focused"] == true
                && shelf["is_active"] == false
                && shelf["is_focused"] == false
                && home["output"].is_string()
                && home["output"] == shelf["output"],
        )?;
        let v = one(windows, "pid", json!(viewer))?;
        let d = one(windows, "pid", json!(desk))?;
        let id = Identity {
            viewer: id(v)?,
            desktop: id(d)?,
            home: id(home)?,
            shelf: id(shelf)?,
            screen,
        };
        require(id.viewer != id.desktop && id.home != id.shelf)?;
        require(
            v["app_id"] == "org.tandem.LabOwn"
                && v["is_floating"] == true
                && d["app_id"] == "org.tandem.Desktop"
                && d["is_floating"] == false
                && d["workspace_id"] == id.home
                && d["layout"]["window_size"] == json!(screen.size()),
        )?;
        let hidden = v["workspace_id"] == id.shelf;
        require(hidden || v["workspace_id"] == id.home)?;
        let viewer_focus = v["is_focused"].as_bool().ok_or_else(invalid)?;
        let desktop_focus = d["is_focused"].as_bool().ok_or_else(invalid)?;
        require(!(viewer_focus && (hidden || desktop_focus)))?;
        let geom = Rect::read(&v["layout"], screen)?;
        if screen == Screen::CompactMenu {
            require(
                !hidden
                    && geom.fits(screen)
                    && v["layout"]["window_size"] == json!([geom.w, geom.h]),
            )?;
        }
        Ok(Self {
            id,
            hidden,
            geom,
            viewer_focus,
            desktop_focus,
        })
    }
    fn permits(self, dock: bool, op: u8) -> bool {
        if self.id.screen == Screen::CompactMenu {
            return dock && self.desktop_focus && !self.hidden && op == b'F';
        }
        if dock {
            self.desktop_focus && matches!((self.hidden, op), (true, b'R') | (false, b'F'))
        } else {
            self.viewer_focus && !self.hidden && matches!(op, b'M' | b'Z')
        }
    }
}
struct Bound {
    id: Identity,
    h: Handles,
    conn: Ipc,
    menu: MenuRoute,
}
impl Bound {
    // A menu check is a momentary observation, never permission for an action.
    // Keep the full focus reply local and do not read either layout snapshot.
    fn desktop_focused(&mut self) -> Result<bool> {
        self.h.alive()?;
        let response = self.menu.focused(&mut self.conn)?;
        self.h.alive()?;
        let Some(response) = response else {
            return Ok(false);
        };
        let Some(message) = response.as_object().filter(|m| m.len() == 1) else {
            return Ok(false);
        };
        let Some(window) = message.get("FocusedWindow").and_then(Value::as_object) else {
            // niri returns null while locked or whenever there is no focus.
            return Ok(false);
        };
        Ok(
            window.get("id").and_then(Value::as_u64) == Some(self.id.desktop)
                && window.get("pid").and_then(Value::as_i64) == Some(i64::from(self.h.desk))
                && window.get("app_id").and_then(Value::as_str) == Some("org.tandem.Desktop")
                && window.get("workspace_id").and_then(Value::as_u64) == Some(self.id.home)
                && window.get("layout").and_then(|v| v.get("window_size"))
                    == Some(&json!(self.id.screen.size()))
                && window.get("is_focused").and_then(Value::as_bool) == Some(true)
                && window.get("is_floating").and_then(Value::as_bool) == Some(false),
        )
    }
    fn menu_probe(&mut self, dock: bool) -> Result<()> {
        if !dock {
            return Ok(());
        }
        let focused = self.desktop_focused();
        // The dedicated route has already discarded a failed connection.
        // Lost process identity and errors on shared IPC are still fatal.
        send(
            self.h.dock,
            if matches!(&focused, Ok(true)) {
                b'+'
            } else {
                b'!'
            },
        )?;
        focused.map(|_| ())
    }
    fn read(&mut self) -> Result<Snapshot> {
        let s = self.conn.snapshot(&self.h, self.id.screen)?;
        require(s.id == self.id)?;
        Ok(s)
    }
    fn confirm(&mut self, hidden: bool, check: impl Fn(&Snapshot) -> bool) -> Result<Snapshot> {
        let until = Instant::now() + Duration::from_millis(550);
        loop {
            let s = self.read()?;
            if s.hidden == hidden && check(&s) {
                return Ok(s);
            }
            if Instant::now() >= until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(14));
        }
    }
    fn move_to(&mut self, hidden: bool) -> Result<Snapshot> {
        require(self.id.screen == Screen::Normal)?;
        let reference = if hidden { self.id.shelf } else { self.id.home };
        self.conn.action(json!({"MoveWindowToWorkspace":{"window_id":self.id.viewer,"reference":{"Id":reference},"focus":false}}))?;
        self.confirm(hidden, |_| true)
    }
    fn focus(&mut self) -> Result<()> {
        self.conn
            .action(json!({"FocusWindow":{"id":self.id.viewer}}))?;
        // A visible window can still belong to an unfocused task.
        // Re-read the pinned window until the compositor confirms focus.
        self.confirm(false, |s| s.viewer_focus)?;
        Ok(())
    }
    // Fixed edges leave the desktop menu and both Dock slots reachable.
    // Stop a multi-request resize immediately on focus or identity loss.
    fn resize(&mut self, target: Rect) -> Result<()> {
        require(self.id.screen == Screen::Normal && target.fits(self.id.screen))?;
        let id = self.id.viewer;
        for (k, n) in [("SetWindowWidth", target.w), ("SetWindowHeight", target.h)] {
            let s = self.read()?;
            require(!s.hidden && s.viewer_focus)?;
            self.conn
                .action(json!({(k):{"id":id,"change":{"SetFixed":n}}}))?;
            self.confirm(false, |s| {
                let r = s.geom;
                if k == "SetWindowWidth" {
                    r.w == n
                } else {
                    r.h == n
                }
            })?;
        }
        let s = self.read()?;
        require(!s.hidden && s.viewer_focus)?;
        self.conn.action(json!({"MoveFloatingWindow":{"id":id,"x":{"SetFixed":target.i},"y":{"SetFixed":target.j}}}))?;
        self.confirm(false, |s| s.geom == target)?;
        Ok(())
    }
    fn notify(&self, state: u8) -> Result<()> {
        self.h.alive()?;
        send(self.h.dock, state)?;
        send(self.h.bar, state)
    }
    fn run(&mut self) -> Result<()> {
        let zoom = Rect {
            i: 12,
            j: 48,
            w: 1416,
            h: if self.h.theme == 1 { 730 } else { 736 },
        };
        let mut current = self.read()?;
        require(!current.hidden && current.viewer_focus && current.geom.fits(self.id.screen))?;
        let mut original = None;
        let mut state = b'N';
        self.notify(state)?;
        // Repeated Dock queries must not postpone the existing hidden
        // viewer's independent watchdog heartbeat indefinitely.
        const HEARTBEAT: Duration = Duration::from_millis(900);
        let mut heartbeat = Instant::now() + HEARTBEAT;
        let mut watch = [self.h.vp, self.h.dp, self.h.bar, self.h.dock].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        loop {
            let timeout = if current.hidden {
                let remaining = heartbeat.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    require(self.read()?.hidden)?;
                    send(self.h.bar, b'M')?;
                    heartbeat = Instant::now() + HEARTBEAT;
                    continue;
                }
                remaining.as_millis().max(1) as i32
            } else {
                -1
            };
            let n = unsafe { libc::poll(watch.as_mut_ptr(), 4, timeout) };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            if watch[..2].iter().any(|p| p.revents != 0)
                || watch[2..].iter().any(|p| p.revents & !libc::POLLIN != 0)
            {
                return Ok(());
            }
            if n == 0 {
                continue;
            }
            let dock = watch[3].revents != 0;
            let fd = if dock { self.h.dock } else { self.h.bar };
            let op = receive(fd)?;
            if op == b'?' {
                self.menu_probe(dock)?;
                continue;
            }
            let s = self.read()?;
            require(s.hidden == current.hidden)?;
            if !s.hidden && s.geom != current.geom {
                original = None;
                state = b'N';
            }
            if !s.permits(dock, op) {
                send(fd, state)?;
                continue;
            }
            match op {
                b'M' => {
                    self.move_to(true)?;
                }
                b'R' => {
                    let next = self.move_to(false)?;
                    if next.desktop_focus {
                        self.focus()?
                    }
                    self.confirm(false, |s| s.geom == current.geom)?;
                }
                b'F' => self.focus()?,
                b'Z' => {
                    let goal = original.take().unwrap_or_else(|| {
                        original = Some(s.geom);
                        zoom
                    });
                    self.resize(goal)?;
                }
                _ => return Err(invalid()),
            }
            current = self.read()?;
            require(current.hidden == (op == b'M'))?;
            state = if current.hidden {
                b'M'
            } else if original.is_some() {
                b'Z'
            } else {
                b'N'
            };
            self.notify(state)?;
            heartbeat = Instant::now() + HEARTBEAT;
        }
    }
}
fn run() -> Result<()> {
    let h = Handles::open()?;
    let screen = Screen::from_flag(std::env::var_os("TANDEM_COMPACT_MENU").as_deref())?;
    // Descriptor type, socket credentials and distinct numbers verified by Handles.
    let mut conn = Ipc(UnixStream::from(unsafe { OwnedFd::from_raw_fd(h.ipc) }));
    conn.0.set_nonblocking(false)?;
    let menu = MenuRoute::inherited(&h, &conn)?;
    let id = conn.snapshot(&h, screen)?.id;
    Bound { id, h, conn, menu }.run()
}
fn main() {
    if let Err(e) = run() {
        eprintln!("niri frame stopped ({:?})", e.kind());
        std::process::exit(2)
    }
}

#[cfg(test)]
#[path = "../niri_tests.rs"]
mod tests;
