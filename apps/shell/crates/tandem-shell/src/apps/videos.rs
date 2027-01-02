//! Built-in TandemOS `视频` GPUI application.
//!
//! Apple Human Interface Guidelines (macOS QuickTime Player / Apple TV) widescreen cinema layout:
//! - Full-bleed dark cinema stage (`0x0A0D14FF`) with calm window titlebar (active filename or `"视频"`)
//! - Centered film presentation (`▶ 播放` + `1080p · 04:12`) or minimal `"无播放内容"` stage
//! - Optional inline top path bar triggered on demand (`"打开视频文件…"` or `Ctrl+O`)
//! - Centered compact floating QuickTime dark-glass control pod (`max_w(560px)`, `18px` bottom hover)
//!   with thin interactive timeline scrubber, quiet `1.0×` speed toggle, `|◀` `▶` `▶|` transport,
//!   and `片单` drawer toggle
//! - Right `248px` playlist drawer (collapsed by default when library is empty; opens via `片单`
//!   or automatically when local videos exist).

use crate::{
    apps::common::{
        KeyEditResult, apply_text_key, close_builtin_window, format_bytes, open_standard_window,
        single_canvas_shell,
    },
    glass_util,
    state::ShellStore,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, SharedString, Stateful, Window, WindowHandle, div, prelude::*, px,
    rgba,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};
use tandem_core::{
    apps::videos::{self, TOOLBAR_SPEED_PRESETS, VideoItem, VideoMetadata, VideosState},
    catalog,
    media::{self, MediaAction, MediaStatus, PlaybackState},
    theme::ThemeTokens,
};

const CINEMA_STAGE_BG: u32 = 0x0A0D14FF;
const CONTROL_POD_BG: u32 = 0x161B26E0;
const CONTROL_POD_BORDER: u32 = 0xFFFFFF1C;
const CONTROL_POD_MAX_WIDTH: f32 = 560.0;
const PLAYLIST_DRAWER_BG: u32 = 0x0F131DF5;
const PLAYLIST_DRAWER_WIDTH: f32 = 248.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReelTab {
    Library,
    Queue,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveInput {
    None,
    Search,
    OpenPath,
}

struct StageVideoInfo {
    path: PathBuf,
    title: String,
    file_name: String,
    subtitle_line: String,
    duration_sec: Option<f64>,
    duration_label: String,
}

pub struct VideosApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    reel_tab: ReelTab,
    drawer_open: bool,
    user_toggled_drawer: bool,
    path_bar_open: bool,
    active_input: ActiveInput,
    search_query: String,
    open_path_input: String,
    scrubber_fraction: f32,
    scan_dirs: Vec<PathBuf>,
    custom_dirs: Vec<PathBuf>,
    library: Vec<VideoItem>,
    state: VideosState,
    has_ffprobe: bool,
    scanning: bool,
    scan_generation: u64,
    selected_video: Option<PathBuf>,
}

