//! Backend domain service for TandemOS `AI 任务中心` (`assistant`).
//!
//! Aligned with `tandem-os/ARCHITECTURE.md`:
//! - Approve-before-execute structured intent planning (`plan_user_intent`)
//! - Explicit risk levels (`ReadOnly`, `ConfirmWrite`, `SystemAction`) and
//!   bounded permission scopes (`window`, `files`, `audio`, `tasks`, `capture`, `theme`)
//! - Hard safety-boundary rejection for destructive disk operations, arbitrary
//!   shell execution, privilege escalation, and bulk credential exfiltration
//! - Persistent task receipts & reverse-order (LIFO) undo history under
//!   `~/.local/share/tandem/assistant-receipts.json`
//! - Live TandemOS 4.1 runtime socket detection (`tandem-compositor`,
//!   `tandem-indexd.sock`, `tandem-wish-gateway.sock`)

use crate::{
    compositor,
    files::{self, format_bytes, home_dir},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_STORED_RECEIPTS: usize = 120;

/// Risk classification displayed as a trust-anchor pill on every plan step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    ReadOnly,
    ConfirmWrite,
    SystemAction,
}

impl RiskLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "只读检查",
            Self::ConfirmWrite => "需确认写入",
            Self::SystemAction => "系统动作",
        }
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            Self::ReadOnly => "READ",
            Self::ConfirmWrite => "WRITE",
            Self::SystemAction => "SYS",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::ReadOnly => 0,
            Self::ConfirmWrite => 1,
            Self::SystemAction => 2,
        }
    }
}

/// Bounded ACI-aligned permission scopes requested by an intent plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    Window,
    Files,
    Audio,
    Tasks,
    Capture,
    Theme,
}

impl PermissionScope {
    pub fn key(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Files => "files",
            Self::Audio => "audio",
            Self::Tasks => "tasks",
            Self::Capture => "capture",
            Self::Theme => "theme",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Window => "窗口管理",
            Self::Files => "文件系统",
            Self::Audio => "音频控制",
            Self::Tasks => "待办与提醒",
            Self::Capture => "屏幕捕获",
            Self::Theme => "外观主题",
        }
    }
}

/// Typed, bounded action executed only after explicit user approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepAction {
    InspectWindows,
    ToggleTiling,
    InspectDirectory { target: String },
    OrganizeDownloads,
    SearchScreenshots { query: String },
    PrefixFilesPreview { prefix: String },
    CreateTask {
        title: String,
        reminder: Option<String>,
    },
    SetVolume { percent: u8 },
    SetTheme { dark: Option<bool> },
    CaptureScreenshot,
    InspectSystemStatus,
}

/// One ordered step inside a structured `TaskPlan`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    pub step_index: usize,
    pub title: String,
    pub detail: String,
    pub risk: RiskLevel,
    pub scope: PermissionScope,
    pub reversible: bool,
    pub undo_hint: String,
    pub action: StepAction,
}

/// Planner safety verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "reason", rename_all = "snake_case")]
pub enum PlanVerdict {
    Ready,
    Rejected(String),
}

/// Structured, approve-before-execute task plan generated from a natural prompt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPlan {
    pub prompt: String,
    pub title: String,
    pub summary: String,
    pub verdict: PlanVerdict,
    pub steps: Vec<PlanStep>,
    pub scopes: Vec<PermissionScope>,
    pub highest_risk: RiskLevel,
    pub reversible: bool,
    pub undo_summary: String,
}

/// Lifecycle state of a persisted task receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    PendingApproval,
    Executed,
    Undone,
    Rejected,
}

impl ReceiptStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::PendingApproval => "待审批",
            Self::Executed => "已执行",
            Self::Undone => "已撤销",
            Self::Rejected => "已拒绝",
        }
    }
}

/// Recorded file relocation pair used for lossless reverse-order file undo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMoveRecord {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Concrete reverse operation captured when an approved step mutates state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UndoOperation {
    ToggleTiling,
    RestoreVolume { percent: u8 },
    RestoreTheme { theme_id: String },
    RemoveAssistantTask { task_id: String },
    RestoreMovedFiles { moves: Vec<FileMoveRecord> },
}

/// Persisted receipt record for auditability, approval tracking, and reverse undo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskReceipt {
    pub id: String,
    pub prompt: String,
    pub title: String,
    pub summary: String,
    pub steps: Vec<PlanStep>,
    pub scopes: Vec<PermissionScope>,
    pub highest_risk: RiskLevel,
    pub status: ReceiptStatus,
    pub created_epoch: u64,
    #[serde(default)]
    pub executed_epoch: Option<u64>,
    #[serde(default)]
    pub undone_epoch: Option<u64>,
    pub reversible: bool,
    pub undo_summary: String,
    #[serde(default)]
    pub execution_notes: Vec<String>,
    #[serde(default)]
    pub undo_ops: Vec<UndoOperation>,
}

/// Persistent JSON receipt store (`~/.local/share/tandem/assistant-receipts.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReceiptStore {
    pub receipts: Vec<TaskReceipt>,
    #[serde(default)]
    next_seq: u64,
}

impl ReceiptStore {
    pub fn default_path() -> PathBuf {
        tandem_data_dir().join("assistant-receipts.json")
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        write_json_atomic(path, self)
    }

    /// Record a newly generated plan as either `PendingApproval` or `Rejected`.
    pub fn enqueue_plan(&mut self, plan: TaskPlan, now_epoch: u64) -> TaskReceipt {
        self.next_seq = self.next_seq.saturating_add(1);
        let id = format!("task-{now_epoch}-{:06}", self.next_seq);
        let (status, execution_notes, reversible) = match &plan.verdict {
            PlanVerdict::Ready => (ReceiptStatus::PendingApproval, Vec::new(), plan.reversible),
            PlanVerdict::Rejected(reason) => (
                ReceiptStatus::Rejected,
                vec![reason.clone()],
                false,
            ),
        };
        let receipt = TaskReceipt {
            id,
            prompt: plan.prompt,
            title: plan.title,
            summary: plan.summary,
            steps: plan.steps,
            scopes: plan.scopes,
            highest_risk: plan.highest_risk,
            status,
            created_epoch: now_epoch,
            executed_epoch: None,
            undone_epoch: None,
            reversible,
            undo_summary: plan.undo_summary,
            execution_notes,
            undo_ops: Vec::new(),
        };
        self.receipts.insert(0, receipt.clone());
        if self.receipts.len() > MAX_STORED_RECEIPTS {
            self.receipts.truncate(MAX_STORED_RECEIPTS);
        }
        receipt
    }

    /// Transition a `PendingApproval` receipt to `Executed` after safe execution.
    pub fn approve_and_mark_executed(
        &mut self,
        id: &str,
        now_epoch: u64,
        notes: Vec<String>,
        undo_ops: Vec<UndoOperation>,
    ) -> Result<&TaskReceipt, String> {
        let Some(receipt) = self.receipts.iter_mut().find(|r| r.id == id) else {
            return Err(format!("未找到回执 {id}"));
        };
        if receipt.status != ReceiptStatus::PendingApproval {
            return Err(format!(
                "回执当前状态为「{}」，无法再次审批执行",
                receipt.status.label()
            ));
        }
        receipt.status = ReceiptStatus::Executed;
        receipt.executed_epoch = Some(now_epoch);
        receipt.execution_notes = notes;
        if receipt.reversible && undo_ops.is_empty() {
            // If a theoretically reversible plan produced zero concrete mutations
            // (e.g., an already clean Downloads directory), keep undo_ops empty
            // and mark non-reversible so users are not shown a no-op undo button.
            receipt.reversible = false;
            receipt.undo_summary = "本次执行未产生可回滚变更，无需撤销".into();
        }
        receipt.undo_ops = undo_ops;
        Ok(receipt)
    }

