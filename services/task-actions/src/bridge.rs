//! The desktop owns both pipes. A desktop host call can be emitted only when the SDK
//! delivers the pending action back from the private manager.
use crate::{
    catalog::{self, Step},
    session::Session,
    task::{Command, Outcome, Status},
};
use aci_sdk::{ActionDetail, Client, Invocation, Provider};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, Read, Write},
    sync::mpsc,
    time::Duration,
};
use tokio::{sync::mpsc as channel, time::timeout};

/// A single command and one provider callback at a time.
struct Dispatch {
    request: Invocation,
    reply: mpsc::SyncSender<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    seq: u64,
    status: Status,
    #[serde(default)]
    count: u32,
}

pub struct Bridge {
    client: Client,
    catalog: HashMap<Step, ActionDetail>,
    callbacks: channel::Receiver<Dispatch>,
    pub input: channel::Receiver<Vec<u8>>,
    seq: u64,
}

pub fn emit(value: Value) -> Result<()> {
    let mut line = serde_json::to_vec(&value)?;
    line.push(b'\n');
    let mut out = io::stdout().lock();
    out.write_all(&line)?;
    out.flush()?;
    Ok(())
}

fn stdin_rows() -> channel::Receiver<Vec<u8>> {
    let (tx, rx) = channel::channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let mut row = Vec::new();
            if input
                .by_ref()
                .take(1025)
                .read_until(b'\n', &mut row)
                .is_err()
                || !row.ends_with(b"\n")
                || row.len() > 1024
                || tx.blocking_send(row).is_err()
            {
                break;
            }
        }
    });
    rx
}

impl Bridge {
    pub async fn connect(session: &mut Session) -> Result<Self> {
        let client = session.connect().await?;
        let (tx, callbacks) = channel::channel(1);
        for app in session.mode.apps() {
            let tx = tx.clone();
            let provider = Provider::with_cancellation(
                catalog::manifest(session.mode, app)?,
                move |request, cancel| {
                    ensure!(!cancel.is_cancelled());
                    let (reply, rx) = mpsc::sync_channel(1);
                    tx.try_send(Dispatch { request, reply })
                        .map_err(|_| anyhow::anyhow!("unexpected dispatch"))?;
                    let result = rx.recv_timeout(Duration::from_secs(14))?;
                    ensure!(!cancel.is_cancelled());
                    Ok(result)
                },
            );
            tokio::spawn(provider.serve_uds());
        }
        let catalog = catalog::discover(&client, session.mode).await?;
        session.seal()?;
        Ok(Self {
            client,
            catalog,
            callbacks,
            input: stdin_rows(),
            seq: 0,
        })
    }

    pub async fn call(&mut self, step: Step, cmd: &Command) -> Result<Outcome> {
        let detail = self
            .catalog
            .get(&step)
            .context("action outside this session")?;
        let args = json!({"task":cmd.task, "revision":cmd.revision});
        let req = Client::request_action(detail, args, None)?;
        let invocation = self.client.invoke(&req);
        tokio::pin!(invocation);
        let dispatch = tokio::select! {
            item = self.callbacks.recv() => item.context("provider stopped")?,
            _ = &mut invocation => bail!("manager rejected dispatch"),
        };
        let received = dispatch.request;
        ensure!(
            received.app == req.app
                && received.action == req.action
                && received.generation == req.generation
                && received.args == req.args
        );
        self.seq = self.seq.checked_add(1).context("sequence exhausted")?;
        emit(json!({"type":"call","seq":self.seq,"action":step.wire(),
                    "task":cmd.task,"revision":cmd.revision}))?;
        let row = tokio::select! {
            row = timeout(Duration::from_secs(12), self.input.recv()) => row?.context("desktop closed")?,
            _ = &mut invocation => bail!("dispatch interrupted"),
        };
        let reply: Reply = serde_json::from_slice(&row)?;
        ensure!(reply.seq == self.seq);
        let value = json!({"status":reply.status,"count":reply.count});
        dispatch.reply.send(value.clone())?;
        let output = invocation.await?;
        ensure!(output == value);
        Ok(serde_json::from_value(output)?)
    }
}
