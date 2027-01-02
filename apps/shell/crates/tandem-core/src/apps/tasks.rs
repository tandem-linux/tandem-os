//! Backend domain service for TandemOS `待办与提醒` (`tasks`) built-in application.
//!
//! Pure safe Rust (`#![forbid(unsafe_code)]`) providing:
//! - Full task & custom list data model (`TaskPriority`, `TaskSource`, `TaskItem`, `TaskStore`)
//! - Smart views (`TaskFilter`) with pure filtering, priority-first sorting, and live counts
//! - Atomic JSON persistence under `${XDG_DATA_HOME:-~/.local/share}/tandem/tasks.json`
//!   with curated welcome tasks created ONLY when the persistence file does not yet exist
//! - Bounded deletion undo stack (`deleted_stack`) for one-click / `Ctrl+Z` recovery
//! - Read-only interop scanner for TandemOS 4.1 checklist data directories
//!   (`${XDG_DATA_HOME:-~/.local/share}/tandem-checklist-*`)

use crate::files::home_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Default custom lists pre-populated in a fresh TandemOS task store.
pub const DEFAULT_LISTS: &[&str] = &["工作", "个人", "系统维护"];

/// Maximum number of deleted tasks retained in the undo stack.
pub const MAX_UNDO_DEPTH: usize = 50;

/// Prefix of TandemOS 4.1 third-party checklist provider directories.
const CHECKLIST_INTEROP_PREFIX: &str = "tandem-checklist-";

/// Task priority level ordered `Low < Medium < High`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Low,
    #[default]
    Medium,
    High,
}

impl TaskPriority {
    pub const ALL: &'static [TaskPriority] = &[Self::Low, Self::Medium, Self::High];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "低",
            Self::Medium => "中",
            Self::High => "高",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Low,
        }
    }
}

/// Origin of a task record (native local store vs TandemOS 4.1 checklist provider).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSource {
    #[default]
    Local,
    ChecklistInterop(String),
}

impl TaskSource {
    pub fn label(&self) -> String {
        match self {
            Self::Local => "本地待办".to_string(),
            Self::ChecklistInterop(provider) => format!("Checklist · {provider}"),
        }
    }
}

/// Single to-do / reminder item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskItem {
    pub id: u64,
    pub title: String,
    pub notes: String,
    pub list_name: String,
    pub priority: TaskPriority,
    /// Optional ISO calendar date (`YYYY-MM-DD`).
    pub due_date: Option<String>,
    pub completed: bool,
    pub starred: bool,
    pub created_epoch: u64,
    pub source: TaskSource,
}

impl TaskItem {
    /// Returns `true` when the task has a valid non-empty due date on or before `today_ymd`.
    pub fn is_due_today_or_overdue(&self, today_ymd: &str) -> bool {
        self.due_date
            .as_deref()
            .is_some_and(|due| !due.is_empty() && due <= today_ymd)
    }
}

/// Sidebar smart views and custom list filter selector.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TaskFilter {
    Today,
    Scheduled,
    Important,
    #[default]
    AllActive,
    Completed,
    List(String),
}

impl TaskFilter {
    pub fn title(&self) -> String {
        match self {
            Self::Today => "今天".to_string(),
            Self::Scheduled => "计划中".to_string(),
            Self::Important => "重要".to_string(),
            Self::AllActive => "全部待办".to_string(),
            Self::Completed => "已完成".to_string(),
            Self::List(name) => name.clone(),
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            Self::Today => "今日到期与已逾期的待办事项",
            Self::Scheduled => "已设定截止日期的计划任务",
            Self::Important => "已标星关注的重要事项",
            Self::AllActive => "所有未完成的待办事项",
            Self::Completed => "已归档完成的任务记录",
            Self::List(_) => "自定义清单分组视图",
        }
    }
}

/// Quick-add due date presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuePreset {
    #[default]
    None,
    Today,
    Tomorrow,
    ThisWeek,
}

impl DuePreset {
    pub const ALL: &'static [DuePreset] = &[Self::None, Self::Today, Self::Tomorrow, Self::ThisWeek];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无日期",
            Self::Today => "今天",
            Self::Tomorrow => "明天",
            Self::ThisWeek => "本周",
        }
    }

    /// Resolve the preset against `today_ymd` (`YYYY-MM-DD`) and ISO weekday (`1 = Mon ..= 7 = Sun`).
    pub fn resolve(self, today_ymd: &str, weekday_mon1: u8) -> Option<String> {
        match self {
            Self::None => None,
            Self::Today => parse_ymd(today_ymd).map(|_| today_ymd.to_string()),
            Self::Tomorrow => add_days_ymd(today_ymd, 1),
            Self::ThisWeek => {
                let days_until_sunday = i32::from(7_u8.saturating_sub(weekday_mon1.clamp(1, 7)));
                add_days_ymd(today_ymd, days_until_sunday)
            }
        }
    }
}

