//! ACI over a single full-duplex Unix stream. Either peer may initiate RPCs.
mod peer;
mod wire;
use anyhow::{Context, Result, ensure};
pub use peer::{Peer, Request, attach};
use std::{
    env, fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::PathBuf,
};
use tokio::{net::UnixStream, sync::mpsc};
pub use wire::*;

pub fn uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Never fall back to a predictable shared location such as /tmp.
pub fn runtime_dir() -> Result<PathBuf> {
    let dir = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is unset")?);
    let meta = fs::symlink_metadata(&dir)?;
    ensure!(
        dir.is_absolute() && meta.is_dir() && meta.uid() == uid() && meta.mode() & 0o022 == 0,
        "Insecure XDG_RUNTIME_DIR"
    );
    Ok(dir.join("aci"))
}

pub fn socket_path() -> Result<PathBuf> {
    let dir = runtime_dir()?;
    let meta = fs::symlink_metadata(&dir)?;
    ensure!(
        meta.is_dir() && meta.uid() == uid() && meta.mode() & 0o777 == 0o700,
        "Expected a private ACI runtime directory (0700)"
    );
    Ok(dir.join("manager.sock"))
}

pub async fn connect() -> Result<(Peer, mpsc::Receiver<Request>)> {
    let path = socket_path()?;
    let meta = fs::symlink_metadata(&path)?;
    ensure!(
        meta.file_type().is_socket() && meta.uid() == uid() && meta.mode() & 0o777 == 0o600,
        "Expected a private ACI manager socket (0600)"
    );
    let stream = UnixStream::connect(path).await?;
    ensure!(stream.peer_cred()?.uid() == uid(), "Unexpected manager UID");
    Ok(attach(stream))
}
