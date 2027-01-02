//! Built-in TandemOS `截图` GPUI Floating Capture HUD (macOS Sequoia / Tahoe `Cmd+Shift+5` archetype).

use crate::{
    apps::common::{
        action_button, close_builtin_window, floating_hud_shell, format_bytes,
        open_standard_window, seg_tab, segmented_bar,
    },
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    Stateful, Window, WindowHandle, div, prelude::*, px, rgb, rgba, size,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tandem_core::{
    apps::capture::{
        self, CaptureDirs, CaptureEntry, CaptureMode, DELAY_OPTIONS, RecordingController,
        RecordingPoll,
    },
    catalog,
    theme::ThemeTokens,
};

const HUD_WIDTH: f32 = 580.0;
const HUD_HEIGHT_COMPACT: f32 = 300.0;
const HUD_HEIGHT_EXPANDED: f32 = 340.0;
const MAX_RECENT_ITEMS: usize = 3;

pub struct CaptureApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    mode: CaptureMode,
    delay_secs: u8,
    dirs: CaptureDirs,
    entries: Vec<CaptureEntry>,
    expanded_for_entries: bool,
    tz_offset_secs: i64,
    recorder: Arc<Mutex<RecordingController>>,
    recording_active: bool,
    recording_elapsed_secs: u64,
    recording_tick_gen: u64,
    countdown_remaining: Option<u8>,
    countdown_gen: u64,
    busy: bool,
}

impl CaptureApp {
    pub fn new(
        store: Entity<ShellStore>,
        dirs: CaptureDirs,
        initial_entries: Vec<CaptureEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let expanded_for_entries = !initial_entries.is_empty();

        Self {
            store,
            focus_handle,
            mode: CaptureMode::FullScreen,
            delay_secs: 0,
            dirs,
            entries: initial_entries,
            expanded_for_entries,
            tz_offset_secs: capture::local_utc_offset_secs(),
            recorder: Arc::new(Mutex::new(RecordingController::new())),
            recording_active: false,
            recording_elapsed_secs: 0,
            recording_tick_gen: 0,
            countdown_remaining: None,
            countdown_gen: 0,
            busy: false,
        }
    }

    fn apply_entries(&mut self, entries: Vec<CaptureEntry>, cx: &mut Context<Self>) {
        let should_expand = !entries.is_empty();
        self.entries = entries;
        if self.expanded_for_entries != should_expand {
            self.expanded_for_entries = should_expand;
            let target_height = if should_expand {
                HUD_HEIGHT_EXPANDED
            } else {
                HUD_HEIGHT_COMPACT
            };
            let handle = self
                .store
                .read(cx)
                .builtin_windows
                .get(catalog::CAPTURE_ID)
                .copied();
            if let Some(handle) = handle {
                cx.spawn(async move |_, cx| {
                    cx.update(|cx| {
                        let _ = handle.update(cx, |_, window, _| {
                            window.resize(size(px(HUD_WIDTH), px(target_height)));
                        });
                    });
                })
                .detach();
            }
        }
    }