/// Visual urgency level for rendering due date pills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueUrgency {
    Overdue,
    Today,
    Tomorrow,
    Upcoming,
}

/// Aggregated badge counts for all smart views and custom lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskCounts {
    pub today: usize,
    pub scheduled: usize,
    pub important: usize,
    pub all_active: usize,
    pub completed: usize,
    pub total: usize,
    pub by_list: BTreeMap<String, usize>,
}

impl TaskCounts {
    /// Completion ratio in `0.0..=1.0`.
    pub fn completion_ratio(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.completed as f32 / self.total as f32
        }
    }
}

/// Undo stack entry capturing a deleted task and its former index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedTaskRecord {
    pub item: TaskItem,
    pub original_index: usize,
}

/// Read-only descriptor for a detected TandemOS 4.1 checklist data directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistInteropSource {
    pub provider_id: String,
    pub dir_name: String,
    pub path: PathBuf,
    pub has_database: bool,
    pub file_count: usize,
}

/// Persistent container for tasks, custom lists, ID counter, and in-memory undo stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskStore {
    pub lists: Vec<String>,
    pub tasks: Vec<TaskItem>,
    pub next_id: u64,
    #[serde(skip)]
    pub deleted_stack: Vec<DeletedTaskRecord>,
}

impl Default for TaskStore {
    fn default() -> Self {
        Self::empty()
    }
}

impl TaskStore {
    /// Empty store pre-seeded with the three standard TandemOS lists (`工作`, `个人`, `系统维护`).
    pub fn empty() -> Self {
        Self {
            lists: DEFAULT_LISTS.iter().map(|s| (*s).to_string()).collect(),
            tasks: Vec::new(),
            next_id: 1,
            deleted_stack: Vec::new(),
        }
    }

    /// Initial welcome dataset used ONLY when `tasks.json` does not exist yet.
    pub fn with_welcome_tasks(today_ymd: &str, weekday_mon1: u8) -> Self {
        let mut store = Self::empty();
        let tomorrow = DuePreset::Tomorrow.resolve(today_ymd, weekday_mon1);
        let this_week = DuePreset::ThisWeek.resolve(today_ymd, weekday_mon1);
        let now = current_epoch_secs();

        let seed = [
            (
                "整理本周 TandemOS 桌面工作区与项目文档",
                "按项目归档下载目录并确认待同步的重要文件",
                "工作",
                TaskPriority::High,
                Some(today_ymd.to_string()),
                false,
                true,
            ),
            (
                "检查系统更新与本地模型权重状态",
                "可在「软件中心」与「本地模型中心」中一键核验版本",
                "系统维护",
                TaskPriority::Medium,
                Some(today_ymd.to_string()),
                false,
                false,
            ),
            (
                "整理个人周计划并设置重点到期提醒",
                "点击任务右侧「发送提醒通知」即可推送桌面通知",
                "个人",
                TaskPriority::Medium,
                tomorrow,
                false,
                true,
            ),
            (
                "核查 SSH 密钥与核心配置备份",
                "确认 ~/.local/share/tandem 与密码密钥环处于最新状态",
                "系统维护",
                TaskPriority::High,
                this_week,
                false,
                false,
            ),
            (
                "熟悉待办快捷键：按 N 快速新建，Ctrl+Z 撤销删除",
                "勾选完成后任务会自动归入「已完成」智能视图",
                "个人",
                TaskPriority::Low,
                None,
                true,
                false,
            ),
        ];

        for (offset, (title, notes, list_name, priority, due_date, completed, starred)) in
            seed.into_iter().enumerate()
        {
            let id = store.next_id;
            store.next_id += 1;
            store.tasks.push(TaskItem {
                id,
                title: title.to_string(),
                notes: notes.to_string(),
                list_name: list_name.to_string(),
                priority,
                due_date,
                completed,
                starred,
                created_epoch: now.saturating_sub(5_u64.saturating_sub(offset as u64) * 60),
                source: TaskSource::Local,
            });
        }
        store
    }

