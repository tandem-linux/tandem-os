//! Built-in TandemOS `系统监视器` (`monitor`) GPUI application.

use crate::apps::common::{
    KeyEditResult, action_button, apply_text_key, close_builtin_window, danger_button,
    format_bytes, open_standard_window, seg_tab, segmented_bar, single_canvas_shell,
};
use crate::state::ShellStore;
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    Window, WindowHandle, div, prelude::*, px, relative, rgba,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tandem_core::{
    apps::monitor::{
        HISTORY_CAPACITY, MonitorPrefs, MonitorSampler, MonitorSnapshot, NetInterfaceRate,
        ProcessInfo, ProcessSort, filter_and_sort_processes, format_rate, terminate_process,
    },
    catalog,
    theme::ThemeTokens,
};

const MAX_VISIBLE_PROCESS_ROWS: usize = 220;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MonitorTab {
    #[default]
    Cpu,
    Memory,
    Network,
    Services,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableSort {
    Cpu,
    Memory,
    Threads,
    Pid,
    Name,
}

impl TableSort {
    fn from_process_sort(sort: ProcessSort) -> Self {
        match sort {
            ProcessSort::Cpu => Self::Cpu,
            ProcessSort::Memory => Self::Memory,
            ProcessSort::Pid => Self::Pid,
            ProcessSort::Name => Self::Name,
        }
    }

    fn to_process_sort(self) -> Option<ProcessSort> {
        match self {
            Self::Cpu => Some(ProcessSort::Cpu),
            Self::Memory => Some(ProcessSort::Memory),
            Self::Threads => None,
            Self::Pid => Some(ProcessSort::Pid),
            Self::Name => Some(ProcessSort::Name),
        }
    }

    fn default_descending(self) -> bool {
        matches!(self, Self::Cpu | Self::Memory | Self::Threads)
    }
}

pub struct MonitorApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    sampler: Arc<Mutex<MonitorSampler>>,
    snapshot: MonitorSnapshot,
    tab: MonitorTab,
    table_sort: TableSort,
    sort_reversed: bool,
    prefs: MonitorPrefs,
    prefs_path: PathBuf,
    search_query: String,
    search_focused: bool,
    selected_pid: Option<u32>,
    confirming_pid: Option<u32>,
    paused: bool,
}

