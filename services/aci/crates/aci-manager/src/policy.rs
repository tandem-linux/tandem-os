use aci_protocol::Manifest;
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zbus::{Connection, fdo};

pub fn config() -> Result<PathBuf> {
    let path = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"))
        .join("aci");
    ensure!(path.is_absolute(), "InvalidConfigPath");
    fs::create_dir_all(&path)?;
    Ok(path)
}
pub fn read<T: DeserializeOwned + Default>(name: &str) -> Result<T> {
    match fs::read(config()?.join(name)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}
pub fn write_private<T: Serialize>(name: &str, value: &T) -> Result<()> {
    let base = config()?;
    let mut file = NamedTempFile::new_in(&base)?;
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))?;
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(base.join(name))?;
    Ok(())
}
/// Cheap change detector only. Never substitute it for hashing an executable
/// before launching it. An updated program has to register its new contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp(u64, u64, i64, i64, u64);
impl Stamp {
    pub fn from(meta: fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self(
            meta.dev(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec(),
            meta.len(),
        )
    }
}

pub async fn executable(conn: &Connection, sender: &str) -> Result<(PathBuf, fs::File, Stamp)> {
    let pid = fdo::DBusProxy::new(conn)
        .await?
        .get_connection_unix_process_id(sender.try_into()?)
        .await?;
    process_executable(pid)
}

pub fn process_executable(pid: u32) -> Result<(PathBuf, fs::File, Stamp)> {
    let proc_exe = format!("/proc/{pid}/exe");
    let file = fs::File::open(&proc_exe)?;
    let path = fs::read_link(&proc_exe)?;
    let stamp = Stamp::from(file.metadata()?);
    ensure!(
        path.is_absolute() && Stamp::from(fs::metadata(&path)?) == stamp,
        "UnknownExecutable"
    );
    Ok((path, file, stamp))
}
pub async fn fingerprint(manifest: Manifest, exe: PathBuf, file: fs::File) -> Result<String> {
    tokio::task::spawn_blocking(move || manifest.fingerprint_file(&exe, file)).await?
}

pub fn path_text(path: &Path) -> Result<String> {
    Ok(path.to_str().context("InvalidPath")?.to_owned())
}
