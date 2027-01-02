//! Built-in TandemOS `文本编辑` GPUI application.
//!
//! Apple Human Interface Guidelines (macOS Sequoia) clean document & code editor:
//! - Calm window header displaying only the active document name (`未命名`, `shell.json`)
//! - `34px` top tab & action bar: left `边栏` toggle, minimal document tabs (`未命名 ×`) + `+`,
//!   right `打开…` and `保存`
//! - Slim `30px` inline input bar shown strictly on demand (`OpenPath`, `SaveAs`, `Find`)
//! - Collapsible `168px` quiet `文件` sidebar with plain filenames
//! - Clean editing canvas starting genuinely empty on line `1` with a thin vertical cursor bar,
//!   `44px` right-aligned line-number gutter, soft active-line highlight, and syntax tinting
//! - Ultra-quiet `22px` footer showing file path (or `未保存`) on the left and
//!   `第 1 行，第 1 列 · 0 字` on the right

use crate::apps::common::{
    KeyEditResult, apply_text_key, close_builtin_window, open_standard_window, single_canvas_shell,
};
use crate::state::ShellStore;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    ScrollHandle, SharedString, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use tandem_core::{
    apps::editor::{
        EditorDocument, FileLanguage, LineTone, SearchMatch, discover_quick_open_files,
        display_compact_path, expand_user_path, find_matches, line_tone, load_recent_from,
        open_file, recent_files_path, record_recent, save_file, save_recent_to,
    },
    catalog,
    clipboard::{read_wayland_clipboard, write_wayland_clipboard},
    files,
    theme::ThemeTokens,
};

const WINDOW_WIDTH: f32 = 1020.0;
const WINDOW_HEIGHT: f32 = 660.0;
const TAB_STRIP_HEIGHT: f32 = 34.0;
const EXPLORER_WIDTH: f32 = 168.0;
const INLINE_BAR_HEIGHT: f32 = 30.0;
const GUTTER_WIDTH: f32 = 44.0;
const STATUS_BAR_HEIGHT: f32 = 22.0;

const DIRECT_RENDER_MAX_LINES: usize = 600;
const WINDOWED_LINES_RADIUS: usize = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputBarMode {
    None,
    OpenPath,
    SaveAs,
    Find,
}

#[derive(Clone, Copy)]
struct WorkbenchPalette {
    paper_bg: u32,
    gutter_bg: u32,
    tab_well_bg: u32,
    tab_active_bg: u32,
    hover_bg: u32,
    sidebar_bg: u32,
    inline_bar_bg: u32,
    footer_bg: u32,
    hairline: u32,
    accent: u32,
    active_line_bg: u32,
    match_line_bg: u32,
    gutter_num_fg: u32,
    gutter_num_active_fg: u32,
    code_ink: u32,
    comment_fg: u32,
    heading_fg: u32,
    section_fg: u32,
    key_fg: u32,
    string_fg: u32,
    keyword_fg: u32,
    caret_fg: u32,
}

impl WorkbenchPalette {
    fn from_tokens(tokens: &ThemeTokens) -> Self {
        if tokens.dark {
            Self {
                paper_bg: 0x101521FF,
                gutter_bg: 0x0E131EFF,
                tab_well_bg: 0x0B0F18FF,
                tab_active_bg: 0x1A2234FF,
                hover_bg: 0xFFFFFF0D,
                sidebar_bg: 0x0C111BFF,
                inline_bar_bg: 0x131A2AFF,
                footer_bg: 0x0D121CFF,
                hairline: tokens.hairline,
                accent: 0x0A84FFFF,
                active_line_bg: 0x0A84FF16,
                match_line_bg: 0xF59E0B1A,
                gutter_num_fg: 0x526077FF,
                gutter_num_active_fg: 0xCBD5E1FF,
                code_ink: 0xE2E8F0FF,
                comment_fg: 0x64748BFF,
                heading_fg: 0x60A5FAFF,
                section_fg: 0x2DD4BFFF,
                key_fg: 0x7DD3FCFF,
                string_fg: 0x6EE7B7FF,
                keyword_fg: 0xC084FCFF,
                caret_fg: 0x0A84FFFF,
            }
        } else {
            Self {
                paper_bg: 0xFFFFFFFF,
                gutter_bg: 0xFAFBFDFF,
                tab_well_bg: 0xF2F5FAFF,
                tab_active_bg: 0xFFFFFFFF,
                hover_bg: 0x0F172A0B,
                sidebar_bg: 0xF5F7FBFF,
                inline_bar_bg: 0xF7F9FDFF,
                footer_bg: 0xF7F9FCFF,
                hairline: tokens.hairline,
                accent: 0x007AFFFF,
                active_line_bg: 0x007AFF0B,
                match_line_bg: 0xF59E0B14,
                gutter_num_fg: 0x94A3B8FF,
                gutter_num_active_fg: 0x334155FF,
                code_ink: 0x0F172AFF,
                comment_fg: 0x8492A6FF,
                heading_fg: 0x0066CCFF,
                section_fg: 0x0F766EFF,
                key_fg: 0x0369A1FF,
                string_fg: 0x047857FF,
                keyword_fg: 0x7C3AEDFF,
                caret_fg: 0x007AFFFF,
            }
        }
    }
}

pub struct EditorApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    editor_scroll: ScrollHandle,
    home_dir: PathBuf,
    next_doc_id: u64,
    untitled_counter: usize,
    docs: Vec<EditorDocument>,
    active_idx: usize,
    show_explorer: bool,
    recent_files: Vec<PathBuf>,
    quick_open_files: Vec<PathBuf>,
    input_mode: InputBarMode,
    path_input: String,
    find_query: String,
    find_matches: Vec<SearchMatch>,
    active_match_idx: usize,
    status_notice: String,
}