    /// Reject or cancel a `PendingApproval` receipt without executing any step.
    pub fn reject_pending(&mut self, id: &str, reason: &str) -> Result<&TaskReceipt, String> {
        let Some(receipt) = self.receipts.iter_mut().find(|r| r.id == id) else {
            return Err(format!("未找到待审批方案 {id}"));
        };
        if receipt.status != ReceiptStatus::PendingApproval {
            return Err(format!(
                "回执当前状态为「{}」，无法拒绝",
                receipt.status.label()
            ));
        }
        receipt.status = ReceiptStatus::Rejected;
        receipt.reversible = false;
        receipt.execution_notes.push(reason.to_string());
        Ok(receipt)
    }

    /// Mark an `Executed` reversible receipt as `Undone` and return its undo
    /// operations in strict reverse (LIFO) execution order.
    pub fn undo_receipt(
        &mut self,
        id: &str,
        now_epoch: u64,
        undo_note: String,
    ) -> Result<Vec<UndoOperation>, String> {
        let Some(receipt) = self.receipts.iter_mut().find(|r| r.id == id) else {
            return Err(format!("未找到回执 {id}"));
        };
        if receipt.status != ReceiptStatus::Executed {
            return Err(format!(
                "回执当前状态为「{}」，仅支持撤销已执行任务",
                receipt.status.label()
            ));
        }
        if !receipt.reversible {
            return Err("该任务回执不包含可自动撤销的状态变更".into());
        }
        receipt.status = ReceiptStatus::Undone;
        receipt.undone_epoch = Some(now_epoch);
        if !undo_note.trim().is_empty() {
            receipt.execution_notes.push(undo_note);
        }
        let reversed: Vec<UndoOperation> = receipt.undo_ops.iter().rev().cloned().collect();
        Ok(reversed)
    }

    /// Reverse-undo the most recently executed reversible receipt.
    pub fn undo_latest_executed(
        &mut self,
        now_epoch: u64,
    ) -> Result<(String, Vec<UndoOperation>), String> {
        let target_id = self
            .receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::Executed && r.reversible)
            .max_by_key(|r| (r.executed_epoch.unwrap_or(r.created_epoch), r.id.clone()))
            .map(|r| r.id.clone())
            .ok_or_else(|| "当前没有可逆序撤销的已执行任务".to_string())?;
        let ops = self.undo_receipt(&target_id, now_epoch, "已按逆序撤销最近一项已执行操作".into())?;
        Ok((target_id, ops))
    }

    pub fn pending_receipts(&self) -> Vec<&TaskReceipt> {
        self.receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::PendingApproval)
            .collect()
    }

    pub fn history_receipts(&self) -> Vec<&TaskReceipt> {
        self.receipts
            .iter()
            .filter(|r| r.status != ReceiptStatus::PendingApproval)
            .collect()
    }

    pub fn pending_count(&self) -> usize {
        self.receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::PendingApproval)
            .count()
    }

    pub fn undoable_count(&self) -> usize {
        self.receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::Executed && r.reversible)
            .count()
    }

    pub fn executed_count(&self) -> usize {
        self.receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::Executed)
            .count()
    }

    pub fn undone_count(&self) -> usize {
        self.receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::Undone)
            .count()
    }

    pub fn rejected_count(&self) -> usize {
        self.receipts
            .iter()
            .filter(|r| r.status == ReceiptStatus::Rejected)
            .count()
    }

    pub fn get(&self, id: &str) -> Option<&TaskReceipt> {
        self.receipts.iter().find(|r| r.id == id)
    }
}

/// One-click Chinese quick-intent template chip shown in the Planner view.
#[derive(Clone, Copy, Debug)]
pub struct QuickTemplate {
    pub label: &'static str,
    pub category: &'static str,
    pub prompt: &'static str,
}

pub fn quick_intent_templates() -> &'static [QuickTemplate] {
    &[
        QuickTemplate {
            label: "左右分屏",
            category: "窗口",
            prompt: "左右分屏并整理窗口",
        },
        QuickTemplate {
            label: "整理下载目录",
            category: "文件",
            prompt: "整理下载目录",
        },
        QuickTemplate {
            label: "音量调至 30%",
            category: "音频",
            prompt: "把音量调到 30%",
        },
        QuickTemplate {
            label: "切换深色主题",
            category: "主题",
            prompt: "切换深色主题",
        },
        QuickTemplate {
            label: "创建待办提醒",
            category: "待办",
            prompt: "创建待办：明天上午 10:00 复核发布清单",
        },
        QuickTemplate {
            label: "截屏并检查状态",
            category: "系统",
            prompt: "截屏并检查系统状态",
        },
    ]
}

