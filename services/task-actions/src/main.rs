//! One private desktop task controller, invoked with no command-line options.
mod bridge;
mod catalog;
mod session;
mod task;

use anyhow::{Result, ensure};
use bridge::{Bridge, emit};
use serde_json::json;
use session::Session;
use std::{process::ExitCode, time::Duration};
use task::{Command, Op, Status, Task};
use tokio::{
    signal::unix::{SignalKind, signal},
    time::{interval, timeout},
};

async fn run(mut session: Session) -> Result<()> {
    let mut stop = signal(SignalKind::terminate())?;
    let mut bus = timeout(Duration::from_secs(8), Bridge::connect(&mut session)).await??;
    let mut task = Task::default();
    let mut tick = interval(Duration::from_secs(2));
    emit(json!({"type":"ready"}))?;
    loop {
        let line = tokio::select! {
            _ = stop.recv() => break,
            _ = tick.tick() => {ensure!(session.alive()?); continue;}
            line = bus.input.recv() => match line {Some(line) => line, None => break},
        };
        let cmd = Command::parse(&line)?;
        let completed = tokio::select! {
            _ = stop.recv() => break,
            result = timeout(Duration::from_secs(32), task.execute(&mut bus, &cmd)) => result,
        };
        match completed {
            Ok(Ok(outcome)) => emit(cmd.result(outcome))?,
            _ => {
                let status = if matches!(
                    cmd.op,
                    Op::Create
                        | Op::Undo
                        | Op::CreateList
                        | Op::CreateBoth
                        | Op::ResumeList
                        | Op::UndoList
                        | Op::UndoBoth
                ) {
                    Status::Unknown
                } else {
                    Status::Failed
                };
                emit(cmd.result(status.into()))?;
                anyhow::bail!("session ended during dispatch");
            }
        }
    }
    Ok(())
}

fn start() -> Result<()> {
    ensure!(std::env::args_os().len() == 1);
    let session = Session::start()?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(run(session))
}

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("tandem-tasks: private ACI session unavailable or interrupted");
            ExitCode::FAILURE
        }
    }
}
