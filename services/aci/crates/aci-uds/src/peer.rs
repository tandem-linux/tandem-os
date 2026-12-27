use aci_protocol::{CallError, CallResult, Effect, MAX_BYTES};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    sync::{Notify, mpsc, oneshot},
};

const LIMIT: usize = 128;
type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<CallResult>>>>;

#[derive(Clone)]
pub struct Peer {
    outgoing: mpsc::Sender<Vec<u8>>,
    pending: Pending,
    serial: Arc<AtomicU64>,
    shutdown: Arc<Notify>,
}

pub struct Request {
    pub id: Option<Value>,
    pub method: String,
    pub params: Value,
}

fn closed() -> Box<CallError> {
    CallError::new(
        "TransportFailed",
        "The ACI connection was lost. Verify any pending write before retrying.",
    )
    .into()
}

fn busy() -> Box<CallError> {
    CallError::new("Busy", "Too many pending ACI messages. Try again later.").into()
}

/// The I/O task alone reads and writes frames. Dropping a single call can
/// never leave a partial frame in the stream or consume another call's reply.
pub fn attach(stream: UnixStream) -> (Peer, mpsc::Receiver<Request>) {
    let (outgoing, mut frames) = mpsc::channel::<Vec<u8>>(LIMIT);
    let (incoming, requests) = mpsc::channel(LIMIT);
    let peer = Peer {
        outgoing,
        pending: Pending::default(),
        serial: Arc::new(AtomicU64::new(1)),
        shutdown: Arc::default(),
    };
    let pending = peer.pending.clone();
    let shutdown = peer.shutdown.clone();
    tokio::spawn(async move {
        let (mut read, mut write) = stream.into_split();
        let writer = async {
            while let Some(bytes) = frames.recv().await {
                write.write_u32(bytes.len() as u32).await?;
                write.write_all(&bytes).await?;
            }
            Ok::<(), std::io::Error>(())
        };
        tokio::select! {
            _ = shutdown.notified() => (),
            _ = read_frames(&mut read, &pending, &incoming) => (),
            _ = writer => (),
        }
        frames.close();
        pending.lock().unwrap().clear();
    });
    (peer, requests)
}

async fn read_frames(
    read: &mut (impl tokio::io::AsyncRead + Unpin),
    pending: &Pending,
    incoming: &mpsc::Sender<Request>,
) -> Result<()> {
    loop {
        let len = read.read_u32().await? as usize;
        ensure!((1..=MAX_BYTES).contains(&len), "Invalid ACI frame length");
        let mut bytes = vec![0; len];
        read.read_exact(&mut bytes).await?;
        receive(serde_json::from_slice(&bytes)?, pending, incoming)?;
    }
}

fn receive(mut value: Value, pending: &Pending, incoming: &mpsc::Sender<Request>) -> Result<()> {
    ensure!(value["jsonrpc"] == "2.0", "Expected JSON-RPC 2.0");
    let msg = value.as_object_mut().unwrap();
    let id = msg.remove("id");
    if let Some(method) = msg.remove("method") {
        ensure!(
            !msg.contains_key("result") && !msg.contains_key("error"),
            "Ambiguous ACI message"
        );
        ensure!(
            id.as_ref().is_none_or(|v| v.is_i64()
                || v.is_u64()
                || v.as_str().is_some_and(|s| s.len() <= 128)),
            "Invalid RPC ID"
        );
        let request = Request {
            id,
            method: method
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("Invalid RPC method"))?
                .to_owned(),
            params: msg.remove("params").unwrap_or_else(|| json!({})),
        };
        incoming.try_send(request).map_err(|_| busy())?;
    } else {
        let id = id
            .and_then(|v| v.as_u64())
            .ok_or_else(|| anyhow::anyhow!("Invalid RPC reply ID"))?;
        let reply = match (msg.remove("result"), msg.remove("error")) {
            (Some(result), None) => Ok(result),
            (None, Some(mut error)) if error["code"].is_i64() && error["message"].is_string() => {
                Err(
                    serde_json::from_value(error["data"].take()).unwrap_or_else(|_| {
                        CallError::new("RpcError", "The peer returned an unrecognized RPC error.")
                            .into()
                    }),
                )
            }
            _ => anyhow::bail!("Invalid RPC reply"),
        };
        // A late reply after cancellation is harmless.
        if let Some(tx) = pending.lock().unwrap().remove(&id) {
            let _ = tx.send(reply);
        }
    }
    Ok(())
}

struct Waiting(Pending, u64);
impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

impl Peer {
    pub fn is_closed(&self) -> bool {
        self.outgoing.is_closed()
    }

    fn send(&self, msg: Value) -> CallResult<()> {
        let bytes = msg.to_string().into_bytes();
        if bytes.len() > MAX_BYTES {
            return Err(
                CallError::new("RequestTooLarge", "Reduce the size of the ACI message.").into(),
            );
        }
        self.outgoing.try_send(bytes).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => busy(),
            mpsc::error::TrySendError::Closed(_) => closed(),
        })
    }

    /// Queue before marking a write as potentially started.
    pub fn begin_call(
        &self,
        method: &str,
        params: Value,
    ) -> CallResult<impl Future<Output = CallResult> + use<>> {
        let id = self.serial.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().unwrap();
            if pending.len() >= LIMIT {
                return Err(busy());
            }
            pending.insert(id, tx);
        }
        let guard = Waiting(self.pending.clone(), id);
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        Ok(async move {
            let _guard = guard;
            // ACI v1 execution deadlines are at most 20 seconds.
            tokio::time::timeout(Duration::from_secs(30), rx)
                .await
                .map_err(|_| {
                    CallError::new(
                        "TransportFailed",
                        "The ACI peer did not reply. Verify any pending write before retrying.",
                    )
                })?
                .map_err(|_| closed())?
        })
    }

    /// Expose the original CallError to SDK users via anyhow::Error::downcast.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        Ok(self
            .begin_call(method, params)
            .map_err(|err| *err)?
            .await
            .map_err(|err| *err)?)
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<()> {
        Ok(self.send(json!({"jsonrpc":"2.0","method":method,"params":params}))?)
    }

    pub fn respond(&self, id: Value, result: CallResult) -> Result<()> {
        self.respond_action(id, result, Effect::Read)
    }

    /// A completed write may have crossed another transport whose payload
    /// fits on its own but overflows the final JSON-RPC envelope.
    pub fn respond_action(&self, id: Value, result: CallResult, effect: Effect) -> Result<()> {
        self.queue_reply(id, result, effect).inspect_err(|_| {
            // A full queue must not silently discard a mandatory response.
            self.shutdown.notify_one();
        })
    }

    fn queue_reply(&self, id: Value, result: CallResult, effect: Effect) -> Result<()> {
        let error = match result {
            Ok(value) => match self.send(json!({"jsonrpc":"2.0","id":id,"result":value})) {
                Ok(()) => return Ok(()),
                Err(e) if e.code == "RequestTooLarge" => {
                    let err = CallError::new(
                        "ResponseTooLarge",
                        "The ACI response exceeded the size limit.",
                    );
                    if effect == Effect::Write {
                        err.for_write(true)
                    } else {
                        err
                    }
                }
                Err(e) => return Err(e.into()),
            },
            Err(e) => *e,
        };
        let code = match error.code.as_str() {
            "MethodNotFound" => -32601,
            "InvalidParams" => -32602,
            "InternalError" => -32603,
            _ => -32000,
        };
        Ok(self.send(json!({"jsonrpc":"2.0","id":id,
            "error":{"code":code,"message":error.message,"data":error}}))?)
    }
}