    fn refresh_library(&mut self, cx: &mut Context<Self>) {
        let dirs = self.dirs.clone();
        cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move { capture::scan_captures(&dirs.screenshots, &dirs.recordings) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.apply_entries(entries, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn push_error_notice(&self, err: &str, cx: &mut Context<Self>) {
        if err == "已取消选区" {
            return;
        }
        let msg = err.to_string();
        self.store.update(cx, |s, cx| {
            s.notifications.push_local("截图", "操作未完成", &msg);
            s.last_notice = Some(msg);
            cx.notify();
        });
    }

    fn begin_capture_trigger(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.recording_active || self.countdown_remaining.is_some() {
            return;
        }
        let mode = self.mode;
        let delay = self.delay_secs;
        if delay == 0 {
            self.execute_capture_now(mode, cx);
            return;
        }

        self.countdown_gen = self.countdown_gen.wrapping_add(1);
        let generation = self.countdown_gen;
        self.countdown_remaining = Some(delay);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let mut remaining = delay;
            while remaining > 0 {
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;
                remaining -= 1;
                let keep = this
                    .update(cx, |app, cx| {
                        if app.countdown_gen != generation || app.countdown_remaining.is_none() {
                            return false;
                        }
                        if remaining > 0 {
                            app.countdown_remaining = Some(remaining);
                        } else {
                            app.countdown_remaining = None;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    return;
                }
            }

            let _ = this.update(cx, |app, cx| {
                if app.countdown_gen == generation {
                    app.execute_capture_now(mode, cx);
                }
            });
        })
        .detach();
    }

    fn cancel_countdown(&mut self, cx: &mut Context<Self>) {
        if self.countdown_remaining.is_some() {
            self.countdown_gen = self.countdown_gen.wrapping_add(1);
            self.countdown_remaining = None;
            cx.notify();
        }
    }

    fn execute_capture_now(&mut self, mode: CaptureMode, cx: &mut Context<Self>) {
        if self.busy || self.recording_active {
            return;
        }
        if mode.is_recording() {
            self.start_recording(cx);
        } else {
            self.run_screenshot(mode, cx);
        }
    }

    fn run_screenshot(&mut self, mode: CaptureMode, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();

        let dirs = self.dirs.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let saved = capture::take_screenshot(mode, &dirs.screenshots)?;
                    let clip_ok = capture::copy_capture_path(&saved).is_ok();
                    let entries = capture::scan_captures(&dirs.screenshots, &dirs.recordings);
                    Ok::<(PathBuf, bool, Vec<CaptureEntry>), String>((saved, clip_ok, entries))
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.busy = false;
                match outcome {
                    Ok((path, clip_ok, entries)) => {
                        app.apply_entries(entries, cx);
                        let file_name = short_file_name(&path);
                        let note_body = if clip_ok {
                            format!("{file_name} · 已拷贝路径")
                        } else {
                            file_name.clone()
                        };
                        app.store.update(cx, |s, cx| {
                            s.notifications
                                .push_local("截图", "截图已存储", &note_body);
                            s.last_notice = Some(format!("截图已存储：{file_name}"));
                            cx.notify();
                        });
                    }
                    Err(err) => {
                        app.push_error_notice(&err, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_recording(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();

        let recorder = self.recorder.clone();
        let rec_dir = self.dirs.recordings.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let Ok(mut guard) = recorder.lock() else {
                        return Err("录制控制器锁定失败".to_string());
                    };
                    guard.start(&rec_dir, None)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.busy = false;
                match outcome {
                    Ok(_) => {
                        app.recording_active = true;
                        app.recording_elapsed_secs = 0;
                        app.start_recording_ticker(cx);
                    }
                    Err(err) => {
                        app.push_error_notice(&err, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_recording_ticker(&mut self, cx: &mut Context<Self>) {
        self.recording_tick_gen = self.recording_tick_gen.wrapping_add(1);
        let generation = self.recording_tick_gen;
        let recorder = self.recorder.clone();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(1))
                    .await;

                let rec_ref = recorder.clone();
                let poll = cx
                    .background_executor()
                    .spawn(async move {
                        rec_ref
                            .lock()
                            .map(|mut g| g.poll_status())
                            .unwrap_or(RecordingPoll::Idle)
                    })
                    .await;

                let keep_going = this
                    .update(cx, |app, cx| {
                        if app.recording_tick_gen != generation || !app.recording_active {
                            return false;
                        }
                        match poll {
                            RecordingPoll::Running { elapsed_secs, .. } => {
                                app.recording_elapsed_secs = elapsed_secs;
                                cx.notify();
                                true
                            }
                            RecordingPoll::ExitedUnexpectedly { path, exit_code } => {
                                app.recording_active = false;
                                app.recording_elapsed_secs = 0;
                                let msg = format!(
                                    "录制已中断（退出码 {:?}）：{}",
                                    exit_code,
                                    short_file_name(&path)
                                );
                                app.push_error_notice(&msg, cx);
                                app.refresh_library(cx);
                                cx.notify();
                                false
                            }
                            RecordingPoll::Idle => {
                                app.recording_active = false;
                                app.recording_elapsed_secs = 0;
                                cx.notify();
                                false
                            }
                        }
                    })
                    .unwrap_or(false);

                if !keep_going {
                    break;
                }
            }
        })
        .detach();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if !self.recording_active || self.busy {
            return;
        }
        self.busy = true;
        self.recording_tick_gen = self.recording_tick_gen.wrapping_add(1);
        cx.notify();

        let recorder = self.recorder.clone();
        let dirs = self.dirs.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let active = recorder.lock().ok().and_then(|mut g| g.take_active());
                    let Some(rec) = active else {
                        let entries = capture::scan_captures(&dirs.screenshots, &dirs.recordings);
                        return Err(("当前没有正在进行的屏幕录制".to_string(), entries));
                    };
                    match capture::finalize_recording(rec) {
                        Ok(summary) => {
                            let clip_ok = capture::copy_capture_path(&summary.path).is_ok();
                            let entries =
                                capture::scan_captures(&dirs.screenshots, &dirs.recordings);
                            Ok((summary, clip_ok, entries))
                        }
                        Err(err) => {
                            let entries =
                                capture::scan_captures(&dirs.screenshots, &dirs.recordings);
                            Err((err, entries))
                        }
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.busy = false;
                app.recording_active = false;
                app.recording_elapsed_secs = 0;
                match outcome {
                    Ok((summary, clip_ok, entries)) => {
                        app.apply_entries(entries, cx);
                        let file_name = short_file_name(&summary.path);
                        let duration_text = capture::format_duration_mmss(summary.duration_secs);
                        let size_text = format_bytes(summary.size_bytes);
                        let note_body = if clip_ok {
                            format!("{file_name} · {duration_text} · {size_text} · 已拷贝路径")
                        } else {
                            format!("{file_name} · {duration_text} · {size_text}")
                        };
                        app.store.update(cx, |s, cx| {
                            s.notifications
                                .push_local("截图", "屏幕录制已存储", &note_body);
                            s.last_notice = Some(format!("屏幕录制已存储：{file_name}"));
                            cx.notify();
                        });
                    }
                    Err((err, entries)) => {
                        app.apply_entries(entries, cx);
                        app.push_error_notice(&err, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        if let Err(err) = capture::open_capture(path) {
            self.push_error_notice(&err, cx);
        }
    }

    fn open_dir(&mut self, dir: &Path, cx: &mut Context<Self>) {
        if let Err(err) = capture::ensure_and_open_dir(dir) {
            self.push_error_notice(&err, cx);
        }
    }

    fn copy_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let file_name = short_file_name(&path);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { capture::copy_capture_path(&path) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => {
                    app.store.update(cx, |s, cx| {
                        s.last_notice = Some(format!("已拷贝路径：{file_name}"));
                        cx.notify();
                    });
                }
                Err(err) => {
                    app.push_error_notice(&err, cx);
                }
            });
        })
        .detach();
    }

    fn trash_item(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let dirs = self.dirs.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    capture::trash_capture(&path)?;
                    Ok::<Vec<CaptureEntry>, String>(capture::scan_captures(
                        &dirs.screenshots,
                        &dirs.recordings,
                    ))
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                match outcome {
                    Ok(entries) => {
                        app.apply_entries(entries, cx);
                    }
                    Err(err) => {
                        app.push_error_notice(&err, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn finalize_on_close(&self) {
        if let Ok(mut guard) = self.recorder.lock()
            && let Some(rec) = guard.take_active()
        {
            std::thread::spawn(move || {
                let _ = capture::finalize_recording(rec);
            });
        }
    }

    fn controls_locked(&self) -> bool {
        self.recording_active || self.countdown_remaining.is_some() || self.busy
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            self.finalize_on_close();
            close_builtin_window(&self.store, catalog::CAPTURE_ID, window, cx);
            return;
        }
        if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("r") {
            self.refresh_library(cx);
            return;
        }
        let plain = !ev.keystroke.modifiers.control
            && !ev.keystroke.modifiers.alt
            && !ev.keystroke.modifiers.platform;
        match key {
            "escape" => self.cancel_countdown(cx),
            "f5" => self.refresh_library(cx),
            "enter" if plain => {
                if self.recording_active && !self.busy {
                    self.stop_recording(cx);
                } else if !self.controls_locked() {
                    self.begin_capture_trigger(cx);
                }
            }
            "1" if plain && !self.controls_locked() => {
                self.mode = CaptureMode::FullScreen;
                cx.notify();
            }
            "2" if plain && !self.controls_locked() => {
                self.mode = CaptureMode::Region;
                cx.notify();
            }
            "3" if plain && !self.controls_locked() => {
                self.mode = CaptureMode::Window;
                cx.notify();
            }
            "4" if plain && !self.controls_locked() => {
                self.mode = CaptureMode::ScreenRecord;
                cx.notify();
            }
            _ => {}
        }
    }

    /// Band 1: 4 clean Apple HIG viewfinder mode cards (`捕捉全屏`, `捕捉选区`, `捕捉窗口`, `录制屏幕`).
    fn render_viewfinder_deck(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .min_h(px(86.0))
            .w_full()
            .flex()
            .gap(px(10.0))
            .children(
                CaptureMode::ALL
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(idx, mode)| self.render_mode_tile(idx, mode, tokens, cx)),
            )
    }

    fn render_mode_tile(
        &self,
        idx: usize,
        mode: CaptureMode,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.mode == mode;
        let rec_live = mode.is_recording() && self.recording_active;

        let (tile_bg, ring_color, label_fg) = if rec_live {
            (
                if tokens.dark { 0xFF453A26 } else { 0xFF3B3014 },
                if tokens.dark { 0xFF453AFF } else { 0xFF3B30FF },
                if tokens.dark { 0xFFFFFFFF } else { 0x991B1BFF },
            )
        } else if active {
            (
                if tokens.dark { 0x0A84FF28 } else { 0x007AFF14 },
                if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF },
                if tokens.dark { 0xFFFFFFFF } else { 0x0051A8FF },
            )
        } else {
            (
                if tokens.dark { 0xFFFFFF0D } else { 0xFFFFFF96 },
                tokens.hairline,
                tokens.text_primary,
            )
        };

        let hover_bg = if active || rec_live {
            tile_bg
        } else {
            tokens.pill_hover_bg
        };

        div()
            .id(("capture-mode-tile", idx))
            .flex_1()
            .min_w_0()
            .h_full()
            .px(px(8.0))
            .py(px(10.0))
            .rounded(px(12.0))
            .bg(rgba(tile_bg))
            .when(active || rec_live, |el| {
                el.border_2().border_color(rgba(ring_color))
            })
            .when(!active && !rec_live, |el| {
                el.border_1().border_color(rgba(ring_color))
            })
            .hover(move |s| s.bg(rgba(hover_bg)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.controls_locked() {
                    this.mode = mode;
                    cx.notify();
                }
            }))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(9.0))
            .child(render_viewfinder_graphic(mode, active, rec_live, tokens))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(if active || rec_live {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(rgba(label_fg))
                    .truncate()
                    .child(mode_hig_label(mode)),
            )
    }

    /// Band 2: Segmented delay (`无延时` | `3 秒` | `5 秒`) on the left, primary `"捕捉"` button on the right.
    fn render_control_strip(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> Div {
        let delay_tabs: Vec<AnyElement> = DELAY_OPTIONS
            .iter()
            .copied()
            .enumerate()
            .map(|(idx, secs)| {
                seg_tab(
                    ("capture-delay-tab", idx),
                    delay_hig_label(secs),
                    self.delay_secs == secs,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        if !this.controls_locked() {
                            this.delay_secs = secs;
                            cx.notify();
                        }
                    }),
                )
                .into_any_element()
            })
            .collect();

        let primary_action: AnyElement = if self.recording_active {
            let stop_bg = if tokens.dark { 0xFF453AFF } else { 0xFF3B30FF };
            let stop_hover = if tokens.dark { 0xFF6157FF } else { 0xE03126FF };
            let stop_label = format!(
                "停止录制 · {}",
                capture::format_duration_mmss(self.recording_elapsed_secs)
            );
            div()
                .id("capture-shutter-stop")
                .px(px(16.0))
                .py(px(6.0))
                .rounded(px(8.5))
                .bg(rgba(stop_bg))
                .hover(move |s| s.bg(rgba(stop_hover)))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.stop_recording(cx)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xffffff))
                .child(stop_label)
                .into_any_element()
        } else if let Some(rem) = self.countdown_remaining {
            let hover = tokens.pill_hover_bg;
            div()
                .id("capture-shutter-cancel")
                .px(px(14.0))
                .py(px(6.0))
                .rounded(px(8.5))
                .bg(rgba(tokens.pill_inactive_bg))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .hover(move |s| s.bg(rgba(hover)))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.cancel_countdown(cx)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(format!("{rem} 秒 · 取消"))
                .into_any_element()
        } else if self.busy {
            div()
                .px(px(18.0))
                .py(px(6.0))
                .rounded(px(8.5))
                .bg(rgba(tokens.pill_inactive_bg))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .text_color(rgba(tokens.text_muted))
                .child("捕捉中…")
                .into_any_element()
        } else {
            let (bg, hover) = if tokens.dark {
                (0x0A84FFFF, 0x3399FFFF)
            } else {
                (0x007AFFFF, 0x0066DBFF)
            };
            div()
                .id("capture-shutter-btn")
                .px(px(20.0))
                .py(px(6.0))
                .rounded(px(8.5))
                .bg(rgba(bg))
                .hover(move |s| s.bg(rgba(hover)))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.begin_capture_trigger(cx)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xffffff))
                .child("捕捉")
                .into_any_element()
        };

        div()
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(segmented_bar(delay_tabs, tokens))
            .child(primary_action)
    }

    /// Band 3: Quiet storage destination row when empty, or up to 3 clean horizontal recent items.
    fn render_bottom_area(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> Div {
        let container = div()
            .w_full()
            .flex_shrink_0()
            .pt(px(10.0))
            .border_t_1()
            .border_color(rgba(tokens.hairline));

        if self.entries.is_empty() {
            let target_dir = self.dirs.dir_for_mode(self.mode).to_path_buf();
            let folder_label = friendly_folder_label(&target_dir);

            return container.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_muted))
                            .truncate()
                            .child(format!("存储至「{folder_label}」")),
                    )
                    .child(action_button(
                        "capture-open-folder",
                        "打开文件夹",
                        false,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            this.open_dir(&target_dir, cx);
                        }),
                    )),
            );
        }

        container.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(8.0))
                .children(
                    self.entries
                        .iter()
                        .take(MAX_RECENT_ITEMS)
                        .cloned()
                        .enumerate()
                        .map(|(idx, entry)| self.render_recent_item(idx, entry, tokens, cx)),
                ),
        )
    }

    fn render_recent_item(
        &self,
        idx: usize,
        entry: CaptureEntry,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let card_bg = if tokens.dark { 0xFFFFFF0D } else { 0xFFFFFFA8 };
        let btn_hover = tokens.pill_hover_bg;
        let time_short = format_short_timestamp(entry.modified_secs, self.tz_offset_secs);
        let meta_line = format!("{time_short} · {}", entry.size_label());

        let open_path = entry.path.clone();
        let copy_path = entry.path.clone();
        let trash_path = entry.path;

        div()
            .id(("capture-recent-card", idx))
            .flex_1()
            .min_w_0()
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(10.0))
            .bg(rgba(card_bg))
            .border_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(tokens.text_primary))
                                    .truncate()
                                    .child(entry.name),
                            )
                            .child(
                                div()
                                    .id(("capture-recent-trash", idx))
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .flex_shrink_0()
                                    .rounded(px(4.0))
                                    .hover(move |s| s.bg(rgba(btn_hover)))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.trash_item(trash_path.clone(), cx);
                                    }))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .child("×"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(tokens.text_muted))
                            .truncate()
                            .child(meta_line),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id(("capture-recent-open", idx))
                            .flex_1()
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(rgba(tokens.pill_inactive_bg))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .hover(move |s| s.bg(rgba(btn_hover)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_path(&open_path, cx);
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_primary))
                            .child("打开"),
                    )
                    .child(
                        div()
                            .id(("capture-recent-copy", idx))
                            .flex_1()
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(rgba(tokens.pill_inactive_bg))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .hover(move |s| s.bg(rgba(btn_hover)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.copy_path(copy_path.clone(), cx);
                            }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(tokens.text_primary))
                            .child("拷贝"),
                    ),
            )
    }
}

