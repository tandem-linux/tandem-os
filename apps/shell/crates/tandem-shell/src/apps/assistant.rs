//! Built-in TandemOS `AI 助手` (`assistant`) GPUI application.
//!
//! Apple Intelligence / Spotlight clean-sheet layout (`right_rail_shell` with `272px` right rail):
//! - Centered greeting, quiet 1-line subtitle, and 2×3 minimal suggestion cards when idle
//! - Single calm grouped confirmation card with numbered steps, subtle `只读` / `需确认`
//!   labels, and crisp `批准并执行` / `取消` actions when reviewing a plan
//! - Floating rounded `///` input capsule with single primary `发送` pill button
//! - Quiet `272px` `最近回执` rail with conditional `撤销上一步` action

use crate::{
    apps::common::{
        KeyEditResult, action_button, apply_text_key, close_builtin_window, open_standard_window,
        right_rail_shell,
    },
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    Stateful, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::path::{Path, PathBuf};
use tandem_core::{
    apps::assistant::{
        PlanStep, ReceiptStatus, ReceiptStore, RiskLevel, StepAction, TaskReceipt, UndoOperation,
        add_assistant_task_in, default_assistant_tasks_path, format_epoch_label,
        inspect_directory_summary, now_epoch_secs, organize_downloads_in, plan_user_intent,
        preview_prefix_rename_in, remove_assistant_task_in, restore_moved_files,
        search_screenshots_in,
    },
    catalog, clipboard,
    files::home_dir,
    theme::{DesktopTheme, ThemeTokens},
};

struct SuggestionSpec {
    title: &'static str,
    hint: &'static str,
    prompt: &'static str,
}

const SUGGESTIONS: [SuggestionSpec; 6] = [
    SuggestionSpec {
        title: "将窗口左右分屏",
        hint: "自动排列当前工作区窗口",
        prompt: "将窗口左右分屏",
    },
    SuggestionSpec {
        title: "整理下载文件夹",
        hint: "按文件类型归类文件",
        prompt: "整理下载文件夹",
    },
    SuggestionSpec {
        title: "将音量调至 30%",
        hint: "平滑调整系统输出响度",
        prompt: "将音量调至 30%",
    },
    SuggestionSpec {
        title: "切换深色外观",
        hint: "启用桌面与窗口夜间配色",
        prompt: "切换深色模式",
    },
    SuggestionSpec {
        title: "添加明日待办提醒",
        hint: "写入明天上午的日程事项",
        prompt: "添加待办：明天上午 10:00 复核工作事项",
    },
    SuggestionSpec {
        title: "截取当前屏幕",
        hint: "保存桌面画面至图片目录",
        prompt: "截图保存当前屏幕",
    },
];

enum StepExecutionSlot {
    Immediate {
        note: String,
        undo_op: Option<UndoOperation>,
    },
    Deferred(StepAction),
}

pub struct AssistantApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    prompt_input: String,
    input_focused: bool,
    receipt_store: ReceiptStore,
    receipts_path: PathBuf,
    tasks_path: PathBuf,
    active_receipt_id: Option<String>,
    busy: bool,
}

