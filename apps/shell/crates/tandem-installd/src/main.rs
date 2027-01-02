#![forbid(unsafe_code)]
//! TandemOS installation backend daemon (`tandem-installd`).
//!
//! Speaks newline-delimited JSON (`InstallRequest` -> `InstallEvent`) over a Unix
//! Domain Socket so the GPUI installer frontend always runs unprivileged on Wayland.
//!
//! Safety modes:
//! - `--mock` (default when neither `--live` nor `--allow-loop-only` is passed):
//!   pure in-memory simulation, safe for any unprivileged desktop user.
//! - `--allow-loop-only`: allows writing ONLY to `/dev/loop*` file-backed test images.
//! - `--live`: production Live ISO mode; still hard-locks the Live boot medium and
//!   any disk backing `/`, `/home`, `/boot`, `/usr`, `/var`.

use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tandem_core::installer::{
    DEFAULT_INSTALLD_SOCKET, FirmwareMode, InstallEvent, InstallRequest, InstallStage, SafetyMode,
    execute_install, mock_disks, probe_disks, simulate_mock_install,
};

const MAX_REQUEST_BYTES: u64 = 65_536;

struct BusyGuard<'a>(&'a AtomicBool);

impl<'a> BusyGuard<'a> {
    fn try_acquire(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct DaemonOptions {
    socket_path: PathBuf,
    safety_mode: SafetyMode,
    base_squashfs: Option<PathBuf>,
    target_dir: PathBuf,
    once: bool,
}

impl DaemonOptions {
    fn parse_from<I, S>(iter: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut socket_path = PathBuf::from(
            env::var("TANDEM_INSTALLD_SOCKET").unwrap_or_else(|_| DEFAULT_INSTALLD_SOCKET.into()),
        );
        let mut safety_mode = SafetyMode::Mock;
        let mut base_squashfs = None;
        let mut target_dir = PathBuf::from("/target");
        let mut once = false;

        let mut args = iter.into_iter().map(Into::into);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--socket" => {
                    let v = args.next().ok_or("--socket 需要路径参数")?;
                    socket_path = PathBuf::from(v);
                }
                "--mock" => safety_mode = SafetyMode::Mock,
                "--allow-loop-only" => safety_mode = SafetyMode::LoopOnly,
                "--live" => safety_mode = SafetyMode::LiveInstall,
                "--base-squashfs" => {
                    let v = args.next().ok_or("--base-squashfs 需要路径参数")?;
                    base_squashfs = Some(PathBuf::from(v));
                }
                "--target-dir" => {
                    let v = args.next().ok_or("--target-dir 需要路径参数")?;
                    target_dir = PathBuf::from(v);
                }
                "--once" => once = true,
                "-h" | "--help" => {
                    println!(
                        "Usage: tandem-installd [--mock|--allow-loop-only|--live] [--socket PATH] [--base-squashfs PATH] [--target-dir PATH]"
                    );
                    std::process::exit(0);
                }
                other => return Err(format!("未知参数: {other}")),
            }
        }

        Ok(Self {
            socket_path,
            safety_mode,
            base_squashfs,
            target_dir,
            once,
        })
    }

    fn parse() -> Result<Self, String> {
        Self::parse_from(env::args().skip(1))
    }
}

fn send_event(stream: &mut UnixStream, ev: &InstallEvent) -> bool {
    if let Ok(json) = serde_json::to_string(ev) {
        writeln!(stream, "{json}").is_ok() && stream.flush().is_ok()
    } else {
        false
    }
}