    /// Add a custom list name if non-empty and not already present.
    pub fn add_list(&mut self, name: &str) -> Result<String, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("清单名称不能为空".to_string());
        }
        if self.lists.iter().any(|existing| existing == trimmed) {
            return Err(format!("清单「{trimmed}」已存在"));
        }
        let owned = trimmed.to_string();
        self.lists.push(owned.clone());
        Ok(owned)
    }

    /// Create and append a new task, returning the created item.
    pub fn add_task(
        &mut self,
        title: &str,
        list_name: &str,
        priority: TaskPriority,
        due_date: Option<String>,
        starred: bool,
    ) -> Result<TaskItem, String> {
        let trimmed_title = title.trim();
        if trimmed_title.is_empty() {
            return Err("待办标题不能为空".to_string());
        }
        let target_list = {
            let candidate = list_name.trim();
            if candidate.is_empty() {
                self.lists
                    .first()
                    .cloned()
                    .unwrap_or_else(|| DEFAULT_LISTS[0].to_string())
            } else {
                if !self.lists.iter().any(|l| l == candidate) {
                    self.lists.push(candidate.to_string());
                }
                candidate.to_string()
            }
        };
        let normalized_due = due_date
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty());

        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let item = TaskItem {
            id,
            title: trimmed_title.to_string(),
            notes: String::new(),
            list_name: target_list,
            priority,
            due_date: normalized_due,
            completed: false,
            starred,
            created_epoch: current_epoch_secs(),
            source: TaskSource::Local,
        };
        self.tasks.push(item.clone());
        Ok(item)
    }

    /// Update the notes field of an existing task.
    pub fn update_notes(&mut self, id: u64, notes: &str) -> bool {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            task.notes = notes.trim().to_string();
            true
        } else {
            false
        }
    }

    /// Toggle completion status of a task and return its new state.
    pub fn toggle_completed(&mut self, id: u64) -> Option<bool> {
        let task = self.tasks.iter_mut().find(|t| t.id == id)?;
        task.completed = !task.completed;
        Some(task.completed)
    }

    /// Toggle star/important status of a task and return its new state.
    pub fn toggle_starred(&mut self, id: u64) -> Option<bool> {
        let task = self.tasks.iter_mut().find(|t| t.id == id)?;
        task.starred = !task.starred;
        Some(task.starred)
    }

    /// Cycle task priority (`Low -> Medium -> High -> Low`) and return the new priority.
    pub fn cycle_priority(&mut self, id: u64) -> Option<TaskPriority> {
        let task = self.tasks.iter_mut().find(|t| t.id == id)?;
        task.priority = task.priority.next();
        Some(task.priority)
    }

    /// Delete a task by ID and push it onto `deleted_stack` for undo recovery.
    pub fn delete_task(&mut self, id: u64) -> Option<TaskItem> {
        let pos = self.tasks.iter().position(|t| t.id == id)?;
        let item = self.tasks.remove(pos);
        self.push_deleted(item.clone(), pos);
        Some(item)
    }

    /// Restore the most recently deleted task from `deleted_stack`.
    pub fn undo_delete(&mut self) -> Option<TaskItem> {
        let rec = self.deleted_stack.pop()?;
        if !rec.item.list_name.is_empty() && !self.lists.iter().any(|l| l == &rec.item.list_name) {
            self.lists.push(rec.item.list_name.clone());
        }
        let insert_idx = rec.original_index.min(self.tasks.len());
        self.next_id = self.next_id.max(rec.item.id.saturating_add(1));
        self.tasks.insert(insert_idx, rec.item.clone());
        Some(rec.item)
    }

    /// Remove all completed tasks, recording them onto `deleted_stack` for recovery.
    pub fn clear_completed(&mut self) -> usize {
        let mut removed = 0;
        let mut idx = 0;
        while idx < self.tasks.len() {
            if self.tasks[idx].completed {
                let item = self.tasks.remove(idx);
                self.push_deleted(item, idx);
                removed += 1;
            } else {
                idx += 1;
            }
        }
        removed
    }

    /// Look up a task by ID.
    pub fn find_task(&self, id: u64) -> Option<&TaskItem> {
        self.tasks.iter().find(|t| t.id == id)
    }

    /// Compute badge counts for smart views and custom lists.
    pub fn counts(&self, today_ymd: &str) -> TaskCounts {
        compute_counts(&self.tasks, &self.lists, today_ymd)
    }

    /// Return tasks matching `filter`, ordered by completion, priority, star, and due date.
    pub fn filtered_tasks(&self, filter: &TaskFilter, today_ymd: &str) -> Vec<TaskItem> {
        filter_tasks(&self.tasks, filter, today_ymd)
    }

    fn push_deleted(&mut self, item: TaskItem, original_index: usize) {
        self.deleted_stack.push(DeletedTaskRecord {
            item,
            original_index,
        });
        if self.deleted_stack.len() > MAX_UNDO_DEPTH {
            self.deleted_stack.remove(0);
        }
    }
}