impl AssistantApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let receipts_path = ReceiptStore::default_path();
        let tasks_path = default_assistant_tasks_path();
        let receipt_store = ReceiptStore::load_from(&receipts_path);

        Self {
            store,
            focus_handle,
            prompt_input: String::new(),
            input_focused: true,
            receipt_store,
            receipts_path,
            tasks_path,
            active_receipt_id: None,
            busy: false,
        }
    }

    fn persist_receipts_async(&self, cx: &mut Context<Self>) {
        let snapshot = self.receipt_store.clone();
        let path = self.receipts_path.clone();
        cx.spawn(async move |_, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { snapshot.save_to(&path) })
                .await;
        })
        .detach();
    }

    fn submit_prompt(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let trimmed = self.prompt_input.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let plan = plan_user_intent(&trimmed);
        let receipt = self.receipt_store.enqueue_plan(plan, now_epoch_secs());
        self.active_receipt_id = Some(receipt.id);
        self.prompt_input.clear();
        self.persist_receipts_async(cx);
        cx.notify();
    }

    fn apply_suggestion(
        &mut self,
        title: &'static str,
        prompt: &'static str,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let mut plan = plan_user_intent(prompt);
        plan.prompt = title.to_string();
        let receipt = self.receipt_store.enqueue_plan(plan, now_epoch_secs());
        self.active_receipt_id = Some(receipt.id);
        self.input_focused = true;
        self.persist_receipts_async(cx);
        cx.notify();
    }

    fn cancel_receipt(&mut self, receipt_id: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self
            .receipt_store
            .reject_pending(receipt_id, "已取消执行该方案")
            .is_ok()
        {
            if self.active_receipt_id.as_deref() == Some(receipt_id) {
                self.active_receipt_id = None;
            }
            self.persist_receipts_async(cx);
            cx.notify();
        }
    }

    fn approve_and_execute(&mut self, receipt_id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(receipt) = self.receipt_store.get(&receipt_id).cloned() else {
            return;
        };
        if receipt.status != ReceiptStatus::PendingApproval {
            return;
        }

        let (
            prev_theme,
            prev_volume_pct,
            prev_tiling,
            comp_available,
            comp_ws_count,
            comp_win_count,
            sys_snap,
        ) = {
            let state = self.store.read(cx);
            (
                state.theme,
                state
                    .system
                    .volume
                    .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                    .unwrap_or(50),
                state.compositor.active_tiling_enabled(),
                state.compositor.available,
                state.compositor.workspaces.len(),
                state.compositor.windows.len(),
                state.system.clone(),
            )
        };

        self.busy = true;
        cx.notify();

        let mut slots: Vec<StepExecutionSlot> = Vec::with_capacity(receipt.steps.len());
        for step in &receipt.steps {
            match &step.action {
                StepAction::InspectWindows => {
                    let note = if comp_available {
                        format!(
                            "当前共 {comp_ws_count} 个工作区、{comp_win_count} 个窗口（{}）",
                            if prev_tiling { "平铺布局" } else { "自由布局" }
                        )
                    } else {
                        "当前未连接窗口合成器，已跳过布局读取".into()
                    };
                    slots.push(StepExecutionSlot::Immediate {
                        note,
                        undo_op: None,
                    });
                }
                StepAction::ToggleTiling => {
                    self.store.update(cx, |s, cx| s.toggle_tiling(cx));
                    slots.push(StepExecutionSlot::Immediate {
                        note: "已切换当前工作区窗口平铺布局".into(),
                        undo_op: Some(UndoOperation::ToggleTiling),
                    });
                }
                StepAction::SetVolume { percent } => {
                    let pct = *percent;
                    self.store
                        .update(cx, |s, cx| s.set_volume(f32::from(pct) / 100.0, cx));
                    slots.push(StepExecutionSlot::Immediate {
                        note: format!("系统音量已设为 {pct}%（原 {prev_volume_pct}%）"),
                        undo_op: Some(UndoOperation::RestoreVolume {
                            percent: prev_volume_pct,
                        }),
                    });
                }
                StepAction::SetTheme { dark } => {
                    let target = match dark {
                        Some(true) => DesktopTheme::ObsidianPrism,
                        Some(false) => DesktopTheme::DaylightPorcelain,
                        None => prev_theme.next(),
                    };
                    self.store.update(cx, |s, cx| s.set_theme(target, cx));
                    slots.push(StepExecutionSlot::Immediate {
                        note: format!("外观已切换至「{}」", target.name()),
                        undo_op: Some(UndoOperation::RestoreTheme {
                            theme_id: prev_theme.id().to_string(),
                        }),
                    });
                }
                StepAction::CaptureScreenshot => {
                    self.store.update(cx, |s, cx| s.capture_screenshot(cx));
                    slots.push(StepExecutionSlot::Immediate {
                        note: "已截取当前屏幕并保存至图片目录".into(),
                        undo_op: None,
                    });
                }
                StepAction::InspectSystemStatus => {
                    let cpu = sys_snap
                        .telemetry
                        .cpu_percent
                        .map(|c| format!("{c}%"))
                        .unwrap_or_else(|| "--".into());
                    let mem =
                        match (sys_snap.telemetry.mem_used_gib, sys_snap.telemetry.mem_total_gib) {
                            (Some(u), Some(t)) => format!("{u:.1}/{t:.1} GB"),
                            _ => "--".into(),
                        };
                    let wifi = match sys_snap.wifi {
                        Some(true) if !sys_snap.wifi_name.is_empty() => {
                            format!("已连 {}", sys_snap.wifi_name)
                        }
                        Some(true) => "已开启".into(),
                        Some(false) => "已关闭".into(),
                        None => "--".into(),
                    };
                    let bat = sys_snap
                        .battery
                        .as_ref()
                        .map(|b| b.short_label())
                        .unwrap_or_else(|| "交流电源".into());
                    slots.push(StepExecutionSlot::Immediate {
                        note: format!("处理器 {cpu} · 内存 {mem} · 网络 {wifi} · 电源 {bat}"),
                        undo_op: None,
                    });
                }
                deferred => {
                    slots.push(StepExecutionSlot::Deferred(deferred.clone()));
                }
            }
        }

        let tasks_path = self.tasks_path.clone();
        let receipts_path = self.receipts_path.clone();
        let notif_title = receipt_heading(&receipt);
        let now = now_epoch_secs();

        cx.spawn(async move |this, cx| {
            let (notes, undo_ops) = cx
                .background_executor()
                .spawn(async move {
                    let mut notes = Vec::new();
                    let mut undo_ops = Vec::new();
                    for slot in slots {
                        match slot {
                            StepExecutionSlot::Immediate { note, undo_op } => {
                                notes.push(note);
                                if let Some(op) = undo_op {
                                    undo_ops.push(op);
                                }
                            }
                            StepExecutionSlot::Deferred(action) => {
                                execute_deferred_action(
                                    action,
                                    &tasks_path,
                                    now,
                                    &mut notes,
                                    &mut undo_ops,
                                );
                            }
                        }
                    }
                    (notes, undo_ops)
                })
                .await;

            let updated_store = this
                .update(cx, |app, cx| {
                    app.busy = false;
                    let first_note = notes.first().cloned();
                    if let Ok(rec) = app.receipt_store.approve_and_mark_executed(
                        &receipt_id,
                        now_epoch_secs(),
                        notes,
                        undo_ops,
                    ) {
                        let body = first_note.unwrap_or_else(|| rec.summary.clone());
                        app.store.read(cx).notifications.push_local(
                            "AI 助手",
                            &format!("已完成：{notif_title}"),
                            &body,
                        );
                        app.active_receipt_id = Some(receipt_id.clone());
                        app.prompt_input.clear();
                        cx.notify();
                        Some(app.receipt_store.clone())
                    } else {
                        cx.notify();
                        None
                    }
                })
                .ok()
                .flatten();

            if let Some(snapshot) = updated_store {
                let _ = cx
                    .background_executor()
                    .spawn(async move { snapshot.save_to(&receipts_path) })
                    .await;
            }
        })
        .detach();
    }

    fn undo_receipt_by_id(&mut self, receipt_id: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Ok(ops) = self.receipt_store.undo_receipt(
            receipt_id,
            now_epoch_secs(),
            "已撤销该项操作".into(),
        ) else {
            return;
        };
        let label = self
            .receipt_store
            .get(receipt_id)
            .map(receipt_heading)
            .unwrap_or_else(|| "操作".into());
        self.apply_undo_operations(ops, format!("已撤销：{label}"), cx);
    }

    fn undo_latest(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Ok((target_id, ops)) = self.receipt_store.undo_latest_executed(now_epoch_secs()) else {
            return;
        };
        let label = self
            .receipt_store
            .get(&target_id)
            .map(receipt_heading)
            .unwrap_or_else(|| "最近操作".into());
        self.apply_undo_operations(ops, format!("已撤销：{label}"), cx);
    }

    fn apply_undo_operations(
        &mut self,
        reversed_ops: Vec<UndoOperation>,
        headline: String,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        cx.notify();

        let mut bg_ops = Vec::new();
        let mut immediate_notes = Vec::new();

        for op in reversed_ops {
            match op {
                UndoOperation::ToggleTiling => {
                    self.store.update(cx, |s, cx| s.toggle_tiling(cx));
                    immediate_notes.push("已恢复窗口布局".to_string());
                }
                UndoOperation::RestoreVolume { percent } => {
                    self.store
                        .update(cx, |s, cx| s.set_volume(f32::from(percent) / 100.0, cx));
                    immediate_notes.push(format!("音量已恢复至 {percent}%"));
                }
                UndoOperation::RestoreTheme { theme_id } => {
                    if let Some(theme) = DesktopTheme::ALL
                        .iter()
                        .copied()
                        .find(|t| t.id() == theme_id)
                    {
                        self.store.update(cx, |s, cx| s.set_theme(theme, cx));
                        immediate_notes.push(format!("外观已恢复为「{}」", theme.name()));
                    }
                }
                other => bg_ops.push(other),
            }
        }

        let tasks_path = self.tasks_path.clone();
        let receipts_path = self.receipts_path.clone();
        let store_snapshot = self.receipt_store.clone();

        cx.spawn(async move |this, cx| {
            let mut extra_notes = cx
                .background_executor()
                .spawn(async move {
                    let mut notes = Vec::new();
                    for op in bg_ops {
                        match op {
                            UndoOperation::RemoveAssistantTask { task_id } => {
                                match remove_assistant_task_in(&tasks_path, &task_id) {
                                    Ok(true) => notes.push("已移除新建待办".into()),
                                    Ok(false) => notes.push("待办条目已不存在".into()),
                                    Err(err) => notes.push(format!("撤销待办失败：{err}")),
                                }
                            }
                            UndoOperation::RestoreMovedFiles { moves } => {
                                match restore_moved_files(&moves) {
                                    Ok(count) => notes.push(format!("已还原 {count} 个已移动文件")),
                                    Err(err) => notes.push(format!("文件还原失败：{err}")),
                                }
                            }
                            UndoOperation::ToggleTiling
                            | UndoOperation::RestoreVolume { .. }
                            | UndoOperation::RestoreTheme { .. } => {}
                        }
                    }
                    let _ = store_snapshot.save_to(&receipts_path);
                    notes
                })
                .await;

            immediate_notes.append(&mut extra_notes);
            let detail = if immediate_notes.is_empty() {
                headline
            } else {
                format!("{headline}（{}）", immediate_notes.join(" · "))
            };
            let _ = this.update(cx, |app, cx| {
                app.busy = false;
                app.store
                    .read(cx)
                    .notifications
                    .push_local("AI 助手", "已撤销操作", &detail);
                cx.notify();
            });
        })
        .detach();
    }

    fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let pasted = cx
                .background_executor()
                .spawn(async move { clipboard::read_wayland_clipboard() })
                .await;
            if let Some(text) = pasted {
                let cleaned = text.replace(['\r', '\n'], " ");
                let _ = this.update(cx, |app, cx| {
                    app.prompt_input.push_str(cleaned.trim());
                    app.input_focused = true;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control {
            if key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q") {
                close_builtin_window(&self.store, catalog::ASSISTANT_ID, window, cx);
                return;
            }
            if key.eq_ignore_ascii_case("v") {
                self.paste_from_clipboard(cx);
                return;
            }
            if key.eq_ignore_ascii_case("z") && self.receipt_store.undoable_count() > 0 {
                self.undo_latest(cx);
                return;
            }
        }

        if self.input_focused {
            match apply_text_key(&mut self.prompt_input, ev) {
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Submit => self.submit_prompt(cx),
                KeyEditResult::Escape => {
                    if !self.prompt_input.is_empty() {
                        self.prompt_input.clear();
                        cx.notify();
                    } else if self.active_receipt_id.is_some() {
                        self.active_receipt_id = None;
                        cx.notify();
                    }
                }
                KeyEditResult::Ignored => {}
            }
        } else if key == "escape" && self.active_receipt_id.is_some() {
            self.active_receipt_id = None;
            cx.notify();
        }
    }
}