impl Focusable for CaptureApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_capture_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<CaptureApp>>> {
    let dirs = CaptureDirs::default_dirs();
    let initial_entries = capture::scan_captures(&dirs.screenshots, &dirs.recordings);
    let initial_height = if initial_entries.is_empty() {
        HUD_HEIGHT_COMPACT
    } else {
        HUD_HEIGHT_EXPANDED
    };

    open_standard_window(
        "截图",
        "tandem-capture",
        HUD_WIDTH,
        initial_height,
        move |window, cx| CaptureApp::new(store, dirs, initial_entries, window, cx),
        cx,
    )
}

impl Render for CaptureApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, controls, settings) = {
            let state = self.store.read(cx);
            (
                state.tokens(),
                state.window_controls_style(),
                state.settings.clone(),
            )
        };
        let store_close = self.store.clone();
        let recorder_close = self.recorder.clone();

        let hud_body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(18.0))
            .py(px(14.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(self.render_viewfinder_deck(&tokens, cx))
            .child(self.render_control_strip(&tokens, cx))
            .child(self.render_bottom_area(&tokens, cx))
            .into_any_element();

        floating_hud_shell(
            window,
            "capture",
            "截图",
            controls,
            &tokens,
            &settings,
            hud_body,
            move |_, window, cx| {
                if let Ok(mut guard) = recorder_close.lock()
                    && let Some(rec) = guard.take_active()
                {
                    std::thread::spawn(move || {
                        let _ = capture::finalize_recording(rec);
                    });
                }
                close_builtin_window(&store_close, catalog::CAPTURE_ID, window, cx);
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn mode_hig_label(mode: CaptureMode) -> &'static str {
    match mode {
        CaptureMode::FullScreen => "捕捉全屏",
        CaptureMode::Region => "捕捉选区",
        CaptureMode::Window => "捕捉窗口",
        CaptureMode::ScreenRecord => "录制屏幕",
    }
}

fn delay_hig_label(secs: u8) -> String {
    if secs == 0 {
        "无延时".to_string()
    } else {
        format!("{secs} 秒")
    }
}

/// Pure-GPUI geometric viewfinder frame for each of the 4 capture modes.
fn render_viewfinder_graphic(
    mode: CaptureMode,
    active: bool,
    rec_live: bool,
    tokens: &ThemeTokens,
) -> Div {
    let stroke = if rec_live {
        if tokens.dark { 0xFF453AFF } else { 0xFF3B30FF }
    } else if active {
        if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF }
    } else if tokens.dark {
        0x94A3B8CC
    } else {
        0x475569CC
    };

    let sub_stroke = if tokens.dark {
        0x94A3B844
    } else {
        0x64748B38
    };

    let screen_fill = if rec_live {
        if tokens.dark { 0xFF453A20 } else { 0xFF3B3012 }
    } else if active {
        if tokens.dark { 0x0A84FF24 } else { 0x007AFF10 }
    } else if tokens.dark {
        0x0F172A55
    } else {
        0xF1F5F9B8
    };

    match mode {
        CaptureMode::FullScreen => div()
            .relative()
            .w(px(64.0))
            .h(px(40.0))
            .rounded(px(6.5))
            .bg(rgba(screen_fill))
            .border_2()
            .border_color(rgba(stroke))
            .child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .left(px(5.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .border_t_2()
                    .border_l_2()
                    .border_color(rgba(stroke)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(5.0))
                    .right(px(5.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .border_t_2()
                    .border_r_2()
                    .border_color(rgba(stroke)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(5.0))
                    .left(px(5.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .border_b_2()
                    .border_l_2()
                    .border_color(rgba(stroke)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(5.0))
                    .right(px(5.0))
                    .w(px(6.0))
                    .h(px(6.0))
                    .border_b_2()
                    .border_r_2()
                    .border_color(rgba(stroke)),
            ),

        CaptureMode::Region => div()
            .w(px(64.0))
            .h(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .relative()
                    .w(px(56.0))
                    .h(px(34.0))
                    .rounded(px(4.5))
                    .bg(rgba(screen_fill))
                    .border_1()
                    .border_dashed()
                    .border_color(rgba(stroke))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(6.0))
                            .h(px(6.0))
                            .border_t_2()
                            .border_l_2()
                            .border_color(rgba(stroke)),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .right_0()
                            .w(px(6.0))
                            .h(px(6.0))
                            .border_t_2()
                            .border_r_2()
                            .border_color(rgba(stroke)),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w(px(6.0))
                            .h(px(6.0))
                            .border_b_2()
                            .border_l_2()
                            .border_color(rgba(stroke)),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .right_0()
                            .w(px(6.0))
                            .h(px(6.0))
                            .border_b_2()
                            .border_r_2()
                            .border_color(rgba(stroke)),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(stroke))
                            .child("+"),
                    ),
            ),

        CaptureMode::Window => div()
            .relative()
            .w(px(64.0))
            .h(px(40.0))
            .child(
                div()
                    .absolute()
                    .top(px(2.0))
                    .left(px(4.0))
                    .w(px(42.0))
                    .h(px(26.0))
                    .rounded(px(5.0))
                    .bg(rgba(if tokens.dark { 0x0F172A66 } else { 0xE2E8F0AA }))
                    .border_1()
                    .border_color(rgba(sub_stroke)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(2.0))
                    .right(px(4.0))
                    .w(px(48.0))
                    .h(px(30.0))
                    .rounded(px(5.5))
                    .bg(rgba(if tokens.dark { 0x1E293BEE } else { 0xFFFFFFF2 }))
                    .border_2()
                    .border_color(rgba(stroke))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(8.0))
                            .w_full()
                            .px(px(4.0))
                            .bg(rgba(screen_fill))
                            .border_b_1()
                            .border_color(rgba(sub_stroke))
                            .flex()
                            .items_center()
                            .gap(px(2.5))
                            .child(
                                div()
                                    .w(px(2.5))
                                    .h(px(2.5))
                                    .rounded_full()
                                    .bg(rgba(stroke)),
                            )
                            .child(
                                div()
                                    .w(px(2.5))
                                    .h(px(2.5))
                                    .rounded_full()
                                    .bg(rgba(stroke)),
                            ),
                    )
                    .child(div().flex_1()),
            ),

        CaptureMode::ScreenRecord => {
            let dot_fill = if rec_live {
                if tokens.dark { 0xFF453AFF } else { 0xFF3B30FF }
            } else {
                stroke
            };
            div()
                .w(px(64.0))
                .h(px(40.0))
                .rounded(px(6.5))
                .bg(rgba(screen_fill))
                .border_2()
                .border_color(rgba(stroke))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(stroke))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(rgba(dot_fill)),
                        ),
                )
        }
    }
}

fn friendly_folder_label(dir: &Path) -> String {
    let parts: Vec<&str> = dir
        .components()
        .rev()
        .take(2)
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    match parts.as_slice() {
        [leaf, "Pictures"] => format!("图片/{leaf}"),
        [leaf, "Videos"] => format!("视频/{leaf}"),
        [leaf, parent] => format!("{parent}/{leaf}"),
        [leaf] => (*leaf).to_string(),
        _ => "图片/Screenshots".to_string(),
    }
}

fn short_file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| path.display().to_string())
}

fn format_short_timestamp(unix_secs: u64, tz_offset_secs: i64) -> String {
    if unix_secs == 0 {
        return "--:--".into();
    }
    let dt = capture::civil_from_unix_secs(unix_secs, tz_offset_secs);
    format!(
        "{:02}-{:02} {:02}:{:02}",
        dt.month, dt.day, dt.hour, dt.minute
    )
}
