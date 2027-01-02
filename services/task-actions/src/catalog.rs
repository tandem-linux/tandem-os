//! Independent resident provider registrations share the desktop pipe.
//! Only opaque task references pass through ACI. The actual selection, title,
//! text, search query and any authority to change a note stay inside the desktop host.
use aci_sdk::{ActionDetail, Client, Effect, Manifest, Scope};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::collections::HashMap;

pub const INDEX: &str = "org.tandem.Index";
pub const REVIEW: &str = "org.tandem.Review";
pub const NOTES: &str = "org.tandem.Notes";
pub const LISTS: &str = "org.tandem.Lists";
const CALENDAR: &str = "org.tandem.Calendar";
const AUDIO: &str = "org.tandem.Audio";

/// Select both the manager policy and its resident providers before starting
/// the session. A pipe command can never change the selected catalog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Tasks,
    Calendar,
    Audio,
    Followup,
}

impl Mode {
    pub fn apps(self) -> &'static [&'static str] {
        match self {
            Self::Tasks => &[INDEX, REVIEW, NOTES, LISTS],
            Self::Calendar => &[CALENDAR],
            Self::Audio => &[AUDIO],
            Self::Followup => &[LISTS],
        }
    }

    fn includes(self, step: Step) -> bool {
        match self {
            Self::Followup => matches!(step, Step::ListStatus | Step::CreateList),
            _ => self.apps().contains(&step.contract().0),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Step {
    Search,
    Review,
    Create,
    Status,
    Undo,
    CreateList,
    ListStatus,
    UndoList,
    PreviewReminder,
    CreateReminder,
    ReminderStatus,
    UndoReminder,
    PreviewVolume,
    ApplyVolume,
    VolumeStatus,
    UndoVolume,
}

impl Step {
    const ALL: [Self; 16] = [
        Self::Search,
        Self::Review,
        Self::Create,
        Self::Status,
        Self::Undo,
        Self::CreateList,
        Self::ListStatus,
        Self::UndoList,
        Self::PreviewReminder,
        Self::CreateReminder,
        Self::ReminderStatus,
        Self::UndoReminder,
        Self::PreviewVolume,
        Self::ApplyVolume,
        Self::VolumeStatus,
        Self::UndoVolume,
    ];

    pub fn contract(self) -> (&'static str, &'static str, Effect) {
        match self {
            Self::Search => (INDEX, "search", Effect::Read),
            Self::Review => (REVIEW, "show", Effect::Write),
            Self::Create => (NOTES, "create_draft", Effect::Write),
            Self::Status => (NOTES, "get_status", Effect::Read),
            Self::Undo => (NOTES, "undo", Effect::Write),
            Self::CreateList => (LISTS, "create", Effect::Write),
            Self::ListStatus => (LISTS, "get_status", Effect::Read),
            Self::UndoList => (LISTS, "undo", Effect::Write),
            Self::PreviewReminder => (CALENDAR, "preview_reminder", Effect::Read),
            Self::CreateReminder => (CALENDAR, "create_reminder", Effect::Write),
            Self::ReminderStatus => (CALENDAR, "get_status", Effect::Read),
            Self::UndoReminder => (CALENDAR, "undo_reminder", Effect::Write),
            Self::PreviewVolume => (AUDIO, "preview_volume", Effect::Read),
            Self::ApplyVolume => (AUDIO, "apply_volume", Effect::Write),
            Self::VolumeStatus => (AUDIO, "get_status", Effect::Read),
            Self::UndoVolume => (AUDIO, "undo_volume", Effect::Write),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::PreviewReminder => "核对桌面上的本机日历提醒草稿，不写入日历。",
            Self::CreateReminder => "用户确认后，按已核对的任务编号和版本创建一条本机提醒。",
            Self::ReminderStatus => "只核对指定任务的提醒状态，不读取其他日历项。",
            Self::UndoReminder => "用户确认后，撤销指定任务创建且未被接管的提醒。",
            Self::PreviewVolume => "在桌面核对本次音量调整草稿，保留当前音量。",
            Self::ApplyVolume => "用户确认后在桌面应用一次已核对的音量调整。",
            Self::VolumeStatus => "由桌面核实本次调整或撤销的结果。",
            Self::UndoVolume => "用户确认后撤销本次调整，设备或音量已变化时停止。",
            _ => "",
        }
    }

    pub fn wire(self) -> String {
        let (app, method, _) = self.contract();
        format!(
            "{}.{}",
            app.trim_start_matches("org.tandem.").to_ascii_lowercase(),
            method
        )
    }
}

pub fn manifest(mode: Mode, app: &str) -> Result<Manifest> {
    ensure!(mode.apps().contains(&app));
    let maximum = if matches!(app, CALENDAR | AUDIO) {
        1
    } else {
        u32::MAX
    };
    let actions = Step::ALL
        .into_iter()
        .filter(|step| mode.includes(*step))
        .filter_map(|step| {
            let (provider, id, effect) = step.contract();
            (provider == app).then(|| json!({
            "id": id, "name": step.wire(), "description": step.description(), "version": 1, "effect": effect,
            "input": {
                "type":"object","additionalProperties":false,"required":["task","revision"],
                "properties":{"task":{"type":"string"},"revision":{"type":"string"}}
            },
            "output": {
                "type":"object","additionalProperties":false,"required":["status","count"],
                "properties":{
                    "status":{"type":"string","enum":["ok","empty","stale","denied","cancelled",
                            "failed","created","undone","missing","changed","unknown"]},
                    "count":{"type":"integer","minimum":0,"maximum":maximum}
                }
            }
        }))
        })
        .collect::<Vec<_>>();
    let m: Manifest = serde_json::from_value(json!({"id":app, "name":app, "actions":actions}))?;
    m.validate()?;
    Ok(m)
}

/// Resolve a closed set of actions once. Each later request is bound to the
/// discovered generation, so an application restart requires a fresh session.
pub async fn discover(client: &Client, mode: Mode) -> Result<HashMap<Step, ActionDetail>> {
    let apps = mode.apps();
    let grant = client.access().await?;
    ensure!(grant.can_read && grant.can_write && grant.source == "executable");
    loop {
        let visible = client.search_apps("").await?;
        ensure!(visible.iter().all(|app| apps.contains(&app.id.as_str())));
        if visible.len() == apps.len() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }
    let mut catalog = HashMap::new();
    for step in Step::ALL {
        let (app, id, effect) = step.contract();
        if !mode.includes(step) {
            continue;
        }
        let detail = client.describe_action(app, id).await?;
        ensure!(detail.app_id == app && detail.action_id == id && detail.version == 1);
        ensure!(detail.scope == Scope::Global && detail.effect == effect);
        catalog.insert(step, detail);
    }
    if let [app] = apps {
        let expected = manifest(mode, app)?;
        ensure!(client.list_actions(app).await?.len() == expected.actions.len());
        let generation = &catalog.values().next().context("empty catalog")?.generation;
        for action in expected.actions {
            let found = catalog.values().find(|d| d.action_id == action.id);
            ensure!(found.is_some_and(|d| &d.generation == generation
                && d.input == action.input
                && d.output == action.output));
        }
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contracts_expose_only_typed_task_references() -> Result<()> {
        let mut total = 0;
        for &app in Mode::Tasks.apps() {
            let m = manifest(Mode::Tasks, app)?;
            for a in &m.actions {
                total += 1;
                m.check_value(&a.input, &json!({"task":"t","revision":"r"}))?;
                assert!(
                    m.check_value(&a.input, &json!({"task":"t","revision":"r","body":"x"}))
                        .is_err()
                );
                assert!(
                    m.check_value(&a.output, &json!({"status":"ok","count":0,"path":"x"}))
                        .is_err()
                );
            }
        }
        assert_eq!(total, 8);
        Ok(())
    }

    #[test]
    fn calendar_exposes_no_schedule_or_task_content() -> Result<()> {
        assert_eq!(Mode::Calendar.apps(), [CALENDAR]);
        assert!(!Mode::Tasks.apps().contains(&CALENDAR));
        let m = manifest(Mode::Calendar, CALENDAR)?;
        assert_eq!(m.actions.len(), 4);
        for a in &m.actions {
            assert!(!a.description.is_empty());
            m.check_value(&a.input, &json!({"task":"t","revision":"r"}))?;
            for key in ["text", "date", "time", "approved"] {
                let mut extra = json!({"task":"t","revision":"r"});
                extra[key] = json!("x");
                assert!(m.check_value(&a.input, &extra).is_err());
            }
            assert!(
                m.check_value(&a.output, &json!({"status":"created","count":2}))
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn audio_exposes_no_settings_or_approval() -> Result<()> {
        assert_eq!(Mode::Audio.apps(), [AUDIO]);
        for mode in [Mode::Tasks, Mode::Calendar, Mode::Followup] {
            assert!(manifest(mode, AUDIO).is_err());
            for app in mode.apps() {
                assert!(manifest(Mode::Audio, app).is_err());
            }
        }
        let m = manifest(Mode::Audio, AUDIO)?;
        assert_eq!(m.actions.len(), 4);
        for a in &m.actions {
            assert!(!a.description.is_empty());
            let ids = json!({"task":"t","revision":"r"});
            m.check_value(&a.input, &ids)?;
            for key in ["device", "volume", "muted", "approved"] {
                let mut extra = ids.clone();
                extra[key] = json!("x");
                assert!(m.check_value(&a.input, &extra).is_err());
            }
            assert!(
                m.check_value(&a.output, &json!({"status":"ok","count":2}))
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn followup_reuses_just_two_list_actions() -> Result<()> {
        assert_eq!(Mode::Followup.apps(), [LISTS]);
        for app in [INDEX, REVIEW, NOTES, CALENDAR] {
            assert!(manifest(Mode::Followup, app).is_err());
        }
        let limited = manifest(Mode::Followup, LISTS)?;
        let mut original = manifest(Mode::Tasks, LISTS)?;
        original.actions.retain(|a| a.id != "undo");
        assert_eq!(limited.actions.len(), 2);
        assert_eq!(json!(limited), json!(original));
        Ok(())
    }
}