impl VideosApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let state = videos::load_state();
        let has_ffprobe = videos::ffprobe_available();
        let scan_dirs = videos::default_video_dirs();

        let mut app = Self {
            store,
            focus_handle,
            reel_tab: ReelTab::Library,
            drawer_open: false,
            user_toggled_drawer: false,
            path_bar_open: false,
            active_input: ActiveInput::None,
            search_query: String::new(),
            open_path_input: String::new(),
            scrubber_fraction: 0.0,
            scan_dirs,
            custom_dirs: Vec::new(),
            library: Vec::new(),
            state,
            has_ffprobe,
            scanning: false,
            scan_generation: 0,
            selected_video: None,
        };
        app.refresh_library(cx);
        app
    }

    fn persist_state(&self) {
        let _ = videos::save_state(&self.state);
    }

    fn rebuild_scan_dirs(&mut self) {
        let mut dirs = videos::default_video_dirs();
        for extra in &self.custom_dirs {
            if extra.is_dir() && !dirs.contains(extra) {
                dirs.push(extra.clone());
            }
        }
        self.scan_dirs = dirs;
    }

    fn refresh_library(&mut self, cx: &mut Context<Self>) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        self.rebuild_scan_dirs();
        self.has_ffprobe = videos::ffprobe_available();
        self.scanning = true;
        cx.notify();

        let dirs = self.scan_dirs.clone();
        let should_probe = self.has_ffprobe;
        cx.spawn(async move |this, cx| {
            let scanned = cx
                .background_executor()
                .spawn(async move { videos::scan_video_library(&dirs) })
                .await;
            let probe_targets: Vec<PathBuf> = scanned
                .iter()
                .take(48)
                .map(|item| item.path.clone())
                .collect();

            let still_current = this
                .update(cx, |app, cx| {
                    if app.scan_generation != generation {
                        return false;
                    }
                    app.library = scanned;
                    if !app.user_toggled_drawer && !app.library.is_empty() {
                        app.drawer_open = true;
                    }
                    if app
                        .selected_video
                        .as_ref()
                        .is_none_or(|sel| !sel.is_file() && app.find_library_item(sel).is_none())
                    {
                        app.selected_video = app.library.first().map(|v| v.path.clone());
                        app.scrubber_fraction = 0.0;
                    }
                    app.scanning = false;
                    cx.notify();
                    true
                })
                .unwrap_or(false);

            if !still_current || !should_probe || probe_targets.is_empty() {
                return;
            }

            let probed: Vec<(PathBuf, VideoMetadata)> = cx
                .background_executor()
                .spawn(async move {
                    probe_targets
                        .into_iter()
                        .filter_map(|path| videos::probe_video_metadata(&path).map(|m| (path, m)))
                        .collect()
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.scan_generation != generation {
                    return;
                }
                for (path, meta) in probed {
                    if let Some(item) = app.library.iter_mut().find(|v| v.path == path) {
                        item.metadata = Some(meta);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn play_video(&mut self, path: PathBuf, title: String, cx: &mut Context<Self>) {
        self.selected_video = Some(path.clone());
        self.state
            .record_watch(&path, &title, videos::now_unix_secs());
        self.persist_state();

        let opts = self.state.options.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { videos::launch_video_player(&path, opts) })
                .await;

            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { MediaStatus::read() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.store.update(cx, |store, cx| {
                    store.media = refreshed;
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn play_queue(&mut self, cx: &mut Context<Self>) {
        if self.state.queue.is_empty() {
            return;
        }
        let queue_paths = self.state.queue.clone();
        let now = videos::now_unix_secs();
        if let Some(first) = queue_paths.first() {
            let title = self.display_title_for_path(first);
            self.selected_video = Some(first.clone());
            self.state.record_watch(first, &title, now);
            self.persist_state();
        }
        let opts = self.state.options.clone();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { videos::launch_video_queue(&queue_paths, opts) })
                .await;
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { MediaStatus::read() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.store.update(cx, |store, cx| {
                    store.media = refreshed;
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn open_custom_path(&mut self, cx: &mut Context<Self>) {
        let raw = self.open_path_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        let target = expand_user_path(&raw);
        if target.is_dir() {
            if !self.custom_dirs.contains(&target) {
                self.custom_dirs.push(target);
            }
            self.active_input = ActiveInput::None;
            self.path_bar_open = false;
            self.open_path_input.clear();
            self.refresh_library(cx);
            return;
        }

        if videos::is_subtitle_file(&target) {
            self.state.options.subtitles_enabled = true;
            self.state.options.subtitle_file = Some(target);
            self.persist_state();
            self.active_input = ActiveInput::None;
            self.path_bar_open = false;
            self.open_path_input.clear();
            cx.notify();
            return;
        }

        let file_name = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("视频")
            .to_string();
        let title = target
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&file_name)
            .to_string();

        if target.is_file() && self.find_library_item(&target).is_none() {
            let meta_fs = fs::metadata(&target).ok();
            let size_bytes = meta_fs.as_ref().map_or(0, |m| m.len());
            let modified_secs = meta_fs
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            let extension = target
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();
            let source_label = target
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let subtitles = videos::discover_sidecar_subtitles(&target);
            self.library.insert(
                0,
                VideoItem {
                    path: target.clone(),
                    title: title.clone(),
                    file_name,
                    extension,
                    source_label,
                    size_bytes,
                    modified_secs,
                    metadata: None,
                    subtitles,
                },
            );

            if self.has_ffprobe {
                let probe_path = target.clone();
                let match_path = target.clone();
                cx.spawn(async move |this, cx| {
                    let probed = cx
                        .background_executor()
                        .spawn(async move { videos::probe_video_metadata(&probe_path) })
                        .await;
                    if let Some(meta) = probed {
                        let _ = this.update(cx, |app, cx| {
                            if let Some(item) =
                                app.library.iter_mut().find(|v| v.path == match_path)
                            {
                                item.metadata = Some(meta);
                                cx.notify();
                            }
                        });
                    }
                })
                .detach();
            }
        }

        self.selected_video = Some(target.clone());
        self.scrubber_fraction = 0.0;
        self.active_input = ActiveInput::None;
        self.path_bar_open = false;
        self.open_path_input.clear();
        self.play_video(target, title, cx);
    }

    fn set_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.state.options.speed = speed.clamp(0.5, 2.0);
        self.persist_state();
        cx.notify();
    }

    fn cycle_speed(&mut self, cx: &mut Context<Self>) {
        let cur = self.state.options.speed;
        let next_idx = TOOLBAR_SPEED_PRESETS
            .iter()
            .position(|s| (*s - cur).abs() < 0.03)
            .map_or(1, |i| (i + 1) % TOOLBAR_SPEED_PRESETS.len());
        self.set_speed(TOOLBAR_SPEED_PRESETS[next_idx], cx);
    }

    fn step_speed(&mut self, delta: isize, cx: &mut Context<Self>) {
        let cur = self.state.options.speed;
        let cur_idx = TOOLBAR_SPEED_PRESETS
            .iter()
            .position(|s| (*s - cur).abs() < 0.03)
            .unwrap_or(1) as isize;
        let max_idx = TOOLBAR_SPEED_PRESETS.len().saturating_sub(1) as isize;
        let next_idx = (cur_idx + delta).clamp(0, max_idx) as usize;
        self.set_speed(TOOLBAR_SPEED_PRESETS[next_idx], cx);
    }

    fn toggle_favorite(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.state.toggle_favorite(path);
        self.persist_state();
        cx.notify();
    }

    fn toggle_queue(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.state.toggle_queue(path);
        self.persist_state();
        cx.notify();
    }

    fn send_mpris_action(
        &mut self,
        bus_name: String,
        action: MediaAction,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { media::perform(&bus_name, action) })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { MediaStatus::read() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.store.update(cx, |store, cx| {
                    store.media = refreshed;
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn active_reel_paths(&self) -> Vec<PathBuf> {
        match self.reel_tab {
            ReelTab::Queue if !self.state.queue.is_empty() => self.state.queue.clone(),
            ReelTab::Recent if !self.state.history.is_empty() => {
                self.state.history.iter().map(|h| h.path.clone()).collect()
            }
            _ => self.filtered_library().into_iter().map(|v| v.path).collect(),
        }
    }

    fn step_stage_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let list = self.active_reel_paths();
        if list.is_empty() {
            return;
        }
        let len = list.len() as isize;
        let cur_idx = self
            .selected_video
            .as_ref()
            .and_then(|sel| list.iter().position(|p| p == sel))
            .unwrap_or(0) as isize;
        let next_idx = (cur_idx + delta).rem_euclid(len) as usize;
        self.selected_video = Some(list[next_idx].clone());
        self.scrubber_fraction = 0.0;
        cx.notify();
    }

    fn transport_play_pause(&mut self, active_bus: Option<String>, cx: &mut Context<Self>) {
        if let Some(bus) = active_bus {
            self.send_mpris_action(bus, MediaAction::PlayPause, cx);
            return;
        }
        if self.reel_tab == ReelTab::Queue && !self.state.queue.is_empty() {
            self.play_queue(cx);
            return;
        }
        if let Some(stage) = self.stage_presentation() {
            self.play_video(stage.path, stage.title, cx);
        } else {
            self.path_bar_open = true;
            self.active_input = ActiveInput::OpenPath;
            cx.notify();
        }
    }

    fn find_library_item(&self, path: &Path) -> Option<&VideoItem> {
        self.library.iter().find(|item| item.path == path)
    }

    fn display_title_for_path(&self, path: &Path) -> String {
        if let Some(item) = self.find_library_item(path) {
            return item.title.clone();
        }
        path.file_stem()
            .or_else(|| path.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("未命名视频")
            .to_string()
    }

    fn filtered_library(&self) -> Vec<VideoItem> {
        let needle = self.search_query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.library.clone();
        }
        self.library
            .iter()
            .filter(|item| {
                item.file_name.to_ascii_lowercase().contains(&needle)
                    || item.title.to_ascii_lowercase().contains(&needle)
                    || item.source_label.to_ascii_lowercase().contains(&needle)
                    || item.extension.to_ascii_lowercase().contains(&needle)
                    || item.metadata.as_ref().is_some_and(|meta| {
                        meta.codec_badge()
                            .is_some_and(|c| c.to_ascii_lowercase().contains(&needle))
                            || meta
                                .resolution_badge()
                                .is_some_and(|r| r.to_ascii_lowercase().contains(&needle))
                    })
            })
            .cloned()
            .collect()
    }

    fn stage_presentation(&self) -> Option<StageVideoInfo> {
        let active_path = self
            .selected_video
            .clone()
            .or_else(|| self.library.first().map(|v| v.path.clone()))
            .or_else(|| self.state.queue.iter().find(|p| p.is_file()).cloned())?;

        if let Some(item) = self.find_library_item(&active_path) {
            let duration_sec = item.metadata.as_ref().and_then(|m| m.duration_sec);
            let duration_label = duration_sec
                .map(videos::format_duration)
                .unwrap_or_else(|| "00:00".into());
            let subtitle_line = format_video_meta(
                item.metadata.as_ref(),
                &item.extension,
                item.size_bytes,
            );

            return Some(StageVideoInfo {
                path: item.path.clone(),
                title: item.title.clone(),
                file_name: item.file_name.clone(),
                subtitle_line,
                duration_sec,
                duration_label,
            });
        }

        let title = self.display_title_for_path(&active_path);
        let file_name = active_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&title)
            .to_string();
        let ext = active_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let size_bytes = fs::metadata(&active_path).map_or(0, |m| m.len());
        let subtitle_line = format_video_meta(None, ext, size_bytes);

        Some(StageVideoInfo {
            path: active_path,
            title,
            file_name,
            subtitle_line,
            duration_sec: None,
            duration_label: "00:00".into(),
        })
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control {
            if key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q") {
                let store = self.store.clone();
                close_builtin_window(&store, catalog::VIDEOS_ID, window, cx);
                return;
            }
            if key.eq_ignore_ascii_case("f") {
                self.user_toggled_drawer = true;
                self.drawer_open = true;
                self.active_input = ActiveInput::Search;
                cx.notify();
                return;
            }
            if key.eq_ignore_ascii_case("r") {
                self.refresh_library(cx);
                return;
            }
            if key.eq_ignore_ascii_case("o") {
                self.path_bar_open = !self.path_bar_open;
                self.active_input = if self.path_bar_open {
                    ActiveInput::OpenPath
                } else {
                    ActiveInput::None
                };
                cx.notify();
                return;
            }
            if key.eq_ignore_ascii_case("b") || key.eq_ignore_ascii_case("l") {
                self.user_toggled_drawer = true;
                self.drawer_open = !self.drawer_open;
                cx.notify();
                return;
            }
        }

        match self.active_input {
            ActiveInput::Search => match apply_text_key(&mut self.search_query, ev) {
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Submit => {
                    self.active_input = ActiveInput::None;
                    cx.notify();
                }
                KeyEditResult::Escape => {
                    self.search_query.clear();
                    self.active_input = ActiveInput::None;
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            },
            ActiveInput::OpenPath => match apply_text_key(&mut self.open_path_input, ev) {
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Submit => self.open_custom_path(cx),
                KeyEditResult::Escape => {
                    self.active_input = ActiveInput::None;
                    self.path_bar_open = false;
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            },
            ActiveInput::None => match key {
                "escape" if self.path_bar_open => {
                    self.path_bar_open = false;
                    cx.notify();
                }
                "/" => {
                    self.user_toggled_drawer = true;
                    self.drawer_open = true;
                    self.active_input = ActiveInput::Search;
                    cx.notify();
                }
                "space" => {
                    let bus = self
                        .store
                        .read(cx)
                        .media
                        .player
                        .as_ref()
                        .map(|p| p.bus_name.clone());
                    self.transport_play_pause(bus, cx);
                }
                "[" => self.step_speed(-1, cx),
                "]" => self.step_speed(1, cx),
                "up" | "left" => self.step_stage_selection(-1, cx),
                "down" | "right" => self.step_stage_selection(1, cx),
                _ => {
                    if ev.keystroke.key_char.as_deref() == Some("/") {
                        self.user_toggled_drawer = true;
                        self.drawer_open = true;
                        self.active_input = ActiveInput::Search;
                        cx.notify();
                    }
                }
            },
        }
    }

    fn render_inline_path_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.path_bar_open {
            return None;
        }
        let editing = self.active_input == ActiveInput::OpenPath;
        let has_text = !self.open_path_input.is_empty();

        let input_content = if has_text {
            let text = if editing {
                format!("{}▏", self.open_path_input)
            } else {
                self.open_path_input.clone()
            };
            div()
                .text_color(rgba(0xF8FAFCFF))
                .child(text)
                .into_any_element()
        } else if editing {
            div()
                .flex()
                .items_center()
                .child(div().text_color(rgba(0xF8FAFCFF)).child("▏"))
                .child(div().text_color(rgba(0x64748BFF)).child("输入视频文件路径…"))
                .into_any_element()
        } else {
            div()
                .text_color(rgba(0x64748BFF))
                .child("输入视频文件路径…")
                .into_any_element()
        };

        Some(
            div()
                .w_full()
                .px(px(24.0))
                .pt(px(16.0))
                .flex()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(CONTROL_POD_MAX_WIDTH))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(12.0))
                        .bg(rgba(CONTROL_POD_BG))
                        .border_1()
                        .border_color(rgba(CONTROL_POD_BORDER))
                        .shadow(glass_util::floating_overlay_shadows(true))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("videos-path-input")
                                .flex_1()
                                .min_w_0()
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .bg(rgba(0x0A0D14C8))
                                .border_1()
                                .border_color(rgba(if editing {
                                    0xFFFFFF36
                                } else {
                                    0xFFFFFF14
                                }))
                                .cursor_pointer()
                                .overflow_hidden()
                                .text_size(px(12.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.active_input = ActiveInput::OpenPath;
                                    cx.notify();
                                }))
                                .child(input_content),
                        )
                        .child(
                            div()
                                .id("videos-path-submit")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .bg(rgba(0xFFFFFF1C))
                                .hover(|s| s.bg(rgba(0xFFFFFF2C)))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(0xF8FAFCFF))
                                .on_click(cx.listener(|this, _, _, cx| this.open_custom_path(cx)))
                                .child("打开"),
                        )
                        .child(
                            div()
                                .id("videos-path-close")
                                .w(px(26.0))
                                .h(px(26.0))
                                .rounded(px(7.0))
                                .hover(|s| s.bg(rgba(0xFFFFFF16)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .text_color(rgba(0x94A3B8FF))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.path_bar_open = false;
                                    this.active_input = ActiveInput::None;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_stage_centerpiece(
        &self,
        stage_info: Option<&StageVideoInfo>,
        media_status: &MediaStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = match stage_info {
            Some(info) => {
                let active_player = media_status.player.as_ref();
                let is_playing =
                    active_player.and_then(|p| p.playback) == Some(PlaybackState::Playing);
                let active_bus = active_player.map(|p| p.bus_name.clone());
                let path_play = info.path.clone();
                let title_play = info.title.clone();

                div()
                    .px(px(32.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .text_size(px(22.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xF8FAFCFF))
                            .child(truncate_chars(&info.title, 42)),
                    )
                    .when(!info.subtitle_line.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(rgba(0x94A3B8FF))
                                .child(info.subtitle_line.clone()),
                        )
                    })
                    .child(
                        div()
                            .id("videos-stage-play")
                            .mt(px(6.0))
                            .px(px(22.0))
                            .py(px(9.0))
                            .rounded_full()
                            .bg(rgba(0xFFFFFF16))
                            .border_1()
                            .border_color(rgba(0xFFFFFF26))
                            .hover(|s| s.bg(rgba(0xFFFFFF26)))
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgba(0xF8FAFCFF))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(bus) = active_bus.clone() {
                                    this.send_mpris_action(bus, MediaAction::PlayPause, cx);
                                } else {
                                    this.play_video(path_play.clone(), title_play.clone(), cx);
                                }
                            }))
                            .child(if is_playing { "❚❚ 暂停" } else { "▶ 播放" }),
                    )
                    .into_any_element()
            }
            None => div()
                .px(px(32.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .w(px(52.0))
                        .h(px(52.0))
                        .rounded_full()
                        .bg(rgba(0xFFFFFF08))
                        .border_1()
                        .border_color(rgba(0xFFFFFF14))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(17.0))
                        .text_color(rgba(0x64748BFF))
                        .child("▶"),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xCBD5E1FF))
                        .child("无播放内容"),
                )
                .child(
                    div()
                        .id("videos-empty-open")
                        .mt(px(2.0))
                        .px(px(18.0))
                        .py(px(7.5))
                        .rounded_full()
                        .bg(rgba(0xFFFFFF12))
                        .border_1()
                        .border_color(rgba(0xFFFFFF20))
                        .hover(|s| s.bg(rgba(0xFFFFFF20)))
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xE2E8F0FF))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.path_bar_open = true;
                            this.active_input = ActiveInput::OpenPath;
                            cx.notify();
                        }))
                        .child("打开视频文件…"),
                )
                .into_any_element(),
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .child(content)
            .into_any_element()
    }

    fn render_control_pod(
        &self,
        stage_info: Option<&StageVideoInfo>,
        media_status: &MediaStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_player = media_status.player.as_ref();
        let is_playing =
            active_player.and_then(|p| p.playback) == Some(PlaybackState::Playing);

        let total_sec = stage_info.and_then(|s| s.duration_sec);
        let total_label = stage_info
            .map(|s| s.duration_label.clone())
            .unwrap_or_else(|| "00:00".into());
        let effective_fraction = if self.scrubber_fraction > 0.0 {
            self.scrubber_fraction
        } else if is_playing {
            0.36
        } else {
            0.0
        };
        let elapsed_label = match total_sec {
            Some(secs) if secs > 0.0 && effective_fraction > 0.0 => {
                videos::format_duration(secs * f64::from(effective_fraction))
            }
            _ => "00:00".into(),
        };

        let speed_label = videos::format_speed(self.state.options.speed);
        let speed_modified = (self.state.options.speed - 1.0).abs() > 0.01;

        let bus_prev = active_player.map(|p| p.bus_name.clone());
        let bus_toggle = active_player.map(|p| p.bus_name.clone());
        let bus_next = active_player.map(|p| p.bus_name.clone());

        div()
            .w_full()
            .px(px(24.0))
            .pb(px(18.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(CONTROL_POD_MAX_WIDTH))
                    .px(px(18.0))
                    .py(px(11.0))
                    .rounded(px(16.0))
                    .bg(rgba(CONTROL_POD_BG))
                    .border_1()
                    .border_color(rgba(CONTROL_POD_BORDER))
                    .shadow(glass_util::floating_overlay_shadows(true))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    // Thin QuickTime timeline scrubber bar (00:00 on left, 00:00 / duration on right)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(40.0))
                                    .text_size(px(11.0))
                                    .text_color(rgba(0x94A3B8FF))
                                    .child(elapsed_label),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .h(px(14.0))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(3.5))
                                            .rounded_full()
                                            .bg(rgba(0xFFFFFF20))
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(gpui::relative(
                                                        effective_fraction.clamp(0.0, 1.0),
                                                    ))
                                                    .rounded_full()
                                                    .bg(rgba(0xE2E8F0EE)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .bottom_0()
                                            .left_0()
                                            .right_0()
                                            .flex()
                                            .children((0..=20_usize).map(|idx| {
                                                let frac = idx as f32 / 20.0;
                                                div()
                                                    .id(("videos-scrub-hit", idx))
                                                    .flex_1()
                                                    .h_full()
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.scrubber_fraction = frac;
                                                            cx.notify();
                                                        },
                                                    ))
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(40.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(11.0))
                                    .text_color(rgba(0x94A3B8FF))
                                    .child(total_label),
                            ),
                    )
                    // Bottom row: left quiet 1.0× speed toggle; center |◀ ▶ ▶|; right quiet 片单 toggle
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div().w(px(80.0)).flex().items_center().child(
                                    pod_quiet_button(
                                        "videos-pod-speed",
                                        speed_label,
                                        speed_modified,
                                        cx.listener(|this, _, _, cx| this.cycle_speed(cx)),
                                    ),
                                ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(14.0))
                                    .child(pod_transport_step(
                                        "videos-pod-prev",
                                        "|◀",
                                        cx.listener(move |this, _, _, cx| {
                                            if let Some(bus) = bus_prev.clone() {
                                                this.send_mpris_action(
                                                    bus,
                                                    MediaAction::Previous,
                                                    cx,
                                                );
                                            } else {
                                                this.step_stage_selection(-1, cx);
                                            }
                                        }),
                                    ))
                                    .child(
                                        div()
                                            .id("videos-pod-playpause")
                                            .w(px(36.0))
                                            .h(px(36.0))
                                            .rounded_full()
                                            .bg(rgba(0xFFFFFF1C))
                                            .hover(|s| s.bg(rgba(0xFFFFFF2C)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.5))
                                            .text_color(rgba(0xFFFFFFFF))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.transport_play_pause(bus_toggle.clone(), cx);
                                            }))
                                            .child(if is_playing { "❚❚" } else { "▶" }),
                                    )
                                    .child(pod_transport_step(
                                        "videos-pod-next",
                                        "▶|",
                                        cx.listener(move |this, _, _, cx| {
                                            if let Some(bus) = bus_next.clone() {
                                                this.send_mpris_action(bus, MediaAction::Next, cx);
                                            } else {
                                                this.step_stage_selection(1, cx);
                                            }
                                        }),
                                    )),
                            )
                            .child(
                                div()
                                    .w(px(80.0))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .child(pod_quiet_button(
                                        "videos-pod-drawer",
                                        "片单",
                                        self.drawer_open,
                                        cx.listener(|this, _, _, cx| {
                                            this.user_toggled_drawer = true;
                                            this.drawer_open = !this.drawer_open;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_playlist_drawer(&self, cx: &mut Context<Self>) -> AnyElement {
        let search_editing = self.active_input == ActiveInput::Search;
        let has_query = !self.search_query.is_empty();

        let search_content = if has_query {
            let text = if search_editing {
                format!("{}▏", self.search_query)
            } else {
                self.search_query.clone()
            };
            div()
                .text_color(rgba(0xF1F5F9FF))
                .child(text)
                .into_any_element()
        } else if search_editing {
            div()
                .flex()
                .items_center()
                .child(div().text_color(rgba(0xF1F5F9FF)).child("▏"))
                .child(div().text_color(rgba(0x64748BFF)).child("搜索"))
                .into_any_element()
        } else {
            div()
                .text_color(rgba(0x64748BFF))
                .child("搜索")
                .into_any_element()
        };

        let tabs = div()
            .p(px(2.5))
            .rounded(px(9.0))
            .bg(rgba(0xFFFFFF0C))
            .border_1()
            .border_color(rgba(0xFFFFFF10))
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(drawer_segment_tab(
                "videos-tab-library",
                "片库",
                self.reel_tab == ReelTab::Library,
                cx.listener(|this, _, _, cx| {
                    this.reel_tab = ReelTab::Library;
                    cx.notify();
                }),
            ))
            .child(drawer_segment_tab(
                "videos-tab-queue",
                "队列",
                self.reel_tab == ReelTab::Queue,
                cx.listener(|this, _, _, cx| {
                    this.reel_tab = ReelTab::Queue;
                    cx.notify();
                }),
            ))
            .child(drawer_segment_tab(
                "videos-tab-recent",
                "最近",
                self.reel_tab == ReelTab::Recent,
                cx.listener(|this, _, _, cx| {
                    this.reel_tab = ReelTab::Recent;
                    cx.notify();
                }),
            ));

        let context_actions = match self.reel_tab {
            ReelTab::Library => None,
            ReelTab::Queue if !self.state.queue.is_empty() => Some(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(drawer_text_action(
                        "videos-queue-play",
                        "播放",
                        true,
                        cx.listener(|this, _, _, cx| this.play_queue(cx)),
                    ))
                    .child(drawer_text_action(
                        "videos-queue-clear",
                        "清空",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.state.clear_queue();
                            this.persist_state();
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            ),
            ReelTab::Recent if !self.state.history.is_empty() => Some(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(drawer_text_action(
                        "videos-recent-clear",
                        "清空",
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.state.clear_history();
                            this.persist_state();
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            ),
            _ => None,
        };

        let list_body = match self.reel_tab {
            ReelTab::Library => self.render_library_rows(cx),
            ReelTab::Queue => self.render_queue_rows(cx),
            ReelTab::Recent => self.render_recent_rows(cx),
        };

        div()
            .w(px(PLAYLIST_DRAWER_WIDTH))
            .h_full()
            .bg(rgba(PLAYLIST_DRAWER_BG))
            .border_l_1()
            .border_color(rgba(0xFFFFFF12))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(14.0))
                    .pt(px(12.0))
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(rgba(0xFFFFFF10))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(tabs)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(28.0))
                                    .px(px(9.0))
                                    .rounded(px(7.5))
                                    .bg(rgba(0xFFFFFF09))
                                    .border_1()
                                    .border_color(rgba(if search_editing {
                                        0xFFFFFF2E
                                    } else {
                                        0xFFFFFF12
                                    }))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("videos-search-input")
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .cursor_pointer()
                                            .text_size(px(11.5))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.active_input = ActiveInput::Search;
                                                cx.notify();
                                            }))
                                            .child(search_content),
                                    )
                                    .children(has_query.then(|| {
                                        div()
                                            .id("videos-search-clear")
                                            .w(px(16.0))
                                            .h(px(16.0))
                                            .rounded_full()
                                            .hover(|s| s.bg(rgba(0xFFFFFF1E)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.0))
                                            .text_color(rgba(0x94A3B8FF))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.search_query.clear();
                                                this.active_input = ActiveInput::None;
                                                cx.notify();
                                            }))
                                            .child("×")
                                    })),
                            )
                            .child(
                                div()
                                    .id("videos-drawer-add")
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(px(7.5))
                                    .bg(rgba(if self.path_bar_open {
                                        0xFFFFFF1C
                                    } else {
                                        0xFFFFFF09
                                    }))
                                    .border_1()
                                    .border_color(rgba(0xFFFFFF12))
                                    .hover(|s| s.bg(rgba(0xFFFFFF18)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(14.0))
                                    .text_color(rgba(0xCBD5E1FF))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.path_bar_open = !this.path_bar_open;
                                        this.active_input = if this.path_bar_open {
                                            ActiveInput::OpenPath
                                        } else {
                                            ActiveInput::None
                                        };
                                        cx.notify();
                                    }))
                                    .child("+"),
                            ),
                    )
                    .children(context_actions),
            )
            .child(
                div()
                    .id("videos-drawer-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(10.0))
                    .py(px(8.0))
                    .child(list_body),
            )
            .into_any_element()
    }

    fn render_library_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let items = self.filtered_library();
        if items.is_empty() {
            if self.scanning {
                return render_empty_drawer_state("正在扫描…", None);
            }
            if !self.search_query.trim().is_empty() {
                return render_empty_drawer_state("无匹配结果", None);
            }
            let refresh_btn = drawer_text_action(
                "videos-drawer-refresh",
                "刷新",
                false,
                cx.listener(|this, _, _, cx| {
                    if !this.scanning {
                        this.refresh_library(cx);
                    }
                }),
            )
            .into_any_element();
            return render_empty_drawer_state("无视频", Some(refresh_btn));
        }

        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(items.into_iter().enumerate().map(|(idx, item)| {
                let is_selected = self.selected_video.as_ref() == Some(&item.path);
                let is_fav = self.state.is_favorite(&item.path);
                let is_queued = self.state.is_in_queue(&item.path);
                let meta_line = format_video_meta(
                    item.metadata.as_ref(),
                    &item.extension,
                    item.size_bytes,
                );

                let path_sel = item.path.clone();
                let title_sel = item.title.clone();
                let path_play = item.path.clone();
                let title_play = item.title.clone();
                let path_q = item.path.clone();
                let path_fav = item.path;

                playlist_row(
                    ("videos-lib-row", idx),
                    ("videos-lib-sel", idx),
                    is_selected,
                    truncate_chars(&item.title, 18),
                    meta_line,
                    cx.listener(move |this, _, _, cx| {
                        if this.selected_video.as_ref() == Some(&path_sel) {
                            this.play_video(path_sel.clone(), title_sel.clone(), cx);
                        } else {
                            this.selected_video = Some(path_sel.clone());
                            this.scrubber_fraction = 0.0;
                            cx.notify();
                        }
                    }),
                    vec![
                        row_action_icon(
                            ("videos-lib-play", idx),
                            "▶",
                            false,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.play_video(path_play.clone(), title_play.clone(), cx);
                            }),
                        )
                        .into_any_element(),
                        row_action_icon(
                            ("videos-lib-queue", idx),
                            if is_queued { "✓" } else { "+" },
                            is_queued,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_queue(&path_q, cx);
                            }),
                        )
                        .into_any_element(),
                        row_action_icon(
                            ("videos-lib-fav", idx),
                            if is_fav { "★" } else { "☆" },
                            is_fav,
                            true,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_favorite(&path_fav, cx);
                            }),
                        )
                        .into_any_element(),
                    ],
                )
            }))
            .into_any_element()
    }

    fn render_queue_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let needle = self.search_query.trim().to_ascii_lowercase();
        let entries: Vec<(usize, PathBuf)> = self
            .state
            .queue
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, p)| {
                needle.is_empty()
                    || p.to_string_lossy().to_ascii_lowercase().contains(&needle)
                    || self
                        .display_title_for_path(p)
                        .to_ascii_lowercase()
                        .contains(&needle)
            })
            .collect();

        if entries.is_empty() {
            let msg = if needle.is_empty() {
                "队列为空"
            } else {
                "无匹配结果"
            };
            return render_empty_drawer_state(msg, None);
        }

        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(entries.into_iter().map(|(idx, path)| {
                let is_selected = self.selected_video.as_ref() == Some(&path);
                let is_fav = self.state.is_favorite(&path);
                let title = self.display_title_for_path(&path);
                let meta_line = if let Some(item) = self.find_library_item(&path) {
                    format_video_meta(
                        item.metadata.as_ref(),
                        &item.extension,
                        item.size_bytes,
                    )
                } else {
                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or_default();
                    format_video_meta(None, ext, 0)
                };

                let path_sel = path.clone();
                let title_sel = title.clone();
                let path_play = path.clone();
                let title_play = title.clone();
                let path_rem = path.clone();
                let path_fav = path;

                playlist_row(
                    ("videos-q-row", idx),
                    ("videos-q-sel", idx),
                    is_selected,
                    truncate_chars(&title, 18),
                    meta_line,
                    cx.listener(move |this, _, _, cx| {
                        if this.selected_video.as_ref() == Some(&path_sel) {
                            this.play_video(path_sel.clone(), title_sel.clone(), cx);
                        } else {
                            this.selected_video = Some(path_sel.clone());
                            this.scrubber_fraction = 0.0;
                            cx.notify();
                        }
                    }),
                    vec![
                        row_action_icon(
                            ("videos-q-play", idx),
                            "▶",
                            false,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.play_video(path_play.clone(), title_play.clone(), cx);
                            }),
                        )
                        .into_any_element(),
                        row_action_icon(
                            ("videos-q-rem", idx),
                            "×",
                            false,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_queue(&path_rem, cx);
                            }),
                        )
                        .into_any_element(),
                        row_action_icon(
                            ("videos-q-fav", idx),
                            if is_fav { "★" } else { "☆" },
                            is_fav,
                            true,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_favorite(&path_fav, cx);
                            }),
                        )
                        .into_any_element(),
                    ],
                )
            }))
            .into_any_element()
    }

    fn render_recent_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = videos::now_unix_secs();
        let needle = self.search_query.trim().to_ascii_lowercase();
        let entries: Vec<_> = self
            .state
            .history
            .iter()
            .filter(|e| {
                needle.is_empty()
                    || e.title.to_ascii_lowercase().contains(&needle)
                    || e.path.to_string_lossy().to_ascii_lowercase().contains(&needle)
            })
            .cloned()
            .collect();

        if entries.is_empty() {
            let msg = if needle.is_empty() {
                "无播放记录"
            } else {
                "无匹配结果"
            };
            return render_empty_drawer_state(msg, None);
        }

        div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(entries.into_iter().enumerate().map(|(idx, entry)| {
                let is_selected = self.selected_video.as_ref() == Some(&entry.path);
                let is_fav = self.state.is_favorite(&entry.path);
                let is_queued = self.state.is_in_queue(&entry.path);
                let rel_time = videos::format_relative_watch_time(entry.watched_at_secs, now);
                let meta_line = match self
                    .find_library_item(&entry.path)
                    .and_then(|v| v.metadata.as_ref())
                    .and_then(|m| m.duration_sec)
                {
                    Some(secs) => format!("{} · {rel_time}", videos::format_duration(secs)),
                    None => rel_time,
                };

                let path_sel = entry.path.clone();
                let title_sel = entry.title.clone();
                let path_play = entry.path.clone();
                let title_play = entry.title.clone();
                let path_q = entry.path.clone();
                let path_fav = entry.path;

                playlist_row(
                    ("videos-rec-row", idx),
                    ("videos-rec-sel", idx),
                    is_selected,
                    truncate_chars(&entry.title, 18),
                    meta_line,
                    cx.listener(move |this, _, _, cx| {
                        if this.selected_video.as_ref() == Some(&path_sel) {
                            this.play_video(path_sel.clone(), title_sel.clone(), cx);
                        } else {
                            this.selected_video = Some(path_sel.clone());
                            this.scrubber_fraction = 0.0;
                            cx.notify();
                        }
                    }),
                    vec![
                        row_action_icon(
                            ("videos-rec-play", idx),
                            "▶",
                            false,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.play_video(path_play.clone(), title_play.clone(), cx);
                            }),
                        )
                        .into_any_element(),
                        row_action_icon(
                            ("videos-rec-queue", idx),
                            if is_queued { "✓" } else { "+" },
                            is_queued,
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_queue(&path_q, cx);
                            }),
                        )
                        .into_any_element(),
                        row_action_icon(
                            ("videos-rec-fav", idx),
                            if is_fav { "★" } else { "☆" },
                            is_fav,
                            true,
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_favorite(&path_fav, cx);
                            }),
                        )
                        .into_any_element(),
                    ],
                )
            }))
            .into_any_element()
    }
}

