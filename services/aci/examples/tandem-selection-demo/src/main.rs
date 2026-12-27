//! Test-only provider. The harness owns an isolated Qt desktop and passes a
//! private socket as stdin. Only a bounded count crosses this boundary.
use aci_sdk::{Manifest, Provider, public_error};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::Mutex,
    time::Duration,
};

fn manifest() -> Result<Manifest> {
    Ok(serde_json::from_value(json!({
        "id":"org.tandem.SelectionDemo",
        "name":"tandem 文管联调",
        "description":"仅报告隔离测试窗口的实时选中数量。",
        "actions":[{
            "id":"selection_count","version":1,"scope":"global","effect":"read",
            "name":"读取选中项数量","description":"不返回文件名、路径、引用或内容。",
            "input":{"type":"object","properties":{},"required":[],"additionalProperties":false},
            "output":{"type":"object","properties":{"count":{"type":"integer","minimum":0,"maximum":64}},
                      "required":["count"],"additionalProperties":false}
        }]
    }))?)
}

// On a transport failure, drop the socket. A late byte must never become
// the result of the next query. 255 means the view is not available.
fn query(channel: &Mutex<Option<UnixStream>>) -> Result<u8> {
    let mut guard = channel.try_lock().map_err(|_| anyhow::anyhow!("Busy"))?;
    let mut stream = guard.take().ok_or_else(|| anyhow::anyhow!("Closed"))?;
    stream.write_all(b"?")?;
    let mut answer = [0];
    stream.read_exact(&mut answer)?;
    *guard = Some(stream);
    if answer[0] > 64 {
        return Err(public_error("Unavailable"));
    }
    Ok(answer[0])
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    ensure!(std::env::args().nth(1).as_deref() == Some("--isolated-qt-test"));
    let stream = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    stream.peer_addr()?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
    let channel = Mutex::new(Some(stream));
    Provider::new(manifest()?, move |_| Ok(json!({"count":query(&channel)?})))
        .serve_uds()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_result_and_closed_input() -> Result<()> {
        let m = manifest()?;
        m.validate()?;
        let a = &m.actions[0];
        assert!(m.check_value(&a.input, &json!({"path":"/"})).is_err());
        assert!(m.check_value(&a.output, &json!({"count":65})).is_err());
        assert!(
            m.check_value(&a.output, &json!({"count":1,"path":"x"}))
                .is_err()
        );
        let (local, mut peer) = UnixStream::pair()?;
        let channel = Mutex::new(Some(local));
        peer.write_all(&[64, 65, 255, 0])?;
        assert_eq!(query(&channel)?, 64);
        assert!(query(&channel).is_err());
        assert!(query(&channel).is_err());
        assert_eq!(query(&channel)?, 0);
        drop(peer);
        assert!(query(&channel).is_err());
        assert!(channel.lock().unwrap().is_none());
        Ok(())
    }
}
