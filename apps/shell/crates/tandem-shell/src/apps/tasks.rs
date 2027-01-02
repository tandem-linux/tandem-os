//! Built-in TandemOS `提醒事项` (`tasks`) GPUI application.
//!
//! Spatial Archetype (Apple Human Interface Guidelines — macOS Reminders):
//! - Left Frosted Sidebar (`224px`):
//!   - 2×2 smart tiles (`今天`, `计划`, `旗标`, `全部`) + `已完成` with `24×24` circular badges,
//!     top-right bold counts, and bottom-left labels
//!   - `1px` hairline divider + `我的列表` colored dot rows + quiet `+ 添加列表` footer
//! - Right Checklist Sheet:
//!   - Large clean `26px` bold accent header (title on left, count on right)
//!   - `1px` hairline-divided rows with `18×18` circular checkbox, `13.5px` title,
//!     single quiet `11.5px` muted metadata line (`工作 · 今天`), subtle `★` flag, and hover/selection `×`
//!   - Single quiet bottom quick-add input line (`+ 新提醒事项`)

use crate::{
    apps::common::{
        KeyEditResult, action_button, app_shell_layout, apply_text_key, close_builtin_window,
        open_standard_window,
    },
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    SharedString, Window, WindowHandle, div, prelude::*, px, rgb, rgba,
};
use std::path::PathBuf;
use tandem_core::{
    apps::tasks::{
        self as tasks_core, ChecklistInteropSource, TaskCounts, TaskFilter, TaskItem, TaskPriority,
        TaskSource, TaskStore,
    },
    catalog,
    theme::ThemeTokens,
};

const SHORT_NOTE_MAX_CHARS: usize = 18;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputMode {
    None,
    QuickAdd,
    NewList,
}

struct BentoTileSpec {
    idx: usize,
    label: &'static str,
    glyph: SharedString,
    badge_bg: u32,
    active_bg: u32,
    count: usize,
    target: TaskFilter,
}

pub struct TasksApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    tasks_path: PathBuf,
    task_store: TaskStore,
    filter: TaskFilter,
    selected_task_id: Option<u64>,
    input_mode: InputMode,
    quick_add_title: String,
    quick_add_list: String,
    new_list_name: String,
    interop_sources: Vec<ChecklistInteropSource>,
}

