use aci_protocol::{
    CallError, LEGACY_DETAIL_BYTES as MAX_STDERR_BYTES, MAX_BYTES, ProviderFailure, Record,
};
use anyhow::{Result, bail, ensure};
use serde_json::Value;
use std::{os::fd::AsRawFd, process::Stdio, time::Instant};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

async fn drain_stderr(mut reader: impl tokio::io::AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        if kept.len() <= MAX_STDERR_BYTES {
            let take = (MAX_STDERR_BYTES + 1 - kept.len()).min(n);
            kept.extend_from_slice(&buf[..take]);
        }
    }
    Ok(kept)
}

fn failure(stdout: &[u8], stderr: &[u8], exit: Option<i32>) -> CallError {
    if let Ok(text) = std::str::from_utf8(stdout)
        && let Some(err) = ProviderFailure::from_wire(text.trim_end())
    {
        return err.into_call_error();
    }
    // Legacy CLIs only. A crash, traceback or diagnostic log is not a public error.
    if matches!(exit, None | Some(101)) {
        return ProviderFailure::HandlerFailed.into_call_error();
    }
    CallError::legacy_provider(stderr)
}

// Hash and execute the same open file, even if a package upgrade replaces its path.
pub async fn call(
    r: &Record,
    request: &str,
    started: &mut bool,
    activate_ms: &mut u64,
) -> Result<Value> {
    let activate_start = Instant::now();
    let file = std::fs::File::open(&r.source)?;
    let fd = format!("/proc/self/fd/{}", file.as_raw_fd());
    let manifest = r.manifest.clone();
    let source = r.source.clone();
    let expected = r.revision.clone();
    let (file, fd) = tokio::task::spawn_blocking(move || -> Result<_> {
        ensure!(
            manifest.fingerprint_file(std::path::Path::new(&source), file.try_clone()?)?
                == expected,
            CallError::new(
                "ProgramChanged",
                "The provider executable changed. Register it again."
            )
        );
        Ok((file, fd))
    })
    .await??;
    let mut child = Command::new(fd)
        .env_remove("ACI_TOKEN")
        .arg("--aci-invoke")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    *activate_ms = activate_start.elapsed().as_millis() as u64;
    *started = true;
    drop(file);
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap().take(MAX_BYTES as u64 + 1);
    let stderr = child.stderr.take().unwrap();
    let mut result = Vec::new();
    // A provider may reject the call before consuming all of stdin. Drain
    // its answer even if the input pipe closes during a large request.
    let (sent, _, err_bytes) = tokio::try_join!(
        async {
            let sent = stdin.write_all(request.as_bytes()).await;
            drop(stdin);
            Ok::<_, std::io::Error>(sent)
        },
        stdout.read_to_end(&mut result),
        drain_stderr(stderr),
    )?;
    ensure!(
        result.len() <= MAX_BYTES,
        CallError::new(
            "ResponseTooLarge",
            "The provider response exceeded the size limit."
        )
    );
    let status = child.wait().await?;
    if !status.success() {
        bail!(failure(&result, &err_bytes, status.code()));
    }
    sent?;
    Ok(serde_json::from_slice(&result).map_err(|_| CallError::invalid_result())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn draining_keeps_a_bounded_utf8_preview() {
        let error = format!("{}文{}", "x".repeat(511), "x".repeat(10000));
        let mut reader = error.as_bytes();
        let kept = drain_stderr(&mut reader).await.unwrap();
        assert!(reader.is_empty());
        assert_eq!(kept.len(), MAX_STDERR_BYTES + 1);
        let err = failure(b"", &kept, Some(1));
        assert_eq!(
            err.suberr,
            Some(json!(format!("{} [truncated]", "x".repeat(511))))
        );
    }

    #[test]
    fn explicit_public_frames_win_over_stderr_and_legacy_logs_are_bounded() {
        let wire = ProviderFailure::Public(json!({"hint":"Read again."})).to_wire();
        let err = failure(wire.as_bytes(), b"secret debug output", Some(1));
        assert_eq!(err.suberr, Some(json!({"hint":"Read again."})));
        let private = ProviderFailure::Private.to_wire();
        assert_eq!(failure(private.as_bytes(), b"debug", Some(1)).suberr, None);
        assert_eq!(
            failure(b"", b"Old CLI error\n", Some(1)).suberr,
            Some(json!("Old CLI error"))
        );
        assert_eq!(failure(b"", b"panic payload", Some(101)).suberr, None);
        assert_eq!(failure(b"", b"token=hidden", Some(1)).suberr, None);
        assert_eq!(failure(b"", b"", Some(1)).suberr, None);
    }
}