impl MonitorApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let prefs_path = MonitorPrefs::default_path();
        let has_saved_prefs = prefs_path.exists();
        let mut prefs = MonitorPrefs::load(&prefs_path);
        if !has_saved_prefs {
            prefs.sort = ProcessSort::Cpu;
        }
        let table_sort = TableSort::from_process_sort(prefs.sort);
        let sampler = Arc::new(Mutex::new(MonitorSampler::default()));

        let app = Self {
            store,
            focus_handle,
            sampler,
            snapshot: MonitorSnapshot::default(),
            tab: MonitorTab::Cpu,
            table_sort,
            sort_reversed: false,
            prefs,
            prefs_path,
            search_query: String::new(),
            search_focused: false,
            selected_pid: None,
            confirming_pid: None,
            paused: false,
        };
        app.start_refresh_loop(cx);
        app
    }

    fn start_refresh_loop(&self, cx: &mut Context<Self>) {
        let sampler = Arc::clone(&self.sampler);
        cx.spawn(async move |this, cx| {
            let mut warmup_tick = true;
            loop {
                let Ok(should_sample) = this.update(cx, |app, _| !app.paused) else {
                    break;
                };
                if should_sample {
                    let sampler_bg = Arc::clone(&sampler);
                    let snap = cx
                        .background_executor()
                        .spawn(async move {
                            let mut guard = sampler_bg.lock().unwrap_or_else(|e| e.into_inner());
                            guard.sample()
                        })
                        .await;
                    let alive = this
                        .update(cx, |app, cx| {
                            app.apply_snapshot(snap);
                            cx.notify();
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
                let delay = if warmup_tick {
                    warmup_tick = false;
                    Duration::from_millis(300)
                } else {
                    Duration::from_secs(2)
                };
                cx.background_executor().timer(delay).await;
            }
        })
        .detach();
    }

    fn apply_snapshot(&mut self, snap: MonitorSnapshot) {
        if let Some(pid) = self.selected_pid
            && !snap.processes.iter().any(|p| p.pid == pid)
        {
            self.selected_pid = None;
            self.confirming_pid = None;
        }
        self.snapshot = snap;
    }

    fn refresh_now(&mut self, cx: &mut Context<Self>) {
        let sampler = Arc::clone(&self.sampler);
        cx.spawn(async move |this, cx| {
            let snap = cx
                .background_executor()
                .spawn(async move {
                    let mut guard = sampler.lock().unwrap_or_else(|e| e.into_inner());
                    guard.sample()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.apply_snapshot(snap);
                cx.notify();
            });
        })
        .detach();
    }

    fn persist_prefs(&self) {
        let _ = self.prefs.save(&self.prefs_path);
    }

    fn switch_tab(&mut self, tab: MonitorTab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.confirming_pid = None;
        match tab {
            MonitorTab::Cpu => self.apply_sort(TableSort::Cpu, false),
            MonitorTab::Memory => self.apply_sort(TableSort::Memory, false),
            MonitorTab::Network | MonitorTab::Services => {}
        }
        cx.notify();
    }

    fn apply_sort(&mut self, sort: TableSort, toggle_if_same: bool) {
        if self.table_sort == sort {
            if toggle_if_same {
                self.sort_reversed = !self.sort_reversed;
            }
        } else {
            self.table_sort = sort;
            self.sort_reversed = false;
        }
        if let Some(core_sort) = sort.to_process_sort()
            && self.prefs.sort != core_sort
        {
            self.prefs.sort = core_sort;
            self.persist_prefs();
        }
    }

    fn click_column_sort(&mut self, sort: TableSort, cx: &mut Context<Self>) {
        self.apply_sort(sort, true);
        cx.notify();
    }

    fn toggle_kernel_threads(&mut self, cx: &mut Context<Self>) {
        self.prefs.show_kernel_threads = !self.prefs.show_kernel_threads;
        self.persist_prefs();
        cx.notify();
    }

    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        self.paused = !self.paused;
        cx.notify();
    }

    fn select_pid(&mut self, pid: u32, cx: &mut Context<Self>) {
        if self.selected_pid != Some(pid) {
            self.selected_pid = Some(pid);
            self.confirming_pid = None;
            cx.notify();
        }
    }

    fn sorted_processes(&self, tandem_only: bool) -> Vec<&ProcessInfo> {
        let base_sort = self.table_sort.to_process_sort().unwrap_or(ProcessSort::Cpu);
        let mut list = filter_and_sort_processes(
            &self.snapshot.processes,
            &self.search_query,
            base_sort,
            tandem_only,
            self.prefs.show_kernel_threads,
        );
        if self.table_sort == TableSort::Threads {
            list.sort_by(|a, b| {
                b.threads
                    .cmp(&a.threads)
                    .then_with(|| b.cpu_percent.total_cmp(&a.cpu_percent))
                    .then_with(|| a.pid.cmp(&b.pid))
            });
        }
        if self.sort_reversed {
            list.reverse();
        }
        list
    }

    fn step_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.tab == MonitorTab::Network {
            return;
        }
        let tandem_only = self.tab == MonitorTab::Services;
        let filtered = self.sorted_processes(tandem_only);
        let len = filtered.len().min(MAX_VISIBLE_PROCESS_ROWS);
        if len == 0 {
            return;
        }
        let next_idx = match self
            .selected_pid
            .and_then(|pid| filtered.iter().take(len).position(|p| p.pid == pid))
        {
            Some(curr) => (curr as isize + delta).clamp(0, (len - 1) as isize) as usize,
            None => 0,
        };
        let next_pid = filtered[next_idx].pid;
        self.select_pid(next_pid, cx);
    }

    fn selected_killable_pid(&self) -> Option<u32> {
        if self.tab == MonitorTab::Network {
            return None;
        }
        let pid = self.selected_pid?;
        if pid <= 1 || pid == std::process::id() {
            return None;
        }
        let tandem_only = self.tab == MonitorTab::Services;
        self.snapshot
            .processes
            .iter()
            .find(|p| p.pid == pid && (!tandem_only || p.is_tandem_service))
            .map(|p| p.pid)
    }

    fn send_signal(&mut self, pid: u32, force: bool, cx: &mut Context<Self>) {
        if pid <= 1 || pid == std::process::id() {
            self.confirming_pid = None;
            cx.notify();
            return;
        }
        self.confirming_pid = None;
        cx.notify();

        let sampler = Arc::clone(&self.sampler);
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { terminate_process(pid, force) })
                .await;
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let snap = cx
                .background_executor()
                .spawn(async move {
                    let mut guard = sampler.lock().unwrap_or_else(|e| e.into_inner());
                    guard.sample()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.apply_snapshot(snap);
                cx.notify();
            });
        })
        .detach();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            close_builtin_window(&self.store, catalog::MONITOR_ID, window, cx);
            return;
        }

        if self.search_focused {
            match apply_text_key(&mut self.search_query, ev) {
                KeyEditResult::Changed => {
                    self.confirming_pid = None;
                    cx.notify();
                }
                KeyEditResult::Submit => {
                    self.search_focused = false;
                    cx.notify();
                }
                KeyEditResult::Escape => {
                    if !self.search_query.is_empty() {
                        self.search_query.clear();
                    } else {
                        self.search_focused = false;
                    }
                    self.confirming_pid = None;
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            }
            return;
        }

        let is_slash = key == "/" || ev.keystroke.key_char.as_deref() == Some("/");
        if is_slash && !ev.keystroke.modifiers.control && !ev.keystroke.modifiers.alt {
            self.search_focused = true;
            cx.notify();
            return;
        }

        let no_mods = !ev.keystroke.modifiers.control && !ev.keystroke.modifiers.alt;
        match key {
            "escape" => {
                if self.confirming_pid.is_some() {
                    self.confirming_pid = None;
                } else if !self.search_query.is_empty() {
                    self.search_query.clear();
                } else {
                    self.selected_pid = None;
                }
                cx.notify();
            }
            "1" if no_mods => self.switch_tab(MonitorTab::Cpu, cx),
            "2" if no_mods => self.switch_tab(MonitorTab::Memory, cx),
            "3" if no_mods => self.switch_tab(MonitorTab::Network, cx),
            "4" if no_mods => self.switch_tab(MonitorTab::Services, cx),
            "up" if no_mods => self.step_selection(-1, cx),
            "down" if no_mods => self.step_selection(1, cx),
            "k" if no_mods => self.toggle_kernel_threads(cx),
            "r" | "f5" if no_mods => self.refresh_now(cx),
            "space" if no_mods => self.toggle_pause(cx),
            _ => {}
        }
    }
}

