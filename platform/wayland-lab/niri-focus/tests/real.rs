//! Read-only checks for the trusted private Linux lab launcher. The launcher
//! owns selection, child creation and approval. Never open a compositor by
//! name or reconnect. No daemon, CLI or reusable grant is installed.
#![cfg(target_os = "linux")]

use std::ffi::{c_int, c_short, c_uint, c_ulong, c_void};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};
use std::{env, fs};
use tandem_niri_focus_lab::{Binding, FocusLease, Observation, PrivatePair, observe};

// Linux ABI for the Debian amd64/arm64 lab. Keep this test independent of
// external commands and avoid adding dependencies to the adapter.
const SOL_SOCKET: c_int = 1;
const SO_TYPE: c_int = 3;
const SO_PEERCRED: c_int = 17;
const SO_DOMAIN: c_int = 39;
const AF_UNIX: c_uint = 1;
const SOCK_STREAM: c_uint = 1;
const POLLIN: c_short = 1;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

unsafe extern "C" {
    fn dup(fd: c_int) -> c_int;
    fn geteuid() -> c_uint;
    fn getsockopt(
        fd: c_int,
        level: c_int,
        option: c_int,
        value: *mut c_void,
        len: *mut c_uint,
    ) -> c_int;
    fn poll(fds: *mut PollFd, count: c_ulong, timeout: c_int) -> c_int;
}

fn number<T: std::str::FromStr>(name: &str) -> Option<T> {
    let text = env::var(name).ok()?;
    text.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    text.parse().ok()
}

fn duplicate(fd: RawFd) -> Option<OwnedFd> {
    // SAFETY: dup validates the descriptor and returns a fresh owned copy
    // on success. Never take ownership of an arbitrary test-harness FD.
    let copy = unsafe { dup(fd) };
    (copy >= 0).then(|| unsafe { OwnedFd::from_raw_fd(copy) })
}

fn socket_words<const N: usize>(fd: &OwnedFd, option: c_int) -> Option<[c_uint; N]> {
    let mut words = [0; N];
    let size = size_of_val(&words) as c_uint;
    let mut len = size;
    // SAFETY: both pointers refer to writable storage of the supplied size.
    let rc = unsafe {
        getsockopt(
            fd.as_raw_fd(),
            SOL_SOCKET,
            option,
            words.as_mut_ptr().cast(),
            &mut len,
        )
    };
    (rc == 0 && len == size).then_some(words)
}

fn live_child(pidfd: &OwnedFd, expected: i32) -> bool {
    let fd = pidfd.as_raw_fd();
    // The kernel reports the pidfd target in this PID namespace. Ordinary
    // files and sockets have no Pid field. A reaped child reports -1.
    let Some(pid) = fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))
        .ok()
        .and_then(|info| {
            info.lines()
                .find_map(|s| s.strip_prefix("Pid:")?.trim().parse::<i32>().ok())
        })
    else {
        return false;
    };
    if pid != expected {
        return false;
    }
    let mut event = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    // SAFETY: one writable pollfd. Exited but unreaped children are already
    // readable. Any readiness, error or interruption invalidates the grant.
    unsafe { poll(&mut event, 1, 0) == 0 }
}

fn peer(stream: &OwnedFd, pid: i32) -> Option<()> {
    if socket_words::<1>(stream, SO_DOMAIN)? != [AF_UNIX]
        || socket_words::<1>(stream, SO_TYPE)? != [SOCK_STREAM]
    {
        return None;
    }
    let [other, uid, _] = socket_words::<3>(stream, SO_PEERCRED)?;
    // SAFETY: geteuid has no arguments or preconditions.
    (other == pid as u32 && uid == unsafe { geteuid() }).then_some(())
}

fn idle(fd: RawFd) -> bool {
    let mut item = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    // SAFETY: writable storage for one descriptor for the duration of poll.
    unsafe { poll(&mut item, 1, 0) == 0 }
}

