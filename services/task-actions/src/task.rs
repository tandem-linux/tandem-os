use crate::{
    bridge::Bridge,
    catalog::{Mode, Step},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::{Uuid, Variant, Version};

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Search,
    Review,
    Create,
    Status,
    Undo,
    CreateList,
    CreateBoth,
    ResumeList,
    ListStatus,
    UndoList,
    UndoBoth,
    PreviewReminder,
    CreateReminder,
    ReminderStatus,
    UndoReminder,
    PreviewVolume,
    ApplyVolume,
    UndoVolume,
    PreviewFollowup,
    CreateFollowup,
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

    fn followup_ids(&self) -> bool {
        [&self.task, &self.revision].into_iter().all(|text| {
            Uuid::parse_str(text).is_ok_and(|id| {
                id.get_variant() == Variant::RFC4122
                    && id.get_version() == Some(Version::Random)
                    && id.to_string() == *text
            })
        })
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
    Previewed(Step),
    FollowupPreview,
    // The next permitted operation for a possible write is observation.
    Check,
    Created(Step),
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

    async fn check(&mut self, bus: &mut Bridge, cmd: &Command, read: Step) -> Result<Outcome> {
        self.bind(cmd);
        self.phase = Phase::Check;
        let status = bus.call(read, cmd).await?;
        match status.status {
            Status::Created => self.phase = Phase::Created(read),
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
                let read = match step {
                    Step::Create | Step::Undo => Step::Status,
                    Step::CreateList | Step::UndoList => Step::ListStatus,
                    _ => return Ok(Status::Denied.into()),
                };
                let observed = self.check(bus, cmd, read).await?;
                if (matches!(step, Step::Undo | Step::UndoList)
                    && observed.status == Status::Created)
                    || (matches!(step, Step::Create | Step::CreateList)
                        && observed.status == Status::Undone)
                {
                    return Ok(Status::Unknown.into());
                }
                Ok(observed)
            }
            _ => Ok(answer),
        }
    }

    async fn setting_status(
        &mut self,
        bus: &mut Bridge,
        cmd: &Command,
        read: Step,
    ) -> Result<Outcome> {
        self.bind(cmd);
        self.phase = Phase::Check;
        let row = bus.call(read, cmd).await?;
        match (row.status, row.count) {
            (Status::Created, 1) => self.phase = Phase::Created(read),
            (Status::Changed, 1)
            | (Status::Missing | Status::Undone | Status::Denied | Status::Stale, 0) => {}
            _ => return Ok(Status::Unknown.into()),
        }
        Ok(row)
    }

    /// The desktop host owns the preview and the actual approval. Only calendar permits
    /// recovery by reading a durable receipt. Audio is one plan per pipe.
    async fn setting(&mut self, bus: &mut Bridge, cmd: &Command, mode: Mode) -> Result<Outcome> {
        let audio = mode == Mode::Audio;
        let (preview, apply, read, undo) = if audio {
            (
                Step::PreviewVolume,
                Step::ApplyVolume,
                Step::VolumeStatus,
                Step::UndoVolume,
            )
        } else {
            (
                Step::PreviewReminder,
                Step::CreateReminder,
                Step::ReminderStatus,
                Step::UndoReminder,
            )
        };
        let (step, expected) = match (mode, cmd.op) {
            (Mode::Calendar, Op::ReminderStatus) => {
                return self.setting_status(bus, cmd, read).await;
            }
            (Mode::Calendar, Op::PreviewReminder) | (Mode::Audio, Op::PreviewVolume) => {
                if audio {
                    if self.phase != Phase::Idle {
                        self.phase = Phase::Check;
                        return Ok(Status::Stale.into());
                    }
                } else if self.matches(cmd)
                    && matches!(self.phase, Phase::Check | Phase::Created(_))
                {
                    return Ok(Status::Stale.into());
                }
                self.bind(cmd);
                if audio {
                    self.phase = Phase::Check;
                }
                let reply = bus.call(preview, cmd).await?;
                match (reply.status, reply.count) {
                    (Status::Ok, 1) => self.phase = Phase::Previewed(preview),
                    (Status::Changed, 1) if audio => {}
                    (Status::Denied | Status::Stale | Status::Cancelled | Status::Failed, 0) => {}
                    _ => return Ok(Status::Unknown.into()),
                }
                return Ok(reply);
            }
            (Mode::Calendar, Op::CreateReminder) | (Mode::Audio, Op::ApplyVolume)
                if self.matches(cmd) && self.phase == Phase::Previewed(preview) =>
            {
                (apply, (Status::Created, 1))
            }
            (Mode::Calendar, Op::UndoReminder) | (Mode::Audio, Op::UndoVolume)
                if self.matches(cmd) && self.phase == Phase::Created(read) =>
            {
                (undo, (Status::Undone, 0))
            }
            _ => {
                if audio && self.phase != Phase::Idle {
                    self.phase = Phase::Check;
                }
                return Ok(Status::Stale.into());
            }
        };

        self.phase = Phase::Check;
        let answer = bus.call(step, cmd).await?;
        let reported = (answer.status, answer.count);
        match reported {
            (Status::Denied | Status::Stale | Status::Cancelled | Status::Failed, 0)
            | (Status::Changed, 1) => return Ok(answer),
            _ => {}
        }
        // Never replay an uncertain write. Verify it on the same command and
        // discard undo eligibility if the two answers contradict one another.
        if audio && reported != expected {
            return Ok(Status::Unknown.into());
        }
        let observed = self.setting_status(bus, cmd, read).await?;
        let actual = (observed.status, observed.count);
        if audio && matches!(actual, (Status::Denied | Status::Stale, 0)) {
            return Ok(observed);
        }
        if (reported == expected || reported == (Status::Unknown, 0))
            && (actual == expected || actual == (Status::Changed, 1))
        {
            return Ok(observed);
        }
        self.phase = Phase::Check;
        Ok(Status::Unknown.into())
    }

    /// One independent checklist per connection. Never import the original
    /// list, copy, or preview authorization into the ordinary task workflow.
    async fn followup(&mut self, bus: &mut Bridge, cmd: &Command) -> Result<Outcome> {
        match cmd.op {
            Op::PreviewFollowup if self.phase == Phase::Idle && cmd.followup_ids() => {
                self.bind(cmd);
            }
            Op::CreateFollowup if self.phase == Phase::FollowupPreview && self.matches(cmd) => {}
            _ => {
                if self.phase == Phase::FollowupPreview {
                    self.phase = Phase::Check;
                }
                return Ok(Status::Stale.into());
            }
        }

        // Consume the preview before any asynchronous call. An existing
        // object must never be mistaken for a successful new creation.
        self.phase = Phase::Check;
        let before = bus.call(Step::ListStatus, cmd).await?;
        match (before.status, before.count) {
            (Status::Missing, 0) => {}
            (Status::Created | Status::Changed | Status::Undone, 0) => {
                return Ok(Status::Stale.into());
            }
            (Status::Denied | Status::Stale | Status::Cancelled | Status::Failed, 0) => {
                return Ok(before);
            }
            _ => return Ok(Status::Unknown.into()),
        }
        if cmd.op == Op::PreviewFollowup {
            self.phase = Phase::FollowupPreview;
            return Ok(Status::Ok.into());
        }

        let write = bus.call(Step::CreateList, cmd).await?;
        match (write.status, write.count) {
            (Status::Denied | Status::Stale | Status::Cancelled | Status::Failed, 0) => {
                return Ok(write);
            }
            (Status::Created | Status::Unknown, 0) => {}
            _ => return Ok(Status::Unknown.into()),
        }
        let after = bus.call(Step::ListStatus, cmd).await?;
        if (after.status, after.count) == (Status::Created, 0) {
            return Ok(after);
        }
        Ok(Status::Unknown.into())
    }

    pub async fn execute(
        &mut self,
        bus: &mut Bridge,
        cmd: &Command,
        mode: Mode,
    ) -> Result<Outcome> {
        match mode {
            Mode::Calendar | Mode::Audio => return self.setting(bus, cmd, mode).await,
            Mode::Followup => return self.followup(bus, cmd).await,
            Mode::Tasks => {}
        }
        match cmd.op {
            Op::Status => return self.check(bus, cmd, Step::Status).await,
            Op::ListStatus => return self.check(bus, cmd, Step::ListStatus).await,
            Op::Search => {
                if self.matches(cmd) && matches!(self.phase, Phase::Check | Phase::Created(_)) {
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
            (Op::CreateList, Phase::Reviewed(_)) => self.write(bus, cmd, Step::CreateList).await,
            (Op::CreateBoth, Phase::Reviewed(_)) => {
                let note = self.write(bus, cmd, Step::Create).await?;
                if note.status != Status::Created {
                    return Ok(note);
                }
                self.write(bus, cmd, Step::CreateList).await
            }
            (Op::ResumeList, Phase::Created(Step::Status)) => {
                // A fresh confirmation can fill the missing leg, never replay a note.
                let list = self.check(bus, cmd, Step::ListStatus).await?;
                if list.status != Status::Missing {
                    return Ok(list);
                }
                let note = self.check(bus, cmd, Step::Status).await?;
                if note.status != Status::Created {
                    return Ok(note);
                }
                self.write(bus, cmd, Step::CreateList).await
            }
            (Op::Undo, Phase::Created(Step::Status)) => self.write(bus, cmd, Step::Undo).await,
            (Op::UndoList, Phase::Created(Step::ListStatus)) => {
                self.write(bus, cmd, Step::UndoList).await
            }
            (Op::UndoBoth, Phase::Created(Step::Status)) => {
                // The note has been verified. Verify the list before the first
                // compensation and recheck the note after the list is archived.
                let list = self.check(bus, cmd, Step::ListStatus).await?;
                if list.status == Status::Undone {
                    return Ok(Status::Changed.into());
                }
                if list.status != Status::Created {
                    return Ok(list);
                }
                let note = self.check(bus, cmd, Step::Status).await?;
                if note.status == Status::Undone {
                    return Ok(Status::Changed.into());
                }
                if note.status != Status::Created {
                    return Ok(note);
                }
                let undone = self.write(bus, cmd, Step::UndoList).await?;
                if undone.status != Status::Undone {
                    return Ok(undone);
                }
                let note = self.check(bus, cmd, Step::Status).await?;
                if note.status != Status::Created {
                    return Ok(note);
                }
                self.write(bus, cmd, Step::Undo).await
            }
            (Op::Create, Phase::Check | Phase::Created(Step::Status))
            | (Op::Undo, Phase::Check) => self.check(bus, cmd, Step::Status).await,
            (Op::CreateList, Phase::Check | Phase::Created(Step::ListStatus))
            | (Op::UndoList, Phase::Check) => self.check(bus, cmd, Step::ListStatus).await,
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
