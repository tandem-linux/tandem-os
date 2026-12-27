//! Only the parent desktop owns these inherited pipes. Local sequence numbers
//! are separate from the manager's dispatch IDs. No socket or HTTP server.
use crate::reject;
use aci_sdk::Cancellation;
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type Routes = Arc<Mutex<HashMap<u32, mpsc::SyncSender<Value>>>>;
pub struct Desktop {
    next: AtomicU32,
    routes: Routes,
}
pub struct Channel<'a> {
    host: &'a Desktop,
    id: u32,
    rx: mpsc::Receiver<Value>,
}

impl Desktop {
    pub fn start() -> Self {
        let routes: Routes = Default::default();
        let readers = routes.clone();
        std::thread::spawn(move || {
            let mut input = io::stdin().lock();
            loop {
                let mut row = String::new();
                if input.by_ref().take(8193).read_line(&mut row).is_err() || !row.ends_with('\n') {
                    break;
                }
                let Ok(data) = serde_json::from_str::<Value>(&row) else {
                    break;
                };
                let Some(id) = data["seq"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                    break;
                };
                if let Some(tx) = readers.lock().unwrap().get(&id) {
                    let _ = tx.try_send(data);
                }
            }
            // Never leave a detached provider after the parent exits.
            std::process::exit(0);
        });
        Self {
            next: AtomicU32::new(1),
            routes,
        }
    }
    pub fn open(&self) -> Result<Channel<'_>> {
        let mut map = self.routes.lock().unwrap();
        if map.len() >= 8 {
            return Err(reject("Busy"));
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::sync_channel(3);
        map.insert(id, tx);
        Ok(Channel { host: self, id, rx })
    }
}
impl Channel<'_> {
    pub fn send(&self, mut message: Value) -> Result<()> {
        message["seq"] = json!(self.id);
        let mut row = serde_json::to_vec(&message)?;
        ensure!(row.len() < 4096);
        row.push(b'\n');
        io::stdout().lock().write_all(&row)?;
        Ok(())
    }
    pub fn receive(&self, until: Instant, cancel: &Cancellation) -> Result<Value> {
        while Instant::now() < until && !cancel.is_cancelled() {
            match self.rx.recv_timeout(Duration::from_millis(30)) {
                Ok(v) => {
                    if let Some(code) = v["error"].as_str() {
                        let cause = match code {
                            "denied" => "Declined",
                            "stale" => "StaleContext",
                            "busy" => "Busy",
                            "expired" => "Expired",
                            "undo" => "UndoUnavailable",
                            _ => "Unavailable",
                        };
                        return Err(reject(cause));
                    }
                    return Ok(v);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        }
        Err(reject("CancelledOrExpired"))
    }
}
impl Drop for Channel<'_> {
    fn drop(&mut self) {
        self.host.routes.lock().unwrap().remove(&self.id);
    }
}
