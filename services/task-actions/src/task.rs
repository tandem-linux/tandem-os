use crate::{bridge::Bridge, catalog::Step};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Search,
    Review,
    Create,
    Status,
    Undo,
    Cancel,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub op: Op,
    pub task: String,
    pub revision: String,
}

impl Command {
    pub fn parse(line: &[u8]) -> Result<Self> {
        let cmd: Self = serde_json::from_slice(line)?;
        for id in [&cmd.task, &cmd.revision] {
            ensure!(
                (1..=96).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            );
        }
        Ok(cmd)
    }

    pub fn result(&self, reply: Outcome) -> Value {
        json!({"type":"result", "op":self.op, "task":self.task, "revision":self.revision,
            "status":reply.status, "count":reply.count})
    }
}

#[derive(Debug, Serialize, Deserialize, Copy, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Empty,
    Stale,
    Denied,
    Cancelled,
    Failed,
    Created,
    Undone,
    Missing,
    Changed,
    Unknown,
}

#[derive(Debug, Deserialize)]
pub struct Outcome {
    pub status: Status,
    pub count: u32,
}

impl From<Status> for Outcome {
    fn from(status: Status) -> Self {
        Self { status, count: 0 }
    }
}

#[derive(Default, Debug, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Reviewed(u32),
    // The next permitted operation for a possible write is observation.
    Check,
    Created,
}

/// One foreground task per pipe. Approval, note identity and durable receipts
/// are owned by the desktop. A fresh connection can only resume through status.
#[derive(Default)]
pub struct Task {
    id: String,
    revision: String,
    phase: Phase,
}

impl Task {
    fn matches(&self, cmd: &Command) -> bool {
        self.id == cmd.task && self.revision == cmd.revision
    }

    fn bind(&mut self, cmd: &Command) {
        self.id.clone_from(&cmd.task);
        self.revision.clone_from(&cmd.revision);
        self.phase = Phase::Idle;
    }

    async fn review(&mut self, bus: &mut Bridge, cmd: &Command, count: u32) -> Result<Outcome> {
        self.phase = Phase::Idle;
        let mut result = bus.call(Step::Review, cmd).await?;
        if result.status == Status::Ok {
            result.count = count;
            self.phase = Phase::Reviewed(count);
        } else if matches!(result.status, Status::Created | Status::Undone) {
            return Ok(Status::Failed.into());
        }
        Ok(result)
    }

    async fn check(&mut self, bus: &mut Bridge, cmd: &Command) -> Result<Outcome> {
        self.bind(cmd);
        self.phase = Phase::Check;
        let status = bus.call(Step::Status, cmd).await?;
        match status.status {
            Status::Created => self.phase = Phase::Created,
            Status::Ok | Status::Empty => return Ok(Status::Unknown.into()),
            _ => {}
        }
        Ok(status)
    }

    async fn write(&mut self, bus: &mut Bridge, cmd: &Command, step: Step) -> Result<Outcome> {
        self.phase = Phase::Check;
        let answer = bus.call(step, cmd).await?;
        match answer.status {
            Status::Created | Status::Undone | Status::Ok | Status::Unknown => {
                // Verify against the note store even if the provider already
                // returned a receipt. Never issue a second speculative write.
                let observed = self.check(bus, cmd).await?;
                if (step == Step::Undo && observed.status == Status::Created)
                    || (step == Step::Create && observed.status == Status::Undone)
                {
                    return Ok(Status::Unknown.into());
                }
                Ok(observed)
            }
            _ => Ok(answer),
        }
    }

    pub async fn execute(&mut self, bus: &mut Bridge, cmd: &Command) -> Result<Outcome> {
        match cmd.op {
            Op::Status => return self.check(bus, cmd).await,
            Op::Search => {
                if self.matches(cmd) && matches!(self.phase, Phase::Check | Phase::Created) {
                    return Ok(Status::Stale.into());
                }
                self.bind(cmd);
                let found = bus.call(Step::Search, cmd).await?;
                return match found.status {
                    Status::Ok if found.count > 0 => self.review(bus, cmd, found.count).await,
                    Status::Ok | Status::Empty => Ok(Status::Empty.into()),
                    Status::Created | Status::Undone => Ok(Status::Failed.into()),
                    _ => Ok(found),
                };
            }
            _ if !self.matches(cmd) => return Ok(Status::Stale.into()),
            Op::Cancel => {
                *self = Self::default();
                return Ok(Status::Cancelled.into());
            }
            _ => {}
        }
        match (cmd.op, &self.phase) {
            (Op::Review, Phase::Reviewed(n)) => self.review(bus, cmd, *n).await,
            (Op::Create, Phase::Reviewed(_)) => self.write(bus, cmd, Step::Create).await,
            (Op::Undo, Phase::Created) => self.write(bus, cmd, Step::Undo).await,
            (Op::Create, Phase::Check | Phase::Created) | (Op::Undo, Phase::Check) => {
                self.check(bus, cmd).await
            }
            _ => Ok(Status::Stale.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_references_are_bounded_not_paths_or_dialogue() {
        let valid = json!({"op":"search","task":"t1","revision":"v2_3-a"});
        assert!(Command::parse(valid.to_string().as_bytes()).is_ok());
        for value in ["", "/tmp/name", "x y", &"a".repeat(97)] {
            let mut sample = valid.clone();
            sample["task"] = json!(value);
            assert!(Command::parse(sample.to_string().as_bytes()).is_err());
        }
        let mut extra = valid;
        extra["approved"] = json!(true);
        assert!(Command::parse(extra.to_string().as_bytes()).is_err());
    }
}
