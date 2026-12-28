//! Private Linux UDS manager for one tandem-tasks process. No connection to
//! the desktop's MCP/window session, no reusable credentials and no DBus.
use crate::catalog::Mode;
use aci_sdk::{Client, file_sha256, uds};
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tempfile::TempDir;

pub struct Session {
    pub mode: Mode,
    manager: Child,
    _runtime: TempDir,
}

impl Session {
    /// Called synchronously by main, before starting any runtime or reader.
    pub fn start(mode: Mode) -> Result<Self> {
        let exe = env::current_exe()?;
        let verified = file_sha256(&mut fs::File::open("/proc/self/exe")?)?;
        let base = uds::runtime_dir()?;
        let runtime = tempfile::Builder::new()
            .prefix("td-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(base.parent().context("missing runtime directory")?)?;
        let root = runtime.path();
        let config = root.join("aci");
        fs::create_dir(&config)?;
        fs::set_permissions(&config, fs::Permissions::from_mode(0o700))?;
        let path = serde_json::to_string(exe.to_str().context("invalid executable path")?)?;
        let rule = format!("executable={path}\nsha256=\"{verified}\"\n");
        let mut policy =
            format!("[[clients]]\nname=\"tasks\"\naccess=[\"read\",\"write\"]\n{rule}");
        for app in mode.apps() {
            policy.push_str(&format!("[[providers]]\nid=\"{app}\"\n{rule}"));
        }
        fs::write(config.join("config.toml"), policy)?;

        let mut cmd = Command::new(exe.with_file_name("aci-manager"));
        cmd.arg("--uds-only")
            .env_clear()
            .env("XDG_RUNTIME_DIR", root)
            .env("XDG_CONFIG_HOME", root)
            .env("XDG_STATE_HOME", root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let parent = std::process::id();
        // SAFETY: only the initial thread exists while setting the SDK's UDS
        // location. The child hook uses only Linux syscalls, before exec.
        unsafe {
            env::set_var("XDG_RUNTIME_DIR", root);
            cmd.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getppid() as u32 != parent {
                    return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
                }
                Ok(())
            });
        }
        Ok(Self {
            mode,
            manager: cmd.spawn()?,
            _runtime: runtime,
        })
    }

    pub async fn connect(&mut self) -> Result<Client> {
        loop {
            ensure!(self.manager.try_wait()?.is_none(), "manager stopped");
            if let Ok(client) = Client::connect_uds().await {
                return Ok(client);
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }

    pub fn seal(&self) -> Result<()> {
        // Already connected providers and the client keep their streams.
        // A dropped connection must never reconnect to another session.
        fs::remove_file(uds::socket_path()?)?;
        Ok(())
    }

    pub fn alive(&mut self) -> Result<bool> {
        Ok(self.manager.try_wait()?.is_none())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.manager.kill();
        let _ = self.manager.wait();
    }
}
