//! A private desktop task endpoint. An inherited socket pair, two live
//! children and an existing compositor connection, never a named listener.
use super::{Result, invalid, require};
use std::{env, fs, os::fd::RawFd};

pub(super) struct Handles {
    pub ipc: RawFd,
    pub bar: RawFd,
    pub dock: RawFd,
    pub vp: RawFd,
    pub dp: RawFd,
    pub viewer: i32,
    pub desk: i32,
    pub theme: i32,
}
impl Handles {
    pub fn alive(&self) -> Result<()> {
        pinned(self.vp, self.viewer)?;
        pinned(self.dp, self.desk)
    }
    pub fn open() -> Result<Self> {
        require(
            env::var("TANDEM_PRIVATE_LAB").as_deref() == Ok("1") && unsafe { libc::geteuid() } != 0,
        )?;
        let nums = env::args()
            .skip(1)
            .map(|v| v.parse::<i32>())
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| invalid())?;
        let [ipc, bar, dock, vp, dp, compositor, viewer, desk, theme] = nums[..] else {
            return Err(invalid());
        };
        let fds = [ipc, bar, dock, vp, dp];
        require(
            matches!(theme, 0 | 1) && compositor > 0 && viewer > 0 && desk > 0 && viewer != desk,
        )?;
        for (i, &n) in fds.iter().enumerate() {
            require(n >= 3 && !fds[..i].contains(&n))?;
        }
        require(peer_pid(ipc, libc::SOCK_STREAM)? == compositor)?;
        let parent = unsafe { libc::getppid() };
        require(parent > 0)?;
        for f in [bar, dock] {
            require(peer_pid(f, libc::SOCK_SEQPACKET)? == parent)?;
        }

        let handles = Self {
            ipc,
            bar,
            dock,
            vp,
            dp,
            viewer,
            desk,
            theme,
        };
        handles.alive()?;
        Ok(handles)
    }
}
pub(super) fn peer_pid(fd: RawFd, kind: i32) -> Result<i32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut ty = 0i32;
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    let mut len = size_of_val(&addr) as libc::socklen_t;
    // The launcher creates anonymous packet pairs before spawning either
    // child. Only the IPC stream is a connected filesystem socket.
    unsafe {
        require(
            libc::getpeername(fd, (&raw mut addr).cast(), &mut len) == 0
                && addr.sun_family == libc::AF_UNIX as libc::sa_family_t,
        )?;
        if kind == libc::SOCK_SEQPACKET {
            require(len as usize == std::mem::offset_of!(libc::sockaddr_un, sun_path))?;
        }
        len = size_of_val(&ty) as _;
        require(
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_TYPE,
                (&raw mut ty).cast(),
                &mut len,
            ) == 0
                && ty == kind,
        )?;
        len = size_of_val(&cred) as _;
        require(
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &mut len,
            ) == 0
                && cred.pid > 0
                && cred.uid == libc::geteuid(),
        )?;
    }
    Ok(cred.pid)
}
fn pinned(fd: RawFd, pid: i32) -> Result<()> {
    // A zombie may retain a matching fdinfo PID until reaped.
    let mut status = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    require(unsafe { libc::poll(&mut status, 1, 0) } == 0)?;
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{fd}"))?;
    require(info.lines().any(|s| {
        s.strip_prefix("Pid:")
            .is_some_and(|v| v.trim().parse() == Ok(pid))
    }))
}
pub(super) fn send(fd: RawFd, state: u8) -> Result<()> {
    require(
        unsafe {
            libc::send(
                fd,
                (&raw const state).cast(),
                1,
                libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
            )
        } == 1,
    )
}
pub(super) fn receive(fd: RawFd) -> Result<u8> {
    let mut b = 0u8;
    require(
        unsafe {
            libc::recv(
                fd,
                (&raw mut b).cast(),
                1,
                libc::MSG_DONTWAIT | libc::MSG_TRUNC,
            )
        } == 1,
    )?;
    Ok(b)
}