impl TasksApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let tasks_path = tasks_core::default_tasks_path();
        let task_store =
            tasks_core::load_tasks_from(&tasks_path).unwrap_or_else(|_| TaskStore::empty());
        let default_list = task_store
            .lists
            .first()
            .cloned()
            .unwrap_or_else(|| "工作".to_string());

        cx.spawn(async move |this, cx| {
            let sources = cx
                .background_executor()
                .spawn(async move { tasks_core::scan_checklist_interop_dirs() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.interop_sources = sources;
                cx.notify();
            });
        })
        .detach();

        Self {
            store,
            focus_handle,
            tasks_path,
            task_store,
            filter: TaskFilter::AllActive,
            selected_task_id: None,
            input_mode: InputMode::None,
            quick_add_title: String::new(),
            quick_add_list: default_list,
            new_list_name: String::new(),
            interop_sources: Vec::new(),
        }
    }

    fn persist(&self) {
        let _ = tasks_core::save_tasks_to(&self.tasks_path, &self.task_store);
    }

    fn set_filter(&mut self, filter: TaskFilter, cx: &mut Context<Self>) {
        if let TaskFilter::List(ref list) = filter {
            self.quick_add_list = list.clone();
        }
        if self.input_mode == InputMode::NewList {
            self.input_mode = InputMode::None;
            self.new_list_name.clear();
        }
        self.selected_task_id = None;
        self.filter = filter;
        cx.notify();
    }

    fn start_quick_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input_mode = InputMode::QuickAdd;
        if let TaskFilter::List(ref list) = self.filter {
            self.quick_add_list = list.clone();
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn start_new_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input_mode = InputMode::NewList;
        self.new_list_name.clear();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn submit_quick_add(&mut self, cx: &mut Context<Self>) {
        let title = self.quick_add_title.trim().to_string();
        if title.is_empty() {
            self.input_mode = InputMode::None;
            cx.notify();
            return;
        }

        let today = tasks_core::today_ymd();
        let target_list = match &self.filter {
            TaskFilter::List(name) => name.clone(),
            _ => self.quick_add_list.clone(),
        };
        let effective_due =
            matches!(self.filter, TaskFilter::Today | TaskFilter::Scheduled).then_some(today);
        let effective_starred = matches!(self.filter, TaskFilter::Important);

        if let Ok(created) = self.task_store.add_task(
            &title,
            &target_list,
            TaskPriority::Medium,
            effective_due,
            effective_starred,
        ) {
            self.quick_add_title.clear();
            self.input_mode = InputMode::None;
            self.selected_task_id = Some(created.id);
            if matches!(self.filter, TaskFilter::Completed) {
                self.filter = TaskFilter::AllActive;
            }
            self.persist();
        }
        cx.notify();
    }

    fn submit_new_list(&mut self, cx: &mut Context<Self>) {
        let name = self.new_list_name.trim().to_string();
        if name.is_empty() {
            self.input_mode = InputMode::None;
            self.new_list_name.clear();
            cx.notify();
            return;
        }
        if let Ok(created) = self.task_store.add_list(&name) {
            self.new_list_name.clear();
            self.input_mode = InputMode::None;
            self.quick_add_list = created.clone();
            self.selected_task_id = None;
            self.filter = TaskFilter::List(created);
            self.persist();
        }
        cx.notify();
    }

    fn toggle_completed(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.task_store.toggle_completed(id).is_some() {
            self.persist();
            cx.notify();
        }
    }

    fn toggle_starred(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.task_store.toggle_starred(id).is_some() {
            self.persist();
            cx.notify();
        }
    }

    fn cycle_task_priority(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.task_store.cycle_priority(id).is_some() {
            self.persist();
            cx.notify();
        }
    }

    fn send_reminder(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(task) = self.task_store.find_task(id) else {
            return;
        };
        let today = tasks_core::today_ymd();
        let (summary, body) = tasks_core::format_reminder_notification(task, &today);
        self.store.update(cx, |s, cx| {
            s.notifications.push_local("提醒事项", &summary, &body);
            cx.notify();
        });
    }

    fn delete_task(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.task_store.delete_task(id).is_some() {
            if self.selected_task_id == Some(id) {
                self.selected_task_id = None;
            }
            self.persist();
            cx.notify();
        }
    }

    fn undo_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(restored) = self.task_store.undo_delete() {
            self.selected_task_id = Some(restored.id);
            self.persist();
            cx.notify();
        }
    }

    fn clear_completed(&mut self, cx: &mut Context<Self>) {
        if self.task_store.clear_completed() > 0 {
            self.selected_task_id = None;
            self.persist();
            cx.notify();
        }
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let today = tasks_core::today_ymd();
        let visible = self.task_store.filtered_tasks(&self.filter, &today);
        if visible.is_empty() {
            self.selected_task_id = None;
            return;
        }
        let next_idx = match self
            .selected_task_id
            .and_then(|id| visible.iter().position(|t| t.id == id))
        {
            Some(cur) => {
                let len = visible.len() as isize;
                (cur as isize + delta).rem_euclid(len) as usize
            }
            None if delta >= 0 => 0,
            None => visible.len() - 1,
        };
        self.selected_task_id = Some(visible[next_idx].id);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let alt = ev.keystroke.modifiers.alt;

        if ctrl && key.eq_ignore_ascii_case("z") {
            let can_undo_here = match self.input_mode {
                InputMode::None => true,
                InputMode::QuickAdd => self.quick_add_title.is_empty(),
                InputMode::NewList => self.new_list_name.is_empty(),
            };
            if can_undo_here {
                self.undo_delete(cx);
                return;
            }
        }

        if ctrl && key.eq_ignore_ascii_case("n") {
            self.start_quick_add(window, cx);
            return;
        }

        match self.input_mode {
            InputMode::QuickAdd => match apply_text_key(&mut self.quick_add_title, ev) {
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Submit => self.submit_quick_add(cx),
                KeyEditResult::Escape => {
                    self.input_mode = InputMode::None;
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            },
            InputMode::NewList => match apply_text_key(&mut self.new_list_name, ev) {
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Submit => self.submit_new_list(cx),
                KeyEditResult::Escape => {
                    self.input_mode = InputMode::None;
                    self.new_list_name.clear();
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            },
            InputMode::None => {
                if ctrl || alt {
                    return;
                }
                match key {
                    "n" | "N" => self.start_quick_add(window, cx),
                    "l" | "L" => self.start_new_list(window, cx),
                    "up" => self.move_selection(-1, cx),
                    "down" => self.move_selection(1, cx),
                    "1" => self.set_filter(TaskFilter::Today, cx),
                    "2" => self.set_filter(TaskFilter::Scheduled, cx),
                    "3" => self.set_filter(TaskFilter::Important, cx),
                    "4" => self.set_filter(TaskFilter::AllActive, cx),
                    "5" => self.set_filter(TaskFilter::Completed, cx),
                    "space" | " " => {
                        if let Some(id) = self.selected_task_id {
                            self.toggle_completed(id, cx);
                        }
                    }
                    "backspace" | "delete" => {
                        if let Some(id) = self.selected_task_id {
                            self.delete_task(id, cx);
                        }
                    }
                    "f" | "F" | "s" | "S" => {
                        if let Some(id) = self.selected_task_id {
                            self.toggle_starred(id, cx);
                        }
                    }
                    "p" | "P" => {
                        if let Some(id) = self.selected_task_id {
                            self.cycle_task_priority(id, cx);
                        }
                    }
                    "r" | "R" => {
                        if let Some(id) = self.selected_task_id {
                            self.send_reminder(id, cx);
                        }
                    }
                    "escape" => {
                        if self.selected_task_id.take().is_some() {
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn render_bento_tile(
        &self,
        spec: BentoTileSpec,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let active = self.filter == spec.target;
        let tile_bg = if active {
            spec.active_bg
        } else {
            tokens.widget_bg
        };
        let tile_border = if active {
            spec.active_bg
        } else {
            tokens.hairline
        };
        let badge_fill = if active { 0xFFFFFF33 } else { spec.badge_bg };
        let hover_bg = if active {
            spec.active_bg
        } else {
            tokens.pill_hover_bg
        };
        let count_color = if active {
            0xFFFFFFFF
        } else {
            tokens.text_primary
        };
        let label_color = if active {
            0xFFFFFFEE
        } else {
            tokens.text_secondary
        };
        let target_click = spec.target;

        div()
            .id(("tasks-bento", spec.idx))
            .flex_1()
            .min_w_0()
            .p(px(9.5))
            .rounded(px(11.5))
            .bg(rgba(tile_bg))
            .border_1()
            .border_color(rgba(tile_border))
            .hover(move |s| s.bg(rgba(hover_bg)))
            .cursor_pointer()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(7.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_filter(target_click.clone(), cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(circle_badge(spec.glyph, badge_fill))
                    .child(
                        div()
                            .text_size(px(19.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(count_color))
                            .child(spec.count.to_string()),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(label_color))
                    .truncate()
                    .child(spec.label),
            )
            .into_any_element()
    }

    fn render_sidebar(
        &self,
        counts: &TaskCounts,
        today_ymd: &str,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row1_left = BentoTileSpec {
            idx: 0,
            label: "今天",
            glyph: today_day_glyph(today_ymd).into(),
            badge_bg: if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF },
            active_bg: if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF },
            count: counts.today,
            target: TaskFilter::Today,
        };
        let row1_right = BentoTileSpec {
            idx: 1,
            label: "计划",
            glyph: "○".into(),
            badge_bg: if tokens.dark { 0xFF453AFF } else { 0xFF3B30FF },
            active_bg: 0xDC2626FF,
            count: counts.scheduled,
            target: TaskFilter::Scheduled,
        };
        let row2_left = BentoTileSpec {
            idx: 2,
            label: "旗标",
            glyph: "★".into(),
            badge_bg: if tokens.dark { 0xFF9F0AFF } else { 0xFF9500FF },
            active_bg: 0xD97706FF,
            count: counts.important,
            target: TaskFilter::Important,
        };
        let row2_right = BentoTileSpec {
            idx: 3,
            label: "全部",
            glyph: "●".into(),
            badge_bg: if tokens.dark { 0x636A78FF } else { 0x525866FF },
            active_bg: if tokens.dark { 0x475569FF } else { 0x334155FF },
            count: counts.all_active,
            target: TaskFilter::AllActive,
        };

        let completed_active = self.filter == TaskFilter::Completed;
        let completed_bg = if completed_active {
            0x059669FF
        } else {
            tokens.widget_bg
        };
        let completed_border = if completed_active {
            0x059669FF
        } else {
            tokens.hairline
        };
        let completed_hover = if completed_active {
            0x059669FF
        } else {
            tokens.pill_hover_bg
        };
        let completed_fg = if completed_active {
            0xFFFFFFFF
        } else {
            tokens.text_secondary
        };
        let completed_count_fg = if completed_active {
            0xFFFFFFFF
        } else {
            tokens.text_primary
        };
        let completed_badge_bg = if completed_active {
            0xFFFFFF33
        } else if tokens.dark {
            0x30D158FF
        } else {
            0x34C759FF
        };

        let new_list_active = self.input_mode == InputMode::NewList;
        let has_interop = !self.interop_sources.is_empty();
        let pill_hover = tokens.pill_hover_bg;

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(6.0))
            .child(
                div()
                    .id("tasks-sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    // 2×2 Apple Reminders Smart Tiles
                    .child(
                        div()
                            .flex()
                            .gap(px(7.0))
                            .child(self.render_bento_tile(row1_left, tokens, cx))
                            .child(self.render_bento_tile(row1_right, tokens, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(7.0))
                            .child(self.render_bento_tile(row2_left, tokens, cx))
                            .child(self.render_bento_tile(row2_right, tokens, cx)),
                    )
                    // Compact "已完成" smart tile
                    .child(
                        div()
                            .id("tasks-bento-completed")
                            .px(px(9.5))
                            .py(px(7.0))
                            .rounded(px(11.5))
                            .bg(rgba(completed_bg))
                            .border_1()
                            .border_color(rgba(completed_border))
                            .hover(move |s| s.bg(rgba(completed_hover)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_filter(TaskFilter::Completed, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(circle_badge("✓", completed_badge_bg))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(completed_fg))
                                            .child("已完成"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(completed_count_fg))
                                    .child(counts.completed.to_string()),
                            ),
                    )
                    // Hairline divider
                    .child(div().h(px(1.0)).my(px(3.0)).bg(rgba(tokens.hairline)))
                    // "我的列表" section header
                    .child(
                        div()
                            .px(px(8.0))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_muted))
                            .child("我的列表"),
                    )
                    // Colored dot custom list rows
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .children(self.task_store.lists.iter().enumerate().map(
                                |(idx, list_name)| {
                                    let target = TaskFilter::List(list_name.clone());
                                    let active = self.filter == target;
                                    let dot_color = list_dot_color(list_name, idx, tokens.dark);
                                    let count = counts.by_list.get(list_name).copied().unwrap_or(0);
                                    let row_bg = if active {
                                        tokens.accent_fill
                                    } else {
                                        0x00000000
                                    };
                                    let row_fg = if active {
                                        tokens.text_primary
                                    } else {
                                        tokens.text_secondary
                                    };
                                    let count_fg = if active {
                                        tokens.text_primary
                                    } else {
                                        tokens.text_muted
                                    };
                                    let display_name = list_name.clone();

                                    div()
                                        .id(("tasks-list-nav", idx))
                                        .px(px(8.0))
                                        .py(px(6.5))
                                        .rounded(px(8.5))
                                        .bg(rgba(row_bg))
                                        .hover(move |s| s.bg(rgba(pill_hover)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_filter(target.clone(), cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(10.0))
                                                        .text_color(rgba(dot_color))
                                                        .child("●"),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(12.5))
                                                        .font_weight(if active {
                                                            FontWeight::SEMIBOLD
                                                        } else {
                                                            FontWeight::NORMAL
                                                        })
                                                        .text_color(rgba(row_fg))
                                                        .truncate()
                                                        .child(display_name),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .text_size(px(11.5))
                                                .text_color(rgba(count_fg))
                                                .child(count.to_string()),
                                        )
                                },
                            )),
                    )
                    // Quiet external read-only lists (only when external provider dirs exist)
                    .children(has_interop.then(|| {
                        div()
                            .mt(px(4.0))
                            .pt(px(6.0))
                            .border_t_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .pb(px(2.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_muted))
                                    .child("外部列表"),
                            )
                            .children(self.interop_sources.iter().enumerate().map(|(idx, src)| {
                                div()
                                    .id(("tasks-interop", idx))
                                    .px(px(8.0))
                                    .py(px(5.5))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child("○"),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(12.0))
                                                    .text_color(rgba(tokens.text_secondary))
                                                    .truncate()
                                                    .child(src.provider_id.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(rgba(tokens.text_muted))
                                            .child(src.file_count.to_string()),
                                    )
                            }))
                    })),
            )
            // Quiet "+ 添加列表" pinned at the bottom of the sidebar
            .child(if new_list_active {
                let has_name = !self.new_list_name.trim().is_empty();
                div()
                    .px(px(8.0))
                    .py(px(5.5))
                    .rounded(px(8.5))
                    .bg(rgba(tokens.widget_bg))
                    .border_1()
                    .border_color(rgba(tokens.accent_text))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(if self.new_list_name.is_empty() {
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .truncate()
                            .child("▏列表名称")
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_primary))
                            .truncate()
                            .child(format!("{}▏", self.new_list_name))
                    })
                    .child(if has_name {
                        div()
                            .id("tasks-new-list-submit")
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(5.5))
                            .hover(move |s| s.bg(rgba(pill_hover)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.accent_text))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_new_list(cx);
                            }))
                            .child("添加")
                            .into_any_element()
                    } else {
                        div()
                            .id("tasks-new-list-cancel")
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(5.0))
                            .hover(move |s| s.bg(rgba(pill_hover)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_mode = InputMode::None;
                                this.new_list_name.clear();
                                cx.notify();
                            }))
                            .child("×")
                            .into_any_element()
                    })
                    .into_any_element()
            } else {
                div()
                    .id("tasks-add-list-btn")
                    .px(px(8.0))
                    .py(px(6.0))
                    .rounded(px(8.5))
                    .hover(move |s| s.bg(rgba(pill_hover)))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(rgba(tokens.text_secondary))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.start_new_list(window, cx);
                    }))
                    .child("+ 添加列表")
                    .into_any_element()
            })
            .into_any_element()
    }

    fn render_task_row(
        &self,
        idx: usize,
        task: &TaskItem,
        today_ymd: &str,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let task_id = task.id;
        let completed = task.completed;
        let starred = task.starred;
        let is_selected = self.selected_task_id == Some(task_id);
        let show_list_tag = !matches!(self.filter, TaskFilter::List(_));
        let view_accent = filter_accent_color(&self.filter, &self.task_store.lists, tokens.dark);

        let row_bg = if is_selected {
            if tokens.dark {
                0xFFFFFF0B
            } else {
                0x0F172A07
            }
        } else {
            0x00000000
        };
        let row_hover = if tokens.dark {
            0xFFFFFF09
        } else {
            0x0F172A06
        };
        let pill_hover = tokens.pill_hover_bg;
        let del_hover = if tokens.dark { 0xEF44442E } else { 0xEF444416 };
        let ring_color = if tokens.dark {
            0x94A3B86E
        } else {
            0x64748B5C
        };

        let mut title_el = div()
            .text_size(px(13.5))
            .text_color(rgba(if completed {
                tokens.text_muted
            } else {
                tokens.text_primary
            }))
            .truncate()
            .child(task.title.clone());
        if completed {
            title_el = title_el.line_through();
        }

        let second_line = build_task_second_line(task, today_ymd, show_list_tag);

        // Circular 18×18 checkbox on left
        let radio_circle = if completed {
            div()
                .id(("tasks-check", idx))
                .flex_shrink_0()
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(rgba(view_accent))
                .hover(|s| s.opacity(0.84))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_completed(task_id, cx);
                }))
                .child("✓")
        } else {
            div()
                .id(("tasks-check", idx))
                .flex_shrink_0()
                .w(px(18.0))
                .h(px(18.0))
                .p(px(1.5))
                .rounded_full()
                .bg(rgba(ring_color))
                .hover(|s| s.opacity(0.75))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_completed(task_id, cx);
                }))
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .bg(rgba(tokens.window_canvas_bg)),
                )
        };

        div()
            .id(("tasks-row", idx))
            .w_full()
            .px(px(6.0))
            .py(px(10.5))
            .bg(rgba(row_bg))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .hover(move |s| s.bg(rgba(row_hover)))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            // Left: 18×18 circular checkbox + clean title & single quiet muted second line
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(radio_circle)
                    .child(
                        div()
                            .id(("tasks-body", idx))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.selected_task_id = if this.selected_task_id == Some(task_id) {
                                    None
                                } else {
                                    Some(task_id)
                                };
                                if this.input_mode != InputMode::None {
                                    this.input_mode = InputMode::None;
                                }
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            }))
                            .child(title_el)
                            .children((!second_line.is_empty()).then(|| {
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .truncate()
                                    .child(second_line)
                            })),
                    ),
            )
            // Right: ONLY subtle ★ flag when flagged (or quiet star toggle) + subtle × on selection/hover
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .id(("tasks-star", idx))
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded(px(6.0))
                            .opacity(if starred {
                                1.0
                            } else if is_selected {
                                0.72
                            } else {
                                0.0
                            })
                            .hover(move |s| s.opacity(1.0).bg(rgba(pill_hover)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.0))
                            .text_color(rgba(if starred {
                                star_color(tokens)
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_starred(task_id, cx);
                            }))
                            .child(if starred { "★" } else { "☆" }),
                    )
                    .child(
                        div()
                            .id(("tasks-del", idx))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded(px(6.0))
                            .opacity(if is_selected { 0.78 } else { 0.0 })
                            .hover(move |s| s.opacity(1.0).bg(rgba(del_hover)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.5))
                            .text_color(rgba(tokens.text_muted))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.delete_task(task_id, cx);
                            }))
                            .child("×"),
                    ),
            )
            .into_any_element()
    }

    fn render_composer_bar(
        &self,
        view_accent: u32,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let typing = self.input_mode == InputMode::QuickAdd;
        let can_submit = !self.quick_add_title.trim().is_empty();
        let pill_hover = tokens.pill_hover_bg;
        let idle_inset_bg = if tokens.dark {
            0xFFFFFF07
        } else {
            0x0F172A05
        };

        div()
            .px(px(24.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(rgba(tokens.hairline))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("tasks-quick-add-input")
                            .flex_1()
                            .min_w_0()
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(9.0))
                            .bg(rgba(if typing {
                                tokens.widget_bg
                            } else {
                                idle_inset_bg
                            }))
                            .when(typing, |el| el.border_1().border_color(rgba(view_accent)))
                            .hover(move |s| s.bg(rgba(pill_hover)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_quick_add(window, cx);
                            }))
                            .child(if typing {
                                if self.quick_add_title.is_empty() {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(13.0))
                                        .text_color(rgba(tokens.text_muted))
                                        .truncate()
                                        .child("▏新提醒事项")
                                } else {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(13.0))
                                        .text_color(rgba(tokens.text_primary))
                                        .truncate()
                                        .child(format!("{}▏", self.quick_add_title))
                                }
                            } else if !self.quick_add_title.is_empty() {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.0))
                                    .text_color(rgba(tokens.text_primary))
                                    .truncate()
                                    .child(self.quick_add_title.clone())
                            } else {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .truncate()
                                    .child("+ 新提醒事项")
                            }),
                    )
                    .children(can_submit.then(|| {
                        action_button(
                            "tasks-quick-add-submit",
                            "添加",
                            true,
                            tokens,
                            cx.listener(|this, _, _, cx| {
                                this.submit_quick_add(cx);
                            }),
                        )
                    })),
            )
            .into_any_element()
    }

    fn render_main(
        &self,
        counts: &TaskCounts,
        visible_tasks: &[TaskItem],
        today_ymd: &str,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let has_undo = !self.task_store.deleted_stack.is_empty();
        let show_clear_completed =
            matches!(self.filter, TaskFilter::Completed) && counts.completed > 0;
        let view_accent = filter_accent_color(&self.filter, &self.task_store.lists, tokens.dark);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // 1. Large Clean Header ("全部" 26px bold on left, count 26px bold on right)
            .child(
                div()
                    .px(px(24.0))
                    .pt(px(18.0))
                    .pb(px(12.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(26.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(view_accent))
                            .truncate()
                            .child(filter_display_title(&self.filter)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .children(has_undo.then(|| {
                                action_button(
                                    "tasks-undo-del",
                                    "撤销",
                                    false,
                                    tokens,
                                    cx.listener(|this, _, _, cx| this.undo_delete(cx)),
                                )
                            }))
                            .children(show_clear_completed.then(|| {
                                action_button(
                                    "tasks-clear-done",
                                    "清除",
                                    false,
                                    tokens,
                                    cx.listener(|this, _, _, cx| this.clear_completed(cx)),
                                )
                            }))
                            .child(
                                div()
                                    .text_size(px(26.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(view_accent))
                                    .child(visible_tasks.len().to_string()),
                            ),
                    ),
            )
            // 2. Hairline-Divided Checklist Rows
            .child(
                div()
                    .id("tasks-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(24.0))
                    .py(px(4.0))
                    .flex()
                    .flex_col()
                    .children(if visible_tasks.is_empty() {
                        vec![
                            div()
                                .py(px(72.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.5))
                                .text_color(rgba(tokens.text_muted))
                                .child("无提醒事项")
                                .into_any_element(),
                        ]
                    } else {
                        visible_tasks
                            .iter()
                            .enumerate()
                            .map(|(idx, task)| {
                                self.render_task_row(idx, task, today_ymd, tokens, cx)
                            })
                            .collect()
                    }),
            )
            // 3. Single Clean Bottom Quick-Add Bar
            .child(self.render_composer_bar(view_accent, tokens, cx))
            .into_any_element()
    }
}

impl Focusable for TasksApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_tasks_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<TasksApp>>> {
    open_standard_window(
        "提醒事项",
        "tandem-tasks",
        900.0,
        620.0,
        move |window, cx| TasksApp::new(store, window, cx),
        cx,
    )
}

impl Render for TasksApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();

        let today = tasks_core::today_ymd();
        let counts = self.task_store.counts(&today);
        let visible_tasks = self.task_store.filtered_tasks(&self.filter, &today);

        let sidebar = self.render_sidebar(&counts, &today, &tokens, cx);
        let main = self.render_main(&counts, &visible_tasks, &today, &tokens, cx);

        app_shell_layout(
            window,
            "tasks",
            "提醒事项",
            "",
            224.0,
            controls,
            &tokens,
            sidebar,
            main,
            move |_, window, cx| close_builtin_window(&store_close, catalog::TASKS_ID, window, cx),
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

/// Circular `24×24` Apple Reminders smart-tile icon badge (`rounded_full()`).
fn circle_badge(glyph: impl Into<SharedString>, bg_rgba: u32) -> Div {
    div()
        .w(px(24.0))
        .h(px(24.0))
        .rounded_full()
        .bg(rgba(bg_rgba))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(glyph.into())
}

/// Extract today's day-of-month digits (e.g. `"2"` or `"18"`) for the `今天` circular badge.
fn today_day_glyph(today_ymd: &str) -> String {
    today_ymd
        .split('-')
        .nth(2)
        .map(|d| d.trim_start_matches('0'))
        .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
        .map_or_else(|| "●".to_string(), ToString::to_string)
}

/// Concise Apple Reminders Chinese title for each active filter view.
fn filter_display_title(filter: &TaskFilter) -> String {
    match filter {
        TaskFilter::Today => "今天".to_string(),
        TaskFilter::Scheduled => "计划".to_string(),
        TaskFilter::Important => "旗标".to_string(),
        TaskFilter::AllActive => "全部".to_string(),
        TaskFilter::Completed => "已完成".to_string(),
        TaskFilter::List(name) => name.clone(),
    }
}

/// Build the single quiet muted second line (`工作 · 今天` — appending short notes after ` — `).
fn build_task_second_line(task: &TaskItem, today_ymd: &str, show_list_tag: bool) -> String {
    let mut parts = Vec::new();
    if show_list_tag && !task.list_name.is_empty() {
        parts.push(task.list_name.clone());
    }
    if let Some(due) = task.due_date.as_deref().filter(|d| !d.is_empty()) {
        let (due_label, _) = tasks_core::format_due_badge(due, today_ymd);
        parts.push(due_label);
    }
    if let TaskSource::ChecklistInterop(_) = &task.source {
        parts.push(task.source.label());
    }

    let note = task.notes.trim();
    let short_note = (!note.is_empty() && note.chars().count() <= SHORT_NOTE_MAX_CHARS)
        .then_some(note);

    match (parts.is_empty(), short_note) {
        (true, None) => String::new(),
        (true, Some(n)) => n.to_string(),
        (false, None) => parts.join(" · "),
        (false, Some(n)) => format!("{} — {n}", parts.join(" · ")),
    }
}

/// Accent color for the checklist header title, jumbo count, and completed checkboxes.
fn filter_accent_color(filter: &TaskFilter, lists: &[String], dark: bool) -> u32 {
    match filter {
        TaskFilter::Today => {
            if dark {
                0x0A84FFFF
            } else {
                0x007AFFFF
            }
        }
        TaskFilter::Scheduled => {
            if dark {
                0xFF453AFF
            } else {
                0xDC2626FF
            }
        }
        TaskFilter::Important => {
            if dark {
                0xFF9F0AFF
            } else {
                0xD97706FF
            }
        }
        TaskFilter::AllActive => {
            if dark {
                0x94A3B8FF
            } else {
                0x334155FF
            }
        }
        TaskFilter::Completed => {
            if dark {
                0x34D399FF
            } else {
                0x059669FF
            }
        }
        TaskFilter::List(name) => {
            let idx = lists.iter().position(|l| l == name).unwrap_or(0);
            list_dot_color(name, idx, dark)
        }
    }
}

/// Signature dot & title accent color for custom lists (`工作`, `个人`, `系统维护`, and user lists).
fn list_dot_color(name: &str, idx: usize, dark: bool) -> u32 {
    match name {
        "工作" => {
            if dark {
                0x0A84FFFF
            } else {
                0x007AFFFF
            }
        }
        "个人" => {
            if dark {
                0x30D158FF
            } else {
                0x10B981FF
            }
        }
        "系统维护" | "系统" => {
            if dark {
                0xBF5AF2FF
            } else {
                0x7C3AEDFF
            }
        }
        _ => {
            const LIGHT_PALETTE: &[u32] = &[0x0891B2FF, 0xE11D48FF, 0xD97706FF, 0x4F46E5FF];
            const DARK_PALETTE: &[u32] = &[0x22D3EEFF, 0xFB7185FF, 0xFBBF24FF, 0x818CF8FF];
            let palette = if dark { DARK_PALETTE } else { LIGHT_PALETTE };
            palette[idx % palette.len()]
        }
    }
}

fn star_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0xFF9F0AFF } else { 0xFF9500FF }
}
