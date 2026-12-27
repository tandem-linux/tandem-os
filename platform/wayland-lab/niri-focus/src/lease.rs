//! Private lab only. niri v26.04 has no per-app EventStream subscription.
//! The launcher is responsible for isolating this compositor and binding
//! both authenticated sockets to it. Events are negative evidence only.
use super::{Binding, LIMIT, Observation, WAIT, Window, request};
use serde::Deserialize;
use serde::de::IgnoredAny;
use std::collections::HashSet;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
enum Ack {
    Ok(Handled),
}

#[derive(Deserialize)]
enum Handled {
    Handled,
}

// Check the v26.04 initial burst, not arbitrary later event data. Never
// print an IPC error, store a window title or return an event to a client.
#[derive(Deserialize)]
enum Initial {
    WorkspacesChanged { workspaces: Vec<Workspace> },
    WindowsChanged { windows: Vec<Window> },
    KeyboardLayoutsChanged(IgnoredAny),
    OverviewOpenedOrClosed { is_open: bool },
    ConfigLoaded { failed: bool },
    CastsChanged { casts: Vec<IgnoredAny> },
}

#[derive(Deserialize)]
struct Workspace {
    id: u64,
    // niri permits null when no outputs are connected. No lease in that case.
    output: String,
    is_active: bool,
    is_focused: bool,
    active_window_id: Option<u64>,
}

// Workspace and window updates need not be atomic. Reject a contradictory
// snapshot even when the focused window alone matches the owner's grant.
fn initial_workspace(workspaces: &[Workspace], grant: Binding) -> bool {
    let mut ids = HashSet::new();
    let mut active_outputs = HashSet::new();
    for ws in workspaces {
        if !ids.insert(ws.id) || ws.output.trim().is_empty() {
            return false;
        }
        if ws.is_active && !active_outputs.insert(ws.output.as_str()) {
            return false;
        }
        if ws.id == grant.workspace {
            if !ws.is_active || !ws.is_focused || ws.active_window_id != Some(grant.window) {
                return false;
            }
        } else if ws.is_focused || ws.active_window_id == Some(grant.window) {
            return false;
        }
    }
    ids.contains(&grant.workspace)
}

struct Snapshot {
    reader: BufReader<UnixStream>,
    until: Instant,
    remaining: usize,
}

impl Snapshot {
    // One deadline and one byte budget across the whole burst. Preserve
    // read-ahead so that an event in the same packet cannot be lost.
    fn next<T: for<'a> Deserialize<'a>>(&mut self) -> Option<T> {
        let mut line = Vec::new();
        loop {
            self.reader
                .get_ref()
                .set_read_timeout(Some(self.until.checked_duration_since(Instant::now())?))
                .ok()?;
            let bytes = self.reader.fill_buf().ok()?;
            if bytes.is_empty() || Instant::now() >= self.until {
                return None;
            }
            let end = bytes.iter().position(|&x| x == b'\n');
            let size = end.map_or(bytes.len(), |n| n + 1);
            self.remaining = self.remaining.checked_sub(size)?;
            line.extend_from_slice(&bytes[..size]);
            self.reader.consume(size);
            if end.is_some() {
                return serde_json::from_slice(&line).ok();
            }
        }
    }
}

/// Exactly two additional, non-authorized test surfaces. The launcher pins
/// their live children too. Never infer this set from untrusted IPC data.
#[derive(Clone, Copy)]
pub struct PrivatePair {
    pub desktop: (i32, u64),
    pub sibling: (i32, u64),
}

#[derive(Clone, Copy)]
enum Session {
    Single,
    Desktop(PrivatePair),
    Tiled { pid: i32, window: u64 },
}

fn initial_target(windows: &[Window], grant: Binding, session: Session) -> Option<&Window> {
    let pair = match session {
        Session::Single => {
            let [only] = windows else {
                return None;
            };
            return only.belongs_to(grant).then_some(only);
        }
        Session::Tiled { pid, window } => {
            if windows.len() != 2 || pid <= 0 || pid == grant.child_pid || window == grant.window {
                return None;
            }
            // The launcher's sibling is a constraint, never a fallback target.
            let target = windows
                .iter()
                .find(|w| w.belongs_to(grant) && !w.is_floating)?;
            return windows
                .iter()
                .any(|w| {
                    w.pid == pid
                        && w.id == window
                        && w.app_id == super::APP_ID
                        && w.workspace_id == grant.workspace
                        && !w.is_focused
                        && !w.is_floating
                })
                .then_some(target);
        }
        Session::Desktop(pair) => pair,
    };
    if windows.len() != 3 {
        return None;
    }
    let target = windows
        .iter()
        .find(|w| w.belongs_to(grant) && w.is_floating)?;
    let (desk, sibling) = (pair.desktop, pair.sibling);
    if desk.0 <= 0
        || sibling.0 <= 0
        || desk.0 == sibling.0
        || desk.1 == sibling.1
        || [desk, sibling]
            .iter()
            .any(|(p, id)| *p == grant.child_pid || *id == grant.window)
    {
        return None;
    }
    for ((pid, id), app, floating) in [
        (desk, "org.tandem.Desktop", false),
        (sibling, super::APP_ID, true),
    ] {
        if !windows.iter().any(|r| {
            r.pid == pid
                && r.id == id
                && r.app_id == app
                && r.workspace_id == grant.workspace
                && !r.is_focused
                && r.is_floating == floating
        }) {
            return None;
        }
    }
    Some(target)
}