fn execute_deferred_action(
    action: StepAction,
    tasks_path: &Path,
    now: u64,
    notes: &mut Vec<String>,
    undo_ops: &mut Vec<UndoOperation>,
) {
    match action {
        StepAction::InspectDirectory { target } => {
            let dir = home_dir().join(&target);
            notes.push(inspect_directory_summary(&dir));
        }
        StepAction::OrganizeDownloads => {
            let dir = home_dir().join("Downloads");
            match organize_downloads_in(&dir, 20) {
                Ok((moves, summary)) => {
                    notes.push(summary);
                    if !moves.is_empty() {
                        undo_ops.push(UndoOperation::RestoreMovedFiles { moves });
                    }
                }
                Err(err) => notes.push(format!("整理下载文件夹失败：{err}")),
            }
        }
        StepAction::SearchScreenshots { query } => {
            let pics = home_dir().join("Pictures");
            let found = search_screenshots_in(&pics, &query, 6);
            if found.is_empty() {
                notes.push("未找到匹配的屏幕截图".into());
            } else {
                let names: Vec<String> = found
                    .iter()
                    .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                    .collect();
                notes.push(format!("找到 {} 张最近截图：{}", found.len(), names.join("、")));
            }
        }
        StepAction::PrefixFilesPreview { prefix } => {
            let dir = home_dir().join("Downloads");
            let pairs = preview_prefix_rename_in(&dir, &prefix, 6);
            let sample = if pairs.is_empty() {
                "下载文件夹当前没有待添加该前缀的文件".to_string()
            } else {
                let shown: Vec<String> = pairs
                    .iter()
                    .take(3)
                    .map(|(a, b)| format!("{a} -> {b}"))
                    .collect();
                format!(
                    "前缀「{prefix}」重命名样例（共 {} 项）：{}",
                    pairs.len(),
                    shown.join("；")
                )
            };
            notes.push(sample);
            let draft_title = format!("文件前缀复核草稿（前缀 {prefix}，{} 项候选）", pairs.len());
            if let Ok(rec) = add_assistant_task_in(tasks_path, &draft_title, None, now) {
                undo_ops.push(UndoOperation::RemoveAssistantTask { task_id: rec.id });
            }
        }
        StepAction::CreateTask { title, reminder } => {
            match add_assistant_task_in(tasks_path, &title, reminder.as_deref(), now) {
                Ok(rec) => {
                    notes.push(format!("已添加待办「{}」", rec.title));
                    undo_ops.push(UndoOperation::RemoveAssistantTask { task_id: rec.id });
                }
                Err(err) => notes.push(format!("写入待办失败：{err}")),
            }
        }
        StepAction::InspectWindows
        | StepAction::ToggleTiling
        | StepAction::SetVolume { .. }
        | StepAction::SetTheme { .. }
        | StepAction::CaptureScreenshot
        | StepAction::InspectSystemStatus => {}
    }
}

