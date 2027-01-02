//! Built-in TandemOS `时钟` (`Clock`) GPUI application.
//!
//! Precision Top-Segmented Timepiece (`720 × 540`, `single_canvas_shell`, zero left sidebar):
//! - Centered Top Segmented Switcher Bar (`世界时钟` | `闹钟` | `计时器` | `秒表`)
//! - 世界时钟: 2×4 Contrast Day/Night Grid (luminous porcelain daytime cards vs deep
//!   midnight-navy `0x161F33FF` nighttime cards)
//! - 闹钟: 2-Column Alarm Switch Grid (`32px` tabular `HH:MM`, weekday repeat toggles,
//!   tactile `ios_toggle`) + docked inline bottom hairline bar
//! - 计时器: Duration presets + centered `232×232` circular timepiece dial + capsule controls
//! - 秒表: Centered `58px` `00:00.00` digital chronometer + dual Apple stopwatch controls
//!   + hairline lap table

use crate::apps::common::{
    KeyEditResult, action_button, apply_text_key, close_builtin_window, ios_toggle,
    open_standard_window, seg_tab, segmented_bar, single_canvas_shell, surface_card,
};
use crate::state::{ShellStore, sync_toast_overlay};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tandem_core::{
    apps::clock::{
        AlarmItem, AlarmStore, CivilDateTime, FocusMode, FocusTickOutcome, FocusTimer, Stopwatch,
        StopwatchLap, WorldCitySnapshot, alarms_storage_path, current_unix_secs,
        detect_local_utc_offset_minutes, format_mm_ss, snapshot_world_cities,
    },
    catalog,
    theme::ThemeTokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClockPage {
    WorldClock,
    Alarms,
    Focus,
    Stopwatch,
}

pub struct ClockApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    page: ClockPage,
    local_offset_minutes: i32,
    now_unix_secs: i64,

    // Alarms & docked inline bottom composer state
    alarms_path: PathBuf,
    alarms: AlarmStore,
    draft_hour: u8,
    draft_minute: u8,
    draft_label: String,
    draft_repeat_days: Vec<u8>,
    editing_alarm_label: bool,
    active_alert_banner: Option<String>,

    // Timer state
    focus: FocusTimer,
    focus_last_instant: Option<Instant>,
    focus_accum_ms: u64,

    // Stopwatch state
    stopwatch: Stopwatch,
    stopwatch_last_instant: Option<Instant>,
    stopwatch_generation: u64,
}