/// Pure function computing counts across all smart views and custom lists.
pub fn compute_counts(tasks: &[TaskItem], lists: &[String], today_ymd: &str) -> TaskCounts {
    let mut counts = TaskCounts {
        total: tasks.len(),
        ..TaskCounts::default()
    };
    for list in lists {
        counts.by_list.entry(list.clone()).or_insert(0);
    }

    for task in tasks {
        if task.completed {
            counts.completed += 1;
            continue;
        }
        counts.all_active += 1;
        if task.is_due_today_or_overdue(today_ymd) {
            counts.today += 1;
        }
        if task.due_date.as_deref().is_some_and(|d| !d.is_empty()) {
            counts.scheduled += 1;
        }
        if task.starred {
            counts.important += 1;
        }
        *counts.by_list.entry(task.list_name.clone()).or_insert(0) += 1;
    }

    counts
}

/// Pure function filtering and sorting tasks for a given smart view or custom list.
///
/// Sorting order:
/// 1. Uncompleted tasks before completed tasks
/// 2. Higher priority first (`High > Medium > Low`)
/// 3. Starred tasks before unstarred tasks
/// 4. Earlier `due_date` first (`Some` before `None`)
/// 5. Newer `created_epoch` first, then `id` ascending for stability
pub fn filter_tasks(tasks: &[TaskItem], filter: &TaskFilter, today_ymd: &str) -> Vec<TaskItem> {
    let mut out: Vec<TaskItem> = tasks
        .iter()
        .filter(|task| match filter {
            TaskFilter::Today => !task.completed && task.is_due_today_or_overdue(today_ymd),
            TaskFilter::Scheduled => {
                !task.completed && task.due_date.as_deref().is_some_and(|d| !d.is_empty())
            }
            TaskFilter::Important => !task.completed && task.starred,
            TaskFilter::AllActive => !task.completed,
            TaskFilter::Completed => task.completed,
            TaskFilter::List(name) => task.list_name == *name,
        })
        .cloned()
        .collect();

    out.sort_by(|a, b| {
        a.completed
            .cmp(&b.completed)
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| b.starred.cmp(&a.starred))
            .then_with(|| compare_due_dates(a.due_date.as_deref(), b.due_date.as_deref()))
            .then_with(|| b.created_epoch.cmp(&a.created_epoch))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

fn compare_due_dates(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    match (a.filter(|s| !s.is_empty()), b.filter(|s| !s.is_empty())) {
        (Some(da), Some(db)) => da.cmp(db),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// Resolve `${XDG_DATA_HOME:-~/.local/share}`.
pub fn xdg_data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"))
}

/// Default JSON persistence location (`~/.local/share/tandem/tasks.json`).
pub fn default_tasks_path() -> PathBuf {
    xdg_data_home().join("tandem").join("tasks.json")
}

/// Load tasks from `path`.
///
/// Returns curated welcome tasks ONLY when `path` does not exist yet.
/// Existing files (including ones with an empty task list) are loaded verbatim.
pub fn load_tasks_from(path: &Path) -> Result<TaskStore, String> {
    match fs::read(path) {
        Ok(bytes) => {
            let mut loaded: TaskStore = serde_json::from_slice(&bytes)
                .map_err(|err| format!("无法解析待办文件 {}: {err}", path.display()))?;
            if loaded.lists.is_empty() {
                loaded.lists = DEFAULT_LISTS.iter().map(|s| (*s).to_string()).collect();
            }
            let mut max_id = 0_u64;
            for task in &loaded.tasks {
                max_id = max_id.max(task.id);
                if !task.list_name.is_empty() && !loaded.lists.iter().any(|l| l == &task.list_name)
                {
                    loaded.lists.push(task.list_name.clone());
                }
            }
            loaded.next_id = loaded.next_id.max(max_id.saturating_add(1)).max(1);
            Ok(loaded)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(
            TaskStore::with_welcome_tasks(&today_ymd(), today_weekday_mon1()),
        ),
        Err(err) => Err(format!("无法读取待办文件 {}: {err}", path.display())),
    }
}

/// Atomically persist `store` as pretty-printed JSON to `path`.
pub fn save_tasks_to(path: &Path, store: &TaskStore) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("无效的待办保存路径: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("无法创建目录 {}: {err}", parent.display()))?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|err| format!("无法创建临时待办文件: {err}"))?;
    let payload = serde_json::to_vec_pretty(store)
        .map_err(|err| format!("序列化待办数据失败: {err}"))?;
    tmp.write_all(&payload)
        .and_then(|_| tmp.write_all(b"\n"))
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|err| format!("写入临时待办文件失败: {err}"))?;
    tmp.persist(path)
        .map_err(|err| format!("保存待办文件 {} 失败: {}", path.display(), err.error))?;
    Ok(())
}

/// Scan `${XDG_DATA_HOME:-~/.local/share}` for TandemOS 4.1 checklist provider directories
/// (`tandem-checklist-*`) for read-only visibility badges.
pub fn scan_checklist_interop_dirs() -> Vec<ChecklistInteropSource> {
    scan_checklist_interop_dirs_in(&xdg_data_home())
}

/// Deterministic scanner operating on an explicit `data_home` directory (unit-testable).
pub fn scan_checklist_interop_dirs_in(data_home: &Path) -> Vec<ChecklistInteropSource> {
    let Ok(rd) = fs::read_dir(data_home) else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        let Some(provider_id) = dir_name
            .strip_prefix(CHECKLIST_INTEROP_PREFIX)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        let mut has_database = false;
        let mut file_count = 0_usize;
        if let Ok(inner_rd) = fs::read_dir(&path) {
            for child in inner_rd.flatten() {
                if child.file_type().is_ok_and(|ft| ft.is_file()) {
                    file_count += 1;
                    let name = child.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.ends_with(".sqlite3")
                        || name.ends_with(".sqlite")
                        || name.ends_with(".db")
                    {
                        has_database = true;
                    }
                }
            }
        }

        sources.push(ChecklistInteropSource {
            provider_id: provider_id.to_string(),
            dir_name,
            path,
            has_database,
            file_count,
        });
    }
    sources.sort_by(|a, b| a.provider_id.cmp(&b.provider_id));
    sources
}

/// Local calendar date formatted as `YYYY-MM-DD`.
pub fn today_ymd() -> String {
    gio::glib::DateTime::now_local()
        .and_then(|dt| dt.format("%Y-%m-%d"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "2026-01-01".to_string())
}

/// Local ISO weekday (`1 = Monday ..= 7 = Sunday`).
pub fn today_weekday_mon1() -> u8 {
    gio::glib::DateTime::now_local()
        .map(|dt| dt.day_of_week().clamp(1, 7) as u8)
        .unwrap_or(1)
}

/// Current UNIX timestamp in seconds.
pub fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Add `delta_days` to a `YYYY-MM-DD` date string using exact Gregorian calendar arithmetic.
pub fn add_days_ymd(ymd: &str, delta_days: i32) -> Option<String> {
    let (y, m, d) = parse_ymd(ymd)?;
    let shifted = days_from_civil(y, m, d) + i64::from(delta_days);
    let (ny, nm, nd) = civil_from_days(shifted);
    Some(format!("{ny:04}-{nm:02}-{nd:02}"))
}

/// Format a task's `due_date` into a concise Chinese relative label and urgency level.
pub fn format_due_badge(due_ymd: &str, today_ymd: &str) -> (String, DueUrgency) {
    if due_ymd < today_ymd {
        return (
            format!("已逾期 · {}", compact_date_label(due_ymd, today_ymd)),
            DueUrgency::Overdue,
        );
    }
    if due_ymd == today_ymd {
        return ("今天".to_string(), DueUrgency::Today);
    }
    if add_days_ymd(today_ymd, 1).as_deref() == Some(due_ymd) {
        return ("明天".to_string(), DueUrgency::Tomorrow);
    }
    (compact_date_label(due_ymd, today_ymd), DueUrgency::Upcoming)
}

/// Build the desktop notification `(summary, body)` payload for a task reminder.
pub fn format_reminder_notification(task: &TaskItem, today_ymd: &str) -> (String, String) {
    let summary = format!("待办提醒：{}", task.title);
    let mut parts = vec![
        format!("清单：{}", task.list_name),
        format!("优先级：{}", task.priority.label()),
    ];
    if let Some(due) = task.due_date.as_deref().filter(|d| !d.is_empty()) {
        let (badge, _) = format_due_badge(due, today_ymd);
        parts.push(format!("截止：{badge} ({due})"));
    }
    if !task.notes.is_empty() {
        parts.push(task.notes.clone());
    }
    (summary, parts.join(" · "))
}

fn compact_date_label(due_ymd: &str, today_ymd: &str) -> String {
    if let (Some((dy, dm, dd)), Some((ty, _, _))) = (parse_ymd(due_ymd), parse_ymd(today_ymd)) {
        if dy == ty {
            format!("{dm:02}-{dd:02}")
        } else {
            format!("{dy:04}-{dm:02}-{dd:02}")
        }
    } else {
        due_ymd.to_string()
    }
}

fn parse_ymd(ymd: &str) -> Option<(i32, u32, u32)> {
    let mut parts = ymd.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let max_day = days_in_month(year, month);
    if !(1..=max_day).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Howard Hinnant civil-to-serial-day conversion (1970-01-01 == 0).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Inverse of `days_from_civil`.
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crud_add_update_toggle_and_list_management() {
        let mut store = TaskStore::empty();
        assert_eq!(store.lists, vec!["工作", "个人", "系统维护"]);

        assert!(store.add_task("   ", "工作", TaskPriority::Low, None, false).is_err());
        assert!(store.add_list("  ").is_err());
        assert!(store.add_list("工作").is_err());

        let added_list = store.add_list("学习").unwrap();
        assert_eq!(added_list, "学习");
        assert!(store.lists.contains(&"学习".to_string()));

        let t1 = store
            .add_task(
                "阅读 Wayland 合成器设计文档",
                "学习",
                TaskPriority::Medium,
                Some("2027-01-05".to_string()),
                false,
            )
            .unwrap();
        assert_eq!(t1.id, 1);
        assert_eq!(t1.list_name, "学习");
        assert_eq!(t1.source, TaskSource::Local);
        assert!(!t1.completed);
        assert!(!t1.starred);

        assert!(store.update_notes(t1.id, "重点关注 layer-shell 与模糊协议"));
        assert_eq!(
            store.find_task(t1.id).unwrap().notes,
            "重点关注 layer-shell 与模糊协议"
        );

        assert_eq!(store.toggle_starred(t1.id), Some(true));
        assert_eq!(store.cycle_priority(t1.id), Some(TaskPriority::High));
        assert_eq!(store.cycle_priority(t1.id), Some(TaskPriority::Low));
        assert_eq!(store.toggle_completed(t1.id), Some(true));
        assert!(store.find_task(t1.id).unwrap().completed);
        assert_eq!(store.toggle_completed(t1.id), Some(false));
        assert!(!store.find_task(t1.id).unwrap().completed);
    }

    #[test]
    fn smart_filters_counts_and_priority_sorting() {
        let today = "2027-01-02";
        let mut store = TaskStore::empty();

        let low_today = store
            .add_task("低优先级今日任务", "个人", TaskPriority::Low, Some(today.into()), false)
            .unwrap();
        let high_overdue = store
            .add_task(
                "高优先级逾期任务",
                "工作",
                TaskPriority::High,
                Some("2027-01-01".into()),
                false,
            )
            .unwrap();
        let med_tomorrow_star = store
            .add_task(
                "中优先级明日标星任务",
                "工作",
                TaskPriority::Medium,
                Some("2027-01-03".into()),
                true,
            )
            .unwrap();
        let high_unscheduled = store
            .add_task("高优先级无日期任务", "系统维护", TaskPriority::High, None, true)
            .unwrap();
        let done_task = store
            .add_task("已完成任务", "工作", TaskPriority::High, Some(today.into()), true)
            .unwrap();
        store.toggle_completed(done_task.id);

        // Priority enum ordering
        assert!(TaskPriority::High > TaskPriority::Medium);
        assert!(TaskPriority::Medium > TaskPriority::Low);

        // Counts check
        let counts = store.counts(today);
        assert_eq!(counts.today, 2); // low_today + high_overdue (completed excluded)
        assert_eq!(counts.scheduled, 3); // low_today + high_overdue + med_tomorrow_star
        assert_eq!(counts.important, 2); // med_tomorrow_star + high_unscheduled
        assert_eq!(counts.all_active, 4);
        assert_eq!(counts.completed, 1);
        assert_eq!(counts.total, 5);
        assert_eq!(counts.by_list.get("工作"), Some(&2));
        assert_eq!(counts.by_list.get("个人"), Some(&1));
        assert_eq!(counts.by_list.get("系统维护"), Some(&1));
        assert!((counts.completion_ratio() - 0.2).abs() < 1e-6);

        // AllActive sorted by priority descending, then starred descending, then due date ascending
        let active = store.filtered_tasks(&TaskFilter::AllActive, today);
        let active_ids: Vec<u64> = active.iter().map(|t| t.id).collect();
        assert_eq!(
            active_ids,
            vec![
                high_unscheduled.id, // High + starred
                high_overdue.id,     // High + unstarred
                med_tomorrow_star.id, // Medium
                low_today.id,        // Low
            ]
        );

        // Today filter includes overdue + today, excludes tomorrow & completed
        let today_items = store.filtered_tasks(&TaskFilter::Today, today);
        assert_eq!(
            today_items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![high_overdue.id, low_today.id]
        );

        // List filter includes both active and completed in that list, active first
        let work_items = store.filtered_tasks(&TaskFilter::List("工作".into()), today);
        assert_eq!(
            work_items.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![high_overdue.id, med_tomorrow_star.id, done_task.id]
        );

        // Completed filter contains only done_task
        let completed_items = store.filtered_tasks(&TaskFilter::Completed, today);
        assert_eq!(completed_items.len(), 1);
        assert_eq!(completed_items[0].id, done_task.id);
    }

    #[test]
    fn undo_delete_restores_task_order_and_respects_stack_limit() {
        let mut store = TaskStore::empty();
        let t1 = store
            .add_task("任务一", "工作", TaskPriority::High, None, false)
            .unwrap();
        let t2 = store
            .add_task("任务二", "个人", TaskPriority::Medium, None, true)
            .unwrap();
        let t3 = store
            .add_task("任务三", "系统维护", TaskPriority::Low, None, false)
            .unwrap();

        let deleted = store.delete_task(t2.id).unwrap();
        assert_eq!(deleted.id, t2.id);
        assert_eq!(store.tasks.len(), 2);
        assert_eq!(store.deleted_stack.len(), 1);

        let restored = store.undo_delete().unwrap();
        assert_eq!(restored.id, t2.id);
        assert_eq!(
            store.tasks.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![t1.id, t2.id, t3.id]
        );
        assert!(store.undo_delete().is_none());

        // Clear completed pushes to undo stack and can be undone
        store.toggle_completed(t1.id);
        store.toggle_completed(t3.id);
        assert_eq!(store.clear_completed(), 2);
        assert_eq!(store.tasks.len(), 1);
        assert_eq!(store.deleted_stack.len(), 2);
        assert!(store.undo_delete().is_some());
        assert!(store.undo_delete().is_some());
        assert_eq!(store.tasks.len(), 3);

        // Exceeding MAX_UNDO_DEPTH drops the oldest undo entries
        let mut bounded = TaskStore::empty();
        for i in 0..(MAX_UNDO_DEPTH + 5) {
            let item = bounded
                .add_task(&format!("批量任务 {i}"), "工作", TaskPriority::Low, None, false)
                .unwrap();
            bounded.delete_task(item.id);
        }
        assert_eq!(bounded.deleted_stack.len(), MAX_UNDO_DEPTH);
    }

    #[test]
    fn json_persistence_round_trip_and_welcome_only_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tandem/tasks.json");

        // Missing file -> creates sensible welcome tasks
        let initial = load_tasks_from(&path).unwrap();
        assert!(!initial.tasks.is_empty());
        assert_eq!(initial.lists, vec!["工作", "个人", "系统维护"]);
        assert!(!path.exists(), "loading missing file must not silently create it");

        // Save custom store -> round-trip preserves exact data
        let mut custom = TaskStore::empty();
        custom.add_list("研发").unwrap();
        let task = custom
            .add_task(
                "完成待办模块单元测试",
                "研发",
                TaskPriority::High,
                Some("2027-01-10".into()),
                true,
            )
            .unwrap();
        custom.update_notes(task.id, "包含持久化与互通目录扫描测试");
        save_tasks_to(&path, &custom).unwrap();

        let reloaded = load_tasks_from(&path).unwrap();
        assert_eq!(reloaded.lists, custom.lists);
        assert_eq!(reloaded.tasks, custom.tasks);
        assert_eq!(reloaded.next_id, custom.next_id);

        // Existing file with empty tasks must NOT inject welcome tasks
        let empty = TaskStore::empty();
        save_tasks_to(&path, &empty).unwrap();
        let reloaded_empty = load_tasks_from(&path).unwrap();
        assert!(reloaded_empty.tasks.is_empty());
    }

    #[test]
    fn date_arithmetic_presets_due_badges_and_reminder_payload() {
        assert_eq!(add_days_ymd("2024-02-28", 1).as_deref(), Some("2024-02-29"));
        assert_eq!(add_days_ymd("2024-02-29", 1).as_deref(), Some("2024-03-01"));
        assert_eq!(add_days_ymd("2026-12-31", 1).as_deref(), Some("2027-01-01"));
        assert_eq!(add_days_ymd("2027-02-30", 1), None);

        // 2027-01-02 is Saturday (weekday 6) -> Sunday is 2027-01-03
        assert_eq!(
            DuePreset::Today.resolve("2027-01-02", 6).as_deref(),
            Some("2027-01-02")
        );
        assert_eq!(
            DuePreset::Tomorrow.resolve("2027-01-02", 6).as_deref(),
            Some("2027-01-03")
        );
        assert_eq!(
            DuePreset::ThisWeek.resolve("2027-01-02", 6).as_deref(),
            Some("2027-01-03")
        );
        assert_eq!(
            DuePreset::ThisWeek.resolve("2027-01-04", 1).as_deref(),
            Some("2027-01-10")
        );

        let (overdue_text, overdue_urg) = format_due_badge("2027-01-01", "2027-01-02");
        assert_eq!(overdue_urg, DueUrgency::Overdue);
        assert!(overdue_text.contains("已逾期"));

        let (today_text, today_urg) = format_due_badge("2027-01-02", "2027-01-02");
        assert_eq!(today_text, "今天");
        assert_eq!(today_urg, DueUrgency::Today);

        let (tmr_text, tmr_urg) = format_due_badge("2027-01-03", "2027-01-02");
        assert_eq!(tmr_text, "明天");
        assert_eq!(tmr_urg, DueUrgency::Tomorrow);

        let (future_text, future_urg) = format_due_badge("2027-01-15", "2027-01-02");
        assert_eq!(future_text, "01-15");
        assert_eq!(future_urg, DueUrgency::Upcoming);

        let sample = TaskItem {
            id: 7,
            title: "提交版本发布检查表".into(),
            notes: "核对校验和".into(),
            list_name: "工作".into(),
            priority: TaskPriority::High,
            due_date: Some("2027-01-02".into()),
            completed: false,
            starred: true,
            created_epoch: 100,
            source: TaskSource::ChecklistInterop("net.example.Travel".into()),
        };
        assert_eq!(sample.source.label(), "Checklist · net.example.Travel");
        let (summary, body) = format_reminder_notification(&sample, "2027-01-02");
        assert!(summary.contains("提交版本发布检查表"));
        assert!(body.contains("优先级：高"));
        assert!(body.contains("核对校验和"));
    }

    #[test]
    fn scans_tandem_checklist_interop_directories_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let data_home = dir.path();

        // Ignored entries: regular file, unrelated dir, empty suffix dir
        fs::write(data_home.join("tandem-checklist-file"), b"not-a-dir").unwrap();
        fs::create_dir(data_home.join("tandem-inbox")).unwrap();
        fs::create_dir(data_home.join("tandem-checklist-")).unwrap();

        // Two valid checklist provider directories
        let travel = data_home.join("tandem-checklist-net.example.Travel");
        fs::create_dir(&travel).unwrap();
        fs::write(travel.join("inbox.sqlite3"), b"sqlite-placeholder").unwrap();
        fs::write(travel.join("manifest.json"), b"{}").unwrap();

        let notes = data_home.join("tandem-checklist-com.acme.Docs");
        fs::create_dir(&notes).unwrap();
        fs::write(notes.join("state.json"), b"{}").unwrap();

        let found = scan_checklist_interop_dirs_in(data_home);
        assert_eq!(found.len(), 2);

        assert_eq!(found[0].provider_id, "com.acme.Docs");
        assert!(!found[0].has_database);
        assert_eq!(found[0].file_count, 1);

        assert_eq!(found[1].provider_id, "net.example.Travel");
        assert!(found[1].has_database);
        assert_eq!(found[1].file_count, 2);
    }
}