impl Focusable for AssistantApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_assistant_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<AssistantApp>>> {
    open_standard_window(
        "AI 助手",
        "tandem-assistant",
        1020.0,
        640.0,
        move |window, cx| AssistantApp::new(store, window, cx),
        cx,
    )
}

impl Render for AssistantApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, controls) = {
            let state = self.store.read(cx);
            (state.tokens(), state.window_controls_style())
        };
        let store_close = self.store.clone();

        let main_stage = self.render_main_stage(&tokens, cx);
        let right_rail = self.render_right_rail(&tokens, cx);

        right_rail_shell(
            window,
            "assistant",
            "AI 助手",
            272.0,
            controls,
            &tokens,
            main_stage,
            right_rail,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::ASSISTANT_ID, window, cx)
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

impl AssistantApp {
    fn render_main_stage(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let active_receipt = self
            .active_receipt_id
            .as_deref()
            .and_then(|id| self.receipt_store.get(id))
            .cloned();

        let stage_body = if let Some(receipt) = &active_receipt {
            let center_vertically = receipt.steps.len() <= 4;
            div()
                .id("assistant-stage-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(32.0))
                .py(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .when(center_vertically, |el| el.justify_center())
                .child(self.render_active_receipt_card(receipt, tokens, cx))
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .px(px(32.0))
                .py(px(24.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(self.render_idle_stage(tokens, cx))
                .into_any_element()
        };

        let composer = self.render_input_capsule(tokens, cx);

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(stage_body)
            .child(composer)
            .into_any_element()
    }

    fn render_idle_stage(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> Div {
        div()
            .w_full()
            .max_w(px(620.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(28.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.accent_text))
                            .child("///"),
                    )
                    .child(
                        div()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child("有什么可以帮你？"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgba(tokens.text_muted))
                            .child("所有变更均需你确认后执行，并支持随时撤销"),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(self.render_suggestion_row(&SUGGESTIONS[0..3], 0, tokens, cx))
                    .child(self.render_suggestion_row(&SUGGESTIONS[3..6], 3, tokens, cx)),
            )
    }

    fn render_suggestion_row(
        &self,
        slice: &[SuggestionSpec],
        base_idx: usize,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w_full()
            .flex()
            .gap(px(10.0))
            .children(slice.iter().enumerate().map(|(offset, spec)| {
                let idx = base_idx + offset;
                let title = spec.title;
                let prompt = spec.prompt;
                let hover = tokens.pill_hover_bg;

                div()
                    .id(("assistant-suggestion", idx))
                    .flex_1()
                    .min_w_0()
                    .px(px(16.0))
                    .py(px(14.0))
                    .rounded(px(12.0))
                    .bg(rgba(tokens.widget_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .hover(move |s| s.bg(rgba(hover)))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_suggestion(title, prompt, cx);
                    }))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_primary))
                            .overflow_hidden()
                            .child(spec.title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .overflow_hidden()
                            .child(spec.hint),
                    )
            }))
    }

    fn render_active_receipt_card(
        &self,
        receipt: &TaskReceipt,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let heading = receipt_heading(receipt);
        let (dot_rgba, status_label) = receipt_status_meta(receipt, tokens);

        let mut card = div()
            .w_full()
            .max_w(px(580.0))
            .rounded(px(14.0))
            .bg(rgba(tokens.widget_bg))
            .border_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(20.0))
                    .py(px(16.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(15.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .overflow_hidden()
                            .child(heading),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(6.0))
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(rgba(dot_rgba)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(status_label),
                            ),
                    ),
            );

        if receipt.steps.is_empty() {
            let note = receipt
                .execution_notes
                .first()
                .cloned()
                .unwrap_or_else(|| receipt.summary.clone());
            card = card.child(
                div()
                    .px(px(20.0))
                    .py(px(16.0))
                    .border_t_1()
                    .border_color(rgba(tokens.hairline))
                    .text_size(px(13.0))
                    .text_color(rgba(tokens.text_secondary))
                    .child(note),
            );
        } else {
            for (idx, step) in receipt.steps.iter().enumerate() {
                let exec_note = receipt.execution_notes.get(idx).map(String::as_str);
                let right_label = step_right_label(step.risk, receipt.status);
                card = card.child(
                    div()
                        .px(px(20.0))
                        .py(px(13.0))
                        .border_t_1()
                        .border_color(rgba(tokens.hairline))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(13.5))
                                        .text_color(rgba(tokens.text_primary))
                                        .child(format!(
                                            "{}. {}",
                                            step.step_index,
                                            step_display_title(step)
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgba(tokens.text_muted))
                                        .child(right_label),
                                ),
                        )
                        .children(exec_note.map(|note| {
                            div()
                                .pl(px(16.0))
                                .text_size(px(11.5))
                                .text_color(rgba(tokens.text_muted))
                                .child(note.to_string())
                        })),
                );
            }
        }