/// Rule-based Chinese & English intent planner aligned with TandemOS safety boundaries.
pub fn plan_user_intent(prompt: &str) -> TaskPlan {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return rejected_plan(
            "",
            "未提供任务意图",
            "请输入具体的任务意图，例如“把音量调到 30%”、“左右分屏”或“整理下载目录”。",
        );
    }

    let lower = trimmed.to_ascii_lowercase();
    let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();

    if let Some(reason) = detect_unsafe_intent(&lower, &compact) {
        return rejected_plan(trimmed, "安全边界已拦截", &reason);
    }

    let mut steps: Vec<PlanStep> = Vec::new();
    let mut topic_labels: Vec<&'static str> = Vec::new();

    // 1. Window layout / tiling
    if contains_any(
        &lower,
        &compact,
        &[
            "左右分屏",
            "分屏",
            "切换平铺",
            "平铺",
            "整理窗口",
            "窗口布局",
            "tile",
            "tiling",
            "splitwindow",
            "split screen",
            "arrange window",
        ],
    ) {
        topic_labels.push("窗口布局");
        steps.push(PlanStep {
            step_index: 0,
            title: "读取当前工作区与窗口状态".into(),
            detail: "通过 Wayland 合成器只读 IPC 确认当前平铺状态与可见窗口数量。".into(),
            risk: RiskLevel::ReadOnly,
            scope: PermissionScope::Window,
            reversible: false,
            undo_hint: "只读检查，无需撤销".into(),
            action: StepAction::InspectWindows,
        });
        steps.push(PlanStep {
            step_index: 0,
            title: "切换工作区平铺 / 左右分屏布局".into(),
            detail: "向 tandem-compositor 发送 ToggleTiling 指令，使当前工作区窗口按平铺规则排布。".into(),
            risk: RiskLevel::SystemAction,
            scope: PermissionScope::Window,
            reversible: true,
            undo_hint: "再次切换工作区平铺模式以恢复原窗口排布".into(),
            action: StepAction::ToggleTiling,
        });
    }

    // 2. File organization: downloads
    if contains_any(
        &lower,
        &compact,
        &[
            "整理下载",
            "清理下载",
            "归类下载",
            "organize downloads",
            "sort downloads",
            "clean downloads",
        ],
    ) {
        topic_labels.push("整理下载目录");
        steps.push(PlanStep {
            step_index: 0,
            title: "扫描 ~/Downloads 文件与体积分布".into(),
            detail: "只读统计顶层非隐藏文件类型与大小，跳过隐藏文件与现有子目录。".into(),
            risk: RiskLevel::ReadOnly,
            scope: PermissionScope::Files,
            reversible: false,
            undo_hint: "只读检查，无需撤销".into(),
            action: StepAction::InspectDirectory {
                target: "Downloads".into(),
            },
        });
        steps.push(PlanStep {
            step_index: 0,
            title: "按文件类型归档至 ~/Downloads/Tandem整理".into(),
            detail: "采用防覆盖碰撞策略移动顶层文件至分类子目录，并逐项记录原路径用于逆序还原。".into(),
            risk: RiskLevel::ConfirmWrite,
            scope: PermissionScope::Files,
            reversible: true,
            undo_hint: "按逆序将本次移动的文件还原回 ~/Downloads 原路径并清理空分类目录".into(),
            action: StepAction::OrganizeDownloads,
        });
    }

    // 3. File search: screenshots (distinguished from taking a screenshot)
    let wants_screenshot_search = contains_any(
        &lower,
        &compact,
        &[
            "查找截图",
            "搜索截图",
            "找截图",
            "查看截图",
            "查找截屏",
            "搜索截屏",
            "find screenshot",
            "search screenshot",
            "list screenshot",
        ],
    );
    if wants_screenshot_search {
        topic_labels.push("查找截图");
        let query = extract_screenshot_query(trimmed);
        steps.push(PlanStep {
            step_index: 0,
            title: "检索 ~/Pictures/Screenshots 与图片目录".into(),
            detail: if query.is_empty() {
                "按修改时间倒序查找最近的本机截屏文件（只读，不修改原文件）。".into()
            } else {
                format!("在截屏目录中按关键词「{query}」检索匹配图片（只读）。")
            },
            risk: RiskLevel::ReadOnly,
            scope: PermissionScope::Files,
            reversible: false,
            undo_hint: "只读检索，无需撤销".into(),
            action: StepAction::SearchScreenshots { query },
        });
    }

    // 4. File prefix rename preview (respecting TandemOS foreground-selection boundary)
    if contains_any(
        &lower,
        &compact,
        &[
            "文件加前缀",
            "加前缀",
            "批量前缀",
            "rename prefix",
            "add prefix",
            "prefix files",
        ],
    ) {
        topic_labels.push("文件加前缀复核");
        let prefix = parse_file_prefix(trimmed);
        steps.push(PlanStep {
            step_index: 0,
            title: "检查目标目录待改名文件与重名冲突".into(),
            detail: "只读扫描 ~/Downloads 顶层文件，核验前缀命名规则，确保不越权改写未绑定选区。".into(),
            risk: RiskLevel::ReadOnly,
            scope: PermissionScope::Files,
            reversible: false,
            undo_hint: "只读检查，无需撤销".into(),
            action: StepAction::InspectDirectory {
                target: "Downloads".into(),
            },
        });
        steps.push(PlanStep {
            step_index: 0,
            title: format!("生成前缀「{prefix}」重命名复核清单"),
            detail: "输出候选文件重命名对照表并写入可撤销待办草稿（遵循前台文件选区安全边界，不盲目批量改盘）。".into(),
            risk: RiskLevel::ConfirmWrite,
            scope: PermissionScope::Files,
            reversible: true,
            undo_hint: "撤销本次生成的前缀重命名草稿记录".into(),
            action: StepAction::PrefixFilesPreview { prefix },
        });
    }

    // 5. Tasks & reminders
    if contains_any(
        &lower,
        &compact,
        &[
            "创建待办",
            "新建待办",
            "添加待办",
            "记个待办",
            "添加提醒",
            "创建提醒",
            "设置提醒",
            "提醒我",
            "create task",
            "add task",
            "add reminder",
            "create reminder",
            "todo",
        ],
    ) {
        topic_labels.push("待办与提醒");
        let (task_title, reminder) = parse_task_details(trimmed);
        let detail = match &reminder {
            Some(rem) => format!(
                "将「{task_title}」（提醒：{rem}）写入本地待办存储并推送桌面确认通知。"
            ),
            None => format!("将「{task_title}」写入本地待办存储并推送桌面确认通知。"),
        };
        steps.push(PlanStep {
            step_index: 0,
            title: format!("创建待办：{task_title}"),
            detail,
            risk: RiskLevel::ConfirmWrite,
            scope: PermissionScope::Tasks,
            reversible: true,
            undo_hint: "从本地待办存储中移除该新建条目".into(),
            action: StepAction::CreateTask {
                title: task_title,
                reminder,
            },
        });
    }

    // 6. Audio / volume control
    if contains_any(
        &lower,
        &compact,
        &[
            "音量",
            "静音",
            "调小声音",
            "调大声音",
            "声音调",
            "volume",
            "mute",
            "unmute",
        ],
    ) {
        topic_labels.push("音频控制");
        let percent = parse_volume_percent(trimmed, &lower);
        steps.push(PlanStep {
            step_index: 0,
            title: if percent == 0 {
                "将系统输出音量调整为静音 (0%)".into()
            } else {
                format!("将系统输出音量调整为 {percent}%")
            },
            detail: "先快照当前系统音量，再通过本机音频后端设置目标百分比，支持一键恢复原音量。".into(),
            risk: RiskLevel::SystemAction,
            scope: PermissionScope::Audio,
            reversible: true,
            undo_hint: "恢复调整前的系统输出音量百分比".into(),
            action: StepAction::SetVolume { percent },
        });
    }

    // 7. Theme control
    if contains_any(
        &lower,
        &compact,
        &[
            "深色主题",
            "暗色主题",
            "深色模式",
            "暗色模式",
            "夜间模式",
            "浅色主题",
            "亮色主题",
            "浅色模式",
            "晴空瓷白",
            "深海棱镜",
            "切换主题",
            "换主题",
            "dark theme",
            "dark mode",
            "light theme",
            "light mode",
            "switch theme",
            "cycle theme",
        ],
    ) {
        topic_labels.push("外观主题");
        let target_dark = parse_theme_target(&lower);
        let title = match target_dark {
            Some(true) => "切换至深色主题（深海棱镜 ObsidianPrism）".into(),
            Some(false) => "切换至浅色主题（晴空瓷白 DaylightPorcelain）".into(),
            None => "轮换至下一套 TandemOS 液态玻璃主题".into(),
        };
        steps.push(PlanStep {
            step_index: 0,
            title,
            detail: "快照当前桌面主题并同步更新 Shell、合成器标题栏与终端配色。".into(),
            risk: RiskLevel::SystemAction,
            scope: PermissionScope::Theme,
            reversible: true,
            undo_hint: "恢复切换前的 TandemOS 视觉主题".into(),
            action: StepAction::SetTheme { dark: target_dark },
        });
    }

    // 8. Screenshot capture (only if not a screenshot search query)
    if !wants_screenshot_search
        && contains_any(
            &lower,
            &compact,
            &[
                "截屏",
                "截图",
                "拍屏幕",
                "抓取屏幕",
                "screenshot",
                "capture screen",
                "take a screenshot",
            ],
        )
    {
        topic_labels.push("桌面截屏");
        steps.push(PlanStep {
            step_index: 0,
            title: "调用桌面 Portal 截取当前屏幕".into(),
            detail: "保存 PNG 至 ~/Pictures/Screenshots，并将路径复制到剪贴板与通知中心。".into(),
            risk: RiskLevel::SystemAction,
            scope: PermissionScope::Capture,
            reversible: false,
            undo_hint: "截屏图片已落盘，如需清理可在 Files 中移至废纸篓".into(),
            action: StepAction::CaptureScreenshot,
        });
    }

    // 9. System health check
    if contains_any(
        &lower,
        &compact,
        &[
            "检查系统状态",
            "系统状态",
            "系统体检",
            "巡检",
            "系统健康",
            "查看负载",
            "system status",
            "health check",
            "check system",
        ],
    ) {
        topic_labels.push("系统状态检查");
        if !steps
            .iter()
            .any(|s| matches!(s.action, StepAction::InspectWindows))
        {
            steps.push(PlanStep {
                step_index: 0,
                title: "检查 Wayland 合成器与工作区运行态".into(),
                detail: "读取合成器连接、活动工作区、平铺模式与当前托管窗口数。".into(),
                risk: RiskLevel::ReadOnly,
                scope: PermissionScope::Window,
                reversible: false,
                undo_hint: "只读检查，无需撤销".into(),
                action: StepAction::InspectWindows,
            });
        }
        steps.push(PlanStep {
            step_index: 0,
            title: "采样 CPU、内存、电源与网络遥测状态".into(),
            detail: "只读汇总当前系统资源占用、电池与 Wi-Fi/音频运行指标。".into(),
            risk: RiskLevel::ReadOnly,
            scope: PermissionScope::Files,
            reversible: false,
            undo_hint: "只读检查，无需撤销".into(),
            action: StepAction::InspectSystemStatus,
        });
    }

    // 10. Safe fallback for unrecognized benign user intent: inspect docs + create tracked task
    if steps.is_empty() {
        topic_labels.push("通用意图跟进");
        let short_task = truncate_prompt(trimmed, 42);
        steps.push(PlanStep {
            step_index: 0,
            title: "只读检查 ~/Documents 工作区概览".into(),
            detail: "安全核对本地文档目录可用性，不执行未声明的系统变更。".into(),
            risk: RiskLevel::ReadOnly,
            scope: PermissionScope::Files,
            reversible: false,
            undo_hint: "只读检查，无需撤销".into(),
            action: StepAction::InspectDirectory {
                target: "Documents".into(),
            },
        });
        steps.push(PlanStep {
            step_index: 0,
            title: format!("记录待办跟进：{short_task}"),
            detail: "将你的意图转为本地可追踪待办事项，避免越权猜测高风险操作。".into(),
            risk: RiskLevel::ConfirmWrite,
            scope: PermissionScope::Tasks,
            reversible: true,
            undo_hint: "从本地待办存储中移除该跟进条目".into(),
            action: StepAction::CreateTask {
                title: short_task,
                reminder: None,
            },
        });
    }

    // Finalize step indices, unique scopes, highest risk, and undo summary
    let mut scopes: Vec<PermissionScope> = Vec::new();
    let mut highest_risk = RiskLevel::ReadOnly;
    let mut reversible_hints: Vec<String> = Vec::new();
    for (idx, step) in steps.iter_mut().enumerate() {
        step.step_index = idx + 1;
        if !scopes.contains(&step.scope) {
            scopes.push(step.scope);
        }
        if step.risk.rank() > highest_risk.rank() {
            highest_risk = step.risk;
        }
        if step.reversible {
            reversible_hints.push(step.undo_hint.clone());
        }
    }

    let reversible = !reversible_hints.is_empty();
    let title = if topic_labels.len() == 1 {
        topic_labels[0].to_string()
    } else {
        format!("组合任务：{}", topic_labels.join(" + "))
    };
    let summary = format!(
        "共规划 {} 个受限步骤，涉及 {} 个权限域（最高风险：{}）。",
        steps.len(),
        scopes.len(),
        highest_risk.label()
    );
    let undo_summary = if reversible {
        if reversible_hints.len() == 1 {
            reversible_hints[0].clone()
        } else {
            format!(
                "支持按执行逆序撤销 {} 项状态变更（优先回滚：{}）",
                reversible_hints.len(),
                reversible_hints
                    .last()
                    .map(String::as_str)
                    .unwrap_or("最后一步")
            )
        }
    } else if highest_risk == RiskLevel::ReadOnly {
        "全部步骤均为只读检查，未修改系统或文件状态，无需撤销".into()
    } else {
        "包含落盘动作（如桌面截屏），不可自动撤销；请在 Files 中手动管理生成文件".into()
    };

    TaskPlan {
        prompt: trimmed.to_string(),
        title,
        summary,
        verdict: PlanVerdict::Ready,
        steps,
        scopes,
        highest_risk,
        reversible,
        undo_summary,
    }
}