#[derive(Debug, PartialEq, Eq)]
enum Fixture {
    Single,
    Desktop,
    Tiled,
}

// Never interpret a partial or mixed peer binding as a single-window grant.
fn fixture(has: impl Fn(&str) -> bool) -> Option<Fixture> {
    let desktop = [
        "PAIR_DESK_FD",
        "PAIR_DESK_PID",
        "PAIR_DESK_ID",
        "PAIR_SIBLING_FD",
        "PAIR_SIBLING_PID",
        "PAIR_SIBLING_ID",
    ];
    let tiled = ["TILED_SIBLING_FD", "TILED_SIBLING_PID", "TILED_SIBLING_ID"];
    let count = |keys: &[&str]| keys.iter().filter(|k| has(k)).count();
    match (count(&desktop), count(&tiled)) {
        (0, 0) => Some(Fixture::Single),
        (6, 0) if has("NIRI_EVENTS_FD") => Some(Fixture::Desktop),
        (0, 3) if has("NIRI_EVENTS_FD") => Some(Fixture::Tiled),
        _ => None,
    }
}

#[test]
fn peer_bindings_are_complete_exclusive_and_continuous() {
    let fields = [
        "TILED_SIBLING_FD",
        "TILED_SIBLING_ID",
        "TILED_SIBLING_PID",
        "PAIR_DESK_FD",
        "PAIR_DESK_ID",
        "PAIR_DESK_PID",
        "PAIR_SIBLING_FD",
        "PAIR_SIBLING_ID",
        "PAIR_SIBLING_PID",
    ];
    for events in [false, true] {
        for mask in 0..(1 << fields.len()) {
            let mode = fixture(|key| {
                if key == "NIRI_EVENTS_FD" {
                    return events;
                }
                let i = fields.iter().position(|name| *name == key).unwrap();
                mask & (1 << i) != 0
            });
            assert_eq!(
                mode,
                match (events, mask) {
                    (_, 0) => Some(Fixture::Single),
                    (true, 0b111) => Some(Fixture::Tiled),
                    (true, 0b111111000) => Some(Fixture::Desktop),
                    _ => None,
                }
            );
        }
    }
}