        card.child(self.render_receipt_actions(receipt, tokens, cx))
    }

    fn render_receipt_actions(
        &self,
        receipt: &TaskReceipt,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let footer = div()
            .px(px(20.0))
            .py(px(14.0))
            .border_t_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.0));

        if receipt.status == ReceiptStatus::PendingApproval {
            let cancel_id = receipt.id.clone();
            let approve_id = receipt.id.clone();
            let approve_label = if self.busy { "执行中…" } else { "批准并执行" };
            return footer
                .child(action_button(
                    "assistant-plan-cancel",
                    "取消",
                    false,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.cancel_receipt(&cancel_id, cx);
                    }),
                ))
                .child(action_button(
                    "assistant-plan-approve",
                    approve_label,
                    true,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.approve_and_execute(approve_id.clone(), cx);
                    }),
                ));
        }

        let can_undo = receipt.status == ReceiptStatus::Executed && receipt.reversible;
        let undo_id = receipt.id.clone();

        footer
            .children(can_undo.then(|| {
                action_button(
                    "assistant-plan-undo",
                    "撤销",
                    false,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.undo_receipt_by_id(&undo_id, cx);
                    }),
                )
            }))
            .child(action_button(
                "assistant-plan-done",
                "完成",
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.active_receipt_id = None;
                    this.input_focused = true;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            ))
    }

    fn render_input_capsule(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> Div {
        let capsule_bg = if tokens.dark {
            0x161F33F2
        } else {
            0xFFFFFFF7
        };
        let border_col = if self.input_focused {
            tokens.running_dot
        } else {
            tokens.hairline
        };
        let submit_bg = if tokens.dark {
            0x0A84FFFF
        } else {
            0x007AFFFF
        };
        let submit_hover = if tokens.dark {
            0x3399FFFF
        } else {
            0x0066DBFF
        };

        let is_empty = self.prompt_input.is_empty();
        let display_text = if is_empty {
            "描述你想执行的任务…".to_string()
        } else {
            self.prompt_input.clone()
        };

        div()
            .w_full()
            .px(px(32.0))
            .pb(px(18.0))
            .pt(px(6.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(620.0))
                    .pl(px(16.0))
                    .pr(px(6.0))
                    .py(px(6.0))
                    .rounded_full()
                    .bg(rgba(capsule_bg))
                    .border_1()
                    .border_color(rgba(border_col))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(if self.input_focused {
                                tokens.accent_text
                            } else {
                                tokens.text_muted
                            }))
                            .child("///"),
                    )
                    .child(
                        div()
                            .id("assistant-composer-box")
                            .flex_1()
                            .min_w_0()
                            .py(px(4.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.input_focused = true;
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            }))
                            .text_size(px(13.5))
                            .text_color(rgba(if is_empty {
                                tokens.text_muted
                            } else {
                                tokens.text_primary
                            }))
                            .overflow_hidden()
                            .child(display_text),
                    )
                    .child(
                        div()
                            .id("assistant-composer-submit")
                            .px(px(15.0))
                            .py(px(6.0))
                            .rounded_full()
                            .bg(rgba(submit_bg))
                            .hover(move |s| s.bg(rgba(submit_hover)))
                            .cursor_pointer()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0xFFFFFFFF))
                            .on_click(cx.listener(|this, _, _, cx| this.submit_prompt(cx)))
                            .child("发送"),
                    ),
            )
    }

    fn render_right_rail(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let undoable_cnt = self.receipt_store.undoable_count();
        let undo_hover = tokens.pill_hover_bg;

        let header = div()
            .px(px(16.0))
            .py(px(12.0))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_primary))
                    .child("最近回执"),
            )
            .children((undoable_cnt > 0).then(|| {
                div()
                    .id("assistant-rail-undo-latest")
                    .px(px(8.0))
                    .py(px(3.5))
                    .rounded(px(6.0))
                    .hover(move |s| s.bg(rgba(undo_hover)))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.accent_text))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.undo_latest(cx);
                    }))
                    .child("撤销上一步")
            }));

        if self.receipt_store.receipts.is_empty() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .px(px(16.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("尚无执行记录"),
                )
                .into_any_element();
        }

        let mut list = div()
            .id("assistant-rail-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.0))
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(2.0));

        for (idx, rec) in self.receipt_store.receipts.iter().enumerate() {
            let is_selected = self.active_receipt_id.as_deref() == Some(rec.id.as_str());
            list = list.child(self.render_rail_receipt_row(rec, idx, is_selected, tokens, cx));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(list)
            .into_any_element()
    }

    fn render_rail_receipt_row(
        &self,
        rec: &TaskReceipt,
        idx: usize,
        is_selected: bool,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (dot_rgba, status_label) = receipt_status_meta(rec, tokens);
        let ts_epoch = rec
            .undone_epoch
            .or(rec.executed_epoch)
            .unwrap_or(rec.created_epoch);

        let row_bg = if is_selected {
            tokens.accent_fill
        } else {
            0x00000000
        };
        let hover = tokens.pill_hover_bg;
        let title = receipt_heading(rec);
        let view_id = rec.id.clone();

        div()
            .id(("assistant-rail-row", idx))
            .w_full()
            .px(px(10.0))
            .py(px(9.0))
            .rounded(px(9.0))
            .bg(rgba(row_bg))
            .when(!is_selected, move |el| el.hover(move |s| s.bg(rgba(hover))))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(3.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.active_receipt_id.as_deref() == Some(view_id.as_str()) {
                    this.active_receipt_id = None;
                } else {
                    this.active_receipt_id = Some(view_id.clone());
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(rgba(dot_rgba)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .font_weight(if is_selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgba(tokens.text_primary))
                            .overflow_hidden()
                            .child(title),
                    ),
            )
            .child(
                div()
                    .pl(px(13.0))
                    .text_size(px(11.0))
                    .text_color(rgba(tokens.text_muted))
                    .overflow_hidden()
                    .child(format!("{status_label} · {}", format_epoch_label(ts_epoch))),
            )
    }
}