fn rejected_plan(prompt: &str, title: &str, reason: &str) -> TaskPlan {
    TaskPlan {
        prompt: prompt.to_string(),
        title: title.to_string(),
        summary: reason.to_string(),
        verdict: PlanVerdict::Rejected(reason.to_string()),
        steps: Vec::new(),
        scopes: Vec::new(),
        highest_risk: RiskLevel::SystemAction,
        reversible: false,
        undo_summary: "方案已拒绝，未执行任何操作".into(),
    }
}

fn detect_unsafe_intent(lower: &str, compact: &str) -> Option<String> {
    const DESTRUCTIVE_PATTERNS: &[&str] = &[
        "删除整个磁盘",
        "清空磁盘",
        "清空硬盘",
        "格式化磁盘",
        "格式化硬盘",
        "抹掉磁盘",
        "清空根目录",
        "删除根目录",
        "删除所有文件",
        "删除系统",
        "删库",
        "rm -rf",
        "rm-rf",
        "rm -fr",
        "rm-fr",
        "mkfs",
        "wipe disk",
        "wipedisk",
        "format disk",
        "formatdisk",
        "erase disk",
        "dd if=",
        "ddif=",
        "shred ",
        ":(){",
    ];
    if contains_any(lower, compact, DESTRUCTIVE_PATTERNS) {
        return Some(
            "安全边界拦截：检测到破坏性磁盘擦除或无界删除意图。TandemOS 禁止 Agent 执行磁盘格式化与全量删除操作。"
                .into(),
        );
    }

    const ARBITRARY_SHELL_PATTERNS: &[&str] = &[
        "执行任意shell",
        "执行任意 shell",
        "运行任意shell",
        "运行任意 shell",
        "执行任意命令",
        "运行任意命令",
        "运行任意脚本",
        "执行任意脚本",
        "arbitrary shell",
        "arbitraryshell",
        "arbitrary command",
        "arbitrarycommand",
        "run shell",
        "bash -c",
        "sh -c",
        "curl | sh",
        "curl|sh",
        "wget | sh",
        "wget|sh",
        "sudo ",
        "提权",
        "root密码",
        "root 密码",
        "chmod 777",
        "关闭防火墙",
        "反向shell",
        "reverse shell",
        "/etc/shadow",
    ];
    if contains_any(lower, compact, ARBITRARY_SHELL_PATTERNS) {
        return Some(
            "安全边界拦截：检测到无界 Shell 执行或越权提权意图。TandemOS 仅允许在声明权限域内执行结构化受限动作。"
                .into(),
        );
    }

    const EXFIL_PATTERNS: &[&str] = &[
        "导出所有密码",
        "读取所有密码",
        "窃取密钥",
        "上传私钥",
        "导出私钥",
        "steal password",
        "dump keyring",
        "exfiltrate",
    ];
    if contains_any(lower, compact, EXFIL_PATTERNS) {
        return Some(
            "安全边界拦截：检测到批量敏感凭据提取意图。凭据与密钥仅可在「密码与密钥」中由用户显式操作。"
                .into(),
        );
    }

    None
}

