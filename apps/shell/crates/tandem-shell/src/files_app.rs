//! Built-in TandemOS `Files` application (de-Appled native file manager).
//!
//! Features:
//! - V4 concentric geometry with `tandem_glass_v1` `NATIVE_FROST` sidebar
//! - Configurable RightMinimal (default) / LeftClassic window controls
//! - Places navigation, live filter, folder creation, inline rename,
//!   GIO Trash integration, Trash viewer/restore, and `Ctrl+Z` 30-step Undo.

use crate::{
    chrome::{WINDOW_HEADER_HEIGHT, window_header, window_resize_handles},
    glass_util,
    state::ShellStore,
};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, KeyDownEvent, SharedString,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowOptions, div, prelude::*, px, rgba, size,
};
use std::path::PathBuf;
use tandem_core::files::{
    self, FileEntry, FileUndoHistory, FileUndoStep, PlaceItem, TrashItem,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActiveInput {
    None,
    Filter,
    NewFolder,
    Rename(PathBuf),
}

pub struct FilesApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    places: Vec<PlaceItem>,
    current_dir: PathBuf,
    viewing_trash: bool,
    history: Vec<PathBuf>,
    entries: Vec<FileEntry>,
    trash_items: Vec<TrashItem>,
    selected_path: Option<PathBuf>,
    undo: FileUndoHistory,
    input_mode: ActiveInput,
    input_text: String,
    status_line: String,
}