fn handle_client(
    mut stream: UnixStream,
    opts: &DaemonOptions,
    installing: &AtomicBool,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(cloned.take(MAX_REQUEST_BYTES + 1));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }
    if line.len() as u64 > MAX_REQUEST_BYTES {
        send_event(
            &mut stream,
            &InstallEvent::Failed {
                stage: InstallStage::Partition,
                error: "请求负载超出最大长度限制".into(),
            },
        );
        return;
    }

    let req: InstallRequest = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(e) => {
            send_event(
                &mut stream,
                &InstallEvent::Failed {
                    stage: InstallStage::Partition,
                    error: format!("无效请求 JSON: {e}"),
                },
            );
            return;
        }
    };

    match req {
        InstallRequest::ProbeDisks => match probe_disks(opts.safety_mode) {
            Ok(disks) => {
                send_event(
                    &mut stream,
                    &InstallEvent::DiskInventory {
                        firmware: FirmwareMode::detect(),
                        disks,
                    },
                );
            }
            Err(err) => {
                send_event(
                    &mut stream,
                    &InstallEvent::Failed {
                        stage: InstallStage::Partition,
                        error: err,
                    },
                );
            }
        },
        InstallRequest::StartInstall {
            config,
            simulate_failure,
        } => {
            let Some(_busy_guard) = BusyGuard::try_acquire(installing) else {
                send_event(
                    &mut stream,
                    &InstallEvent::Failed {
                        stage: InstallStage::Partition,
                        error: "已有正在执行的安装任务".into(),
                    },
                );
                return;
            };

            if opts.safety_mode == SafetyMode::Mock {
                if let Err(err) = config.validate(&mock_disks()) {
                    send_event(
                        &mut stream,
                        &InstallEvent::Failed {
                            stage: InstallStage::Partition,
                            error: err,
                        },
                    );
                    return;
                }
                simulate_mock_install(
                    &config,
                    simulate_failure,
                    Duration::from_millis(180),
                    &mut |ev| {
                        send_event(&mut stream, &ev);
                    },
                );
            } else {
                let _ = execute_install(
                    &config,
                    opts.safety_mode,
                    opts.base_squashfs.as_deref(),
                    &opts.target_dir,
                    &mut |ev| {
                        send_event(&mut stream, &ev);
                    },
                );
            }
        }
    }
}

fn prepare_socket(path: &Path) -> Result<UnixListener, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("无法创建套接字目录 {}: {e}", parent.display()))?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    let listener = UnixListener::bind(path)
        .map_err(|e| format!("无法绑定套接字 {}: {e}", path.display()))?;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o660));
    Ok(listener)
}