// Only this test process receives the private descriptors. The owner
// notifier and the launcher's independent cancel channel must remain quiet.
// No command from stdin can grant access or select a target.
fn continuous(
    stream: OwnedFd,
    pidfd: OwnedFd,
    binding: Binding,
    niri: i32,
    mode: Fixture,
) -> Option<Observation> {
    let events_fd = number::<RawFd>("NIRI_EVENTS_FD")?;
    let qt = number::<RawFd>("OWN_SIGNAL_FD")?;
    let auth = number::<RawFd>("LAB_CANCEL_FD")?;
    let launcher = number::<i32>("LAB_PID")?;
    let fds = [
        events_fd,
        qt,
        auth,
        number("NIRI_FD")?,
        number("OWN_PIDFD")?,
    ];
    if launcher <= 0
        || fds
            .iter()
            .enumerate()
            .any(|(i, fd)| *fd < 3 || fds[..i].contains(fd))
    {
        return None;
    }
    let events = duplicate(events_fd)?;
    peer(&events, niri)?;
    // Both ends of each socketpair were created by the trusted launcher
    // before passing the writer to Qt. SO_PEERCRED reflects that creator.
    peer(&duplicate(qt)?, launcher)?;
    peer(&duplicate(auth)?, launcher)?;
    let mut extra = Vec::new();
    let mut pin = |prefix: &str| {
        let fd: RawFd = number(&format!("{prefix}_FD"))?;
        let pid: i32 = number(&format!("{prefix}_PID"))?;
        let id: u64 = number(&format!("{prefix}_ID"))?;
        if fd < 3
            || fds.contains(&fd)
            || pid <= 0
            || [launcher, niri, binding.child_pid].contains(&pid)
            || id == binding.window
            || extra.iter().any(|(f, p, _)| *f == fd || *p == pid)
        {
            return None;
        }
        extra.push((fd, pid, duplicate(fd)?));
        Some((pid, id))
    };
    let (peers, tiled) = match mode {
        Fixture::Single => (None, None),
        Fixture::Desktop => (
            Some(PrivatePair {
                desktop: pin("PAIR_DESK")?,
                sibling: pin("PAIR_SIBLING")?,
            }),
            None,
        ),
        Fixture::Tiled => (None, Some(pin("TILED_SIBLING")?)),
    };
    let current = || {
        if !extra.iter().all(|(_, pid, fd)| live_child(fd, *pid)) {
            return None;
        }
        (live_child(&pidfd, binding.child_pid) && idle(qt) && idle(auth)).then_some(binding)
    };
    let until = Instant::now() + Duration::from_secs(30);
    let events = UnixStream::from(events);
    let stream = UnixStream::from(stream);
    let mut grant = if let Some(pair) = peers {
        FocusLease::open_private_pair(events, stream, pair, current)?
    } else if let Some(sibling) = tiled {
        FocusLease::open_private_tiled(events, stream, sibling, current)?
    } else {
        FocusLease::open(events, stream, current)?
    };
    // Wake immediately on either preview's exit even if the compositor has
    // not yet sent a WindowClosed event and no read has been requested.
    let mut fds: Vec<_> = [
        0,
        qt,
        auth,
        events_fd,
        pidfd.as_raw_fd(),
        number("NIRI_FD")?,
    ]
    .into_iter()
    .chain(extra.iter().map(|(_, _, fd)| fd.as_raw_fd()))
    .map(|fd| PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    })
    .collect();
    loop {
        let observation = grant.read(current);
        if observation == Observation::Unavailable {
            return None;
        }
        emit(observation);
        let wait = until.saturating_duration_since(Instant::now()).as_millis() as i32;
        // SAFETY: fds contains exactly the number of PollFd entries supplied.
        let ready = unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, wait) };
        if ready != 1 || fds[0].revents != POLLIN || Instant::now() >= until {
            return None;
        }
        let mut b = [0];
        if std::io::stdin().read(&mut b).ok()? != 1 || b[0] != b'?' {
            return None;
        }
    }
}

fn run() -> Option<Observation> {
    if env::var("TANDEM_PRIVATE_LAB").ok()?.as_str() != "1" {
        return None;
    }
    let stream_fd: RawFd = number("NIRI_FD")?;
    let child_fd: RawFd = number("OWN_PIDFD")?;
    let niri: i32 = number("NIRI_PID")?;
    let binding = Binding {
        child_pid: number("OWN_PID")?,
        window: number("OWN_WINDOW")?,
        workspace: number("OWN_WORKSPACE")?,
        grant_revision: 1,
    };
    if stream_fd < 3
        || child_fd < 3
        || stream_fd == child_fd
        || niri <= 0
        || binding.child_pid <= 0
        || binding.child_pid == niri
    {
        return None;
    }
    let stream = duplicate(stream_fd)?;
    let pidfd = duplicate(child_fd)?;
    peer(&stream, niri)?;
    let mode = fixture(|key| env::var_os(key).is_some())?;
    if env::var_os("NIRI_EVENTS_FD").is_some() {
        return continuous(stream, pidfd, binding, niri, mode);
    }
    Some(observe(UnixStream::from(stream), || {
        live_child(&pidfd, binding.child_pid).then_some(binding)
    }))
}

fn emit(result: Observation) {
    let label = match result {
        Observation::FocusedTiled => "focused_tiled",
        Observation::FocusedFloating => "focused_floating",
        Observation::Unavailable => "unavailable",
    };
    println!("\nLAB_OBSERVATION={label}");
    std::io::stdout().flush().unwrap();
}

#[test]
#[ignore = "requires a private preconnected niri IPC stream and approved child pidfd"]
fn private_focus() {
    emit(run().unwrap_or(Observation::Unavailable));
}