fn subscribe(
    mut events: UnixStream,
    grant: Binding,
    session: Session,
) -> Option<(UnixStream, bool)> {
    let until = Instant::now() + WAIT;
    events.set_nonblocking(false).ok()?;
    events.set_write_timeout(Some(WAIT)).ok()?;
    events.write_all(b"\"EventStream\"\n").ok()?;
    let mut snapshot = Snapshot {
        reader: BufReader::new(events),
        until,
        remaining: LIMIT,
    };
    let Ack::Ok(Handled::Handled) = snapshot.next()?;
    let Initial::WorkspacesChanged { workspaces } = snapshot.next()? else {
        return None;
    };
    if !initial_workspace(&workspaces, grant) {
        return None;
    }
    if matches!(session, Session::Tiled { .. })
        && workspaces
            .iter()
            .any(|ws| ws.id != grant.workspace && ws.active_window_id.is_some())
    {
        // Both possible windows must belong to the authorized workspace.
        return None;
    }
    let Initial::WindowsChanged { windows } = snapshot.next()? else {
        return None;
    };
    let window = initial_target(&windows, grant, session)?;
    let mut next = snapshot.next()?;
    if matches!(next, Initial::KeyboardLayoutsChanged(_)) {
        next = snapshot.next()?;
    }
    let Initial::OverviewOpenedOrClosed { is_open: false } = next else {
        return None;
    };
    let Initial::ConfigLoaded { failed: false } = snapshot.next()? else {
        return None;
    };
    let Initial::CastsChanged { casts } = snapshot.next()? else {
        return None;
    };
    if !casts.is_empty() || !snapshot.reader.buffer().is_empty() || Instant::now() >= until {
        return None;
    }
    let stream = snapshot.reader.into_inner();
    stream.set_nonblocking(true).ok()?;
    Some((stream, window.is_floating))
}

struct Active {
    events: UnixStream,
    queries: UnixStream,
    grant: Binding,
    floating: bool,
    deadline: Instant,
}

impl Active {
    fn intact(&mut self, current: &mut impl FnMut() -> Option<Binding>) -> bool {
        current() == Some(self.grant)
            && Instant::now() < self.deadline
            && matches!(self.events.read(&mut [0]), Err(e) if e.kind()==ErrorKind::WouldBlock)
    }
}

/// Only the lab's trusted owner may create a new grant. The callbacks must
/// independently check the local grant revision, focus, session and pidfd.
/// Any event (even a partial line), stream loss, timeout, stale result or
/// changed grant permanently closes both sockets. Silence grants nothing.
pub struct FocusLease(Option<Active>);

impl FocusLease {
    pub fn open(
        events: UnixStream,
        queries: UnixStream,
        current: impl FnMut() -> Option<Binding>,
    ) -> Option<Self> {
        Self::open_inner(events, queries, Session::Single, current)
    }

    /// Only for a dedicated session consisting of the launcher-owned desktop
    /// and both registered previews. Only the focused preview can be read.
    pub fn open_private_pair(
        events: UnixStream,
        queries: UnixStream,
        peers: PrivatePair,
        current: impl FnMut() -> Option<Binding>,
    ) -> Option<Self> {
        Self::open_inner(events, queries, Session::Desktop(peers), current)
    }

    /// Exactly two independently pinned, same-app tiled previews. The
    /// launcher must check both pidfds on every call to `current`.
    pub fn open_private_tiled(
        events: UnixStream,
        queries: UnixStream,
        (pid, window): (i32, u64),
        current: impl FnMut() -> Option<Binding>,
    ) -> Option<Self> {
        Self::open_inner(events, queries, Session::Tiled { pid, window }, current)
    }

    fn open_inner(
        events: UnixStream,
        queries: UnixStream,
        session: Session,
        mut current: impl FnMut() -> Option<Binding>,
    ) -> Option<Self> {
        let grant = current().filter(|g| g.child_pid > 0 && g.grant_revision > 0)?;
        let deadline = Instant::now() + TTL;
        let (events, floating) = subscribe(events, grant, session)?;
        let mut state = Active {
            events,
            queries,
            grant,
            floating,
            deadline,
        };
        state.intact(&mut current).then_some(Self(Some(state)))
    }

    pub fn revoke(&mut self) {
        self.0 = None;
    }

    pub fn read(&mut self, mut current: impl FnMut() -> Option<Binding>) -> Observation {
        // Take first, put back only after every check has succeeded.
        let Some(mut state) = self.0.take() else {
            return Observation::Unavailable;
        };
        if !state.intact(&mut current) {
            return Observation::Unavailable;
        }
        let Some(row) = request(&mut state.queries) else {
            return Observation::Unavailable;
        };
        if !row.belongs_to(state.grant)
            || row.is_floating != state.floating
            || !state.intact(&mut current)
        {
            return Observation::Unavailable;
        }
        self.0 = Some(state);
        if row.is_floating {
            Observation::FocusedFloating
        } else {
            Observation::FocusedTiled
        }
    }
}

#[cfg(test)]
mod tests;