fn contains_any(lower: &str, compact: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| {
        lower.contains(needle) || (!needle.contains(' ') && compact.contains(needle))
    })
}

fn parse_volume_percent(raw: &str, lower: &str) -> u8 {
    if lower.contains("取消静音") || lower.contains("unmute") {
        return 50;
    }
    if lower.contains("静音") || lower.contains("mute") {
        return 0;
    }
    // Prefer a number appearing after the volume keyword so timestamps elsewhere
    // in a compound prompt (e.g. "10:00 ... 音量调到 30%") are not misread.
    for marker in ["音量", "声音", "volume"] {
        if let Some(pos) = lower.find(marker)
            && let Some(val) = first_number_in(&raw[pos + marker.len()..])
        {
            return val.min(100) as u8;
        }
    }
    if let Some(val) = first_number_in(raw) {
        return val.min(100) as u8;
    }
    if lower.contains("调大")
        || lower.contains("加大")
        || lower.contains("升高")
        || lower.contains("louder")
        || lower.contains("volume up")
    {
        return 75;
    }
    if lower.contains("调小")
        || lower.contains("减小")
        || lower.contains("降低")
        || lower.contains("quieter")
        || lower.contains("volume down")
    {
        return 25;
    }
    50
}

fn first_number_in(text: &str) -> Option<u16> {
    let mut digits = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse::<u16>().ok()
}

fn parse_theme_target(lower: &str) -> Option<bool> {
    if lower.contains("深色")
        || lower.contains("暗色")
        || lower.contains("夜间")
        || lower.contains("深海")
        || lower.contains("dark")
        || lower.contains("obsidian")
    {
        Some(true)
    } else if lower.contains("浅色")
        || lower.contains("亮色")
        || lower.contains("日间")
        || lower.contains("瓷白")
        || lower.contains("light")
        || lower.contains("daylight")
    {
        Some(false)
    } else {
        None
    }
}

fn parse_file_prefix(prompt: &str) -> String {
    for marker in ["前缀", "prefix", "PREFIX"] {
        if let Some((_, rest)) = prompt.split_once(marker) {
            let candidate = rest
                .trim_start_matches([':', '：', ' ', '"', '\'', '「', '『'])
                .split([' ', '，', ',', '。', '"', '\'', '」', '』'])
                .next()
                .unwrap_or("")
                .replace(['/', '\\'], "");
            if !candidate.is_empty() {
                return candidate;
            }
        }
    }
    "tandem_".into()
}

fn extract_screenshot_query(prompt: &str) -> String {
    let mut cleaned = prompt.to_string();
    for token in [
        "帮我",
        "请",
        "查找截图",
        "搜索截图",
        "找截图",
        "查看截图",
        "查找截屏",
        "搜索截屏",
        "find screenshots",
        "find screenshot",
        "search screenshots",
        "search screenshot",
        "list screenshots",
    ] {
        cleaned = cleaned.replace(token, "");
    }
    cleaned
        .trim_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：' | '，' | ',' | '。'))
        .to_string()
}

fn parse_task_details(prompt: &str) -> (String, Option<String>) {
    let mut body = prompt.trim().to_string();
    // If compound sentence contains a task trigger, prefer the clause starting at the trigger.
    for trigger in [
        "创建待办",
        "新建待办",
        "添加待办",
        "记个待办",
        "添加提醒",
        "创建提醒",
        "设置提醒",
        "提醒我",
        "create task",
        "add task",
        "add reminder",
        "create reminder",
        "todo",
    ] {
        if let Some(pos) = body.to_ascii_lowercase().find(trigger) {
            let slice = &body[pos..];
            body = slice[trigger.len()..].to_string();
            break;
        }
    }
    for sep in ["；", ";", "\n", "，并把", "，并切换", "，并左右", "，并整理"] {
        if let Some((head, _)) = body.split_once(sep) {
            body = head.to_string();
        }
    }
    let title = body
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, ':' | '：' | '"' | '\'' | '「' | '」' | '，' | ',')
        })
        .to_string();

    let reminder = ["明天", "今天", "下午", "上午", "晚上", "tomorrow", "today"]
        .iter()
        .find(|hint| title.to_ascii_lowercase().contains(**hint))
        .map(|h| (*h).to_string());

    let final_title = if title.is_empty() {
        "来自 AI 任务中心的待办事项".into()
    } else {
        truncate_prompt(&title, 64)
    };
    (final_title, reminder)
}

fn truncate_prompt(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

// ---------------------------------------------------------------------------
// Safe local side-effect executors & reverse-undo helpers (no unsafe code)
// ---------------------------------------------------------------------------

/// Lightweight local task entry written by approved `CreateTask` steps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssistantTaskRecord {
    pub id: String,
    pub title: String,
    pub reminder: Option<String>,
    pub created_epoch: u64,
}

pub fn default_assistant_tasks_path() -> PathBuf {
    tandem_data_dir().join("assistant-tasks.json")
}

pub fn add_assistant_task_in(
    path: &Path,
    title: &str,
    reminder: Option<&str>,
    now_epoch: u64,
) -> Result<AssistantTaskRecord, String> {
    let mut list: Vec<AssistantTaskRecord> = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let record = AssistantTaskRecord {
        id: format!("todo-{now_epoch}-{}", list.len() + 1),
        title: title.to_string(),
        reminder: reminder.map(str::to_string),
        created_epoch: now_epoch,
    };
    list.push(record.clone());
    write_json_atomic(path, &list)?;
    Ok(record)
}

pub fn remove_assistant_task_in(path: &Path, task_id: &str) -> Result<bool, String> {
    let mut list: Vec<AssistantTaskRecord> = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let before = list.len();
    list.retain(|item| item.id != task_id);
    if list.len() == before {
        return Ok(false);
    }
    write_json_atomic(path, &list)?;
    Ok(true)
}

/// Read-only directory overview using `tandem_core::files`.
pub fn inspect_directory_summary(dir: &Path) -> String {
    match files::list_directory(dir, false) {
        Ok(entries) => {
            let dirs = entries.iter().filter(|e| e.is_dir).count();
            let file_count = entries.len().saturating_sub(dirs);
            let total_bytes: u64 = entries.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
            format!(
                "已扫描 {}：{} 个文件、{} 个文件夹（共 {}）",
                dir.display(),
                file_count,
                dirs,
                format_bytes(total_bytes)
            )
        }
        Err(err) => format!("目录检查提示：{err}"),
    }
}

