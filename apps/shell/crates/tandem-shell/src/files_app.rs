//! Built-in TandemOS `Files` application — reference implementation of
//! `docs/DESIGN-GUIDELINES.md` (TandemOS V4 Refined Liquid Optics × macOS Finder HIG).
//!
//! Spatial & Interaction Design:
//! - Independent full-width frosted top header showing pure active folder name
//! - Frosted left sidebar grouped into `个人收藏` and `位置` with geometric place glyphs
//! - Uncluttered Finder toolbar: connected `[ ‹ | › ]` history capsule, `列表 | 图标`
//!   segmented view switcher, contextual minimal actions, and calm `"搜索"` input
//! - Clickable sortable 4-column List View (`名称 | 修改日期 | 大小 | 种类`) with
//!   graphical sky-blue folder & porcelain document icons (zero `[DIR]`/`[FILE]` tags)
//! - Switchable 5-column Icon Grid View with dimensional folder & document sheets
//! - Interactive bottom Finder Path Bar (`主目录 › workspace › …`) + quiet item count.

use crate::{
    apps::common::{
        KeyEditResult, action_button, app_shell_layout, apply_text_key, seg_tab, segmented_bar,
    },
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, SharedString, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowOptions, div, prelude::*, px, rgb, rgba, size,
};
use std::path::PathBuf;
use tandem_core::{
    files::{
        self, FileCategory, FileEntry, FileSortField, FileUndoHistory, FileUndoStep, PlaceItem,
        PlaceSection, TrashItem,
    },
    theme::ThemeTokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    List,
    Icons,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActiveInput {
    None,
    Search,
    NewFolder,
    Rename(PathBuf),
}

pub struct FilesApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    places: Vec<PlaceItem>,
    current_dir: PathBuf,
    viewing_trash: bool,
    back_stack: Vec<(PathBuf, bool)>,
    forward_stack: Vec<(PathBuf, bool)>,
    entries: Vec<FileEntry>,
    trash_items: Vec<TrashItem>,
    trash_count: usize,
    selected_path: Option<PathBuf>,
    view_mode: ViewMode,
    sort_field: FileSortField,
    sort_ascending: bool,
    undo: FileUndoHistory,
    input_mode: ActiveInput,
    search_query: String,
    modal_input: String,
    transient_notice: Option<String>,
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
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            entries: Vec::new(),
            trash_items: Vec::new(),
            trash_count: 0,
            selected_path: None,
            view_mode: ViewMode::List,
            sort_field: FileSortField::Name,
            sort_ascending: true,
            undo: FileUndoHistory::default(),
            input_mode: ActiveInput::None,
            search_query: String::new(),
            modal_input: String::new(),
            transient_notice: None,
        };
        app.reload(cx);
        app
    }

    fn reload(&mut self, cx: &Context<Self>) {
        let trash = files::list_trash_in(&files::xdg_trash_dir());
        self.trash_count = trash.len();
        if self.viewing_trash {
            self.trash_items = trash;
            self.entries.clear();
            return;
        }
        self.trash_items.clear();
        let show_hidden = self.store.read(cx).settings.show_hidden_files;
        match files::list_directory(&self.current_dir, show_hidden) {
            Ok(mut list) => {
                files::sort_entries(&mut list, self.sort_field, self.sort_ascending);
                self.entries = list;
            }
            Err(err) => {
                self.transient_notice = Some(err);
            }
        }
    }

    fn visible_entries(&self) -> Vec<FileEntry> {
        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.entries.clone();
        }
        self.entries
            .iter()
            .filter(|e| e.name.to_ascii_lowercase().contains(&q))
            .cloned()
            .collect()
    }

    fn navigate_to(&mut self, dir: PathBuf, is_trash: bool, cx: &mut Context<Self>) {
        if self.viewing_trash == is_trash && (is_trash || self.current_dir == dir) {
            return;
        }
        self.back_stack
            .push((self.current_dir.clone(), self.viewing_trash));
        if self.back_stack.len() > 48 {
            self.back_stack.remove(0);
        }
        self.forward_stack.clear();
        self.viewing_trash = is_trash;
        if !is_trash {
            self.current_dir = dir;
        }
        self.selected_path = None;
        self.input_mode = ActiveInput::None;
        self.search_query.clear();
        self.modal_input.clear();
        self.transient_notice = None;
        self.reload(cx);
        cx.notify();
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some((prev_dir, prev_trash)) = self.back_stack.pop() {
            self.forward_stack
                .push((self.current_dir.clone(), self.viewing_trash));
            self.viewing_trash = prev_trash;
            self.current_dir = prev_dir;
            self.selected_path = None;
            self.input_mode = ActiveInput::None;
            self.transient_notice = None;
            self.reload(cx);
            cx.notify();
        }
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some((next_dir, next_trash)) = self.forward_stack.pop() {
            self.back_stack
                .push((self.current_dir.clone(), self.viewing_trash));
            self.viewing_trash = next_trash;
            self.current_dir = next_dir;
            self.selected_path = None;
            self.input_mode = ActiveInput::None;
            self.transient_notice = None;
            self.reload(cx);
            cx.notify();
        }
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        if self.viewing_trash {
            self.navigate_to(files::home_dir(), false, cx);
            return;
        }
        if let Some(parent) = self.current_dir.parent().map(PathBuf::from)
            && parent != self.current_dir
        {
            self.navigate_to(parent, false, cx);
        }
    }

    fn toggle_sort(&mut self, field: FileSortField, cx: &mut Context<Self>) {
        if self.sort_field == field {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_field = field;
            self.sort_ascending = !matches!(field, FileSortField::Modified | FileSortField::Size);
        }
        files::sort_entries(&mut self.entries, self.sort_field, self.sort_ascending);
        cx.notify();
    }

    fn perform_undo(&mut self, cx: &mut Context<Self>) {
        match self.undo.undo() {
            Ok(msg) => self.transient_notice = Some(msg),
            Err(err) => self.transient_notice = Some(err),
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
                self.transient_notice = Some(format!(
                    "已移至废纸篓：{}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ));
                self.selected_path = None;
                self.reload(cx);
            }
            Err(err) => self.transient_notice = Some(err),
        }
        cx.notify();
    }

    fn restore_selected_trash(&mut self, cx: &mut Context<Self>) {
        let Some(orig) = self.selected_path.clone() else {
            return;
        };
        match files::restore_from_trash(&orig) {
            Ok(p) => {
                self.transient_notice = Some(format!(
                    "已放回原处：{}",
                    p.file_name().unwrap_or_default().to_string_lossy()
                ));
                self.selected_path = None;
            }
            Err(err) => self.transient_notice = Some(err),
        }
        self.reload(cx);
        cx.notify();
    }

    fn begin_rename_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(sel) = self.selected_path.clone() {
            self.modal_input = sel
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            self.input_mode = ActiveInput::Rename(sel);
            cx.notify();
        }
    }

    fn submit_modal(&mut self, cx: &mut Context<Self>) {
        let mode = self.input_mode.clone();
        let text = self.modal_input.trim().to_string();
        match mode {
            ActiveInput::NewFolder => {
                if !text.is_empty() {
                    match files::create_folder(&self.current_dir, &text) {
                        Ok(created) => {
                            self.transient_notice = None;
                            self.selected_path = Some(created);
                        }
                        Err(err) => self.transient_notice = Some(err),
                    }
                }
                self.input_mode = ActiveInput::None;
                self.modal_input.clear();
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
                            self.transient_notice = None;
                            self.selected_path = Some(renamed);
                        }
                        Err(err) => self.transient_notice = Some(err),
                    }
                }
                self.input_mode = ActiveInput::None;
                self.modal_input.clear();
                self.reload(cx);
            }
            ActiveInput::Search | ActiveInput::None => {
                self.input_mode = ActiveInput::None;
            }
        }
        cx.notify();
    }

    fn step_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.viewing_trash {
            if self.trash_items.is_empty() {
                return;
            }
            let cur = self
                .selected_path
                .as_ref()
                .and_then(|sel| self.trash_items.iter().position(|t| &t.original_path == sel))
                .unwrap_or(0);
            let next = (cur as isize + delta).clamp(0, self.trash_items.len() as isize - 1) as usize;
            self.selected_path = Some(self.trash_items[next].original_path.clone());
            cx.notify();
            return;
        }
        let list = self.visible_entries();
        if list.is_empty() {
            return;
        }
        let cur = self
            .selected_path
            .as_ref()
            .and_then(|sel| list.iter().position(|e| &e.path == sel))
            .unwrap_or(0);
        let next = (cur as isize + delta).clamp(0, list.len() as isize - 1) as usize;
        self.selected_path = Some(list[next].path.clone());
        cx.notify();
    }

    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = self.selected_path.clone() else {
            return;
        };
        if self.viewing_trash {
            self.restore_selected_trash(cx);
            return;
        }
        if sel.is_dir() {
            self.navigate_to(sel, false, cx);
        } else if let Err(err) = files::open_with_default_app(&sel) {
            self.transient_notice = Some(err);
            cx.notify();
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let shift = ev.keystroke.modifiers.shift;

        if ctrl && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q")) {
            self.store.update(cx, |s, _| s.files_handle = None);
            window.remove_window();
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("z") {
            self.perform_undo(cx);
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("h") {
            let store = self.store.clone();
            store.update(cx, |s, cx| s.toggle_hidden_files(cx));
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("f") {
            self.input_mode = ActiveInput::Search;
            cx.notify();
            return;
        }
        if ctrl && shift && key.eq_ignore_ascii_case("n") && !self.viewing_trash {
            self.input_mode = ActiveInput::NewFolder;
            self.modal_input.clear();
            cx.notify();
            return;
        }

        match &self.input_mode {
            ActiveInput::Search => match apply_text_key(&mut self.search_query, ev) {
                KeyEditResult::Escape => {
                    if !self.search_query.is_empty() {
                        self.search_query.clear();
                    } else {
                        self.input_mode = ActiveInput::None;
                    }
                    cx.notify();
                }
                KeyEditResult::Submit => {
                    self.input_mode = ActiveInput::None;
                    cx.notify();
                }
                KeyEditResult::Changed => cx.notify(),
                KeyEditResult::Ignored => {}
            },
            ActiveInput::NewFolder | ActiveInput::Rename(_) => {
                match apply_text_key(&mut self.modal_input, ev) {
                    KeyEditResult::Escape => {
                        self.input_mode = ActiveInput::None;
                        self.modal_input.clear();
                        cx.notify();
                    }
                    KeyEditResult::Submit => self.submit_modal(cx),
                    KeyEditResult::Changed => cx.notify(),
                    KeyEditResult::Ignored => {}
                }
            }
            ActiveInput::None => match key {
                "/" => {
                    self.input_mode = ActiveInput::Search;
                    cx.notify();
                }
                "escape" if !self.search_query.is_empty() => {
                    self.search_query.clear();
                    cx.notify();
                }
                "up" => self.step_selection(-1, cx),
                "down" => self.step_selection(1, cx),
                "left" if self.view_mode == ViewMode::Icons => self.step_selection(-1, cx),
                "right" if self.view_mode == ViewMode::Icons => self.step_selection(1, cx),
                "enter" => self.activate_selected(cx),
                "delete" if !self.viewing_trash => self.trash_selected(cx),
                "f2" if !self.viewing_trash => self.begin_rename_selected(cx),
                "backspace" => self.go_up(cx),
                _ => {}
            },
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
    let bounds = Bounds::centered(None, size(px(960.0), px(600.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from("文件")),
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

impl FilesApp {
    fn render_sidebar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let favorites: Vec<PlaceItem> = self
            .places
            .iter()
            .filter(|p| p.section == PlaceSection::Favorites)
            .cloned()
            .collect();
        let locations: Vec<PlaceItem> = self
            .places
            .iter()
            .filter(|p| p.section == PlaceSection::Locations)
            .cloned()
            .collect();

        let render_place = |place: PlaceItem, tokens: &ThemeTokens, cx: &mut Context<Self>| {
            let active = if place.is_trash {
                self.viewing_trash
            } else {
                !self.viewing_trash && self.current_dir == place.path
            };
            let path = place.path.clone();
            let is_trash = place.is_trash;
            let is_root = place.id == "root";
            let badge = if is_trash && self.trash_count > 0 {
                Some(self.trash_count.to_string())
            } else {
                None
            };
            let fg = if active {
                tokens.accent_text
            } else {
                tokens.text_primary
            };
            let icon_tint = if active {
                tokens.accent_text
            } else if tokens.dark {
                0x60A5FAFF
            } else {
                0x007AFFFF
            };
            let hover = tokens.pill_hover_bg;

            div()
                .id(place.id)
                .px(px(9.0))
                .py(px(6.5))
                .rounded(px(9.0))
                .bg(rgba(if active {
                    tokens.accent_fill
                } else {
                    0x00000000
                }))
                .hover(move |s| s.bg(rgba(hover)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.navigate_to(path.clone(), is_trash, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(sidebar_place_glyph(is_trash, is_root, icon_tint))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(if active {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgba(fg))
                                .child(place.label),
                        ),
                )
                .children(badge.map(|cnt| {
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(cnt)
                }))
        };

        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(sidebar_section_title("个人收藏", tokens))
                    .children(
                        favorites
                            .into_iter()
                            .map(|p| render_place(p, tokens, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(sidebar_section_title("位置", tokens))
                    .children(
                        locations
                            .into_iter()
                            .map(|p| render_place(p, tokens, cx)),
                    ),
            )
            .into_any_element()
    }

    fn render_toolbar(
        &self,
        show_hidden: bool,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let can_back = !self.back_stack.is_empty();
        let can_fwd = !self.forward_stack.is_empty();
        let has_selected = self.selected_path.is_some();
        let undo_available = self.undo.available();
        let search_focused = self.input_mode == ActiveInput::Search;
        let has_query = !self.search_query.is_empty();
        let store_hidden = self.store.clone();

        let nav_pair = div()
            .flex()
            .items_center()
            .rounded(px(8.0))
            .bg(rgba(tokens.pill_inactive_bg))
            .border_1()
            .border_color(rgba(tokens.hairline))
            .overflow_hidden()
            .child(nav_arrow_btn(
                "f-nav-back",
                "‹",
                can_back,
                tokens,
                cx.listener(|this, _, _, cx| this.go_back(cx)),
            ))
            .child(div().w(px(1.0)).h(px(16.0)).bg(rgba(tokens.hairline)))
            .child(nav_arrow_btn(
                "f-nav-fwd",
                "›",
                can_fwd,
                tokens,
                cx.listener(|this, _, _, cx| this.go_forward(cx)),
            ));

        let view_switcher = segmented_bar(
            vec![
                seg_tab(
                    "f-view-list",
                    "列表",
                    self.view_mode == ViewMode::List,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.view_mode = ViewMode::List;
                        cx.notify();
                    }),
                )
                .into_any_element(),
                seg_tab(
                    "f-view-icons",
                    "图标",
                    self.view_mode == ViewMode::Icons,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.view_mode = ViewMode::Icons;
                        cx.notify();
                    }),
                )
                .into_any_element(),
            ],
            tokens,
        );

        let mut actions = div().flex().items_center().gap(px(6.0));
        if self.viewing_trash {
            if has_selected {
                actions = actions.child(action_button(
                    "f-restore-sel",
                    "放回原处",
                    true,
                    tokens,
                    cx.listener(|this, _, _, cx| this.restore_selected_trash(cx)),
                ));
            }
        } else {
            actions = actions.child(action_button(
                "f-new-folder",
                "新建文件夹",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.input_mode = ActiveInput::NewFolder;
                    this.modal_input.clear();
                    cx.notify();
                }),
            ));
            if has_selected {
                actions = actions
                    .child(action_button(
                        "f-rename",
                        "重命名",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| this.begin_rename_selected(cx)),
                    ))
                    .child(action_button(
                        "f-trash",
                        "移至废纸篓",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| this.trash_selected(cx)),
                    ));
            }
        }
        if undo_available {
            actions = actions.child(action_button(
                "f-undo",
                "撤销",
                false,
                tokens,
                cx.listener(|this, _, _, cx| this.perform_undo(cx)),
            ));
        }

        let search_border = if search_focused {
            if tokens.dark { 0x0A84FFAA } else { 0x007AFF88 }
        } else {
            tokens.hairline
        };

        let search_box = div()
            .id("f-search-field")
            .w(px(172.0))
            .h(px(28.0))
            .px(px(10.0))
            .rounded(px(8.0))
            .bg(rgba(tokens.pill_inactive_bg))
            .border_1()
            .border_color(rgba(search_border))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.input_mode = ActiveInput::Search;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(rgba(if has_query || search_focused {
                        tokens.text_primary
                    } else {
                        tokens.text_muted
                    }))
                    .child(if has_query {
                        self.search_query.clone()
                    } else if search_focused {
                        String::new()
                    } else {
                        "搜索".to_string()
                    })
                    .when(search_focused, |el| {
                        el.child(
                            div()
                                .ml(px(1.0))
                                .w(px(1.5))
                                .h(px(13.0))
                                .bg(rgba(if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF })),
                        )
                    }),
            )
            .children(has_query.then(|| {
                div()
                    .id("f-search-clear")
                    .px(px(3.0))
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_muted))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.search_query.clear();
                        cx.notify();
                    }))
                    .child("×")
            }));

        let hidden_pill = div()
            .id("f-toggle-hidden")
            .px(px(7.5))
            .h(px(28.0))
            .rounded(px(8.0))
            .bg(rgba(if show_hidden {
                tokens.accent_fill
            } else {
                tokens.pill_inactive_bg
            }))
            .border_1()
            .border_color(rgba(tokens.hairline))
            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgba(if show_hidden {
                tokens.accent_text
            } else {
                tokens.text_muted
            }))
            .on_click(move |_, _, cx| {
                store_hidden.update(cx, |s, cx| s.toggle_hidden_files(cx));
            })
            .child(".*");

        div()
            .w_full()
            .h(px(44.0))
            .flex_shrink_0()
            .px(px(14.0))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(nav_pair)
                    .when(!self.viewing_trash, |el| el.child(view_switcher))
                    .child(actions),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(hidden_pill)
                    .when(!self.viewing_trash, |el| el.child(search_box)),
            )
            .into_any_element()
    }

    fn render_inline_editor(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let label = match &self.input_mode {
            ActiveInput::NewFolder => "新建文件夹",
            ActiveInput::Rename(_) => "重命名",
            ActiveInput::None | ActiveInput::Search => return None,
        };
        let field_bg = if tokens.dark { 0x0E1320FF } else { 0xFFFFFFFF };
        let caret_col = if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF };

        Some(
            div()
                .w_full()
                .flex_shrink_0()
                .px(px(16.0))
                .py(px(8.0))
                .bg(rgba(tokens.widget_bg))
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(tokens.text_secondary))
                        .child(label),
                )
                .child(
                    div()
                        .w(px(260.0))
                        .h(px(28.0))
                        .px(px(10.0))
                        .rounded(px(7.0))
                        .bg(rgba(field_bg))
                        .border_1()
                        .border_color(rgba(caret_col))
                        .flex()
                        .items_center()
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_primary))
                        .child(self.modal_input.clone())
                        .child(div().ml(px(1.0)).w(px(1.5)).h(px(14.0)).bg(rgba(caret_col))),
                )
                .child(action_button(
                    "f-modal-ok",
                    "确定",
                    true,
                    tokens,
                    cx.listener(|this, _, _, cx| this.submit_modal(cx)),
                ))
                .child(action_button(
                    "f-modal-cancel",
                    "取消",
                    false,
                    tokens,
                    cx.listener(|this, _, _, cx| {
                        this.input_mode = ActiveInput::None;
                        this.modal_input.clear();
                        cx.notify();
                    }),
                ))
                .into_any_element(),
        )
    }

    fn render_list_view(
        &self,
        entries: Vec<FileEntry>,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sort_arrow = |field: FileSortField| -> &'static str {
            if self.sort_field != field {
                ""
            } else if self.sort_ascending {
                " ↑"
            } else {
                " ↓"
            }
        };

        let col_hdr = |id: &'static str,
                       title: &str,
                       field: FileSortField,
                       width: Option<f32>,
                       align_right: bool,
                       cx: &mut Context<Self>| {
            let active = self.sort_field == field;
            let text = format!("{title}{}", sort_arrow(field));
            let base = div()
                .id(id)
                .cursor_pointer()
                .flex()
                .items_center()
                .when(align_right, |el| el.justify_end())
                .text_size(px(11.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgba(if active {
                    tokens.text_primary
                } else {
                    tokens.text_muted
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_sort(field, cx)))
                .child(text);
            if let Some(w) = width {
                base.w(px(w)).flex_shrink_0()
            } else {
                base.flex_1().min_w_0()
            }
        };

        let header = div()
            .w_full()
            .h(px(28.0))
            .flex_shrink_0()
            .px(px(16.0))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(col_hdr("f-col-name", "名称", FileSortField::Name, None, false, cx))
            .child(col_hdr(
                "f-col-mod",
                "修改日期",
                FileSortField::Modified,
                Some(132.0),
                false,
                cx,
            ))
            .child(col_hdr(
                "f-col-size",
                "大小",
                FileSortField::Size,
                Some(84.0),
                true,
                cx,
            ))
            .child(col_hdr(
                "f-col-kind",
                "种类",
                FileSortField::Kind,
                Some(104.0),
                false,
                cx,
            ));

        if entries.is_empty() {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .child(render_empty_message(
                    if self.search_query.is_empty() {
                        "此文件夹为空"
                    } else {
                        "无匹配项目"
                    },
                    tokens,
                ))
                .into_any_element();
        }

        let zebra_tint = if tokens.dark {
            0xFFFFFF06
        } else {
            0x0F172A05
        };

        let rows: Vec<AnyElement> = entries
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| {
                let is_sel = self.selected_path.as_ref() == Some(&entry.path);
                let path_click = entry.path.clone();
                let is_dir = entry.is_dir;
                let cat = entry.category();
                let size_str = entry.size_label();
                let mod_str = entry.modified_label();
                let kind_str = entry.kind_label();

                let row_bg = if is_sel {
                    tokens.accent_fill
                } else if idx % 2 == 1 {
                    zebra_tint
                } else {
                    0x00000000
                };
                let primary_fg = if is_sel {
                    tokens.accent_text
                } else {
                    tokens.text_primary
                };
                let secondary_fg = if is_sel {
                    tokens.accent_text
                } else {
                    tokens.text_muted
                };

                div()
                    .id(("file-list-row", idx))
                    .w_full()
                    .h(px(30.0))
                    .flex_shrink_0()
                    .px(px(16.0))
                    .bg(rgba(row_bg))
                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        this.transient_notice = None;
                        if ev.click_count() >= 2 {
                            if is_dir {
                                this.navigate_to(path_click.clone(), false, cx);
                            } else if let Err(err) = files::open_with_default_app(&path_click) {
                                this.transient_notice = Some(err);
                                cx.notify();
                            }
                        } else {
                            this.selected_path = Some(path_click.clone());
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(mini_entry_icon(cat, tokens))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(12.5))
                                    .text_color(rgba(primary_fg))
                                    .child(entry.name),
                            ),
                    )
                    .child(
                        div()
                            .w(px(132.0))
                            .flex_shrink_0()
                            .text_size(px(11.5))
                            .text_color(rgba(secondary_fg))
                            .child(mod_str),
                    )
                    .child(
                        div()
                            .w(px(84.0))
                            .flex_shrink_0()
                            .flex()
                            .justify_end()
                            .text_size(px(11.5))
                            .text_color(rgba(secondary_fg))
                            .child(size_str),
                    )
                    .child(
                        div()
                            .w(px(104.0))
                            .flex_shrink_0()
                            .overflow_hidden()
                            .text_size(px(11.5))
                            .text_color(rgba(secondary_fg))
                            .child(kind_str),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .id("files-list-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().w_full().flex_shrink_0().flex().flex_col().children(rows)),
            )
            .into_any_element()
    }

    fn render_icon_grid_view(
        &self,
        entries: Vec<FileEntry>,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if entries.is_empty() {
            return render_empty_message(
                if self.search_query.is_empty() {
                    "此文件夹为空"
                } else {
                    "无匹配项目"
                },
                tokens,
            );
        }

        const COLS: usize = 5;
        let grid_rows: Vec<AnyElement> = entries
            .chunks(COLS)
            .enumerate()
            .map(|(row_idx, chunk)| {
                let mut row = div().w_full().flex_shrink_0().flex().gap(px(10.0)).children(
                    chunk.iter().enumerate().map(|(col_idx, entry)| {
                        let idx = row_idx * COLS + col_idx;
                        let is_sel = self.selected_path.as_ref() == Some(&entry.path);
                        let path_click = entry.path.clone();
                        let is_dir = entry.is_dir;
                        let cat = entry.category();
                        let ext_hint = entry.extension.to_ascii_uppercase();

                        div()
                            .id(("file-grid-tile", idx))
                            .flex_1()
                            .min_w_0()
                            .py(px(12.0))
                            .px(px(8.0))
                            .rounded(px(11.0))
                            .bg(rgba(if is_sel {
                                tokens.accent_fill
                            } else {
                                0x00000000
                            }))
                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                            .cursor_pointer()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(7.0))
                            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                this.transient_notice = None;
                                if ev.click_count() >= 2 {
                                    if is_dir {
                                        this.navigate_to(path_click.clone(), false, cx);
                                    } else if let Err(err) = files::open_with_default_app(&path_click)
                                    {
                                        this.transient_notice = Some(err);
                                        cx.notify();
                                    }
                                } else {
                                    this.selected_path = Some(path_click.clone());
                                    cx.notify();
                                }
                            }))
                            .child(large_entry_icon(cat, &ext_hint, tokens))
                            .child(
                                div()
                                    .max_w_full()
                                    .px(px(4.0))
                                    .overflow_hidden()
                                    .text_size(px(12.0))
                                    .text_color(rgba(if is_sel {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_primary
                                    }))
                                    .child(truncate_middle(&entry.name, 18)),
                            )
                    }),
                );
                for _ in chunk.len()..COLS {
                    row = row.child(div().flex_1().min_w_0());
                }
                row.into_any_element()
            })
            .collect();

        div()
            .id("files-grid-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.0))
            .child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(grid_rows),
            )
            .into_any_element()
    }

    fn render_trash_view(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        if self.trash_items.is_empty() {
            return render_empty_message("废纸篓为空", tokens);
        }

        let rows: Vec<AnyElement> = self
            .trash_items
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let orig = item.original_path.clone();
                let orig_restore = item.original_path.clone();
                let is_sel = self.selected_path.as_ref() == Some(&item.original_path);
                let parent_display = item
                    .original_path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();

                div()
                    .id(("trash-row", idx))
                    .w_full()
                    .flex_shrink_0()
                    .px(px(16.0))
                    .py(px(9.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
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
                    .gap(px(12.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_path = Some(orig.clone());
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(if is_sel {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_primary
                                    }))
                                    .child(item.trash_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .overflow_hidden()
                                    .child(parent_display),
                            ),
                    )
                    .child(action_button(
                        ("trash-putback", idx),
                        "放回原处",
                        false,
                        tokens,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            match files::restore_from_trash(&orig_restore) {
                                Ok(p) => {
                                    this.transient_notice = Some(format!(
                                        "已放回原处：{}",
                                        p.file_name().unwrap_or_default().to_string_lossy()
                                    ));
                                    if this.selected_path.as_ref() == Some(&orig_restore) {
                                        this.selected_path = None;
                                    }
                                }
                                Err(err) => this.transient_notice = Some(err),
                            }
                            this.reload(cx);
                            cx.notify();
                        }),
                    ))
                    .into_any_element()
            })
            .collect();

        div()
            .id("files-trash-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(div().w_full().flex_shrink_0().flex().flex_col().children(rows))
            .into_any_element()
    }

    fn render_path_footer(
        &self,
        visible_count: usize,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let left_crumbs: AnyElement = if self.viewing_trash {
            div()
                .text_size(px(11.0))
                .text_color(rgba(tokens.text_muted))
                .child("废纸篓")
                .into_any_element()
        } else {
            let crumbs = files::path_breadcrumbs(&self.current_dir, &files::home_dir());
            let total = crumbs.len();
            let mut bar = div().flex().items_center().gap(px(4.0)).overflow_hidden();
            for (idx, (label, target)) in crumbs.into_iter().enumerate() {
                if idx > 0 {
                    bar = bar.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgba(tokens.text_muted))
                            .child("›"),
                    );
                }
                let is_last = idx + 1 == total;
                bar = bar.child(
                    div()
                        .id(("f-crumb", idx))
                        .px(px(4.0))
                        .py(px(1.5))
                        .rounded(px(5.0))
                        .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.navigate_to(target.clone(), false, cx);
                        }))
                        .child(
                            div()
                                .w(px(8.0))
                                .h(px(6.5))
                                .rounded(px(1.8))
                                .bg(rgba(if tokens.dark { 0x60A5FACC } else { 0x3B9EFFCC })),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(if is_last {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(rgba(if is_last {
                                    tokens.text_primary
                                } else {
                                    tokens.text_secondary
                                }))
                                .child(label),
                        ),
                );
            }
            bar.into_any_element()
        };

        let right_summary = if let Some(notice) = &self.transient_notice {
            notice.clone()
        } else if self.selected_path.is_some() {
            format!("已选定 1 项，共 {visible_count} 项")
        } else {
            format!("{visible_count} 项")
        };

        div()
            .w_full()
            .h(px(26.0))
            .flex_shrink_0()
            .px(px(14.0))
            .border_t_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(left_crumbs)
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(right_summary),
            )
            .into_any_element()
    }
}