impl Focusable for MonitorApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_monitor_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<MonitorApp>>> {
    open_standard_window(
        "系统监视器",
        "tandem-monitor",
        1040.0,
        660.0,
        move |window, cx| MonitorApp::new(store, window, cx),
        cx,
    )
}

impl Render for MonitorApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();

        let body = self.render_canvas(&tokens, cx);

        single_canvas_shell(
            window,
            "monitor",
            "系统监视器",
            controls,
            &tokens,
            None,
            body,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::MONITOR_ID, window, cx)
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

impl MonitorApp {
    fn render_canvas(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> AnyElement {
        let main_table = match self.tab {
            MonitorTab::Cpu | MonitorTab::Memory => self.render_process_table(tokens, false, cx),
            MonitorTab::Network => self.render_network_table(tokens),
            MonitorTab::Services => self.render_process_table(tokens, true, cx),
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(self.render_toolbar(tokens, cx))
            .child(main_table)
            .child(self.render_summary_pane(tokens))
            .into_any_element()
    }

    fn render_toolbar(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> Div {
        let search_bg = if tokens.dark {
            0x0D1424AA
        } else {
            0x0F172A08
        };
        let search_border = if self.search_focused {
            tokens.running_dot
        } else {
            tokens.hairline
        };
        let search_text = if self.search_focused {
            format!("{}|", self.search_query)
        } else if self.search_query.is_empty() {
            "搜索".to_string()
        } else {
            self.search_query.clone()
        };
        let search_fg = if self.search_query.is_empty() && !self.search_focused {
            tokens.text_muted
        } else {
            tokens.text_primary
        };

        div()
            .h(px(46.0))
            .w_full()
            .px(px(18.0))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(segmented_bar(
                vec![
                    seg_tab(
                        ("monitor-tab", 0_usize),
                        "CPU",
                        self.tab == MonitorTab::Cpu,
                        tokens,
                        cx.listener(|this, _, _, cx| this.switch_tab(MonitorTab::Cpu, cx)),
                    )
                    .into_any_element(),
                    seg_tab(
                        ("monitor-tab", 1_usize),
                        "内存",
                        self.tab == MonitorTab::Memory,
                        tokens,
                        cx.listener(|this, _, _, cx| this.switch_tab(MonitorTab::Memory, cx)),
                    )
                    .into_any_element(),
                    seg_tab(
                        ("monitor-tab", 2_usize),
                        "网络",
                        self.tab == MonitorTab::Network,
                        tokens,
                        cx.listener(|this, _, _, cx| this.switch_tab(MonitorTab::Network, cx)),
                    )
                    .into_any_element(),
                    seg_tab(
                        ("monitor-tab", 3_usize),
                        "系统服务",
                        self.tab == MonitorTab::Services,
                        tokens,
                        cx.listener(|this, _, _, cx| this.switch_tab(MonitorTab::Services, cx)),
                    )
                    .into_any_element(),
                ],
                tokens,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(self.paused, |el| {
                        el.child(action_button(
                            "monitor-resume-btn",
                            "▶ 继续",
                            false,
                            tokens,
                            cx.listener(|this, _, _, cx| this.toggle_pause(cx)),
                        ))
                    })
                    .child(self.render_end_process_control(tokens, cx))
                    .child(
                        div()
                            .w(px(180.0))
                            .h(px(28.0))
                            .px(px(10.0))
                            .rounded(px(7.0))
                            .bg(rgba(search_bg))
                            .border_1()
                            .border_color(rgba(search_border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("monitor-search-input")
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .overflow_hidden()
                                    .text_size(px(12.0))
                                    .text_color(rgba(search_fg))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_focused = true;
                                        cx.notify();
                                    }))
                                    .child(search_text),
                            )
                            .when(!self.search_query.is_empty(), |el| {
                                let clear_hover = tokens.pill_hover_bg;
                                el.child(
                                    div()
                                        .id("monitor-search-clear")
                                        .px(px(4.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .hover(move |s| s.bg(rgba(clear_hover)))
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(rgba(tokens.text_muted))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.search_query.clear();
                                            this.search_focused = false;
                                            cx.notify();
                                        }))
                                        .child("×"),
                                )
                            }),
                    ),
            )
    }

    fn render_end_process_control(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> Div {
        let Some(pid) = self.selected_killable_pid() else {
            let disabled_fg = if tokens.dark {
                0x8C98B258
            } else {
                0x64748B66
            };
            let disabled_border = if tokens.dark {
                0xFFFFFF12
            } else {
                0x0F172A10
            };
            return div().flex().items_center().child(
                div()
                    .px(px(12.0))
                    .py(px(5.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(rgba(disabled_border))
                    .text_size(px(12.0))
                    .text_color(rgba(disabled_fg))
                    .child("结束"),
            );
        };

        if self.confirming_pid == Some(pid) {
            return div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(action_button(
                    "monitor-quit-confirm",
                    "退出",
                    true,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.send_signal(pid, false, cx);
                    }),
                ))
                .child(danger_button(
                    "monitor-force-confirm",
                    "强制退出",
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.send_signal(pid, true, cx);
                    }),
                ))
                .child(action_button(
                    "monitor-end-cancel",
                    "取消",
                    false,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.confirming_pid = None;
                        cx.notify();
                    }),
                ));
        }

        div().flex().items_center().child(action_button(
            "monitor-end-btn",
            "结束",
            false,
            tokens,
            cx.listener(move |this, _, _, cx| {
                this.confirming_pid = Some(pid);
                cx.notify();
            }),
        ))
    }

    fn sort_header_label(&self, label: &'static str, col: TableSort) -> String {
        if self.table_sort != col {
            return label.to_string();
        }
        let descending = col.default_descending() ^ self.sort_reversed;
        let arrow = if descending { "↓" } else { "↑" };
        format!("{label} {arrow}")
    }

    fn render_process_table(
        &self,
        tokens: &ThemeTokens,
        tandem_only: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let filtered = self.sorted_processes(tandem_only);
        let visible_rows: Vec<&ProcessInfo> = filtered
            .into_iter()
            .take(MAX_VISIBLE_PROCESS_ROWS)
            .collect();

        let scroll_id = if tandem_only {
            "monitor-services-scroll"
        } else {
            "monitor-processes-scroll"
        };
        let col_hover = tokens.pill_hover_bg;

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(28.0))
                    .w_full()
                    .px(px(18.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_muted))
                    .child(
                        div()
                            .id("monitor-col-name")
                            .flex_1()
                            .min_w_0()
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(rgba(col_hover)))
                            .cursor_pointer()
                            .text_color(rgba(if self.table_sort == TableSort::Name {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.click_column_sort(TableSort::Name, cx);
                            }))
                            .child(self.sort_header_label("进程名称", TableSort::Name)),
                    )
                    .child(
                        div()
                            .id("monitor-col-cpu")
                            .w(px(88.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(rgba(col_hover)))
                            .cursor_pointer()
                            .flex()
                            .justify_end()
                            .text_color(rgba(if self.table_sort == TableSort::Cpu {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.click_column_sort(TableSort::Cpu, cx);
                            }))
                            .child(self.sort_header_label("% CPU", TableSort::Cpu)),
                    )
                    .child(
                        div()
                            .id("monitor-col-mem")
                            .w(px(104.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(rgba(col_hover)))
                            .cursor_pointer()
                            .flex()
                            .justify_end()
                            .text_color(rgba(if self.table_sort == TableSort::Memory {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.click_column_sort(TableSort::Memory, cx);
                            }))
                            .child(self.sort_header_label("内存", TableSort::Memory)),
                    )
                    .child(
                        div()
                            .id("monitor-col-threads")
                            .w(px(68.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(rgba(col_hover)))
                            .cursor_pointer()
                            .flex()
                            .justify_end()
                            .text_color(rgba(if self.table_sort == TableSort::Threads {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.click_column_sort(TableSort::Threads, cx);
                            }))
                            .child(self.sort_header_label("线程", TableSort::Threads)),
                    )
                    .child(div().w(px(84.0)).child("状态"))
                    .child(
                        div()
                            .id("monitor-col-pid")
                            .w(px(76.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .hover(move |s| s.bg(rgba(col_hover)))
                            .cursor_pointer()
                            .flex()
                            .justify_end()
                            .text_color(rgba(if self.table_sort == TableSort::Pid {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.click_column_sort(TableSort::Pid, cx);
                            }))
                            .child(self.sort_header_label("PID", TableSort::Pid)),
                    ),
            )
            .child(
                div()
                    .id(scroll_id)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(if visible_rows.is_empty() {
                        div()
                            .py(px(48.0))
                            .flex()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("无匹配进程")
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .children(visible_rows.into_iter().enumerate().map(|(idx, proc_info)| {
                                self.render_process_row(idx, proc_info, tandem_only, tokens, cx)
                            }))
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }

    fn render_process_row(
        &self,
        idx: usize,
        p: &ProcessInfo,
        tandem_only: bool,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let row_prefix = if tandem_only {
            "monitor-service-row"
        } else {
            "monitor-process-row"
        };
        let zebra_bg = if tokens.dark {
            0xFFFFFF05
        } else {
            0x0F172A04
        };
        let pid = p.pid;
        let selected = self.selected_pid == Some(pid);
        let base_bg = if selected {
            tokens.accent_fill
        } else if idx % 2 == 1 {
            zebra_bg
        } else {
            0x00000000
        };
        let hover_bg = if selected {
            tokens.accent_fill
        } else {
            tokens.pill_hover_bg
        };

        let primary_fg = if selected {
            tokens.accent_text
        } else {
            tokens.text_primary
        };
        let secondary_fg = if selected {
            tokens.accent_text
        } else {
            tokens.text_secondary
        };
        let muted_fg = if selected {
            tokens.accent_text
        } else {
            tokens.text_muted
        };

        let state_dot = if selected {
            tokens.accent_text
        } else {
            process_state_color(p.state, tokens)
        };
        let is_system = p.uid == 0 || p.is_kernel_thread;
        let tag_bg = if selected {
            if tokens.dark {
                0x0B152C24
            } else {
                0xFFFFFF66
            }
        } else if tokens.dark {
            0xFFFFFF0F
        } else {
            0x0F172A0A
        };

        div()
            .id((row_prefix, idx))
            .h(px(29.0))
            .w_full()
            .px(px(18.0))
            .bg(rgba(base_bg))
            .hover(move |s| s.bg(rgba(hover_bg)))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(12.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_pid(pid, cx);
            }))
            // 进程名称
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .text_size(px(12.5))
                            .font_weight(if selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(primary_fg))
                            .child(p.name.clone()),
                    )
                    .when(tandem_only, |el| {
                        el.child(
                            div()
                                .overflow_hidden()
                                .text_size(px(11.5))
                                .text_color(rgba(muted_fg))
                                .child(format!("· {}", p.tandem_category())),
                        )
                    })
                    .when(!tandem_only && is_system, |el| {
                        el.child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(rgba(tag_bg))
                                .text_size(px(10.5))
                                .text_color(rgba(muted_fg))
                                .child("系统"),
                        )
                    }),
            )
            // % CPU
            .child(
                div()
                    .w(px(88.0))
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .font_weight(if p.cpu_percent >= 10.0 || selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(rgba(primary_fg))
                    .child(format!("{:.1}%", p.cpu_percent)),
            )
            // 内存
            .child(
                div()
                    .w(px(104.0))
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .text_color(rgba(primary_fg))
                    .child(format_bytes(p.rss_bytes)),
            )
            // 线程
            .child(
                div()
                    .w(px(68.0))
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .text_color(rgba(secondary_fg))
                    .child(p.threads.to_string()),
            )
            // 状态
            .child(
                div()
                    .w(px(84.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded_full()
                            .bg(rgba(state_dot)),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(secondary_fg))
                            .child(short_state_label(p.state)),
                    ),
            )
            // PID
            .child(
                div()
                    .w(px(76.0))
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .text_color(rgba(muted_fg))
                    .child(pid.to_string()),
            )
            .into_any_element()
    }

    fn render_network_table(&self, tokens: &ThemeTokens) -> AnyElement {
        let needle = self.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<&NetInterfaceRate> = self
            .snapshot
            .net_rates
            .iter()
            .filter(|iface| {
                if needle.is_empty() {
                    return true;
                }
                let kind = interface_kind_label(iface);
                iface.name.to_ascii_lowercase().contains(&needle) || kind.contains(&needle)
            })
            .collect();

        let zebra_bg = if tokens.dark {
            0xFFFFFF05
        } else {
            0x0F172A04
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(28.0))
                    .w_full()
                    .px(px(18.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_muted))
                    .child(div().flex_1().min_w_0().child("接口"))
                    .child(div().w(px(96.0)).child("类型"))
                    .child(div().w(px(108.0)).flex().justify_end().child("接收/秒"))
                    .child(div().w(px(108.0)).flex().justify_end().child("发送/秒"))
                    .child(div().w(px(108.0)).flex().justify_end().child("已接收"))
                    .child(div().w(px(108.0)).flex().justify_end().child("已发送")),
            )
            .child(
                div()
                    .id("monitor-net-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(if filtered.is_empty() {
                        div()
                            .py(px(48.0))
                            .flex()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("无网络接口")
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .children(filtered.into_iter().enumerate().map(|(idx, iface)| {
                                render_network_row(idx, iface, zebra_bg, tokens)
                            }))
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }

    /// Bottom Docked 3-Column Summary Pane (`124px` tall, `tokens.widget_bg` + `1px` top `hairline`).
    fn render_summary_pane(&self, tokens: &ThemeTokens) -> Div {
        div()
            .h(px(124.0))
            .w_full()
            .bg(rgba(tokens.widget_bg))
            .border_t_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .child(self.render_cpu_summary_bay(tokens))
            .child(self.render_memory_summary_bay(tokens))
            .child(self.render_network_summary_bay(tokens))
    }

    /// Left bay: `CPU 负载` (`系统 / 用户 / 空闲` + clean 24-bar sparkline).
    fn render_cpu_summary_bay(&self, tokens: &ThemeTokens) -> Div {
        let busy = self.snapshot.cpu_percent.clamp(0.0, 100.0);
        let idle_pct = (100.0 - busy).clamp(0.0, 100.0);
        let user_sum: f32 = self
            .snapshot
            .processes
            .iter()
            .filter(|p| !p.is_kernel_thread && p.uid != 0)
            .map(|p| p.cpu_percent)
            .sum();
        let user_pct = user_sum.clamp(0.0, busy);
        let sys_pct = (busy - user_pct).max(0.0);

        let history = &self.snapshot.history;
        let pad = HISTORY_CAPACITY.saturating_sub(history.len());
        let empty_bar = if tokens.dark {
            0xFFFFFF14
        } else {
            0x0F172A12
        };
        let spark_track = if tokens.dark {
            0xFFFFFF08
        } else {
            0x0F172A05
        };

        let bars: Vec<AnyElement> = (0..HISTORY_CAPACITY)
            .map(|idx| {
                let sample_pct = if idx < pad {
                    if history.is_empty() && idx + 1 == HISTORY_CAPACITY {
                        Some(busy)
                    } else {
                        None
                    }
                } else {
                    history.get(idx - pad).map(|pt| pt.cpu_percent)
                };

                let (bar_h, bar_rgba) = match sample_pct {
                    Some(pct) => {
                        let clamped = pct.clamp(0.0, 100.0);
                        let h = 2.5 + (clamped / 100.0) * 35.5;
                        (h, usage_color(clamped, tokens))
                    }
                    None => (2.5, empty_bar),
                };

                div()
                    .id(("monitor-cpu-bar", idx))
                    .flex_1()
                    .h(px(bar_h))
                    .rounded(px(1.5))
                    .bg(rgba(bar_rgba))
                    .into_any_element()
            })
            .collect();

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(18.0))
            .py(px(12.0))
            .border_r_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child("CPU 负载"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child(format!("{busy:.1}%")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .child(summary_inline_stat("系统", format!("{sys_pct:.1}%"), tokens))
                    .child(summary_inline_stat("用户", format!("{user_pct:.1}%"), tokens))
                    .child(summary_inline_stat("空闲", format!("{idle_pct:.1}%"), tokens)),
            )
            .child(
                div()
                    .h(px(46.0))
                    .w_full()
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(rgba(spark_track))
                    .flex()
                    .items_end()
                    .gap(px(2.5))
                    .children(bars),
            )
    }

    /// Center bay: `内存压力` (`物理内存` / `已用内存` / `已缓存文件` / `交换空间` + single clean bar).
    fn render_memory_summary_bay(&self, tokens: &ThemeTokens) -> Div {
        let mem = self.snapshot.memory;
        let total_f = mem.total_bytes.max(1) as f32;
        let cached_bytes = mem.cached_and_buffers_bytes();

        let used_seg = (mem.used_bytes as f32 / total_f).clamp(0.0, 1.0);
        let cache_seg = (cached_bytes as f32 / total_f).clamp(0.0, (1.0 - used_seg).max(0.0));
        let used_pct = mem.usage_percent();
        let used_fill = if used_pct >= 88.0 {
            danger_color(tokens)
        } else if used_pct >= 72.0 {
            amber_color(tokens)
        } else {
            mem_color(tokens)
        };
        let cache_fill = if tokens.dark {
            0x60A5FA88
        } else {
            0x3B82F655
        };
        let bar_track = if tokens.dark {
            0xFFFFFF16
        } else {
            0x0F172A12
        };

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(18.0))
            .py(px(12.0))
            .border_r_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child("内存压力"),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_secondary))
                            .child(format!("{used_pct:.0}%")),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded_full()
                    .bg(rgba(bar_track))
                    .overflow_hidden()
                    .flex()
                    .child(div().h_full().w(relative(used_seg)).bg(rgba(used_fill)))
                    .child(div().h_full().w(relative(cache_seg)).bg(rgba(cache_fill))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(summary_kv_row("物理内存", format_bytes(mem.total_bytes), tokens))
                            .child(summary_kv_row("已用内存", format_bytes(mem.used_bytes), tokens)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(summary_kv_row("已缓存文件", format_bytes(cached_bytes), tokens))
                            .child(summary_kv_row(
                                "交换空间",
                                format_bytes(mem.swap_used_bytes),
                                tokens,
                            )),
                    ),
            )
    }

    /// Right bay: `网络吞吐` (`接收/秒` & `发送/秒` + `进程数 / 线程数`).
    fn render_network_summary_bay(&self, tokens: &ThemeTokens) -> Div {
        let non_lo: Vec<&NetInterfaceRate> = self
            .snapshot
            .net_rates
            .iter()
            .filter(|n| !n.is_loopback)
            .collect();
        let (rx_bps, tx_bps, active_iface) = if !non_lo.is_empty() {
            (
                non_lo.iter().map(|n| n.rx_bytes_per_sec).sum::<f64>(),
                non_lo.iter().map(|n| n.tx_bytes_per_sec).sum::<f64>(),
                non_lo[0].name.as_str(),
            )
        } else {
            (
                self.snapshot
                    .net_rates
                    .iter()
                    .map(|n| n.rx_bytes_per_sec)
                    .sum::<f64>(),
                self.snapshot
                    .net_rates
                    .iter()
                    .map(|n| n.tx_bytes_per_sec)
                    .sum::<f64>(),
                self.snapshot
                    .net_rates
                    .first()
                    .map_or("lo", |n| n.name.as_str()),
            )
        };

        let proc_threads: u32 = self
            .snapshot
            .processes
            .iter()
            .map(|p| p.threads)
            .fold(0u32, u32::saturating_add);
        let total_threads = self.snapshot.load_avg.total_tasks.max(proc_threads);

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(18.0))
            .py(px(12.0))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child("网络吞吐"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .child(active_iface.to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(summary_dot_kv_row(
                        "接收/秒",
                        format_rate(rx_bps),
                        net_rx_color(tokens),
                        tokens,
                    ))
                    .child(summary_dot_kv_row(
                        "发送/秒",
                        format_rate(tx_bps),
                        net_tx_color(tokens),
                        tokens,
                    )),
            )
            .child(div().w_full().h(px(1.0)).bg(rgba(tokens.hairline)))
            .child(
                div()
                    .flex()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(summary_kv_row(
                                "进程数",
                                self.snapshot.total_process_count.to_string(),
                                tokens,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(summary_kv_row("线程数", total_threads.to_string(), tokens)),
                    ),
            )
    }
}