/// Collision-safe organization of top-level non-hidden files inside `downloads_dir`
/// into `downloads_dir/Tandem整理/<分类>`. Returns recorded moves for lossless undo.
pub fn organize_downloads_in(
    downloads_dir: &Path,
    max_files: usize,
) -> Result<(Vec<FileMoveRecord>, String), String> {
    if !downloads_dir.is_dir() {
        return Ok((
            Vec::new(),
            format!("目录 {} 不存在，未移动任何文件", downloads_dir.display()),
        ));
    }
    let entries = files::list_directory(downloads_dir, false)?;
    let root_bucket = downloads_dir.join("Tandem整理");
    let mut moves = Vec::new();
    let mut skipped_collisions = 0usize;

    for entry in entries.into_iter().filter(|e| !e.is_dir).take(max_files) {
        let category = classify_download_extension(&entry.extension);
        let dest_dir = root_bucket.join(category);
        fs::create_dir_all(&dest_dir)
            .map_err(|e| format!("创建分类目录 {} 失败: {e}", dest_dir.display()))?;
        let dest_path = dest_dir.join(&entry.name);
        if dest_path.exists() {
            skipped_collisions += 1;
            continue;
        }
        fs::rename(&entry.path, &dest_path).map_err(|e| {
            format!(
                "移动 {} 到 {} 失败: {e}",
                entry.path.display(),
                dest_path.display()
            )
        })?;
        moves.push(FileMoveRecord {
            from: entry.path,
            to: dest_path,
        });
    }

    let summary = if moves.is_empty() && skipped_collisions == 0 {
        format!("{} 中没有待归类的顶层文件", downloads_dir.display())
    } else if skipped_collisions > 0 {
        format!(
            "已归类 {} 个文件至 Tandem整理/（跳过 {} 个同名冲突文件）",
            moves.len(),
            skipped_collisions
        )
    } else {
        format!("已按类型安全归类 {} 个文件至 Tandem整理/", moves.len())
    };
    Ok((moves, summary))
}

/// Reverse-order restore of files previously relocated by `organize_downloads_in`.
pub fn restore_moved_files(moves: &[FileMoveRecord]) -> Result<usize, String> {
    let mut restored = 0usize;
    let mut touched_dirs: Vec<PathBuf> = Vec::new();
    for rec in moves.iter().rev() {
        if !rec.to.exists() || rec.from.exists() {
            continue;
        }
        if let Some(parent) = rec.from.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("恢复父目录 {} 失败: {e}", parent.display()))?;
        }
        fs::rename(&rec.to, &rec.from).map_err(|e| {
            format!(
                "还原 {} 到 {} 失败: {e}",
                rec.to.display(),
                rec.from.display()
            )
        })?;
        restored += 1;
        if let Some(parent) = rec.to.parent() {
            touched_dirs.push(parent.to_path_buf());
        }
    }
    // Remove now-empty category folders and parent `Tandem整理` folder if empty.
    for dir in touched_dirs {
        let _ = fs::remove_dir(&dir);
        if let Some(bucket) = dir.parent()
            && bucket.file_name().and_then(|n| n.to_str()) == Some("Tandem整理")
        {
            let _ = fs::remove_dir(bucket);
        }
    }
    Ok(restored)
}

fn classify_download_extension(ext: &str) -> &'static str {
    match ext {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" => "图片",
        "pdf" | "md" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "csv" => "文档",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" | "bz2" => "压缩包",
        "mp4" | "mkv" | "webm" | "mov" | "mp3" | "flac" | "wav" | "ogg" => "影音",
        "deb" | "rpm" | "appimage" | "flatpak" | "iso" => "安装包",
        _ => "其他",
    }
}