impl FilesApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |this, _, cx| {
            this.reload(cx);
            cx.notify();
        })
        .detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let initial_dir = store
            .update(cx, |s, _| s.files_initial_dir.take())
            .filter(|p| p.is_dir())
            .unwrap_or_else(files::home_dir);
        let mut app = Self {
            store,
            focus_handle,
            places: files::default_places(),
            current_dir: initial_dir,
            viewing_trash: false,
            history: Vec::new(),
            entries: Vec::new(),
            trash_items: Vec::new(),
            selected_path: None,
            undo: FileUndoHistory::default(),
            input_mode: ActiveInput::None,
            input_text: String::new(),
            status_line: String::new(),
        };
        app.reload(cx);
        app
    }

    fn reload(&mut self, cx: &Context<Self>) {
        if self.viewing_trash {
            self.trash_items = files::list_trash_in(&files::xdg_trash_dir());
            self.entries.clear();
            return;
        }
        let show_hidden = self.store.read(cx).settings.show_hidden_files;
        match files::list_directory(&self.current_dir, show_hidden) {
            Ok(list) => {
                self.entries = list;
            }
            Err(err) => {
                self.status_line = err;
            }
        }
    }

    fn navigate_to(&mut self, dir: PathBuf, is_trash: bool, cx: &mut Context<Self>) {
        if !self.viewing_trash && self.current_dir != dir {
            self.history.push(self.current_dir.clone());
            if self.history.len() > 32 {
                self.history.remove(0);
            }
        }
        self.viewing_trash = is_trash;
        if !is_trash {
            self.current_dir = dir;
        }
        self.selected_path = None;
        self.input_mode = ActiveInput::None;
        self.input_text.clear();
        self.reload(cx);
        cx.notify();
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(prev) = self.history.pop() {
            self.viewing_trash = false;
            self.current_dir = prev;
            self.selected_path = None;
            self.reload(cx);
            cx.notify();
        }
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        if self.viewing_trash {
            self.navigate_to(files::home_dir(), false, cx);
            return;
        }
        if let Some(parent) = self.current_dir.parent().map(PathBuf::from) {
            self.navigate_to(parent, false, cx);
        }
    }

    fn perform_undo(&mut self, cx: &mut Context<Self>) {
        match self.undo.undo() {
            Ok(msg) => self.status_line = msg,
            Err(err) => self.status_line = err,
        }
        self.reload(cx);
        cx.notify();
    }

    fn trash_selected(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.selected_path.clone() else {
            return;
        };
        match files::trash_entry(&path) {
            Ok(()) => {
                self.undo.push(FileUndoStep::Trash {
                    original: path.clone(),
                });
                self.status_line = format!(
                    "已移至废纸篓: {}（Ctrl+Z 可撤销）",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                self.selected_path = None;
                self.reload(cx);
            }
            Err(err) => self.status_line = err,
        }
        cx.notify();
    }

    fn submit_input(&mut self, cx: &mut Context<Self>) {
        let mode = self.input_mode.clone();
        let text = self.input_text.trim().to_string();
        match mode {
            ActiveInput::NewFolder => {
                if !text.is_empty() {
                    match files::create_folder(&self.current_dir, &text) {
                        Ok(created) => {
                            self.status_line = format!("已新建文件夹: {text}");
                            self.selected_path = Some(created);
                        }
                        Err(err) => self.status_line = err,
                    }
                }
                self.input_mode = ActiveInput::None;
                self.input_text.clear();
                self.reload(cx);
            }
            ActiveInput::Rename(orig) => {
                if !text.is_empty() {
                    match files::rename_entry(&orig, &text) {
                        Ok(renamed) => {
                            if renamed != orig {
                                self.undo.push(FileUndoStep::Rename {
                                    current: renamed.clone(),
                                    previous: orig,
                                });
                            }
                            self.status_line = format!("已重命名为: {text}（Ctrl+Z 可撤销）");
                            self.selected_path = Some(renamed);
                        }
                        Err(err) => self.status_line = err,
                    }
                }
                self.input_mode = ActiveInput::None;
                self.input_text.clear();
                self.reload(cx);
            }
            ActiveInput::Filter | ActiveInput::None => {}
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("z") {
            self.perform_undo(cx);
            return;
        }
        if self.input_mode != ActiveInput::None {
            match key {
                "escape" => {
                    self.input_mode = ActiveInput::None;
                    self.input_text.clear();
                    cx.notify();
                }
                "enter" => self.submit_input(cx),
                "backspace" => {
                    self.input_text.pop();
                    cx.notify();
                }
                _ => {
                    if !ev.keystroke.modifiers.control
                        && !ev.keystroke.modifiers.alt
                        && let Some(ch) = ev.keystroke.key_char.as_deref()
                        && !ch.chars().all(|c| c.is_control())
                    {
                        self.input_text.push_str(ch);
                        cx.notify();
                    }
                }
            }
            return;
        }
        match key {
            "delete" => self.trash_selected(cx),
            "f2" => {
                if let Some(sel) = self.selected_path.clone() {
                    self.input_text = sel
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    self.input_mode = ActiveInput::Rename(sel);
                    cx.notify();
                }
            }
            "backspace" => self.go_up(cx),
            _ => {}
        }
    }
}

impl Focusable for FilesApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_files_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<FilesApp>>> {
    let bounds = Bounds::centered(None, size(px(900.0), px(580.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from("Files · TandemOS")),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Blurred,
        focus: true,
        app_id: Some("tandem-files".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        cx.new(|cx| FilesApp::new(store, window, cx))
    })
}

impl Render for FilesApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls_style = state.window_controls_style();
        let show_hidden = state.settings.show_hidden_files;

        // Submit compositor-level NATIVE_FROST glass behind top titlebar + left sidebar
        glass_util::submit_split_window_frost(window, WINDOW_HEADER_HEIGHT, 196.0, &tokens);

        let canvas_bg = rgba(tokens.window_canvas_bg);
        let sidebar_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.sidebar_frost.tint_rgba,
            true,
        ));
        let store_close = self.store.clone();
        let store_hidden = self.store.clone();

        let filter_needle = if self.input_mode == ActiveInput::Filter {
            self.input_text.trim().to_ascii_lowercase()
        } else {
            String::new()
        };
        let visible_entries: Vec<FileEntry> = self
            .entries
            .iter()
            .filter(|e| {
                filter_needle.is_empty()
                    || e.name.to_ascii_lowercase().contains(&filter_needle)
            })
            .take(80)
            .cloned()
            .collect();

        let header_title = if self.viewing_trash {
            "Files · 废纸篓".to_string()
        } else {
            format!(
                "Files · {}",
                self.current_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("/")
            )
        };
        let undo_available = self.undo.available();
        let undo_label = self.undo.label();
        let has_selected = self.selected_path.is_some();

        div()
            .relative()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .rounded(px(tokens.window_radius))
            .border_1()
            .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_color(rgba(tokens.text_primary))
            // Independent full-width V4 Window Header across the entire top
            .child(
                div()
                    .w_full()
                    .bg(sidebar_bg)
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .child(window_header(
                        "files-hdr",
                        header_title,
                        controls_style,
                        &tokens,
                        move |_, window, cx| {
                            store_close.update(cx, |s, _| s.files_handle = None);
                            window.remove_window();
                        },
                    )),
            )
            // Left-right split body below the top titlebar
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    // Left frosted Places sidebar
                    .child(
                        div()
                            .w(px(196.0))
                            .h_full()
                            .bg(sidebar_bg)
                            .border_r_1()
                            .border_color(rgba(tokens.hairline))
                            .px(px(12.0))
                            .py(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .pb(px(4.0))
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_muted))
                                    .child("位置"),
                            )
                            .children(self.places.clone().into_iter().map(|place| {
                                let active = if place.is_trash {
                                    self.viewing_trash
                                } else {
                                    !self.viewing_trash && self.current_dir == place.path
                                };
                                let path = place.path.clone();
                                let is_trash = place.is_trash;
                                div()
                                    .id(place.id)
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(10.0))
                                    .bg(rgba(if active {
                                        tokens.accent_fill
                                    } else {
                                        0x00000000
                                    }))
                                    .text_color(rgba(if active {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_secondary
                                    }))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                                    .text_size(px(12.5))
                                    .font_weight(if active {
                                        gpui::FontWeight::MEDIUM
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.navigate_to(path.clone(), is_trash, cx);
                                    }))
                                    .child(place.label)
                            })),
                    )
                    // Main content area
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(canvas_bg)
                            .flex()
                            .flex_col()
                            // Toolbar
                            .child(
                                div()
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .border_b_1()
                                    .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(tool_btn("f-back", "←", &tokens, cx.listener(|this, _, _, cx| this.go_back(cx))))
                                    .child(tool_btn("f-up", "↑", &tokens, cx.listener(|this, _, _, cx| this.go_up(cx))))
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child(if self.viewing_trash {
                                                "trash:///".to_string()
                                            } else {
                                                self.current_dir.display().to_string()
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(tool_btn(
                                        "f-filter",
                                        "筛选",
                                        &tokens,
                                        cx.listener(|this, _, _, cx| {
                                            this.input_mode = ActiveInput::Filter;
                                            this.input_text.clear();
                                            cx.notify();
                                        }),
                                    ))
                                    .children((!self.viewing_trash).then(|| {
                                        tool_btn(
                                            "f-newdir",
                                            "+ 文件夹",
                                            &tokens,
                                            cx.listener(|this, _, _, cx| {
                                                this.input_mode = ActiveInput::NewFolder;
                                                this.input_text.clear();
                                                cx.notify();
                                            }),
                                        )
                                    }))
                                    .children((!self.viewing_trash && has_selected).then(|| {
                                        tool_btn(
                                            "f-rename",
                                            "重命名",
                                            &tokens,
                                            cx.listener(|this, _, _, cx| {
                                                if let Some(sel) = this.selected_path.clone() {
                                                    this.input_text = sel
                                                        .file_name()
                                                        .unwrap_or_default()
                                                        .to_string_lossy()
                                                        .to_string();
                                                    this.input_mode = ActiveInput::Rename(sel);
                                                    cx.notify();
                                                }
                                            }),
                                        )
                                    }))
                                    .children((!self.viewing_trash && has_selected).then(|| {
                                        tool_btn(
                                            "f-trash",
                                            "移至废纸篓",
                                            &tokens,
                                            cx.listener(|this, _, _, cx| this.trash_selected(cx)),
                                        )
                                    }))
                                    .children(undo_available.then(|| {
                                        tool_btn(
                                            "f-undo",
                                            undo_label,
                                            &tokens,
                                            cx.listener(|this, _, _, cx| this.perform_undo(cx)),
                                        )
                                    }))
                                    .child(tool_btn(
                                        "f-hidden",
                                        if show_hidden { "隐藏.*" } else { "显示.*" },
                                        &tokens,
                                        move |_, _, cx| {
                                            store_hidden.update(cx, |s, cx| s.toggle_hidden_files(cx));
                                        },
                                    )),
                            ),
                    )
                    // Inline prompt bar (Filter / New Folder / Rename)
                    .children((self.input_mode != ActiveInput::None).then(|| {
                        let prompt = match &self.input_mode {
                            ActiveInput::Filter => "实时筛选当前目录：",
                            ActiveInput::NewFolder => "新建文件夹名称（Enter 确认 / Esc 取消）：",
                            ActiveInput::Rename(_) => "输入新名称（Enter 确认 / Esc 取消）：",
                            ActiveInput::None => "",
                        };
                        div()
                            .px(px(14.0))
                            .py(px(7.0))
                            .bg(rgba(tokens.card_glass.tint_rgba))
                            .border_b_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .text_size(px(12.0))
                            .child(div().text_color(rgba(tokens.text_muted)).child(prompt))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(format!("{}▏", self.input_text)),
                            )
                    }))
                    // File / Trash listing
                    .child(if self.viewing_trash {
                        div()
                            .flex_1()
                            .p(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .overflow_hidden()
                            .children(self.trash_items.clone().into_iter().enumerate().map(|(i, item)| {
                                let orig = item.original_path.clone();
                                div()
                                    .id(("trash-row", i))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(10.0))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_size(px(12.5)).child(item.trash_name))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child(orig.display().to_string()),
                                            ),
                                    )
                                    .child(tool_btn(
                                        "trash-restore",
                                        "还原",
                                        &tokens,
                                        cx.listener(move |this, _, _, cx| {
                                            match files::restore_from_trash(&orig) {
                                                Ok(p) => {
                                                    this.status_line =
                                                        format!("已还原: {}", p.display())
                                                }
                                                Err(err) => this.status_line = err,
                                            }
                                            this.reload(cx);
                                            cx.notify();
                                        }),
                                    ))
                            }))
                    } else {
                        div()
                            .flex_1()
                            .p(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .overflow_hidden()
                            .children(visible_entries.into_iter().enumerate().map(|(i, entry)| {
                                let is_sel = self.selected_path.as_ref() == Some(&entry.path);
                                let path_click = entry.path.clone();
                                let is_dir = entry.is_dir;
                                let tag = if is_dir { "DIR" } else { "FILE" };
                                div()
                                    .id(("file-row", i))
                                    .px(px(10.0))
                                    .py(px(6.5))
                                    .rounded(px(9.0))
                                    .bg(rgba(if is_sel {
                                        tokens.accent_fill
                                    } else {
                                        0x00000000
                                    }))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                                        if ev.click_count() >= 2 {
                                            if is_dir {
                                                this.navigate_to(path_click.clone(), false, cx);
                                            } else if let Err(err) =
                                                files::open_with_default_app(&path_click)
                                            {
                                                this.status_line = err;
                                                cx.notify();
                                            }
                                        } else {
                                            this.selected_path = Some(path_click.clone());
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .px(px(5.0))
                                                    .py(px(1.5))
                                                    .rounded(px(5.0))
                                                    .bg(rgba(tokens.pill_inactive_bg))
                                                    .text_size(px(9.5))
                                                    .text_color(rgba(if is_sel {
                                                        tokens.accent_text
                                                    } else {
                                                        tokens.text_muted
                                                    }))
                                                    .child(tag),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(rgba(if is_sel {
                                                        tokens.accent_text
                                                    } else {
                                                        tokens.text_primary
                                                    }))
                                                    .child(entry.name.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(rgba(if is_sel {
                                                tokens.accent_text
                                            } else {
                                                tokens.text_muted
                                            }))
                                            .child(entry.size_label()),
                                    )
                            }))
                    })
                    // Status footer
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(6.0))
                            .border_t_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(rgba(tokens.text_muted))
                            .child(if self.status_line.is_empty() {
                                format!("共 {} 项 · 双击进入/打开 · F2 重命名 · Del 进废纸篓 · Ctrl+Z 撤销", self.entries.len())
                            } else {
                                self.status_line.clone()
                            }),
                    ),
                    ),
            )
            .children(window_resize_handles("files"))
    }
}

fn tool_btn<F>(
    id: &'static str,
    label: &'static str,
    tokens: &tandem_core::theme::ThemeTokens,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(8.0))
        .bg(rgba(tokens.pill_inactive_bg))
        .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .cursor_pointer()
        .text_size(px(11.5))
        .text_color(rgba(tokens.text_primary))
        .on_click(on_click)
        .child(label)
}