fn render_network_row(
    idx: usize,
    iface: &NetInterfaceRate,
    zebra_bg: u32,
    tokens: &ThemeTokens,
) -> AnyElement {
    let base_bg = if idx % 2 == 1 { zebra_bg } else { 0x00000000 };
    let active = !iface.is_loopback && (iface.rx_bytes_per_sec + iface.tx_bytes_per_sec > 0.0);
    let dot_color = if iface.is_loopback {
        tokens.text_muted
    } else if active {
        tokens.status_ok
    } else {
        cpu_color(tokens)
    };

    div()
        .id(("monitor-net-row", idx))
        .h(px(31.0))
        .w_full()
        .px(px(18.0))
        .bg(rgba(base_bg))
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(6.0))
                        .h(px(6.0))
                        .rounded_full()
                        .bg(rgba(dot_color)),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(tokens.text_primary))
                        .child(iface.name.clone()),
                ),
        )
        .child(
            div()
                .w(px(96.0))
                .text_size(px(11.5))
                .text_color(rgba(tokens.text_muted))
                .child(interface_kind_label(iface)),
        )
        .child(
            div()
                .w(px(108.0))
                .flex()
                .justify_end()
                .text_size(px(12.0))
                .font_weight(if iface.rx_bytes_per_sec > 0.0 {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgba(tokens.text_primary))
                .child(format_rate(iface.rx_bytes_per_sec)),
        )
        .child(
            div()
                .w(px(108.0))
                .flex()
                .justify_end()
                .text_size(px(12.0))
                .font_weight(if iface.tx_bytes_per_sec > 0.0 {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgba(tokens.text_primary))
                .child(format_rate(iface.tx_bytes_per_sec)),
        )
        .child(
            div()
                .w(px(108.0))
                .flex()
                .justify_end()
                .text_size(px(12.0))
                .text_color(rgba(tokens.text_secondary))
                .child(format_bytes(iface.rx_bytes_total)),
        )
        .child(
            div()
                .w(px(108.0))
                .flex()
                .justify_end()
                .text_size(px(12.0))
                .text_color(rgba(tokens.text_secondary))
                .child(format_bytes(iface.tx_bytes_total)),
        )
        .into_any_element()
}

fn summary_inline_stat(label: &'static str, value: String, tokens: &ThemeTokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(div().text_color(rgba(tokens.text_muted)).child(label))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(value),
        )
}