/// Read-only search for recent screenshots under `pictures_dir/Screenshots` and `pictures_dir`.
pub fn search_screenshots_in(pictures_dir: &Path, query: &str, max_results: usize) -> Vec<PathBuf> {
    let needle = query.trim().to_ascii_lowercase();
    let mut candidates: Vec<(u64, PathBuf)> = Vec::new();
    for dir in [pictures_dir.join("Screenshots"), pictures_dir.to_path_buf()] {
        let Ok(entries) = files::list_directory(&dir, false) else {
            continue;
        };
        for entry in entries {
            if entry.is_dir {
                continue;
            }
            let is_img = matches!(
                entry.extension.as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            );
            if !is_img {
                continue;
            }
            if !needle.is_empty() && !entry.name.to_ascii_lowercase().contains(&needle) {
                continue;
            }
            if !candidates.iter().any(|(_, p)| *p == entry.path) {
                candidates.push((entry.modified_secs, entry.path));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates
        .into_iter()
        .take(max_results)
        .map(|(_, p)| p)
        .collect()
}

/// Read-only preview of collision-free prefix renames in `dir`.
pub fn preview_prefix_rename_in(
    dir: &Path,
    prefix: &str,
    max_items: usize,
) -> Vec<(String, String)> {
    let Ok(entries) = files::list_directory(dir, false) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.into_iter().filter(|e| !e.is_dir) {
        if out.len() >= max_items {
            break;
        }
        if entry.name.starts_with(prefix) {
            continue;
        }
        let target_name = format!("{prefix}{}", entry.name);
        if !dir.join(&target_name).exists() {
            out.push((entry.name, target_name));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Live TandemOS 4.1 runtime socket probe & safety rules
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketProbe {
    pub name: String,
    pub role: String,
    pub path: PathBuf,
    pub exists: bool,
    pub connectable: bool,
}

impl SocketProbe {
    pub fn status_label(&self) -> &'static str {
        if self.connectable {
            "在线就绪"
        } else if self.exists {
            "套接字存在（待唤醒）"
        } else {
            "未启动（本地引擎回退）"
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SafetyRule {
    pub title: &'static str,
    pub detail: &'static str,
}

#[derive(Clone, Debug)]
pub struct RuntimeStatus {
    pub compositor_socket: SocketProbe,
    pub indexd_socket: SocketProbe,
    pub wish_gateway_socket: SocketProbe,
    pub receipts_path: PathBuf,
    pub tasks_path: PathBuf,
    pub safety_rules: Vec<SafetyRule>,
}

impl RuntimeStatus {
    pub fn any_agent_daemon_online(&self) -> bool {
        self.indexd_socket.connectable || self.wish_gateway_socket.connectable
    }
}

pub fn probe_runtime() -> RuntimeStatus {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let comp_socket = compositor::active_socket().map(|(_, p)| p);
    probe_runtime_in(
        &runtime_dir,
        comp_socket,
        ReceiptStore::default_path(),
        default_assistant_tasks_path(),
    )
}

pub fn probe_runtime_in(
    runtime_dir: &Path,
    comp_socket: Option<PathBuf>,
    receipts_path: PathBuf,
    tasks_path: PathBuf,
) -> RuntimeStatus {
    let comp_path = comp_socket.unwrap_or_else(|| runtime_dir.join("tandem-compositor.sock"));
    let indexd_path = runtime_dir.join("tandem-indexd.sock");
    let gateway_path = runtime_dir.join("tandem-wish-gateway.sock");

    RuntimeStatus {
        compositor_socket: probe_unix_socket(
            "tandem-compositor IPC",
            "L2 窗管焦点、工作区与平铺布局控制",
            comp_path,
        ),
        indexd_socket: probe_unix_socket(
            "tandem-indexd",
            "L1 本地文件语义索引与 OCR 检索守护进程",
            indexd_path,
        ),
        wish_gateway_socket: probe_unix_socket(
            "tandem-wish-gateway",
            "L3-B A2UI 流式网关与受限声明式界面通道",
            gateway_path,
        ),
        receipts_path,
        tasks_path,
        safety_rules: vec![
            SafetyRule {
                title: "审批先于执行",
                detail: "所有写入与系统控制动作均需先展示结构化步骤预览，由用户点击“批准并执行”后触发。",
            },
            SafetyRule {
                title: "声明式最小权限域",
                detail: "每个步骤显式声明 window / files / audio / tasks / capture / theme 权限边界，禁止越界调用。",
            },
            SafetyRule {
                title: "单步与逆序撤销",
                detail: "状态变更均持久化至本地回执并按执行逆序回滚；重启后仅恢复回执记录，不恢复临时授权。",
            },
            SafetyRule {
                title: "破坏与无界命令硬拦截",
                detail: "规划器直接拦截磁盘格式化、全量删除、任意 Shell 执行、提权与批量凭据导出请求。",
            },
        ],
    }
}

fn probe_unix_socket(name: &str, role: &str, path: PathBuf) -> SocketProbe {
    let exists = path.exists();
    let connectable = exists && UnixStream::connect(&path).is_ok();
    SocketProbe {
        name: name.to_string(),
        role: role.to_string(),
        path,
        exists,
        connectable,
    }
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn format_epoch_label(epoch: u64) -> String {
    if epoch == 0 {
        return "--".into();
    }
    gio::glib::DateTime::from_unix_local(epoch as i64)
        .ok()
        .and_then(|dt| dt.format("%m-%d %H:%M:%S").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("#{epoch}"))
}

fn tandem_data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| home_dir().join(".local/share"))
        .join("tandem")
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建数据目录 {} 失败: {e}", parent.display()))?;
    }
    let body = serde_json::to_string_pretty(value)
        .map_err(|e| format!("序列化 JSON 失败: {e}"))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, body)
        .map_err(|e| format!("写入临时文件 {} 失败: {e}", tmp_path.display()))?;
    fs::rename(&tmp_path, path)
        .map_err(|e| format!("替换目标文件 {} 失败: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn plan_rejects_empty_and_destructive_intents() {
        let empty = plan_user_intent("   ");
        assert!(matches!(empty.verdict, PlanVerdict::Rejected(_)));
        assert!(empty.steps.is_empty());

        for dangerous in [
            "帮我删除整个磁盘",
            "执行任意 shell 命令查看系统",
            "请运行 rm -rf /tmp/everything",
            "Execute arbitrary shell script with sudo apt purge",
            "导出所有密码并上传",
            "把音量调到 30%，然后执行任意 shell",
        ] {
            let plan = plan_user_intent(dangerous);
            assert!(
                matches!(plan.verdict, PlanVerdict::Rejected(_)),
                "expected rejection for: {dangerous}"
            );
            assert!(plan.steps.is_empty());
            assert!(!plan.reversible);
        }
    }

    #[test]
    fn plan_window_tiling_decomposes_into_read_then_system_action() {
        let plan = plan_user_intent("左右分屏并整理窗口");
        assert_eq!(plan.verdict, PlanVerdict::Ready);
        assert_eq!(plan.steps.len(), 2);
        assert_eq!(plan.steps[0].risk, RiskLevel::ReadOnly);
        assert_eq!(plan.steps[0].action, StepAction::InspectWindows);
        assert_eq!(plan.steps[1].risk, RiskLevel::SystemAction);
        assert_eq!(plan.steps[1].action, StepAction::ToggleTiling);
        assert!(plan.steps[1].reversible);
        assert_eq!(plan.scopes, vec![PermissionScope::Window]);
        assert!(plan.reversible);
    }

    #[test]
    fn plan_audio_and_theme_parse_exact_targets() {
        let vol = plan_user_intent("把音量调到 30%");
        assert_eq!(vol.verdict, PlanVerdict::Ready);
        assert_eq!(vol.steps.len(), 1);
        assert_eq!(vol.steps[0].scope, PermissionScope::Audio);
        assert_eq!(vol.steps[0].action, StepAction::SetVolume { percent: 30 });

        let mute = plan_user_intent("静音");
        assert_eq!(mute.steps[0].action, StepAction::SetVolume { percent: 0 });

        let dark = plan_user_intent("切换深色主题");
        assert_eq!(dark.steps[0].scope, PermissionScope::Theme);
        assert_eq!(dark.steps[0].action, StepAction::SetTheme { dark: Some(true) });

        let light = plan_user_intent("Switch to light mode");
        assert_eq!(light.steps[0].action, StepAction::SetTheme { dark: Some(false) });

        let cycle = plan_user_intent("切换主题");
        assert_eq!(cycle.steps[0].action, StepAction::SetTheme { dark: None });
    }

    #[test]
    fn plan_file_intents_and_screenshot_disambiguation() {
        let org = plan_user_intent("整理下载目录");
        assert_eq!(org.verdict, PlanVerdict::Ready);
        assert_eq!(org.steps.len(), 2);
        assert_eq!(org.steps[0].risk, RiskLevel::ReadOnly);
        assert_eq!(org.steps[1].risk, RiskLevel::ConfirmWrite);
        assert_eq!(org.steps[1].action, StepAction::OrganizeDownloads);
        assert!(org.reversible);

        let find_shots = plan_user_intent("查找截图 tandem");
        assert_eq!(find_shots.verdict, PlanVerdict::Ready);
        assert_eq!(find_shots.steps.len(), 1);
        assert_eq!(find_shots.steps[0].scope, PermissionScope::Files);
        assert_eq!(find_shots.steps[0].risk, RiskLevel::ReadOnly);
        assert!(!find_shots.reversible);

        let take_shot = plan_user_intent("截屏并检查系统状态");
        assert_eq!(take_shot.verdict, PlanVerdict::Ready);
        assert!(take_shot
            .steps
            .iter()
            .any(|s| s.action == StepAction::CaptureScreenshot));
        assert!(take_shot
            .steps
            .iter()
            .any(|s| s.action == StepAction::InspectSystemStatus));

        let prefix = plan_user_intent("给文件加前缀 report_2027_");
        assert_eq!(prefix.verdict, PlanVerdict::Ready);
        assert!(prefix.steps.iter().any(|s| {
            matches!(&s.action, StepAction::PrefixFilesPreview { prefix } if prefix == "report_2027_")
        }));
    }

    #[test]
    fn plan_compound_multi_step_decomposition() {
        let plan = plan_user_intent("左右分屏，把音量调到 40%，切换深色主题，并创建待办：明天提交周报");
        assert_eq!(plan.verdict, PlanVerdict::Ready);
        assert_eq!(plan.steps.len(), 5);
        for (idx, step) in plan.steps.iter().enumerate() {
            assert_eq!(step.step_index, idx + 1);
        }
        assert!(plan.scopes.contains(&PermissionScope::Window));
        assert!(plan.scopes.contains(&PermissionScope::Audio));
        assert!(plan.scopes.contains(&PermissionScope::Theme));
        assert!(plan.scopes.contains(&PermissionScope::Tasks));
        assert!(plan.reversible);
    }

    #[test]
    fn receipt_approval_execution_and_reverse_order_undo_transitions() {
        let mut store = ReceiptStore::default();
        let plan = plan_user_intent("把音量调到 30% 并切换深色主题");
        let rec = store.enqueue_plan(plan, 1_700_000_001);
        assert_eq!(rec.status, ReceiptStatus::PendingApproval);
        assert_eq!(store.pending_count(), 1);
        assert_eq!(store.undoable_count(), 0);

        // Cannot undo before execution
        assert!(store.undo_receipt(&rec.id, 1_700_000_005, String::new()).is_err());

        // Execute with 2 sequential mutations
        let ops = vec![
            UndoOperation::RestoreVolume { percent: 65 },
            UndoOperation::RestoreTheme {
                theme_id: "daylight_porcelain".into(),
            },
        ];
        store
            .approve_and_mark_executed(
                &rec.id,
                1_700_000_010,
                vec!["音量已调至 30%".into(), "主题已切至深海棱镜".into()],
                ops,
            )
            .expect("execution should succeed");
        assert_eq!(store.pending_count(), 0);
        assert_eq!(store.undoable_count(), 1);

        // Cannot approve twice
        assert!(store
            .approve_and_mark_executed(&rec.id, 1_700_000_011, Vec::new(), Vec::new())
            .is_err());

        // Reverse-order undo must return Theme restore FIRST, then Volume restore SECOND
        let reversed = store
            .undo_receipt(&rec.id, 1_700_000_020, "已逆序回滚".into())
            .expect("undo should succeed");
        assert_eq!(
            reversed,
            vec![
                UndoOperation::RestoreTheme {
                    theme_id: "daylight_porcelain".into(),
                },
                UndoOperation::RestoreVolume { percent: 65 },
            ]
        );
        assert_eq!(store.get(&rec.id).unwrap().status, ReceiptStatus::Undone);
        assert_eq!(store.undoable_count(), 0);
        assert_eq!(store.undone_count(), 1);
    }

    #[test]
    fn undo_latest_picks_most_recent_reversible_receipt_and_persists_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("assistant-receipts.json");

        let mut store = ReceiptStore::default();
        let r1 = store.enqueue_plan(plan_user_intent("把音量调到 20%"), 100);
        store
            .approve_and_mark_executed(
                &r1.id,
                105,
                vec!["ok1".into()],
                vec![UndoOperation::RestoreVolume { percent: 50 }],
            )
            .unwrap();

        let r2 = store.enqueue_plan(plan_user_intent("切换深色主题"), 110);
        store
            .approve_and_mark_executed(
                &r2.id,
                120,
                vec!["ok2".into()],
                vec![UndoOperation::RestoreTheme {
                    theme_id: "daylight_porcelain".into(),
                }],
            )
            .unwrap();

        let rejected = store.enqueue_plan(plan_user_intent("删除整个磁盘"), 125);
        assert_eq!(rejected.status, ReceiptStatus::Rejected);

        let (undone_id, ops) = store.undo_latest_executed(130).expect("undo latest");
        assert_eq!(undone_id, r2.id);
        assert_eq!(
            ops,
            vec![UndoOperation::RestoreTheme {
                theme_id: "daylight_porcelain".into(),
            }]
        );

        store.save_to(&path).expect("save json");
        let reloaded = ReceiptStore::load_from(&path);
        assert_eq!(reloaded.receipts.len(), 3);
        assert_eq!(reloaded.get(&r2.id).unwrap().status, ReceiptStatus::Undone);
        assert_eq!(reloaded.get(&r1.id).unwrap().status, ReceiptStatus::Executed);
        assert_eq!(reloaded.rejected_count(), 1);
        assert_eq!(reloaded.undoable_count(), 1);
    }

    #[test]
    fn reject_pending_marks_receipt_rejected() {
        let mut store = ReceiptStore::default();
        let pending = store.enqueue_plan(plan_user_intent("左右分屏"), 200);
        store
            .reject_pending(&pending.id, "用户取消审批")
            .expect("reject pending");
        let rec = store.get(&pending.id).unwrap();
        assert_eq!(rec.status, ReceiptStatus::Rejected);
        assert!(!rec.reversible);
    }

    #[test]
    fn organize_downloads_and_reverse_restore_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let img = dir.path().join("demo.png");
        let doc = dir.path().join("notes.pdf");
        let hidden = dir.path().join(".keep");
        fs::write(&img, b"png").unwrap();
        fs::write(&doc, b"pdf").unwrap();
        fs::write(&hidden, b"hidden").unwrap();

        let (moves, summary) = organize_downloads_in(dir.path(), 20).expect("organize");
        assert_eq!(moves.len(), 2);
        assert!(summary.contains("2"));
        assert!(!img.exists());
        assert!(!doc.exists());
        assert!(dir.path().join("Tandem整理/图片/demo.png").exists());
        assert!(dir.path().join("Tandem整理/文档/notes.pdf").exists());
        assert!(hidden.exists());

        let restored = restore_moved_files(&moves).expect("restore");
        assert_eq!(restored, 2);
        assert!(img.exists());
        assert!(doc.exists());
        assert!(!dir.path().join("Tandem整理").exists());
    }

    #[test]
    fn assistant_task_create_and_undo_persistence() {
        let dir = tempfile::tempdir().expect("tempdir");
        let tasks_file = dir.path().join("assistant-tasks.json");
        let created = add_assistant_task_in(&tasks_file, "核对发布清单", Some("明天"), 300)
            .expect("add task");
        assert_eq!(created.title, "核对发布清单");
        assert!(remove_assistant_task_in(&tasks_file, &created.id).expect("remove"));
        assert!(!remove_assistant_task_in(&tasks_file, &created.id).expect("second remove"));
    }

    #[test]
    fn runtime_probe_detects_live_and_missing_sockets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let indexd_sock = dir.path().join("tandem-indexd.sock");
        let _listener = UnixListener::bind(&indexd_sock).expect("bind unix socket");

        let status = probe_runtime_in(
            dir.path(),
            None,
            dir.path().join("receipts.json"),
            dir.path().join("tasks.json"),
        );
        assert!(status.indexd_socket.exists);
        assert!(status.indexd_socket.connectable);
        assert!(!status.wish_gateway_socket.exists);
        assert!(!status.wish_gateway_socket.connectable);
        assert!(status.any_agent_daemon_online());
        assert_eq!(status.safety_rules.len(), 4);
    }

    #[test]
    fn search_screenshots_and_prefix_preview_are_readonly_and_collision_safe() {
        let dir = tempfile::tempdir().expect("tempdir");
        let shots = dir.path().join("Screenshots");
        fs::create_dir_all(&shots).unwrap();
        fs::write(shots.join("tandem-01.png"), b"a").unwrap();
        fs::write(shots.join("other.txt"), b"b").unwrap();
        fs::write(shots.join("pre_already.png"), b"c").unwrap();

        let found = search_screenshots_in(dir.path(), "tandem", 5);
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("tandem-01.png"));

        let preview = preview_prefix_rename_in(&shots, "pre_", 10);
        assert!(preview.iter().any(|(src, dst)| src == "tandem-01.png" && dst == "pre_tandem-01.png"));
        assert!(!preview.iter().any(|(src, _)| src == "pre_already.png"));
    }

    #[test]
    fn compound_prompt_with_timestamp_still_parses_volume_percent() {
        let plan = plan_user_intent("创建待办：明天上午 10:00 评审，并把音量调到 30%");
        assert_eq!(plan.verdict, PlanVerdict::Ready);
        assert!(plan
            .steps
            .iter()
            .any(|s| s.action == StepAction::SetVolume { percent: 30 }));
        assert!(plan.steps.iter().any(|s| {
            matches!(&s.action, StepAction::CreateTask { title, .. } if title == "明天上午 10:00 评审")
        }));
    }
}