fn main() {
    let opts = match DaemonOptions::parse() {
        Ok(o) => Arc::new(o),
        Err(e) => {
            eprintln!("tandem-installd: {e}");
            std::process::exit(2);
        }
    };

    let listener = match prepare_socket(&opts.socket_path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("tandem-installd: {e}");
            std::process::exit(1);
        }
    };

    eprintln!(
        "tandem-installd: listening on {} (mode={:?})",
        opts.socket_path.display(),
        opts.safety_mode
    );

    let installing = Arc::new(AtomicBool::new(false));
    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let opts_c = Arc::clone(&opts);
                let busy_c = Arc::clone(&installing);
                if opts.once {
                    handle_client(stream, &opts_c, &busy_c);
                    break;
                }
                thread::spawn(move || handle_client(stream, &opts_c, &busy_c));
            }
                Err(e) => {
                eprintln!("tandem-installd: accept error: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_core::installer::{InstallConfig, InstallerClient};

    fn spawn_test_daemon(opts: Arc<DaemonOptions>, max_conns: usize) -> thread::JoinHandle<()> {
        let listener = prepare_socket(&opts.socket_path).unwrap();
        let installing = Arc::new(AtomicBool::new(false));
        thread::spawn(move || {
            let mut workers = Vec::new();
            for stream in listener.incoming().take(max_conns) {
                let s = stream.unwrap();
                let o = Arc::clone(&opts);
                let b = Arc::clone(&installing);
                workers.push(thread::spawn(move || handle_client(s, &o, &b)));
            }
            for w in workers {
                w.join().unwrap();
            }
        })
    }

    #[test]
    fn cli_options_default_to_safe_mock_and_validate_flags() {
        let def = DaemonOptions::parse_from(Vec::<&str>::new()).unwrap();
        assert_eq!(def.safety_mode, SafetyMode::Mock);
        assert_eq!(def.target_dir, PathBuf::from("/target"));
        assert!(!def.once);

        let custom = DaemonOptions::parse_from([
            "--allow-loop-only",
            "--socket",
            "/tmp/test.sock",
            "--base-squashfs",
            "/tmp/01-base.squashfs",
            "--target-dir",
            "/tmp/mnt",
            "--once",
        ])
        .unwrap();
        assert_eq!(custom.safety_mode, SafetyMode::LoopOnly);
        assert_eq!(custom.socket_path, PathBuf::from("/tmp/test.sock"));
        assert_eq!(
            custom.base_squashfs,
            Some(PathBuf::from("/tmp/01-base.squashfs"))
        );
        assert_eq!(custom.target_dir, PathBuf::from("/tmp/mnt"));
        assert!(custom.once);

        assert!(DaemonOptions::parse_from(["--socket"]).is_err());
        assert!(DaemonOptions::parse_from(["--base-squashfs"]).is_err());
        assert!(DaemonOptions::parse_from(["--target-dir"]).is_err());
        assert!(DaemonOptions::parse_from(["--bogus"]).is_err());
    }

    #[test]
    fn socket_permissions_are_0660_and_malformed_or_oversized_requests_fail_gracefully() {
        let tmp = tempfile::tempdir().unwrap();
        let sock = tmp.path().join("installd.sock");
        let opts = Arc::new(DaemonOptions {
            socket_path: sock.clone(),
            safety_mode: SafetyMode::Mock,
            base_squashfs: None,
            target_dir: tmp.path().join("target"),
            once: false,
        });
        let server = spawn_test_daemon(opts, 3);

        let mode = fs::metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o660);

        // 1. Malformed JSON
        {
            let mut s = UnixStream::connect(&sock).unwrap();
            writeln!(s, "{{not_json").unwrap();
            let mut resp = String::new();
            BufReader::new(s).read_line(&mut resp).unwrap();
            let ev: InstallEvent = serde_json::from_str(resp.trim()).unwrap();
            assert!(matches!(ev, InstallEvent::Failed { .. }));
        }

        // 2. Oversized > 64 KiB single-line payload
        {
            let mut s = UnixStream::connect(&sock).unwrap();
            let giant = "x".repeat((MAX_REQUEST_BYTES as usize) + 512);
            writeln!(s, "{giant}").unwrap();
            let mut resp = String::new();
            BufReader::new(s).read_line(&mut resp).unwrap();
            let ev: InstallEvent = serde_json::from_str(resp.trim()).unwrap();
            match ev {
                InstallEvent::Failed { error, .. } => {
                    assert!(error.contains("超出最大长度"));
                }
                other => panic!("expected Failed, got {other:?}"),
            }
        }

        // 3. Daemon still healthy for valid ProbeDisks afterward
        let client = InstallerClient::new(&sock);
        let (_, disks) = client.probe_disks().unwrap();
        assert_eq!(disks.len(), 3);

        server.join().unwrap();
    }

    #[test]
    fn daemon_validates_config_in_mock_mode_and_enforces_single_flight_concurrency_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let sock = tmp.path().join("race.sock");
        let opts = Arc::new(DaemonOptions {
            socket_path: sock.clone(),
            safety_mode: SafetyMode::Mock,
            base_squashfs: None,
            target_dir: tmp.path().join("target"),
            once: false,
        });
        // Expect 4 connections:
        // 1: invalid locked-disk config -> rejected
        // 2: valid install A (runs ~1s)
        // 3: concurrent install B while A is running -> rejected by BusyGuard
        // 4: follow-up install C after A finishes -> succeeds (proves BusyGuard released)
        let server = spawn_test_daemon(opts, 4);
        let client = InstallerClient::new(&sock);

        // 1. Locked boot USB (/dev/sda) rejected even in --mock mode
        let bad_cfg = InstallConfig {
            target_disk: "/dev/sda".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        let mut bad_events = Vec::new();
        client
            .stream_install(bad_cfg, false, |e| bad_events.push(e))
            .unwrap();
        assert!(bad_events.iter().any(|e| matches!(
            e,
            InstallEvent::Failed { error, .. } if error.contains("已锁定")
        )));

        // 2 & 3. Start valid install A, and once first Progress event arrives, fire concurrent install B
        let valid_cfg = InstallConfig {
            target_disk: "/dev/vda".into(),
            user_password: "1".into(),
            ..InstallConfig::default()
        };
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let sock_a = sock.clone();
        let cfg_a = valid_cfg.clone();
        let handle_a = thread::spawn(move || {
            let mut notified = false;
            let mut evs = Vec::new();
            InstallerClient::new(&sock_a)
                .stream_install(cfg_a, false, |ev| {
                    if !notified && matches!(ev, InstallEvent::Progress { .. }) {
                        notified = true;
                        let _ = started_tx.send(());
                    }
                    evs.push(ev);
                })
                .unwrap();
            evs
        });

        started_rx.recv_timeout(Duration::from_secs(3)).unwrap();

        // Concurrent request B must be immediately rejected while A is in-flight
        let mut evs_b = Vec::new();
        client
            .stream_install(valid_cfg.clone(), false, |e| evs_b.push(e))
            .unwrap();
        assert!(evs_b.iter().any(|e| matches!(
            e,
            InstallEvent::Failed { error, .. } if error.contains("已有正在执行的安装任务")
        )));

        let evs_a = handle_a.join().unwrap();
        assert!(evs_a.iter().any(|e| matches!(e, InstallEvent::Completed)));

        // 4. Subsequent request C after A finishes must succeed
        let mut evs_c = Vec::new();
        client
            .stream_install(valid_cfg, true, |e| evs_c.push(e))
            .unwrap();
        assert!(evs_c.iter().any(|e| matches!(
            e,
            InstallEvent::Failed {
                stage: InstallStage::Bootloader,
                ..
            }
        )));

        server.join().unwrap();
    }
}