fn receipt_heading(receipt: &TaskReceipt) -> String {
    if receipt.prompt.trim().is_empty() {
        receipt.title.clone()
    } else {
        receipt.prompt.clone()
    }
}

fn receipt_status_meta(receipt: &TaskReceipt, tokens: &ThemeTokens) -> (u32, &'static str) {
    match receipt.status {
        ReceiptStatus::PendingApproval => (0xF59E0BFF, "待确认"),
        ReceiptStatus::Executed => (tokens.status_ok, "已执行"),
        ReceiptStatus::Undone => (tokens.text_muted, "已撤销"),
        ReceiptStatus::Rejected => {
            if receipt.steps.is_empty() {
                (0xEF4444FF, "已拦截")
            } else {
                (tokens.text_muted, "已取消")
            }
        }
    }
}

fn step_right_label(risk: RiskLevel, status: ReceiptStatus) -> &'static str {
    match status {
        ReceiptStatus::PendingApproval => match risk {
            RiskLevel::ReadOnly => "只读",
            RiskLevel::ConfirmWrite | RiskLevel::SystemAction => "需确认",
        },
        ReceiptStatus::Executed => "已完成",
        ReceiptStatus::Undone => "已撤销",
        ReceiptStatus::Rejected => "未执行",
    }
}