impl EditorApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let home_dir = files::home_dir();
        let first_doc = EditorDocument::new_untitled(1, 1);
        let app = Self {
            store,
            focus_handle,
            editor_scroll: ScrollHandle::new(),
            home_dir: home_dir.clone(),
            next_doc_id: 2,
            untitled_counter: 1,
            docs: vec![first_doc],
            active_idx: 0,
            show_explorer: true,
            recent_files: Vec::new(),
            quick_open_files: Vec::new(),
            input_mode: InputBarMode::None,
            path_input: String::new(),
            find_query: String::new(),
            find_matches: Vec::new(),
            active_match_idx: 0,
            status_notice: String::new(),
        };

        let recent_path = recent_files_path();
        cx.spawn(async move |this, cx| {
            let (recent, quick) = cx
                .background_executor()
                .spawn(async move {
                    let recent = load_recent_from(&recent_path);
                    let quick = discover_quick_open_files(&home_dir, 14);
                    (recent, quick)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.recent_files = recent;
                app.quick_open_files = quick;
                cx.notify();
            });
        })
        .detach();

        app
    }

    fn active_doc(&self) -> &EditorDocument {
        &self.docs[self.active_idx.min(self.docs.len().saturating_sub(1))]
    }

    fn active_doc_mut(&mut self) -> &mut EditorDocument {
        let idx = self.active_idx.min(self.docs.len().saturating_sub(1));
        self.active_idx = idx;
        &mut self.docs[idx]
    }

    fn create_new_doc(&mut self, cx: &mut Context<Self>) {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        self.untitled_counter += 1;
        let doc = EditorDocument::new_untitled(id, self.untitled_counter);
        self.docs.push(doc);
        self.active_idx = self.docs.len() - 1;
        self.input_mode = InputBarMode::None;
        self.status_notice.clear();
        self.refresh_find_matches();
        self.scroll_to_cursor();
        cx.notify();
    }

    fn switch_to_doc(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.docs.len() {
            self.active_idx = idx;
            self.status_notice.clear();
            self.refresh_find_matches();
            self.scroll_to_cursor();
            cx.notify();
        }
    }

    fn close_doc_by_id(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        let Some(pos) = self.docs.iter().position(|d| d.id == doc_id) else {
            return;
        };
        if self.docs.len() == 1 {
            let id = self.next_doc_id;
            self.next_doc_id += 1;
            self.untitled_counter = 1;
            self.docs[0] = EditorDocument::new_untitled(id, 1);
            self.active_idx = 0;
        } else {
            self.docs.remove(pos);
            if self.active_idx >= self.docs.len() {
                self.active_idx = self.docs.len() - 1;
            }
        }
        self.status_notice.clear();
        self.refresh_find_matches();
        self.scroll_to_cursor();
        cx.notify();
    }

    fn toggle_explorer(&mut self, cx: &mut Context<Self>) {
        self.show_explorer = !self.show_explorer;
        cx.notify();
    }

    fn open_path_bar(&mut self, cx: &mut Context<Self>) {
        let default_prefix = self
            .active_doc()
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(|p| format!("{}/", display_compact_path(p, &self.home_dir)))
            .unwrap_or_else(|| "~/".to_string());
        self.path_input = default_prefix;
        self.input_mode = InputBarMode::OpenPath;
        self.status_notice.clear();
        cx.notify();
    }

    fn open_save_as_bar(&mut self, cx: &mut Context<Self>) {
        let suggested = if let Some(path) = self.active_doc().path.as_deref() {
            display_compact_path(path, &self.home_dir)
        } else {
            format!("~/{}.txt", self.active_doc().title)
        };
        self.path_input = suggested;
        self.input_mode = InputBarMode::SaveAs;
        self.status_notice.clear();
        cx.notify();
    }

    fn open_find_bar(&mut self, cx: &mut Context<Self>) {
        self.input_mode = InputBarMode::Find;
        self.refresh_find_matches();
        cx.notify();
    }

    fn persist_recent(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        record_recent(&mut self.recent_files, path);
        let snapshot = self.recent_files.clone();
        let store_path = recent_files_path();
        cx.spawn(async move |_, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { save_recent_to(&store_path, &snapshot) })
                .await;
        })
        .detach();
    }

    fn open_file_async(&mut self, raw_path: PathBuf, cx: &mut Context<Self>) {
        if let Some(existing_idx) = self
            .docs
            .iter()
            .position(|d| d.path.as_ref() == Some(&raw_path))
        {
            self.active_idx = existing_idx;
            self.input_mode = InputBarMode::None;
            self.status_notice.clear();
            self.refresh_find_matches();
            self.scroll_to_cursor();
            cx.notify();
            return;
        }

        let target = raw_path.clone();
        self.input_mode = InputBarMode::None;
        self.status_notice.clear();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { open_file(&target) })
                .await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(content) => {
                        let replace_empty = app.docs.len() == 1
                            && app.docs[0].path.is_none()
                            && !app.docs[0].dirty
                            && app.docs[0].content.is_empty();
                        let id = app.next_doc_id;
                        app.next_doc_id += 1;
                        let new_doc = EditorDocument::from_file(id, raw_path.clone(), content);
                        if replace_empty {
                            app.docs[0] = new_doc;
                            app.active_idx = 0;
                        } else {
                            app.docs.push(new_doc);
                            app.active_idx = app.docs.len() - 1;
                        }
                        app.status_notice.clear();
                        app.persist_recent(raw_path, cx);
                        app.refresh_find_matches();
                        app.scroll_to_cursor();
                    }
                    Err(err) => {
                        app.status_notice = err;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_active_doc(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.active_doc().path.clone() {
            self.save_doc_to_path(path, cx);
        } else {
            self.open_save_as_bar(cx);
        }
    }

    fn save_doc_to_path(&mut self, target_path: PathBuf, cx: &mut Context<Self>) {
        let doc_id = self.active_doc().id;
        let payload = self.active_doc().content.clone();
        let write_path = target_path.clone();
        self.input_mode = InputBarMode::None;
        self.status_notice.clear();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { save_file(&write_path, &payload) })
                .await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(()) => {
                        if let Some(doc) = app.docs.iter_mut().find(|d| d.id == doc_id) {
                            doc.mark_saved(target_path.clone());
                        }
                        app.status_notice.clear();
                        app.persist_recent(target_path, cx);
                    }
                    Err(err) => {
                        app.status_notice = err;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit_path_bar(&mut self, cx: &mut Context<Self>) {
        let raw = self.path_input.trim().to_string();
        if raw.is_empty() {
            self.input_mode = InputBarMode::None;
            cx.notify();
            return;
        }
        let resolved = expand_user_path(&raw);
        match self.input_mode {
            InputBarMode::OpenPath => self.open_file_async(resolved, cx),
            InputBarMode::SaveAs => self.save_doc_to_path(resolved, cx),
            InputBarMode::Find | InputBarMode::None => {}
        }
    }

    fn perform_undo(&mut self, cx: &mut Context<Self>) {
        if self.active_doc_mut().undo() {
            self.status_notice.clear();
            self.refresh_find_matches();
            self.scroll_to_cursor();
            cx.notify();
        }
    }

    fn perform_redo(&mut self, cx: &mut Context<Self>) {
        if self.active_doc_mut().redo() {
            self.status_notice.clear();
            self.refresh_find_matches();
            self.scroll_to_cursor();
            cx.notify();
        }
    }

    fn refresh_find_matches(&mut self) {
        if self.find_query.is_empty() {
            self.find_matches.clear();
            self.active_match_idx = 0;
            return;
        }
        let content = self.active_doc().content.clone();
        self.find_matches = find_matches(&content, &self.find_query);
        if self.active_match_idx >= self.find_matches.len() {
            self.active_match_idx = 0;
        }
    }

    fn jump_to_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.find_matches.is_empty() {
            return;
        }
        let total = self.find_matches.len() as isize;
        let next = (self.active_match_idx as isize + delta).rem_euclid(total) as usize;
        self.active_match_idx = next;
        let m = self.find_matches[next].clone();
        self.active_doc_mut().set_cursor(m.line, m.col);
        self.scroll_to_cursor();
        cx.notify();
    }

    fn scroll_to_cursor(&self) {
        let doc = self.active_doc();
        let total_lines = doc.line_count();
        let (window_start, _) = visible_line_window(total_lines, doc.cursor_line);
        let top_banner = usize::from(window_start > 0);
        let child_index = doc.cursor_line.saturating_sub(window_start) + top_banner;
        self.editor_scroll.scroll_to_item(child_index);
    }

    fn copy_current_line(&mut self, cx: &mut Context<Self>) {
        let text = self.active_doc().current_line_text().to_string();
        if text.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { write_wayland_clipboard(&text) })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |app, cx| {
                    app.status_notice = err;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn paste_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let mode = self.input_mode;
        cx.spawn(async move |this, cx| {
            let clip = cx
                .background_executor()
                .spawn(async move { read_wayland_clipboard() })
                .await;
            let _ = this.update(cx, |app, cx| {
                let Some(text) = clip else {
                    return;
                };
                match mode {
                    InputBarMode::None => {
                        app.active_doc_mut().insert_text(&text);
                        app.status_notice.clear();
                        app.refresh_find_matches();
                        app.scroll_to_cursor();
                    }
                    InputBarMode::OpenPath | InputBarMode::SaveAs => {
                        let single = text.lines().next().unwrap_or("");
                        app.path_input.push_str(single);
                    }
                    InputBarMode::Find => {
                        let single = text.lines().next().unwrap_or("");
                        app.find_query.push_str(single);
                        app.refresh_find_matches();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let shift = ev.keystroke.modifiers.shift;
        let alt = ev.keystroke.modifiers.alt;

        if ctrl && !alt {
            if key.eq_ignore_ascii_case("n") {
                self.create_new_doc(cx);
                return;
            }
            if key.eq_ignore_ascii_case("o") {
                if self.input_mode == InputBarMode::OpenPath {
                    self.input_mode = InputBarMode::None;
                    cx.notify();
                } else {
                    self.open_path_bar(cx);
                }
                return;
            }
            if key.eq_ignore_ascii_case("b") {
                self.toggle_explorer(cx);
                return;
            }
            if key.eq_ignore_ascii_case("s") {
                if shift {
                    self.open_save_as_bar(cx);
                } else {
                    self.save_active_doc(cx);
                }
                return;
            }
            if key.eq_ignore_ascii_case("f") {
                if self.input_mode == InputBarMode::Find {
                    self.input_mode = InputBarMode::None;
                    cx.notify();
                } else {
                    self.open_find_bar(cx);
                }
                return;
            }
            if key.eq_ignore_ascii_case("w") {
                let id = self.active_doc().id;
                self.close_doc_by_id(id, cx);
                return;
            }
            if key.eq_ignore_ascii_case("v") {
                self.paste_from_clipboard(cx);
                return;
            }
            if key.eq_ignore_ascii_case("c") && self.input_mode == InputBarMode::None {
                self.copy_current_line(cx);
                return;
            }
            if self.input_mode == InputBarMode::None {
                if key.eq_ignore_ascii_case("z") {
                    if shift {
                        self.perform_redo(cx);
                    } else {
                        self.perform_undo(cx);
                    }
                    return;
                }
                if key.eq_ignore_ascii_case("y") {
                    self.perform_redo(cx);
                    return;
                }
            }
        }

        match self.input_mode {
            InputBarMode::OpenPath | InputBarMode::SaveAs => {
                match apply_text_key(&mut self.path_input, ev) {
                    KeyEditResult::Escape => {
                        self.input_mode = InputBarMode::None;
                        cx.notify();
                    }
                    KeyEditResult::Submit => self.submit_path_bar(cx),
                    KeyEditResult::Changed => cx.notify(),
                    KeyEditResult::Ignored => {}
                }
                return;
            }
            InputBarMode::Find => {
                match apply_text_key(&mut self.find_query, ev) {
                    KeyEditResult::Escape => {
                        self.input_mode = InputBarMode::None;
                        cx.notify();
                    }
                    KeyEditResult::Submit => {
                        self.jump_to_match(if shift { -1 } else { 1 }, cx);
                    }
                    KeyEditResult::Changed => {
                        self.active_match_idx = 0;
                        self.refresh_find_matches();
                        if !self.find_matches.is_empty() {
                            let first = self.find_matches[0].clone();
                            self.active_doc_mut().set_cursor(first.line, first.col);
                            self.scroll_to_cursor();
                        }
                        cx.notify();
                    }
                    KeyEditResult::Ignored => {}
                }
                return;
            }
            InputBarMode::None => {}
        }

        match key {
            "enter" => {
                self.active_doc_mut().insert_newline();
                self.status_notice.clear();
                self.refresh_find_matches();
                self.scroll_to_cursor();
                cx.notify();
            }
            "tab" => {
                self.active_doc_mut().insert_text("    ");
                self.status_notice.clear();
                self.refresh_find_matches();
                cx.notify();
            }
            "backspace" => {
                if self.active_doc_mut().backspace() {
                    self.status_notice.clear();
                    self.refresh_find_matches();
                    self.scroll_to_cursor();
                    cx.notify();
                }
            }
            "delete" => {
                if self.active_doc_mut().delete_forward() {
                    self.status_notice.clear();
                    self.refresh_find_matches();
                    cx.notify();
                }
            }
            "up" => {
                self.active_doc_mut().move_up();
                self.scroll_to_cursor();
                cx.notify();
            }
            "down" => {
                self.active_doc_mut().move_down();
                self.scroll_to_cursor();
                cx.notify();
            }
            "left" => {
                self.active_doc_mut().move_left();
                cx.notify();
            }
            "right" => {
                self.active_doc_mut().move_right();
                cx.notify();
            }
            "home" => {
                self.active_doc_mut().move_line_start();
                cx.notify();
            }
            "end" => {
                self.active_doc_mut().move_line_end();
                cx.notify();
            }
            "pageup" => {
                self.active_doc_mut().move_page_up(16);
                self.scroll_to_cursor();
                cx.notify();
            }
            "pagedown" => {
                self.active_doc_mut().move_page_down(16);
                self.scroll_to_cursor();
                cx.notify();
            }
            "space" if !ctrl && !alt && !ev.keystroke.modifiers.platform => {
                let text = ev.keystroke.key_char.as_deref().unwrap_or(" ");
                self.active_doc_mut().insert_text(text);
                self.status_notice.clear();
                self.refresh_find_matches();
                cx.notify();
            }
            _ => {
                if !ctrl
                    && !alt
                    && !ev.keystroke.modifiers.platform
                    && let Some(ch) = ev.keystroke.key_char.as_deref()
                    && !ch.chars().all(|c| c.is_control())
                {
                    self.active_doc_mut().insert_text(ch);
                    self.status_notice.clear();
                    self.refresh_find_matches();
                    cx.notify();
                }
            }
        }
    }

    fn render_tab_strip(
        &self,
        pal: &WorkbenchPalette,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open_active = self.input_mode == InputBarMode::OpenPath;
        let sidebar_open = self.show_explorer;
        let dirty_active = self.active_doc().dirty;
        let hover_bg = pal.hover_bg;

        let tabs = self.docs.iter().enumerate().map(|(idx, doc)| {
            let active = idx == self.active_idx;
            let doc_id = doc.id;
            let dirty = doc.dirty;
            let title = doc.title.clone();
            let bg = if active {
                pal.tab_active_bg
            } else {
                0x00000000
            };
            let fg = if active {
                tokens.text_primary
            } else {
                tokens.text_muted
            };
            let dot_fg = pal.accent;

            div()
                .id(("ed-tab-slot", doc_id as usize))
                .h(px(25.0))
                .max_w(px(164.0))
                .min_w(px(74.0))
                .px(px(7.0))
                .rounded(px(6.5))
                .bg(rgba(bg))
                .when(active, |el| el.border_1().border_color(rgba(pal.hairline)))
                .when(!active, |el| el.hover(move |s| s.bg(rgba(hover_bg))))
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .id(("ed-tab-select", doc_id as usize))
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.switch_to_doc(idx, cx);
                            window.focus(&this.focus_handle, cx);
                        }))
                        .children(dirty.then(|| {
                            div()
                                .id(("ed-tab-dot", doc_id as usize))
                                .flex_shrink_0()
                                .text_size(px(8.0))
                                .text_color(rgba(dot_fg))
                                .child("●")
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.0))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgba(fg))
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .id(("ed-tab-close", doc_id as usize))
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(4.0))
                        .flex_shrink_0()
                        .hover(move |s| s.bg(rgba(hover_bg)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(rgba(tokens.text_muted))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_doc_by_id(doc_id, cx);
                            window.focus(&this.focus_handle, cx);
                        }))
                        .child("×"),
                )
        });

        div()
            .w_full()
            .h(px(TAB_STRIP_HEIGHT))
            .flex_shrink_0()
            .px(px(8.0))
            .bg(rgba(pal.tab_well_bg))
            .border_b_1()
            .border_color(rgba(pal.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(toolbar_btn(
                        "ed-act-sidebar",
                        "边栏",
                        sidebar_open,
                        pal,
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.toggle_explorer(cx);
                            window.focus(&this.focus_handle, cx);
                        }),
                    ))
                    .child(
                        div()
                            .w(px(1.0))
                            .h(px(15.0))
                            .flex_shrink_0()
                            .bg(rgba(pal.hairline)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .children(tabs)
                            .child(
                                div()
                                    .id("ed-tab-new")
                                    .w(px(24.0))
                                    .h(px(24.0))
                                    .rounded(px(6.0))
                                    .flex_shrink_0()
                                    .hover(move |s| s.bg(rgba(hover_bg)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(14.0))
                                    .text_color(rgba(tokens.text_secondary))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.create_new_doc(cx);
                                        window.focus(&this.focus_handle, cx);
                                    }))
                                    .child("+"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(toolbar_btn(
                        "ed-act-open",
                        "打开…",
                        open_active,
                        pal,
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            if this.input_mode == InputBarMode::OpenPath {
                                this.input_mode = InputBarMode::None;
                                cx.notify();
                            } else {
                                this.open_path_bar(cx);
                            }
                            window.focus(&this.focus_handle, cx);
                        }),
                    ))
                    .child(toolbar_btn(
                        "ed-act-save",
                        "保存",
                        dirty_active,
                        pal,
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.save_active_doc(cx);
                            window.focus(&this.focus_handle, cx);
                        }),
                    )),
            )
            .into_any_element()
    }

    fn render_file_sidebar(
        &self,
        pal: &WorkbenchPalette,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active_path = self.active_doc().path.as_deref();

        let mut seen = HashSet::new();
        let mut combined_files: Vec<PathBuf> = Vec::new();
        for path in self
            .recent_files
            .iter()
            .filter(|p| p.is_file())
            .chain(self.quick_open_files.iter())
        {
            if seen.insert(path.clone()) {
                combined_files.push(path.clone());
            }
        }

        let is_empty = combined_files.is_empty();
        let rows = combined_files.into_iter().enumerate().map(|(idx, path)| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("文件")
                .to_string();
            let is_current = active_path == Some(path.as_path());
            let is_dirty = self
                .docs
                .iter()
                .any(|d| d.path.as_ref() == Some(&path) && d.dirty);
            let target = path.clone();

            sidebar_file_row(
                ("ed-file-row", idx),
                name,
                is_current,
                is_dirty,
                pal,
                tokens,
                cx.listener(move |this, _, window, cx| {
                    this.open_file_async(target.clone(), cx);
                    window.focus(&this.focus_handle, cx);
                }),
            )
        });

        div()
            .id(("ed-explorer-pane", 0_usize))
            .w(px(EXPLORER_WIDTH))
            .h_full()
            .flex_shrink_0()
            .bg(rgba(pal.sidebar_bg))
            .border_r_1()
            .border_color(rgba(pal.hairline))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(14.0))
                    .pt(px(10.0))
                    .pb(px(5.0))
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_muted))
                    .child("文件"),
            )
            .child(
                div()
                    .id("ed-explorer-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.0))
                    .pb(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(1.5))
                    .children(is_empty.then(|| {
                        div()
                            .id(("ed-files-empty", 0_usize))
                            .px(px(6.0))
                            .py(px(4.0))
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("无文件")
                    }))
                    .children(rows),
            )
            .into_any_element()
    }

    fn render_inline_bar(
        &self,
        pal: &WorkbenchPalette,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match self.input_mode {
            InputBarMode::None => None,
            InputBarMode::OpenPath | InputBarMode::SaveAs => {
                let is_open = self.input_mode == InputBarMode::OpenPath;
                let label = if is_open { "打开" } else { "存储为" };
                let submit = if is_open { "打开" } else { "保存" };

                Some(
                    div()
                        .w_full()
                        .h(px(INLINE_BAR_HEIGHT))
                        .flex_shrink_0()
                        .px(px(12.0))
                        .bg(rgba(pal.inline_bar_bg))
                        .border_b_1()
                        .border_color(rgba(pal.hairline))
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
                                        .flex_shrink_0()
                                        .text_size(px(11.5))
                                        .text_color(rgba(tokens.text_secondary))
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(22.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(rgba(pal.paper_bg))
                                        .border_1()
                                        .border_color(rgba(pal.hairline))
                                        .overflow_hidden()
                                        .font_family("monospace")
                                        .text_size(px(12.0))
                                        .text_color(rgba(pal.code_ink))
                                        .flex()
                                        .items_center()
                                        .child(
                                            div()
                                                .whitespace_nowrap()
                                                .child(self.path_input.clone()),
                                        )
                                        .child(render_caret_glyph(("ed-bar-caret", 0_usize), pal)),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(toolbar_btn(
                                    "ed-path-ok",
                                    submit,
                                    true,
                                    pal,
                                    tokens,
                                    cx.listener(|this, _, window, cx| {
                                        this.submit_path_bar(cx);
                                        window.focus(&this.focus_handle, cx);
                                    }),
                                ))
                                .child(inline_btn(
                                    "ed-path-esc",
                                    "取消",
                                    true,
                                    pal,
                                    tokens,
                                    cx.listener(|this, _, window, cx| {
                                        this.input_mode = InputBarMode::None;
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    }),
                                )),
                        )
                        .into_any_element(),
                )
            }
            InputBarMode::Find => {
                let query_empty = self.find_query.is_empty();
                let count_label = if query_empty {
                    String::new()
                } else if self.find_matches.is_empty() {
                    "无结果".to_string()
                } else {
                    format!("{}/{}", self.active_match_idx + 1, self.find_matches.len())
                };
                let has_matches = !self.find_matches.is_empty();

                Some(
                    div()
                        .w_full()
                        .h(px(INLINE_BAR_HEIGHT))
                        .flex_shrink_0()
                        .px(px(12.0))
                        .bg(rgba(pal.inline_bar_bg))
                        .border_b_1()
                        .border_color(rgba(pal.hairline))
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
                                        .flex_1()
                                        .max_w(px(280.0))
                                        .min_w_0()
                                        .h(px(22.0))
                                        .px(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(rgba(pal.paper_bg))
                                        .border_1()
                                        .border_color(rgba(pal.hairline))
                                        .overflow_hidden()
                                        .text_size(px(12.0))
                                        .text_color(rgba(pal.code_ink))
                                        .flex()
                                        .items_center()
                                        .children((!query_empty).then(|| {
                                            div()
                                                .id(("ed-find-text", 0_usize))
                                                .whitespace_nowrap()
                                                .child(self.find_query.clone())
                                        }))
                                        .child(render_caret_glyph(("ed-bar-caret", 1_usize), pal))
                                        .children(query_empty.then(|| {
                                            div()
                                                .id(("ed-find-ph", 0_usize))
                                                .pl(px(2.0))
                                                .whitespace_nowrap()
                                                .text_color(rgba(tokens.text_muted))
                                                .child("搜索")
                                        })),
                                )
                                .children((!count_label.is_empty()).then(|| {
                                    div()
                                        .id(("ed-find-count", 0_usize))
                                        .flex_shrink_0()
                                        .text_size(px(11.5))
                                        .text_color(rgba(tokens.text_muted))
                                        .child(count_label)
                                })),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .child(inline_btn(
                                    "ed-find-prev",
                                    "‹",
                                    has_matches,
                                    pal,
                                    tokens,
                                    cx.listener(|this, _, window, cx| {
                                        this.jump_to_match(-1, cx);
                                        window.focus(&this.focus_handle, cx);
                                    }),
                                ))
                                .child(inline_btn(
                                    "ed-find-next",
                                    "›",
                                    has_matches,
                                    pal,
                                    tokens,
                                    cx.listener(|this, _, window, cx| {
                                        this.jump_to_match(1, cx);
                                        window.focus(&this.focus_handle, cx);
                                    }),
                                ))
                                .child(inline_btn(
                                    "ed-find-done",
                                    "完成",
                                    true,
                                    pal,
                                    tokens,
                                    cx.listener(|this, _, window, cx| {
                                        this.input_mode = InputBarMode::None;
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    }),
                                )),
                        )
                        .into_any_element(),
                )
            }
        }
    }

    fn render_code_surface(
        &self,
        pal: &WorkbenchPalette,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let doc = self.active_doc();
        let lang = doc.language();
        let lines = doc.lines();
        let total_lines = lines.len();
        let cursor_line = doc.cursor_line;
        let cursor_col = doc.cursor_col;
        let show_editor_caret = self.input_mode == InputBarMode::None;

        let (window_start, window_end) = visible_line_window(total_lines, cursor_line);
        let active_match = self.find_matches.get(self.active_match_idx).cloned();
        let hover_line_bg = pal.hover_bg;

        let mut rows: Vec<AnyElement> = Vec::with_capacity(window_end - window_start + 2);

        if window_start > 0 {
            rows.push(
                div()
                    .id(("ed-win-banner", 0_usize))
                    .pl(px(GUTTER_WIDTH + 16.0))
                    .pr(px(18.0))
                    .py(px(3.0))
                    .text_size(px(11.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(format!("上方已省略 {window_start} 行"))
                    .into_any_element(),
            );
        }

        for (offset, line_text) in lines[window_start..window_end].iter().enumerate() {
            let line_idx = window_start + offset;
            let is_active = line_idx == cursor_line;
            let line_matches: Vec<(usize, usize, bool)> = if self.find_query.is_empty() {
                Vec::new()
            } else {
                self.find_matches
                    .iter()
                    .filter(|m| m.line == line_idx)
                    .map(|m| {
                        let is_cur = active_match
                            .as_ref()
                            .is_some_and(|am| am.line == m.line && am.col == m.col);
                        (m.col, m.col + m.len, is_cur)
                    })
                    .collect()
            };
            let has_match = !line_matches.is_empty();
            let row_bg = if is_active {
                pal.active_line_bg
            } else if has_match {
                pal.match_line_bg
            } else {
                0x00000000
            };

            let gutter_num_fg = if is_active {
                pal.gutter_num_active_fg
            } else {
                pal.gutter_num_fg
            };

            let tone = line_tone(lang, line_text);
            let weight = match tone {
                LineTone::Heading => FontWeight::BOLD,
                LineTone::Section => FontWeight::SEMIBOLD,
                LineTone::Normal | LineTone::Comment => FontWeight::NORMAL,
            };

            let content_el = render_line_content(
                line_idx,
                lang,
                tone,
                line_text,
                is_active && show_editor_caret,
                cursor_col,
                &line_matches,
                pal,
                tokens,
            );

            rows.push(
                div()
                    .id(("editor-line", line_idx))
                    .w_full()
                    .min_h(px(22.0))
                    .pr(px(18.0))
                    .bg(rgba(row_bg))
                    .hover(move |s| s.bg(rgba(hover_line_bg)))
                    .cursor_pointer()
                    .font_weight(weight)
                    .flex()
                    .items_center()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.input_mode = InputBarMode::None;
                        this.active_doc_mut().select_line(line_idx);
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(GUTTER_WIDTH))
                            .min_h(px(22.0))
                            .flex_shrink_0()
                            .pr(px(10.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_size(px(11.5))
                            .font_weight(if is_active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(rgba(gutter_num_fg))
                            .child(format!("{}", line_idx + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl(px(16.0))
                            .py(px(1.5))
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .child(content_el),
                    )
                    .into_any_element(),
            );
        }

        if window_end < total_lines {
            let remaining = total_lines - window_end;
            rows.push(
                div()
                    .id(("ed-win-banner", 1_usize))
                    .pl(px(GUTTER_WIDTH + 16.0))
                    .pr(px(18.0))
                    .py(px(3.0))
                    .text_size(px(11.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(format!("下方已省略 {remaining} 行"))
                    .into_any_element(),
            );
        }

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(rgba(pal.paper_bg))
            .flex()
            .flex_col()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(GUTTER_WIDTH))
                    .bg(rgba(pal.gutter_bg))
                    .border_r_1()
                    .border_color(rgba(pal.hairline)),
            )
            .child(
                div()
                    .id("editor-canvas-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.editor_scroll)
                    .font_family("monospace")
                    .py(px(8.0))
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .into_any_element()
    }

    fn render_footer(&self, pal: &WorkbenchPalette, tokens: &ThemeTokens) -> AnyElement {
        let doc = self.active_doc();
        let stats = doc.stats();

        let base_left = match doc.path.as_deref() {
            Some(path) if doc.dirty => {
                format!("{} · 未保存", display_compact_path(path, &self.home_dir))
            }
            Some(path) => display_compact_path(path, &self.home_dir),
            None => "未保存".to_string(),
        };
        let left_label = if self.status_notice.is_empty() {
            base_left
        } else {
            format!("{base_left} · {}", self.status_notice)
        };

        let right_label = format!(
            "第 {} 行，第 {} 列 · {} 字",
            doc.cursor_line + 1,
            doc.cursor_col + 1,
            stats.chars
        );

        div()
            .w_full()
            .h(px(STATUS_BAR_HEIGHT))
            .flex_shrink_0()
            .px(px(14.0))
            .bg(rgba(pal.footer_bg))
            .border_t_1()
            .border_color(rgba(pal.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .text_size(px(11.0))
            .text_color(rgba(tokens.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(left_label))
            .child(div().flex_shrink_0().child(right_label))
            .into_any_element()
    }
}

impl Focusable for EditorApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_editor_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<EditorApp>>> {
    open_standard_window(
        "文本编辑",
        "tandem-editor",
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
        move |window, cx| EditorApp::new(store, window, cx),
        cx,
    )
}

impl Render for EditorApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();
        let pal = WorkbenchPalette::from_tokens(&tokens);

        let header_title = self.active_doc().title.clone();

        let tab_strip = self.render_tab_strip(&pal, &tokens, cx);
        let sidebar = self
            .show_explorer
            .then(|| self.render_file_sidebar(&pal, &tokens, cx));
        let inline_bar = self.render_inline_bar(&pal, &tokens, cx);
        let code_surface = self.render_code_surface(&pal, &tokens, cx);
        let footer = self.render_footer(&pal, &tokens);

        let workbench_body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(tab_strip)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .children(sidebar)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .children(inline_bar)
                            .child(code_surface),
                    ),
            )
            .child(footer)
            .into_any_element();

        single_canvas_shell(
            window,
            "editor",
            header_title,
            controls,
            &tokens,
            Some(pal.paper_bg),
            workbench_body,
            move |_, window, cx| close_builtin_window(&store_close, catalog::EDITOR_ID, window, cx),
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn visible_line_window(total_lines: usize, cursor_line: usize) -> (usize, usize) {
    if total_lines <= DIRECT_RENDER_MAX_LINES {
        return (0, total_lines);
    }
    let start = cursor_line.saturating_sub(WINDOWED_LINES_RADIUS);
    let end = (start + WINDOWED_LINES_RADIUS * 2).min(total_lines);
    let adjusted_start = end.saturating_sub(WINDOWED_LINES_RADIUS * 2);
    (adjusted_start, end)
}

fn tone_base_color(tone: LineTone, pal: &WorkbenchPalette) -> u32 {
    match tone {
        LineTone::Normal => pal.code_ink,
        LineTone::Comment => pal.comment_fg,
        LineTone::Heading => pal.heading_fg,
        LineTone::Section => pal.section_fg,
    }
}

fn is_code_keyword(word: &str) -> bool {
    matches!(
        word,
        "fn" | "pub"
            | "let"
            | "mut"
            | "use"
            | "mod"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "const"
            | "static"
            | "async"
            | "await"
            | "match"
            | "if"
            | "else"
            | "for"
            | "while"
            | "loop"
            | "return"
            | "type"
            | "where"
            | "crate"
            | "super"
            | "def"
            | "class"
            | "import"
            | "from"
            | "as"
            | "elif"
            | "try"
            | "except"
            | "with"
            | "yield"
            | "lambda"
            | "function"
            | "export"
            | "default"
            | "interface"
            | "extends"
            | "implements"
            | "new"
            | "local"
            | "source"
            | "alias"
    )
}

fn compute_syntax_spans(
    lang: FileLanguage,
    tone: LineTone,
    line: &str,
    total_chars: usize,
    pal: &WorkbenchPalette,
) -> Vec<(usize, usize, u32)> {
    if total_chars == 0 {
        return Vec::new();
    }
    if tone != LineTone::Normal {
        return vec![(0, total_chars, tone_base_color(tone, pal))];
    }

    let chars: Vec<char> = line.chars().collect();
    let ws_len = chars.iter().take_while(|c| c.is_whitespace()).count();
    if ws_len >= total_chars {
        return vec![(0, total_chars, pal.code_ink)];
    }

    if matches!(
        lang,
        FileLanguage::Toml
            | FileLanguage::Config
            | FileLanguage::Json
            | FileLanguage::Shell
            | FileLanguage::Markdown
    ) {
        let scan_end = total_chars.min(ws_len + 48);
        let mut sep_pos = None;
        for (idx, &ch) in chars.iter().enumerate().take(scan_end).skip(ws_len + 1) {
            if ch == '='
                && !matches!(
                    chars[idx - 1],
                    '!' | '<' | '>' | '=' | '+' | '-' | '*' | '/'
                )
                && !matches!(chars.get(idx + 1), Some('=' | '>'))
            {
                let valid_key = chars[ws_len..idx].iter().all(|&c| {
                    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '"' | '\'' | ' ')
                });
                if valid_key {
                    sep_pos = Some(idx);
                }
                break;
            }
            if ch == ':'
                && matches!(
                    lang,
                    FileLanguage::Json | FileLanguage::Config | FileLanguage::Markdown
                )
                && !matches!(chars.get(idx + 1), Some(':' | '/'))
            {
                let valid_key = chars[ws_len..idx].iter().all(|&c| {
                    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '"' | '\'' | ' ')
                });
                if valid_key {
                    sep_pos = Some(idx);
                }
                break;
            }
        }

        if let Some(sep) = sep_pos {
            let val_trimmed_first = chars[(sep + 1)..]
                .iter()
                .copied()
                .find(|c| !c.is_whitespace());
            let val_fg = if matches!(val_trimmed_first, Some('"' | '\'')) {
                pal.string_fg
            } else {
                pal.code_ink
            };
            let mut out = vec![(0, sep, pal.key_fg), (sep, sep + 1, pal.comment_fg)];
            if sep + 1 < total_chars {
                out.push((sep + 1, total_chars, val_fg));
            }
            return out;
        }
    }

    let word_len = chars[ws_len..]
        .iter()
        .take_while(|c| c.is_ascii_alphabetic() || **c == '_')
        .count();
    if word_len > 0 {
        let word_end = ws_len + word_len;
        let boundary_ok = word_end == total_chars || !chars[word_end].is_alphanumeric();
        if boundary_ok {
            let word = char_slice(line, ws_len, word_end);
            if is_code_keyword(word) {
                let mut out = vec![(0, word_end, pal.keyword_fg)];
                if word_end < total_chars {
                    out.push((word_end, total_chars, pal.code_ink));
                }
                return out;
            }
        }
    }

    vec![(0, total_chars, pal.code_ink)]
}

fn char_slice(s: &str, start_char: usize, end_char: usize) -> &str {
    if start_char >= end_char {
        return "";
    }
    let start_byte = s
        .char_indices()
        .nth(start_char)
        .map_or(s.len(), |(idx, _)| idx);
    let end_byte = s
        .char_indices()
        .nth(end_char)
        .map_or(s.len(), |(idx, _)| idx);
    &s[start_byte..end_byte]
}

fn render_caret_glyph(id: (&'static str, usize), pal: &WorkbenchPalette) -> AnyElement {
    div()
        .id(id)
        .w(px(1.5))
        .h(px(15.5))
        .flex_shrink_0()
        .rounded(px(1.0))
        .bg(rgba(pal.caret_fg))
        .into_any_element()
}

struct CaretDrawState {
    show: bool,
    col: usize,
    emitted: bool,
}

#[allow(clippy::too_many_arguments)]
fn render_line_content(
    line_idx: usize,
    lang: FileLanguage,
    tone: LineTone,
    line: &str,
    show_caret: bool,
    cursor_col: usize,
    line_matches: &[(usize, usize, bool)],
    pal: &WorkbenchPalette,
    tokens: &ThemeTokens,
) -> AnyElement {
    let total_chars = line.chars().count();
    let clamped_col = cursor_col.min(total_chars);

    let mut caret = CaretDrawState {
        show: show_caret,
        col: clamped_col,
        emitted: false,
    };
    let mut segments: Vec<AnyElement> = Vec::new();
    let mut seg_counter: usize = 0;

    if line_matches.is_empty() {
        let syntax_spans = compute_syntax_spans(lang, tone, line, total_chars, pal);
        for (s_start, s_end, fg) in syntax_spans {
            append_text_segment(
                &mut segments,
                line_idx,
                &mut seg_counter,
                line,
                s_start,
                s_end,
                &mut caret,
                None,
                fg,
                pal,
            );
        }
    } else {
        let base_fg = tone_base_color(tone, pal);
        let match_bg = if tokens.dark { 0xF59E0B55 } else { 0xF59E0B44 };
        let active_match_bg = if tokens.dark { 0xF59E0B99 } else { 0xF59E0B88 };
        let match_fg = if tokens.dark { 0xFFFBEBFF } else { 0x78350FFF };

        let mut pos = 0;
        for &(m_start, m_end, is_current) in line_matches {
            let start = m_start.min(total_chars);
            let end = m_end.min(total_chars);
            if start > pos {
                append_text_segment(
                    &mut segments,
                    line_idx,
                    &mut seg_counter,
                    line,
                    pos,
                    start,
                    &mut caret,
                    None,
                    base_fg,
                    pal,
                );
            }
            if end > start {
                append_text_segment(
                    &mut segments,
                    line_idx,
                    &mut seg_counter,
                    line,
                    start,
                    end,
                    &mut caret,
                    Some(if is_current {
                        active_match_bg
                    } else {
                        match_bg
                    }),
                    match_fg,
                    pal,
                );
            }
            pos = end.max(pos);
        }
        if pos < total_chars {
            append_text_segment(
                &mut segments,
                line_idx,
                &mut seg_counter,
                line,
                pos,
                total_chars,
                &mut caret,
                None,
                base_fg,
                pal,
            );
        }
    }

    if caret.show && !caret.emitted {
        segments.push(render_caret_glyph(("ed-caret", line_idx), pal));
    }

    div()
        .flex()
        .items_center()
        .text_size(px(13.0))
        .children(segments)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn append_text_segment(
    out: &mut Vec<AnyElement>,
    line_idx: usize,
    seg_counter: &mut usize,
    line: &str,
    start: usize,
    end: usize,
    caret: &mut CaretDrawState,
    bg_rgba: Option<u32>,
    fg_rgba: u32,
    pal: &WorkbenchPalette,
) {
    let mut make_span = |text: String| {
        let uid = line_idx.saturating_mul(64).saturating_add(*seg_counter);
        *seg_counter += 1;
        let mut el = div()
            .id(("ed-span", uid))
            .whitespace_nowrap()
            .text_color(rgba(fg_rgba))
            .child(text);
        if let Some(bg) = bg_rgba {
            el = el.rounded(px(3.0)).bg(rgba(bg));
        }
        el.into_any_element()
    };

    if caret.show && !caret.emitted && caret.col >= start && caret.col <= end {
        let left = char_slice(line, start, caret.col);
        let right = char_slice(line, caret.col, end);
        if !left.is_empty() {
            out.push(make_span(left.to_string()));
        }
        out.push(render_caret_glyph(("ed-caret", line_idx), pal));
        caret.emitted = true;
        if !right.is_empty() {
            out.push(make_span(right.to_string()));
        }
    } else {
        let slice = char_slice(line, start, end);
        if !slice.is_empty() {
            out.push(make_span(slice.to_string()));
        }
    }
}

fn toolbar_btn<F>(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    pal: &WorkbenchPalette,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active {
        pal.tab_active_bg
    } else {
        0x00000000
    };
    let fg = if active {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let hover = pal.hover_bg;

    div()
        .id(id)
        .h(px(24.0))
        .px(px(9.5))
        .rounded(px(6.0))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(pal.hairline))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

fn inline_btn<F>(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    pal: &WorkbenchPalette,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let fg = if enabled {
        tokens.text_secondary
    } else {
        tokens.text_muted
    };
    let hover = pal.hover_bg;

    div()
        .id(id)
        .h(px(22.0))
        .px(px(7.5))
        .rounded(px(5.0))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn sidebar_file_row<F>(
    id: (&'static str, usize),
    name: String,
    is_current: bool,
    is_dirty: bool,
    pal: &WorkbenchPalette,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if is_current {
        tokens.accent_fill
    } else {
        0x00000000
    };
    let fg = if is_current {
        tokens.accent_text
    } else {
        tokens.text_secondary
    };
    let hover = pal.hover_bg;
    let dot_fg = pal.accent;

    div()
        .id(id)
        .w_full()
        .h(px(26.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .bg(rgba(bg))
        .when(!is_current, |el| el.hover(move |s| s.bg(rgba(hover))))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .on_click(on_click)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .font_weight(if is_current {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgba(fg))
                .child(name),
        )
        .children(is_dirty.then(|| {
            div()
                .flex_shrink_0()
                .text_size(px(8.0))
                .text_color(rgba(dot_fg))
                .child("●")
        }))
        .into_any_element()
}