impl ClockApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let local_offset_minutes = detect_local_utc_offset_minutes();
        let now_unix_secs = current_unix_secs();
        let next_min = CivilDateTime::from_unix_secs(now_unix_secs + 60, local_offset_minutes);
        let alarms_path = alarms_storage_path();
        let alarms = AlarmStore::load_from(&alarms_path);

        let app = Self {
            store,
            focus_handle,
            page: ClockPage::WorldClock,
            local_offset_minutes,
            now_unix_secs,
            alarms_path,
            alarms,
            draft_hour: next_min.hour,
            draft_minute: next_min.minute,
            draft_label: String::new(),
            draft_repeat_days: vec![1, 2, 3, 4, 5],
            editing_alarm_label: false,
            active_alert_banner: None,
            focus: FocusTimer::default(),
            focus_last_instant: None,
            focus_accum_ms: 0,
            stopwatch: Stopwatch::new(),
            stopwatch_last_instant: None,
            stopwatch_generation: 0,
        };
        app.start_main_tick_loop(cx);
        app
    }

    /// 1-second background ticker for World Clock, Alarms, and Timer countdown.
    /// Terminates automatically once the `ClockApp` window entity is dropped.
    fn start_main_tick_loop(&self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let res = this.update(cx, |app, cx| {
                    let notified = app.on_second_tick(cx);
                    cx.notify();
                    notified
                });
                let Ok(notified) = res else {
                    break;
                };
                if notified {
                    cx.update(|cx| sync_toast_overlay(&store, cx));
                }
            }
        })
        .detach();
    }

    /// 33ms precision ticker spawned only while the stopwatch is actively running
    /// so the `00:00.00` centisecond chronometer advances smoothly.
    fn start_stopwatch_tick_loop(&mut self, cx: &mut Context<Self>) {
        self.stopwatch_generation = self.stopwatch_generation.wrapping_add(1);
        let gen_id = self.stopwatch_generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let keep_going = this.update(cx, |app, cx| {
                    if !app.stopwatch.running || app.stopwatch_generation != gen_id {
                        return false;
                    }
                    app.flush_stopwatch_elapsed();
                    cx.notify();
                    true
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_second_tick(&mut self, cx: &mut Context<Self>) -> bool {
        self.now_unix_secs = current_unix_secs();
        let local_now = CivilDateTime::from_unix_secs(self.now_unix_secs, self.local_offset_minutes);
        let mut notified = false;

        // 1. Check due alarms (deduplicated per calendar minute)
        let due_alarms = self.alarms.check_due(&local_now);
        if !due_alarms.is_empty() {
            let mut any_oneshot = false;
            for alarm in &due_alarms {
                if alarm.repeat_days.is_empty() {
                    any_oneshot = true;
                }
                let summary = format!("闹钟 · {}", alarm.time_label());
                let body = alarm.label.clone();
                self.push_local_notification(&summary, &body, cx);
                self.active_alert_banner =
                    Some(format!("{} · {}", alarm.time_label(), alarm.label));
                notified = true;
            }
            if any_oneshot {
                self.persist_alarms_async(cx);
            }
        }

        // 2. Advance Timer using monotonic Instant to prevent drift
        if self.focus.running {
            let now_inst = Instant::now();
            let delta_ms = match self.focus_last_instant {
                Some(prev) => now_inst.duration_since(prev).as_millis() as u64,
                None => 1000,
            };
            self.focus_last_instant = Some(now_inst);
            self.focus_accum_ms = self.focus_accum_ms.saturating_add(delta_ms);
            let whole_secs = self.focus_accum_ms / 1000;
            if whole_secs > 0 {
                self.focus_accum_ms %= 1000;
                if let FocusTickOutcome::Completed { mode, .. } = self.focus.tick(whole_secs) {
                    self.focus_last_instant = None;
                    self.focus_accum_ms = 0;
                    let label = timer_preset_label(mode);
                    self.push_local_notification("计时器", &format!("{label}计时已结束"), cx);
                    self.active_alert_banner = Some(format!("计时结束 · {label}"));
                    notified = true;
                }
            }
        }

        notified
    }

    fn push_local_notification(&self, summary: &str, body: &str, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| {
            s.notifications.push_local("时钟", summary, body);
            cx.notify();
        });
    }

    fn persist_alarms_async(&self, cx: &mut Context<Self>) {
        let snapshot = self.alarms.clone();
        let path = self.alarms_path.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { snapshot.save_to(&path) })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.active_alert_banner = Some(err);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn switch_page(&mut self, page: ClockPage, cx: &mut Context<Self>) {
        self.page = page;
        self.editing_alarm_label = false;
        cx.notify();
    }

    fn submit_new_alarm(&mut self, cx: &mut Context<Self>) {
        let label = if self.draft_label.trim().is_empty() {
            "闹钟".to_string()
        } else {
            self.draft_label.trim().to_string()
        };
        self.alarms.add_alarm(
            self.draft_hour,
            self.draft_minute,
            label,
            self.draft_repeat_days.clone(),
        );
        self.editing_alarm_label = false;
        self.draft_label.clear();
        self.persist_alarms_async(cx);
        cx.notify();
    }

    fn toggle_alarm(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.alarms.toggle_alarm(id).is_some() {
            self.persist_alarms_async(cx);
            cx.notify();
        }
    }

    fn toggle_alarm_weekday(&mut self, id: u64, day: u8, cx: &mut Context<Self>) {
        if let Some(alarm) = self.alarms.alarms.iter_mut().find(|a| a.id == id) {
            if let Some(pos) = alarm.repeat_days.iter().position(|d| *d == day) {
                alarm.repeat_days.remove(pos);
            } else if (1..=7).contains(&day) {
                alarm.repeat_days.push(day);
                alarm.repeat_days.sort_unstable();
            }
            self.persist_alarms_async(cx);
            cx.notify();
        }
    }

    fn remove_alarm(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.alarms.remove_alarm(id) {
            self.persist_alarms_async(cx);
            cx.notify();
        }
    }

    fn toggle_draft_weekday(&mut self, day: u8, cx: &mut Context<Self>) {
        if let Some(pos) = self.draft_repeat_days.iter().position(|d| *d == day) {
            self.draft_repeat_days.remove(pos);
        } else {
            self.draft_repeat_days.push(day);
            self.draft_repeat_days.sort_unstable();
        }
        cx.notify();
    }

    fn toggle_focus(&mut self, cx: &mut Context<Self>) {
        self.focus.toggle();
        if self.focus.running {
            self.focus_last_instant = Some(Instant::now());
            self.focus_accum_ms = 0;
        } else {
            self.focus_last_instant = None;
        }
        cx.notify();
    }

    fn reset_focus(&mut self, cx: &mut Context<Self>) {
        self.focus.reset();
        self.focus_last_instant = None;
        self.focus_accum_ms = 0;
        cx.notify();
    }

    fn select_focus_preset(&mut self, mode: FocusMode, cx: &mut Context<Self>) {
        self.focus.select_preset(mode);
        self.focus_last_instant = None;
        self.focus_accum_ms = 0;
        cx.notify();
    }

    fn flush_stopwatch_elapsed(&mut self) {
        if self.stopwatch.running
            && let Some(prev) = self.stopwatch_last_instant
        {
            let now = Instant::now();
            let delta_ms = now.duration_since(prev).as_millis() as u64;
            if delta_ms > 0 {
                self.stopwatch.tick_ms(delta_ms);
                self.stopwatch_last_instant = Some(now);
            }
        }
    }

    fn toggle_stopwatch(&mut self, cx: &mut Context<Self>) {
        if self.stopwatch.running {
            self.flush_stopwatch_elapsed();
            self.stopwatch.pause();
            self.stopwatch_last_instant = None;
        } else {
            self.stopwatch.start();
            self.stopwatch_last_instant = Some(Instant::now());
            self.start_stopwatch_tick_loop(cx);
        }
        cx.notify();
    }

    fn record_stopwatch_lap(&mut self, cx: &mut Context<Self>) {
        self.flush_stopwatch_elapsed();
        if self.stopwatch.record_lap().is_some() {
            cx.notify();
        }
    }

    fn reset_stopwatch(&mut self, cx: &mut Context<Self>) {
        self.stopwatch.reset();
        self.stopwatch_last_instant = None;
        self.stopwatch_generation = self.stopwatch_generation.wrapping_add(1);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            let store = self.store.clone();
            close_builtin_window(&store, catalog::CLOCK_ID, window, cx);
            return;
        }

        if self.page == ClockPage::Alarms && self.editing_alarm_label {
            match apply_text_key(&mut self.draft_label, ev) {
                KeyEditResult::Changed => {
                    cx.notify();
                }
                KeyEditResult::Submit => {
                    self.submit_new_alarm(cx);
                }
                KeyEditResult::Escape => {
                    self.editing_alarm_label = false;
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            }
            return;
        }

        if ev.keystroke.modifiers.control || ev.keystroke.modifiers.alt {
            return;
        }
        match key {
            "1" => self.switch_page(ClockPage::WorldClock, cx),
            "2" => self.switch_page(ClockPage::Alarms, cx),
            "3" => self.switch_page(ClockPage::Focus, cx),
            "4" => self.switch_page(ClockPage::Stopwatch, cx),
            "space" => match self.page {
                ClockPage::Focus => self.toggle_focus(cx),
                ClockPage::Stopwatch => self.toggle_stopwatch(cx),
                _ => {}
            },
            "l" if self.page == ClockPage::Stopwatch => self.record_stopwatch_lap(cx),
            "r" => match self.page {
                ClockPage::Focus => self.reset_focus(cx),
                ClockPage::Stopwatch => self.reset_stopwatch(cx),
                _ => {}
            },
            "escape" if self.active_alert_banner.is_some() => {
                self.active_alert_banner = None;
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Focusable for ClockApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_clock_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<ClockApp>>> {
    open_standard_window(
        "时钟",
        "tandem-clock",
        720.0,
        540.0,
        move |window, cx| ClockApp::new(store, window, cx),
        cx,
    )
}

impl Render for ClockApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();

        let tabs = vec![
            seg_tab(
                "clock-tab-world",
                "世界时钟",
                self.page == ClockPage::WorldClock,
                &tokens,
                cx.listener(|this, _, _, cx| this.switch_page(ClockPage::WorldClock, cx)),
            )
            .into_any_element(),
            seg_tab(
                "clock-tab-alarms",
                "闹钟",
                self.page == ClockPage::Alarms,
                &tokens,
                cx.listener(|this, _, _, cx| this.switch_page(ClockPage::Alarms, cx)),
            )
            .into_any_element(),
            seg_tab(
                "clock-tab-focus",
                "计时器",
                self.page == ClockPage::Focus,
                &tokens,
                cx.listener(|this, _, _, cx| this.switch_page(ClockPage::Focus, cx)),
            )
            .into_any_element(),
            seg_tab(
                "clock-tab-stopwatch",
                "秒表",
                self.page == ClockPage::Stopwatch,
                &tokens,
                cx.listener(|this, _, _, cx| this.switch_page(ClockPage::Stopwatch, cx)),
            )
            .into_any_element(),
        ];

        let top_switcher_bar = div()
            .w_full()
            .px(px(20.0))
            .py(px(12.0))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_center()
            .child(segmented_bar(tabs, &tokens));

        let page_body = match self.page {
            ClockPage::WorldClock => self.render_world_clock(&tokens),
            ClockPage::Alarms => self.render_alarms(&tokens, cx),
            ClockPage::Focus => self.render_focus(&tokens, cx),
            ClockPage::Stopwatch => self.render_stopwatch(&tokens, cx),
        };

        let canvas_body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(top_switcher_bar)
            .children(self.active_alert_banner.clone().map(|banner| {
                div()
                    .px(px(20.0))
                    .py(px(8.0))
                    .bg(rgba(tokens.accent_fill))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.accent_text))
                            .child(banner),
                    )
                    .child(action_button(
                        "clock-banner-dismiss",
                        "完成",
                        false,
                        &tokens,
                        cx.listener(|this, _, _, cx| {
                            this.active_alert_banner = None;
                            cx.notify();
                        }),
                    ))
            }))
            .child(page_body)
            .into_any_element();

        single_canvas_shell(
            window,
            "clock",
            "时钟",
            controls,
            &tokens,
            None,
            canvas_body,
            move |_, window, cx| close_builtin_window(&store_close, catalog::CLOCK_ID, window, cx),
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

impl ClockApp {
    /// Instrument 1: 2×4 Contrast Day/Night World Clock Grid.
    fn render_world_clock(&self, tokens: &ThemeTokens) -> AnyElement {
        let cities = snapshot_world_cities(self.now_unix_secs, self.local_offset_minutes);

        div()
            .id("clock-world-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.0))
            .py(px(18.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .children(cities.chunks(4).enumerate().map(|(row_idx, row_cities)| {
                div()
                    .id(("clock-city-row", row_idx))
                    .w_full()
                    .flex_1()
                    .flex()
                    .gap(px(14.0))
                    .children(row_cities.iter().enumerate().map(|(col_idx, snap)| {
                        render_bento_city_tile(
                            row_idx * 4 + col_idx,
                            snap,
                            self.local_offset_minutes,
                            tokens,
                        )
                    }))
            }))
            .into_any_element()
    }

    /// Instrument 2: 2-Column Alarm Switch Grid + Docked Inline Bottom Bar.
    fn render_alarms(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> AnyElement {
        let alarms = self.alarms.alarms.clone();

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(if alarms.is_empty() {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.0))
                    .text_color(rgba(tokens.text_muted))
                    .child("无闹钟")
                    .into_any_element()
            } else {
                div()
                    .id("clock-alarms-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(20.0))
                    .py(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .children(alarms.chunks(2).enumerate().map(|(row_idx, pair)| {
                        let single = pair.len() == 1;
                        div()
                            .id(("clock-alarm-row", row_idx))
                            .w_full()
                            .flex()
                            .gap(px(12.0))
                            .children(pair.iter().cloned().enumerate().map(|(col_idx, alarm)| {
                                self.render_alarm_card(row_idx * 2 + col_idx, alarm, tokens, cx)
                            }))
                            .when(single, |el| el.child(div().flex_1().min_w_0()))
                    }))
                    .into_any_element()
            })
            .child(self.render_inline_alarm_bar(tokens, cx))
            .into_any_element()
    }

    fn render_alarm_card(
        &self,
        idx: usize,
        alarm: AlarmItem,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let alarm_id = alarm.id;
        let enabled = alarm.enabled;
        let time_color = if enabled {
            tokens.text_primary
        } else {
            tokens.text_muted
        };
        let sub_color = if enabled {
            tokens.text_secondary
        } else {
            tokens.text_muted
        };
        let del_hover = if tokens.dark { 0xEF444430 } else { 0xFEE2E2FF };
        let del_hover_fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };
        let del_idle_fg = tokens.text_muted;

        surface_card(tokens)
            .id(("clock-alarm-card", idx))
            .flex_1()
            .min_w_0()
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .font_family("monospace")
                                    .text_size(px(32.0))
                                    .line_height(px(36.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(time_color))
                                    .child(alarm.time_label()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(sub_color))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(format!("{}，{}", alarm.label, alarm.repeat_label())),
                            ),
                    )
                    .child(ios_toggle(
                        ("clock-alarm-toggle", idx),
                        enabled,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_alarm(alarm_id, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .children((1_u8..=7_u8).map(|day| {
                                let active_day = alarm.repeat_days.contains(&day);
                                let dot_bg = if active_day {
                                    if enabled {
                                        tokens.accent_fill
                                    } else {
                                        tokens.pill_inactive_bg
                                    }
                                } else {
                                    0x00000000
                                };
                                let dot_fg = if active_day {
                                    if enabled {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_secondary
                                    }
                                } else {
                                    tokens.text_muted
                                };
                                let hover_bg = tokens.pill_hover_bg;
                                div()
                                    .id(("clock-alarm-day", idx * 8 + usize::from(day)))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded_full()
                                    .bg(rgba(dot_bg))
                                    .hover(move |s| s.bg(rgba(hover_bg)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .font_weight(if active_day {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(rgba(dot_fg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_alarm_weekday(alarm_id, day, cx);
                                    }))
                                    .child(weekday_char_zh(day))
                            })),
                    )
                    .child(
                        div()
                            .id(("clock-alarm-del", idx))
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .hover(move |s| s.bg(rgba(del_hover)).text_color(rgba(del_hover_fg)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgba(del_idle_fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_alarm(alarm_id, cx);
                            }))
                            .child("删除"),
                    ),
            )
            .into_any_element()
    }

    fn render_inline_alarm_bar(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> AnyElement {
        let label_display = if self.draft_label.is_empty() {
            if self.editing_alarm_label {
                "▏".to_string()
            } else {
                "标签".to_string()
            }
        } else if self.editing_alarm_label {
            format!("{}▏", self.draft_label)
        } else {
            self.draft_label.clone()
        };

        div()
            .w_full()
            .px(px(20.0))
            .py(px(12.0))
            .border_t_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .gap(px(12.0))
            // Hour / Minute steppers
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(stepper_btn(
                        "clock-hr-dec",
                        "−",
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.draft_hour = (this.draft_hour + 23) % 24;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .w(px(30.0))
                            .text_center()
                            .font_family("monospace")
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child(format!("{:02}", self.draft_hour)),
                    )
                    .child(stepper_btn(
                        "clock-hr-inc",
                        "+",
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.draft_hour = (this.draft_hour + 1) % 24;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .px(px(1.0))
                            .font_family("monospace")
                            .text_size(px(15.0))
                            .text_color(rgba(tokens.text_muted))
                            .child(":"),
                    )
                    .child(stepper_btn(
                        "clock-min-dec",
                        "−",
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.draft_minute = (this.draft_minute + 59) % 60;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .w(px(30.0))
                            .text_center()
                            .font_family("monospace")
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child(format!("{:02}", self.draft_minute)),
                    )
                    .child(stepper_btn(
                        "clock-min-inc",
                        "+",
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.draft_minute = (this.draft_minute + 1) % 60;
                            cx.notify();
                        }),
                    )),
            )
            // Minimal label input
            .child(
                div()
                    .id("clock-alarm-label-input")
                    .flex_1()
                    .min_w_0()
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgba(tokens.pill_inactive_bg))
                    .border_1()
                    .border_color(rgba(if self.editing_alarm_label {
                        tokens.running_dot
                    } else {
                        tokens.hairline
                    }))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_size(px(12.5))
                    .text_color(rgba(if self.draft_label.is_empty() {
                        tokens.text_muted
                    } else {
                        tokens.text_primary
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.editing_alarm_label = true;
                        cx.notify();
                    }))
                    .child(label_display),
            )
            // Weekday repeat selector
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .children((1_u8..=7_u8).map(|day| {
                        let selected = self.draft_repeat_days.contains(&day);
                        let hover_bg = tokens.pill_hover_bg;
                        div()
                            .id(("clock-draft-day", usize::from(day)))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .bg(rgba(if selected {
                                tokens.accent_fill
                            } else {
                                0x00000000
                            }))
                            .hover(move |s| s.bg(rgba(hover_bg)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(if selected {
                                tokens.accent_text
                            } else {
                                tokens.text_muted
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_draft_weekday(day, cx);
                            }))
                            .child(weekday_char_zh(day))
                    })),
            )
            .child(action_button(
                "clock-alarm-save",
                "添加",
                true,
                tokens,
                cx.listener(|this, _, _, cx| this.submit_new_alarm(cx)),
            ))
            .into_any_element()
    }

    /// Instrument 3: Centered Circular Timer Dial Stage.
    fn render_focus(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> AnyElement {
        let presets = [
            (FocusMode::ShortBreak5, "5 分钟"),
            (FocusMode::LongBreak15, "15 分钟"),
            (FocusMode::Focus25, "25 分钟"),
            (FocusMode::Custom(45 * 60), "45 分钟"),
        ];

        let (primary_label, primary_bg, primary_hover) = if self.focus.running {
            ("暂停", 0xD97706FF, 0xB45309FF)
        } else if self.focus.remaining_secs < self.focus.duration_secs
            && self.focus.remaining_secs > 0
        {
            if tokens.dark {
                ("继续", 0x0A84FFFF, 0x3399FFFF)
            } else {
                ("继续", 0x007AFFFF, 0x0066DBFF)
            }
        } else if tokens.dark {
            ("开始", 0x0A84FFFF, 0x3399FFFF)
        } else {
            ("开始", 0x007AFFFF, 0x0066DBFF)
        };

        let ring_border = if self.focus.running {
            if tokens.dark {
                0x0A84FFCC
            } else {
                0x007AFFCC
            }
        } else {
            tokens.hairline
        };

        let dial_bg = if tokens.dark {
            0x162036F2
        } else {
            0xFFFFFFFF
        };

        div()
            .id("clock-focus-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.0))
            .py(px(22.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            // Duration presets
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .children(presets.into_iter().enumerate().map(|(idx, (mode, label))| {
                        let selected = self.focus.mode == mode;
                        action_button(
                            ("clock-focus-preset", idx),
                            label,
                            selected,
                            tokens,
                            cx.listener(move |this, _, _, cx| {
                                this.select_focus_preset(mode, cx);
                            }),
                        )
                    })),
            )
            // Circular timepiece dial
            .child(
                div()
                    .w(px(236.0))
                    .h(px(236.0))
                    .rounded_full()
                    .bg(rgba(dial_bg))
                    .border_2()
                    .border_color(rgba(ring_border))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family("monospace")
                            .text_size(px(52.0))
                            .line_height(px(58.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_primary))
                            .child(format_mm_ss(self.focus.remaining_secs)),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child(timer_preset_label(self.focus.mode)),
                    ),
            )
            // Symmetrical Apple Timer controls
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(16.0))
                    .child(capsule_button(
                        "clock-focus-reset",
                        "重置",
                        tokens.pill_inactive_bg,
                        tokens.text_primary,
                        tokens.pill_hover_bg,
                        tokens,
                        cx.listener(|this, _, _, cx| this.reset_focus(cx)),
                    ))
                    .child(capsule_button(
                        "clock-focus-toggle",
                        primary_label,
                        primary_bg,
                        0xFFFFFFFF,
                        primary_hover,
                        tokens,
                        cx.listener(|this, _, _, cx| this.toggle_focus(cx)),
                    )),
            )
            .into_any_element()
    }

    /// Instrument 4: Digital Chronometer + Dual Apple Stopwatch Controls + Hairline Lap Table.
    fn render_stopwatch(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> AnyElement {
        let entries = self.stopwatch.lap_entries();
        let fastest_delta = if entries.len() >= 2 {
            entries.iter().map(|e| e.delta_ms).min()
        } else {
            None
        };
        let slowest_delta = if entries.len() >= 2 {
            entries.iter().map(|e| e.delta_ms).max()
        } else {
            None
        };

        let prev_split_ms = self.stopwatch.laps.last().copied().unwrap_or(0);
        let current_lap_ms = self.stopwatch.elapsed_ms.saturating_sub(prev_split_ms);

        let show_reset = !self.stopwatch.running && self.stopwatch.elapsed_ms > 0;
        let left_label = if show_reset { "重置" } else { "计次" };
        let left_fg = if self.stopwatch.running || show_reset {
            tokens.text_primary
        } else {
            tokens.text_muted
        };

        let (right_label, right_bg, right_hover) = if self.stopwatch.running {
            ("暂停", 0xDC2626FF, 0xB91C1CFF)
        } else if self.stopwatch.elapsed_ms > 0 {
            ("继续", 0x16A34AFF, 0x15803DFF)
        } else {
            ("开始", 0x16A34AFF, 0x15803DFF)
        };

        let rev_entries: Vec<StopwatchLap> = entries.into_iter().rev().collect();
        let has_lap_section = self.stopwatch.elapsed_ms > 0 || !rev_entries.is_empty();
        let live_lap_index = self.stopwatch.laps.len() + 1;

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Top chronometer stage
            .child(
                div()
                    .pt(px(28.0))
                    .pb(px(22.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(20.0))
                    .child(
                        div()
                            .font_family("monospace")
                            .text_size(px(58.0))
                            .line_height(px(64.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_primary))
                            .child(format_lap_cs(self.stopwatch.elapsed_ms)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(16.0))
                            .child(capsule_button(
                                "clock-sw-left",
                                left_label,
                                tokens.pill_inactive_bg,
                                left_fg,
                                tokens.pill_hover_bg,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    if !this.stopwatch.running && this.stopwatch.elapsed_ms > 0 {
                                        this.reset_stopwatch(cx);
                                    } else {
                                        this.record_stopwatch_lap(cx);
                                    }
                                }),
                            ))
                            .child(capsule_button(
                                "clock-sw-toggle",
                                right_label,
                                right_bg,
                                0xFFFFFFFF,
                                right_hover,
                                tokens,
                                cx.listener(|this, _, _, cx| this.toggle_stopwatch(cx)),
                            )),
                    ),
            )
            // Hairline lap table (hidden cleanly when stopwatch has not started)
            .child(if !has_lap_section {
                div().flex_1().into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(36.0))
                    .pb(px(14.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .py(px(8.0))
                            .border_t_1()
                            .border_b_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .child(div().flex_1().child("计次"))
                            .child(div().w(px(120.0)).text_right().child("单圈"))
                            .child(div().w(px(120.0)).text_right().child("总计")),
                    )
                    .child(
                        div()
                            .id("clock-laps-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children((self.stopwatch.elapsed_ms > 0).then(|| {
                                render_lap_row(
                                    0,
                                    live_lap_index,
                                    current_lap_ms,
                                    self.stopwatch.elapsed_ms,
                                    tokens.text_primary,
                                    tokens,
                                )
                            }))
                            .children(rev_entries.into_iter().enumerate().map(|(i, lap)| {
                                let is_fastest = fastest_delta == Some(lap.delta_ms)
                                    && fastest_delta != slowest_delta;
                                let is_slowest = slowest_delta == Some(lap.delta_ms)
                                    && fastest_delta != slowest_delta;
                                let row_fg = if is_fastest {
                                    tokens.status_ok
                                } else if is_slowest {
                                    if tokens.dark {
                                        0xF87171FF
                                    } else {
                                        0xDC2626FF
                                    }
                                } else {
                                    tokens.text_primary
                                };
                                render_lap_row(
                                    i + 1,
                                    lap.index,
                                    lap.delta_ms,
                                    lap.total_ms,
                                    row_fg,
                                    tokens,
                                )
                            })),
                    )
                    .into_any_element()
            })
            .into_any_element()
    }
}

/// Day/Night contrast World Clock city tile:
/// - Daytime: luminous porcelain surface with crisp dark ink
/// - Nighttime: deep midnight-navy (`0x161F33FF`) surface with crisp light ink
fn render_bento_city_tile(
    idx: usize,
    snap: &WorldCitySnapshot,
    local_offset_minutes: i32,
    tokens: &ThemeTokens,
) -> AnyElement {
    let (tile_bg, tile_border, offset_fg, city_fg, time_fg) = if snap.is_daytime {
        if tokens.dark {
            (0xF4F6FAFF, 0xCBD5E140, 0x64748BFF, 0x0F172AFF, 0x0F172AFF)
        } else {
            (0xFFFFFFFF, 0xE2E8F0FF, 0x64748BFF, 0x0F172AFF, 0x0F172AFF)
        }
    } else {
        (0x161F33FF, 0x263452FF, 0x94A3B8FF, 0xF8FAFCFF, 0xF8FAFCFF)
    };

    let relative_line = format_apple_city_offset(snap, local_offset_minutes);

    div()
        .id(("clock-city-tile", idx))
        .flex_1()
        .min_w_0()
        .p(px(16.0))
        .rounded(px(16.0))
        .bg(rgba(tile_bg))
        .border_1()
        .border_color(rgba(tile_border))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(offset_fg))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(relative_line),
                )
                .child(
                    div()
                        .text_size(px(17.0))
                        .line_height(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(city_fg))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(snap.city.name),
                ),
        )
        .child(
            div()
                .font_family("monospace")
                .text_size(px(32.0))
                .line_height(px(36.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(time_fg))
                .child(snap.time.format_hm()),
        )
        .into_any_element()
}

/// Format relative city offset in Apple Clock Chinese style:
/// `"今天，本地"`, `"今天，+1 小时"`, `"昨天，-13 小时"`, `"明天，+3 小时"`.
fn format_apple_city_offset(snap: &WorldCitySnapshot, local_offset_minutes: i32) -> String {
    let day = match snap.day_relation {
        "今日" => "今天",
        "昨日" => "昨天",
        "明日" => "明天",
        other => other,
    };
    let diff = snap.city.offset_minutes - local_offset_minutes;
    if diff == 0 {
        return format!("{day}，本地");
    }
    let sign = if diff > 0 { '+' } else { '-' };
    let abs = diff.abs();
    let hours = abs / 60;
    let mins = abs % 60;
    if mins == 0 {
        format!("{day}，{sign}{hours} 小时")
    } else if hours == 0 {
        format!("{day}，{sign}{mins} 分钟")
    } else {
        format!("{day}，{sign}{hours} 小时 {mins} 分钟")
    }
}

fn timer_preset_label(mode: FocusMode) -> &'static str {
    match mode {
        FocusMode::ShortBreak5 => "5 分钟",
        FocusMode::LongBreak15 => "15 分钟",
        FocusMode::Focus25 => "25 分钟",
        FocusMode::Custom(2700) => "45 分钟",
        FocusMode::Custom(_) => "自定义",
    }
}

fn weekday_char_zh(day: u8) -> &'static str {
    match day {
        1 => "一",
        2 => "二",
        3 => "三",
        4 => "四",
        5 => "五",
        6 => "六",
        _ => "日",
    }
}

fn format_lap_cs(ms: u64) -> String {
    let total_cs = ms / 10;
    let cs = total_cs % 100;
    let total_secs = total_cs / 100;
    let secs = total_secs % 60;
    let mins = total_secs / 60;
    format!("{mins:02}:{secs:02}.{cs:02}")
}

fn render_lap_row(
    row_idx: usize,
    lap_number: usize,
    delta_ms: u64,
    total_ms: u64,
    fg_rgba: u32,
    tokens: &ThemeTokens,
) -> AnyElement {
    div()
        .id(("clock-lap-row", row_idx))
        .py(px(9.0))
        .border_b_1()
        .border_color(rgba(tokens.hairline))
        .flex()
        .items_center()
        .text_size(px(13.0))
        .text_color(rgba(fg_rgba))
        .child(div().flex_1().child(format!("计次 {lap_number}")))
        .child(
            div()
                .w(px(120.0))
                .text_right()
                .font_family("monospace")
                .child(format_lap_cs(delta_ms)),
        )
        .child(
            div()
                .w(px(120.0))
                .text_right()
                .font_family("monospace")
                .child(format_lap_cs(total_ms)),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn capsule_button<I, F>(
    id: I,
    label: &'static str,
    bg_rgba: u32,
    fg_rgba: u32,
    hover_rgba: u32,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    I: Into<ElementId>,
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let is_solid = fg_rgba == 0xFFFFFFFF;
    div()
        .id(id)
        .min_w(px(88.0))
        .px(px(24.0))
        .py(px(8.5))
        .rounded_full()
        .bg(rgba(bg_rgba))
        .when(!is_solid, |el| {
            el.border_1().border_color(rgba(tokens.hairline))
        })
        .hover(move |s| s.bg(rgba(hover_rgba)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(fg_rgba))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn stepper_btn<F>(
    id: &'static str,
    label: &'static str,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let hover_bg = tokens.pill_hover_bg;
    div()
        .id(id)
        .w(px(24.0))
        .h(px(24.0))
        .rounded(px(7.0))
        .bg(rgba(tokens.pill_inactive_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .hover(move |s| s.bg(rgba(hover_bg)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(tokens.text_primary))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}