fn format_video_meta(
    metadata: Option<&VideoMetadata>,
    extension: &str,
    size_bytes: u64,
) -> String {
    let mut parts = Vec::with_capacity(2);
    if let Some(res) = metadata.and_then(VideoMetadata::resolution_badge) {
        parts.push(res);
    } else if !extension.is_empty() {
        parts.push(extension.to_ascii_uppercase());
    }

    if let Some(secs) = metadata.and_then(|m| m.duration_sec) {
        parts.push(videos::format_duration(secs));
    } else if size_bytes > 0 {
        parts.push(format_bytes(size_bytes));
    }

    parts.join(" · ")
}

fn expand_user_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Ok(home) = env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(rest);
    }
    if trimmed == "~"
        && let Ok(home) = env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home);
    }
    PathBuf::from(trimmed)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let kept: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{kept}…")
}

fn pod_quiet_button<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active { 0xFFFFFF18 } else { 0x00000000 };
    let fg = if active { 0xF8FAFCFF } else { 0x94A3B8FF };
    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.5))
        .rounded(px(7.5))
        .bg(rgba(bg))
        .hover(|s| s.bg(rgba(0xFFFFFF16)))
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label.into())
}

fn pod_transport_step<F>(
    id: impl Into<ElementId>,
    glyph: &'static str,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .w(px(30.0))
        .h(px(30.0))
        .rounded_full()
        .hover(|s| s.bg(rgba(0xFFFFFF16)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .text_color(rgba(0xCBD5E1FF))
        .on_click(on_click)
        .child(glyph)
}

fn drawer_segment_tab<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    active: bool,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active { 0xFFFFFF1A } else { 0x00000000 };
    let fg = if active { 0xF8FAFCFF } else { 0x94A3B8FF };
    div()
        .id(id)
        .flex_1()
        .py(px(4.5))
        .rounded(px(6.5))
        .bg(rgba(bg))
        .hover(|s| s.bg(rgba(0xFFFFFF12)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label)
}

fn drawer_text_action<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    primary: bool,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let fg = if primary { 0xE2E8F0FF } else { 0x94A3B8FF };
    div()
        .id(id)
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .hover(|s| s.bg(rgba(0xFFFFFF14)))
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(if primary {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label)
}

#[allow(clippy::too_many_arguments)]
fn playlist_row<F>(
    row_id: impl Into<ElementId>,
    select_id: impl Into<ElementId>,
    selected: bool,
    title: String,
    subtitle: String,
    on_select: F,
    actions: Vec<AnyElement>,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if selected { 0xFFFFFF14 } else { 0x00000000 };
    let hover_bg = if selected { 0xFFFFFF1A } else { 0xFFFFFF0A };
    div()
        .id(row_id)
        .px(px(10.0))
        .py(px(7.5))
        .rounded(px(8.0))
        .bg(rgba(bg))
        .hover(move |s| s.bg(rgba(hover_bg)))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .id(select_id)
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_click(on_select)
                .child(
                    div()
                        .overflow_hidden()
                        .text_size(px(12.5))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(rgba(0xF1F5F9FF))
                        .child(title),
                )
                .when(!subtitle.is_empty(), |el| {
                    el.child(
                        div()
                            .overflow_hidden()
                            .text_size(px(11.0))
                            .text_color(rgba(0x64748BFF))
                            .child(subtitle),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(1.0))
                .children(actions),
        )
}

fn row_action_icon<F>(
    id: impl Into<ElementId>,
    glyph: &'static str,
    active: bool,
    gold_when_active: bool,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let fg = if active && gold_when_active {
        0xFBBF24FF
    } else if active {
        0xF8FAFCFF
    } else {
        0x64748BFF
    };
    div()
        .id(id)
        .w(px(22.0))
        .h(px(22.0))
        .rounded(px(6.0))
        .hover(|s| s.bg(rgba(0xFFFFFF16)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(glyph)
}

fn render_empty_drawer_state(message: &'static str, action: Option<AnyElement>) -> AnyElement {
    div()
        .py(px(48.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgba(0x64748BFF))
                .child(message),
        )
        .children(action)
        .into_any_element()
}

impl Focusable for VideosApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_videos_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<VideosApp>>> {
    open_standard_window(
        "视频",
        "tandem-videos",
        1000.0,
        620.0,
        move |window, cx| VideosApp::new(store, window, cx),
        cx,
    )
}

impl Render for VideosApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (controls, media_status) = {
            let state = self.store.read(cx);
            (state.window_controls_style(), state.media.clone())
        };
        let cinema_tokens = ThemeTokens::obsidian_prism();
        let store_close = self.store.clone();

        let stage_info = self.stage_presentation();
        let header_title = if let Some(info) = stage_info.as_ref() {
            truncate_chars(&info.file_name, 48)
        } else if let Some(player) = media_status
            .player
            .as_ref()
            .filter(|p| p.playback == Some(PlaybackState::Playing))
        {
            truncate_chars(&player.display_summary(), 48)
        } else {
            "视频".to_string()
        };

        let inline_path_bar = self.render_inline_path_bar(cx);
        let stage_centerpiece =
            self.render_stage_centerpiece(stage_info.as_ref(), &media_status, cx);
        let control_pod = self.render_control_pod(stage_info.as_ref(), &media_status, cx);
        let playlist_drawer = self.drawer_open.then(|| self.render_playlist_drawer(cx));

        let body = div()
            .size_full()
            .bg(rgba(CINEMA_STAGE_BG))
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .children(inline_path_bar)
                    .child(stage_centerpiece)
                    .child(control_pod),
            )
            .children(playlist_drawer)
            .into_any_element();

        single_canvas_shell(
            window,
            "videos",
            header_title,
            controls,
            &cinema_tokens,
            Some(CINEMA_STAGE_BG),
            body,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::VIDEOS_ID, window, cx)
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}