fn step_display_title(step: &PlanStep) -> String {
    match &step.action {
        StepAction::InspectWindows => "读取当前窗口布局".into(),
        StepAction::ToggleTiling => "应用左右分屏".into(),
        StepAction::InspectDirectory { target } => match target.as_str() {
            "Downloads" => "扫描下载文件夹".into(),
            "Documents" => "检查文稿文件夹".into(),
            _ => format!("检查 {target} 文件夹"),
        },
        StepAction::OrganizeDownloads => "按文件类型归类下载文件".into(),
        StepAction::SearchScreenshots { query } => {
            if query.is_empty() {
                "查找最近的屏幕截图".into()
            } else {
                format!("查找包含「{query}」的截图")
            }
        }
        StepAction::PrefixFilesPreview { prefix } => {
            format!("生成前缀「{prefix}」重命名清单")
        }
        StepAction::CreateTask { title, .. } => format!("添加待办：{title}"),
        StepAction::SetVolume { percent } => {
            if *percent == 0 {
                "设为静音".into()
            } else {
                format!("将系统音量设为 {percent}%")
            }
        }
        StepAction::SetTheme { dark } => match dark {
            Some(true) => "切换至深色外观".into(),
            Some(false) => "切换至浅色外观".into(),
            None => "切换系统外观".into(),
        },
        StepAction::CaptureScreenshot => "截取当前屏幕".into(),
        StepAction::InspectSystemStatus => "读取系统运行状态".into(),
    }
}
