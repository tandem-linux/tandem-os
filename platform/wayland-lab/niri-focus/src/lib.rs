//! Minimal niri v26.04 IPC adapter. The trusted lab owns both the preconnected
//! compositor stream and the window binding. There is no command-line or MCP
//! entry, no socket path input and no general-purpose compositor request.

mod lease;
pub use lease::{FocusLease, PrivatePair};

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const LIMIT: usize = 16 * 1024;
const WAIT: Duration = Duration::from_millis(500);
const APP_ID: &str = "org.tandem.LabOwn";

/// The host must bind these values to its own living child, a known toplevel
/// and an unlocked, locally approved session. A PID alone is never a grant.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub child_pid: i32,
    pub window: u64,
    pub workspace: u64,
    pub grant_revision: u64,
}

/// Entire public projection. Even errors must not carry text from the peer.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Observation {
    FocusedFloating,
    FocusedTiled,
    Unavailable,
}

#[derive(Deserialize)]
enum Reply {
    Ok(Response),
}

#[derive(Deserialize)]
enum Response {
    FocusedWindow(Window),
}

// Serde skips the title, layout, recent focus timestamps and future fields.
#[derive(Deserialize)]
struct Window {
    id: u64,
    app_id: String,
    pid: i32,
    workspace_id: u64,
    is_focused: bool,
    is_floating: bool,
}

impl Window {
    fn belongs_to(&self, grant: Binding) -> bool {
        self.app_id == APP_ID
            && self.pid == grant.child_pid
            && self.id == grant.window
            && self.workspace_id == grant.workspace
            && self.is_focused
    }
}

fn request(peer: &mut UnixStream) -> Option<Window> {
    let deadline = Instant::now() + WAIT;
    // An IPC stream handed off by a timeout-based launcher may carry
    // O_NONBLOCK. This connection is dedicated to one bounded exchange.
    peer.set_nonblocking(false).ok()?;
    peer.set_write_timeout(Some(WAIT)).ok()?;
    peer.write_all(b"\"FocusedWindow\"\n").ok()?;
    let mut line = Vec::with_capacity(512);
    let mut block = [0; 1024];
    while line.len() < LIMIT {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        peer.set_read_timeout(Some(remaining)).ok()?;
        let len = peer.read(&mut block).ok()?;
        if len == 0 || line.len() + len > LIMIT {
            return None;
        }
        line.extend_from_slice(&block[..len]);
        if let Some(end) = block[..len].iter().position(|&b| b == b'\n') {
            if end + 1 != len || Instant::now() >= deadline {
                return None;
            }
            let Reply::Ok(Response::FocusedWindow(window)) = serde_json::from_slice(&line).ok()?;
            return Some(window);
        }
    }
    None
}

/// Ask once for only the focused window. The host returns None when it cannot
/// re-establish ownership, permission, lock status or the active session.
pub fn observe(mut peer: UnixStream, mut current: impl FnMut() -> Option<Binding>) -> Observation {
    let Some(grant) = current().filter(|g| g.child_pid > 0) else {
        return Observation::Unavailable;
    };
    let Some(window) = request(&mut peer) else {
        return Observation::Unavailable;
    };
    if !window.belongs_to(grant) || current() != Some(grant) {
        return Observation::Unavailable;
    }
    if window.is_floating {
        Observation::FocusedFloating
    } else {
        Observation::FocusedTiled
    }
}

#[cfg(test)]
mod tests;