impl Render for FilesApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls_style = state.window_controls_style();
        let show_hidden = state.settings.show_hidden_files;
        let store_close = self.store.clone();

        let header_title =
            files::display_folder_title(&self.current_dir, self.viewing_trash, &self.places);
        let visible = self.visible_entries();
        let visible_count = if self.viewing_trash {
            self.trash_items.len()
        } else {
            visible.len()
        };

        let sidebar = self.render_sidebar(&tokens, cx);
        let toolbar = self.render_toolbar(show_hidden, &tokens, cx);
        let inline_editor = self.render_inline_editor(&tokens, cx);
        let content = if self.viewing_trash {
            self.render_trash_view(&tokens, cx)
        } else {
            match self.view_mode {
                ViewMode::List => self.render_list_view(visible, &tokens, cx),
                ViewMode::Icons => self.render_icon_grid_view(visible, &tokens, cx),
            }
        };
        let footer = self.render_path_footer(visible_count, &tokens, cx);

        let main_body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(inline_editor)
            .child(content)
            .child(footer)
            .into_any_element();

        app_shell_layout(
            window,
            "files",
            header_title,
            "",
            188.0,
            controls_style,
            &tokens,
            sidebar,
            main_body,
            move |_, window, cx| {
                store_close.update(cx, |s, _| s.files_handle = None);
                window.remove_window();
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn sidebar_section_title(title: &'static str, tokens: &ThemeTokens) -> Div {
    div()
        .px(px(9.0))
        .pb(px(2.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(tokens.text_muted))
        .child(title)
}

fn sidebar_place_glyph(is_trash: bool, is_root: bool, tint: u32) -> Div {
    if is_trash {
        return div()
            .w(px(13.0))
            .h(px(13.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(rgba(tint))
            .flex()
            .items_start()
            .justify_center()
            .child(div().mt(px(1.5)).w(px(7.0)).h(px(1.5)).bg(rgba(tint)));
    }
    if is_root {
        return div()
            .w(px(13.0))
            .h(px(11.0))
            .rounded(px(2.5))
            .border_1()
            .border_color(rgba(tint))
            .flex()
            .items_end()
            .justify_end()
            .p(px(1.5))
            .child(div().w(px(2.5)).h(px(2.5)).rounded_full().bg(rgba(tint)));
    }
    div()
        .w(px(14.0))
        .h(px(11.5))
        .flex()
        .flex_col()
        .child(
            div()
                .w(px(6.0))
                .h(px(2.5))
                .rounded_t(px(1.5))
                .bg(rgba(tint)),
        )
        .child(
            div()
                .w(px(14.0))
                .h(px(9.0))
                .rounded(px(2.2))
                .bg(rgba(tint)),
        )
}

fn nav_arrow_btn<F>(
    id: impl Into<ElementId>,
    glyph: &'static str,
    enabled: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let fg = if enabled {
        tokens.text_primary
    } else {
        tokens.text_muted
    };
    div()
        .id(id)
        .w(px(27.0))
        .h(px(26.0))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                .on_click(on_click)
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .text_color(rgba(fg))
        .child(glyph)
}

fn category_accent(cat: FileCategory, dark: bool) -> u32 {
    match cat {
        FileCategory::Folder => {
            if dark {
                0x56A8F5FF
            } else {
                0x3694F2FF
            }
        }
        FileCategory::Code => 0x0EA5E9FF,
        FileCategory::Document => 0x64748BFF,
        FileCategory::Pdf => 0xE11D48FF,
        FileCategory::Image => 0x8B5CF6FF,
        FileCategory::Video => 0x7C3AEDFF,
        FileCategory::Audio => 0xEC4899FF,
        FileCategory::Archive => 0xD97706FF,
        FileCategory::Config => 0x0D9488FF,
        FileCategory::Other => 0x94A3B8FF,
    }
}

/// Crisp 16x14 geometric Finder icon for List View (sky-blue folder or porcelain sheet).
fn mini_entry_icon(cat: FileCategory, tokens: &ThemeTokens) -> Div {
    let accent = category_accent(cat, tokens.dark);
    if cat == FileCategory::Folder {
        let tab_col = if tokens.dark { 0x3B82F6FF } else { 0x2B7DE9FF };
        return div()
            .w(px(16.0))
            .h(px(13.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .w(px(7.0))
                    .h(px(2.5))
                    .rounded_t(px(1.5))
                    .bg(rgba(tab_col)),
            )
            .child(
                div()
                    .w(px(16.0))
                    .h(px(10.5))
                    .rounded(px(2.4))
                    .bg(rgba(accent)),
            );
    }

    let paper = if tokens.dark { 0x1E2638FF } else { 0xFFFFFFFF };
    let border = if tokens.dark { 0xFFFFFF2A } else { 0x0F172A26 };
    div()
        .w(px(13.0))
        .h(px(15.5))
        .flex_shrink_0()
        .rounded(px(2.5))
        .bg(rgba(paper))
        .border_1()
        .border_color(rgba(border))
        .flex()
        .items_start()
        .justify_end()
        .p(px(1.5))
        .child(div().w(px(3.5)).h(px(3.5)).rounded(px(1.0)).bg(rgba(accent)))
}

/// Dimensional 52x42 Finder icon for Icon Grid View.
fn large_entry_icon(cat: FileCategory, ext_upper: &str, tokens: &ThemeTokens) -> Div {
    let accent = category_accent(cat, tokens.dark);
    if cat == FileCategory::Folder {
        let back_col = if tokens.dark { 0x2563EBFF } else { 0x2278E3FF };
        return div()
            .w(px(52.0))
            .h(px(41.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .w(px(21.0))
                    .h(px(6.0))
                    .rounded_t(px(4.0))
                    .bg(rgba(back_col)),
            )
            .child(
                div()
                    .w(px(52.0))
                    .h(px(35.0))
                    .rounded(px(6.5))
                    .bg(rgba(accent))
                    .border_t_1()
                    .border_color(rgba(0xFFFFFF44)),
            );
    }

    let paper = if tokens.dark { 0x1A2234FF } else { 0xFFFFFFFF };
    let border = if tokens.dark { 0xFFFFFF28 } else { 0x0F172A20 };
    let short_ext: String = ext_upper.chars().take(4).collect();
    div()
        .w(px(38.0))
        .h(px(46.0))
        .rounded(px(5.5))
        .bg(rgba(paper))
        .border_1()
        .border_color(rgba(border))
        .p(px(4.0))
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .w_full()
                .flex()
                .justify_end()
                .child(div().w(px(7.0)).h(px(7.0)).rounded(px(2.0)).bg(rgba(accent))),
        )
        .child(
            div()
                .w_full()
                .flex()
                .justify_center()
                .text_size(px(8.5))
                .font_weight(FontWeight::BOLD)
                .text_color(if short_ext.is_empty() {
                    rgb(0x94A3B8)
                } else {
                    rgba(accent)
                })
                .child(if short_ext.is_empty() {
                    "DOC".to_string()
                } else {
                    short_ext
                }),
        )
}

fn render_empty_message(text: &'static str, tokens: &ThemeTokens) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.0))
        .text_color(rgba(tokens.text_muted))
        .child(text)
        .into_any_element()
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s.to_string();
    }
    let head = (max_chars.saturating_sub(1)) / 2;
    let tail = max_chars.saturating_sub(1) - head;
    let prefix: String = chars[..head].iter().collect();
    let suffix: String = chars[chars.len() - tail..].iter().collect();
    format!("{prefix}…{suffix}")
}