fn summary_kv_row(label: &'static str, value: String, tokens: &ThemeTokens) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .text_size(px(11.0))
        .child(div().text_color(rgba(tokens.text_muted)).child(label))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(value),
        )
}

fn summary_dot_kv_row(
    label: &'static str,
    value: String,
    dot_rgba: u32,
    tokens: &ThemeTokens,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .text_size(px(11.5))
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
                .child(div().text_color(rgba(tokens.text_secondary)).child(label)),
        )
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(value),
        )
}

fn interface_kind_label(iface: &NetInterfaceRate) -> &'static str {
    let name = iface.name.as_str();
    if iface.is_loopback {
        "本地回环"
    } else if name.starts_with("wl") {
        "无线网络"
    } else if name.starts_with("en") || name.starts_with("eth") {
        "以太网"
    } else if name.starts_with("docker")
        || name.starts_with("veth")
        || name.starts_with("br")
        || name.starts_with("virbr")
        || name.starts_with("wg")
        || name.starts_with("tun")
        || name.starts_with("tap")
        || name.starts_with("tailscale")
    {
        "虚拟接口"
    } else {
        "网络接口"
    }
}

fn short_state_label(state: char) -> &'static str {
    match state {
        'R' => "运行中",
        'S' => "休眠",
        'D' => "等待",
        'I' => "空闲",
        'Z' => "僵尸",
        'T' | 't' => "已暂停",
        _ => "其他",
    }
}

fn process_state_color(state: char, tokens: &ThemeTokens) -> u32 {
    match state {
        'R' => tokens.status_ok,
        'D' | 'T' | 't' => amber_color(tokens),
        'Z' => danger_color(tokens),
        _ => tokens.text_muted,
    }
}

fn cpu_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0x60A5FAFF } else { 0x2563EBFF }
}

fn mem_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0x34D399FF } else { 0x10B981FF }
}

fn amber_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0xFBBF24FF } else { 0xD97706FF }
}

fn danger_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0xF87171FF } else { 0xDC2626FF }
}

fn net_rx_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0x2DD4BFFF } else { 0x0D9488FF }
}

fn net_tx_color(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0x818CF8FF } else { 0x4F46E5FF }
}

fn usage_color(percent: f32, tokens: &ThemeTokens) -> u32 {
    if percent >= 85.0 {
        danger_color(tokens)
    } else if percent >= 65.0 {
        amber_color(tokens)
    } else {
        cpu_color(tokens)
    }
}
