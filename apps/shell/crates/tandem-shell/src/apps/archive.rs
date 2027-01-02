//! Built-in TandemOS `归档实用工具` (`archive`) GPUI application.
//!
//! Spatial Archetype: Single-Canvas Archive Utility (`900.0 x 580.0`, `single_canvas_shell`)
//! following Apple Human Interface Guidelines:
//! - Window header: `"归档实用工具"`
//! - Top toolbar (`44px`): left mode actions (`打开归档…` | `新建归档…`), right archive summary +
//!   `"搜索"` filter input + primary `"解压…"` button when an archive is loaded.
//! - Empty State: minimal geometric archive box icon, calm title & subtitle, primary/secondary
//!   actions, and quiet clickable recent archives list when discovered in `~/Downloads` or `~/Desktop`.
//! - Inspect State: clean borderless Finder-style file table (`名称 | 大小`) with subtle
//!   alternating rows and docked `44px` destination bar (`解压至: <path>` + primary `解压` button).
//! - Create State: clean 2-pane hairline source checklist & output sheet (`.tar.gz` / `.zip`).

use crate::apps::common::{
    KeyEditResult, action_button, apply_text_key, close_builtin_window, format_bytes,
    open_standard_window, seg_tab, segmented_bar, single_canvas_shell,
};
use crate::state::{ShellStore, open_files_window};
use gpui::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, SharedString, Window, WindowHandle, div, prelude::*, px, rgba,
};
use std::path::{Path, PathBuf};
use tandem_core::{
    apps::archive::{self, ArchiveEntry, ArchiveFormat, ArchiveTools, CreateFormat},
    catalog, clipboard,
    files::{self, FileEntry},
    theme::ThemeTokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveMode {
    Inspect,
    Create,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveField {
    None,
    ArchivePath,
    EntryFilter,
    ExtractDest,
    ManualSource,
    OutputPath,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuickDir {
    Desktop,
    Documents,
    Downloads,
    Home,
}

impl QuickDir {
    const ALL: &'static [QuickDir] = &[
        Self::Desktop,
        Self::Documents,
        Self::Downloads,
        Self::Home,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Desktop => "桌面",
            Self::Documents => "文档",
            Self::Downloads => "下载",
            Self::Home => "主目录",
        }
    }

    fn path(self) -> PathBuf {
        let home = files::home_dir();
        match self {
            Self::Desktop => home.join("Desktop"),
            Self::Documents => home.join("Documents"),
            Self::Downloads => home.join("Downloads"),
            Self::Home => home,
        }
    }
}

#[derive(Clone, Debug)]
struct RecentArchiveItem {
    path: PathBuf,
    name: String,
    meta: String,
}

pub struct ArchiveApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    mode: ArchiveMode,
    active_field: ActiveField,
    show_path_bar: bool,

    // Probed CLI capabilities & discovered recent archives
    tools: ArchiveTools,
    recent_archives: Vec<RecentArchiveItem>,
    scanning_recent: bool,

    // Mode A — Inspect & Extract state
    archive_path_input: String,
    loaded_archive: Option<PathBuf>,
    loaded_format: Option<ArchiveFormat>,
    loaded_file_size: u64,
    entries: Vec<ArchiveEntry>,
    selected_entry: Option<usize>,
    entry_filter: String,
    extract_dest_input: String,
    loading_entries: bool,
    extracting: bool,

    // Mode B — Create Archive state
    quick_dir: QuickDir,
    quick_candidates: Vec<FileEntry>,
    manual_source_input: String,
    selected_sources: Vec<PathBuf>,
    create_format: CreateFormat,
    output_path_input: String,
    output_path_edited: bool,
    creating: bool,

    // Transient inline feedback & reveal target
    feedback: String,
    feedback_is_error: bool,
    last_reveal_path: Option<PathBuf>,
}

impl ArchiveApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let default_output = archive::default_output_archive_path(&[], CreateFormat::TarGz)
            .display()
            .to_string();
        let mut app = Self {
            store,
            focus_handle,
            mode: ArchiveMode::Inspect,
            active_field: ActiveField::None,
            show_path_bar: false,
            tools: ArchiveTools::default(),
            recent_archives: Vec::new(),
            scanning_recent: false,
            archive_path_input: String::new(),
            loaded_archive: None,
            loaded_format: None,
            loaded_file_size: 0,
            entries: Vec::new(),
            selected_entry: None,
            entry_filter: String::new(),
            extract_dest_input: String::new(),
            loading_entries: false,
            extracting: false,
            quick_dir: QuickDir::Desktop,
            quick_candidates: Vec::new(),
            manual_source_input: String::new(),
            selected_sources: Vec::new(),
            create_format: CreateFormat::TarGz,
            output_path_input: default_output,
            output_path_edited: false,
            creating: false,
            feedback: String::new(),
            feedback_is_error: false,
            last_reveal_path: None,
        };
        app.refresh_recent(cx);
        app.load_quick_candidates(cx);
        app
    }

    fn clear_feedback(&mut self) {
        self.feedback.clear();
        self.feedback_is_error = false;
    }

    fn refresh_recent(&mut self, cx: &mut Context<Self>) {
        if self.scanning_recent {
            return;
        }
        self.scanning_recent = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (tools, recent) = cx
                .background_executor()
                .spawn(async move {
                    let tools = archive::probe_tools();
                    let paths = archive::scan_recent_archives();
                    (tools, build_recent_items(paths))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.tools = tools;
                app.recent_archives = recent;
                app.scanning_recent = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn load_quick_candidates(&mut self, cx: &mut Context<Self>) {
        let dir = self.quick_dir.path();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_executor()
                .spawn(async move {
                    let mut items = files::list_directory(&dir, false).unwrap_or_default();
                    items.sort_by(|a, b| {
                        b.is_dir
                            .cmp(&a.is_dir)
                            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                    });
                    items.truncate(60);
                    items
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.quick_candidates = list;
                cx.notify();
            });
        })
        .detach();
    }

    fn activate_open_prompt(&mut self, cx: &mut Context<Self>) {
        self.mode = ArchiveMode::Inspect;
        self.show_path_bar = true;
        if self.archive_path_input.trim().is_empty()
            && let Some(loaded) = &self.loaded_archive
        {
            self.archive_path_input = loaded.display().to_string();
        }
        self.active_field = ActiveField::ArchivePath;
        cx.notify();
    }

    fn switch_to_create(&mut self, cx: &mut Context<Self>) {
        self.mode = ArchiveMode::Create;
        self.show_path_bar = false;
        self.active_field = ActiveField::None;
        self.clear_feedback();
        self.last_reveal_path = None;
        if self.quick_candidates.is_empty() {
            self.load_quick_candidates(cx);
        }
        cx.notify();
    }

    fn open_archive_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let resolved = expand_tilde_path(&path);
        if resolved.as_os_str().is_empty() {
            self.feedback_is_error = true;
            self.feedback = "请输入有效的归档文件路径".into();
            cx.notify();
            return;
        }
        self.mode = ArchiveMode::Inspect;
        self.active_field = ActiveField::None;
        self.archive_path_input = resolved.display().to_string();
        self.extract_dest_input = archive::default_extract_dir(&resolved)
            .display()
            .to_string();
        self.loading_entries = true;
        self.selected_entry = None;
        self.last_reveal_path = None;
        self.clear_feedback();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let path_bg = resolved.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let format = ArchiveFormat::from_path(&path_bg)
                        .ok_or_else(|| format!("不支持的归档格式: {}", path_bg.display()))?;
                    let file_size = std::fs::metadata(&path_bg).map_or(0, |m| m.len());
                    let entries = archive::list_archive_entries(&path_bg)?;
                    Ok::<(ArchiveFormat, u64, Vec<ArchiveEntry>), String>((
                        format, file_size, entries,
                    ))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.loading_entries = false;
                match result {
                    Ok((format, file_size, entries)) => {
                        app.loaded_archive = Some(resolved);
                        app.loaded_format = Some(format);
                        app.loaded_file_size = file_size;
                        app.entries = entries;
                        app.selected_entry = None;
                        app.entry_filter.clear();
                        app.show_path_bar = false;
                        app.last_reveal_path = None;
                        app.clear_feedback();
                    }
                    Err(err) => {
                        app.loaded_archive = None;
                        app.loaded_format = None;
                        app.loaded_file_size = 0;
                        app.entries.clear();
                        app.selected_entry = None;
                        app.feedback_is_error = true;
                        app.feedback = err;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_extract(&mut self, cx: &mut Context<Self>) {
        if self.extracting || self.loading_entries {
            return;
        }
        self.mode = ArchiveMode::Inspect;
        let archive_path = match &self.loaded_archive {
            Some(p) => p.clone(),
            None => {
                let raw = self.archive_path_input.trim();
                if raw.is_empty() {
                    self.activate_open_prompt(cx);
                    return;
                }
                expand_tilde_str(raw)
            }
        };
        let dest_dir = if self.extract_dest_input.trim().is_empty() {
            archive::default_extract_dir(&archive_path)
        } else {
            expand_tilde_str(self.extract_dest_input.trim())
        };
        self.extract_dest_input = dest_dir.display().to_string();
        self.active_field = ActiveField::None;
        self.extracting = true;
        self.last_reveal_path = None;
        self.clear_feedback();
        cx.notify();

        let dest_for_ui = dest_dir.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { archive::extract_archive(&archive_path, &dest_dir) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.extracting = false;
                match result {
                    Ok(_) => {
                        app.feedback_is_error = false;
                        app.feedback = "已解压".into();
                        app.last_reveal_path = Some(dest_for_ui);
                    }
                    Err(err) => {
                        app.feedback_is_error = true;
                        app.feedback = err;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_source(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(pos) = self.selected_sources.iter().position(|p| p == &path) {
            self.selected_sources.remove(pos);
        } else {
            self.selected_sources.push(path);
        }
        self.sync_default_output_path();
        cx.notify();
    }

    fn toggle_all_quick_candidates(&mut self, cx: &mut Context<Self>) {
        if self.quick_candidates.is_empty() {
            return;
        }
        let all_picked = self
            .quick_candidates
            .iter()
            .all(|item| self.selected_sources.contains(&item.path));
        if all_picked {
            let page_paths: Vec<PathBuf> = self
                .quick_candidates
                .iter()
                .map(|i| i.path.clone())
                .collect();
            self.selected_sources.retain(|p| !page_paths.contains(p));
        } else {
            for item in &self.quick_candidates {
                if !self.selected_sources.contains(&item.path) {
                    self.selected_sources.push(item.path.clone());
                }
            }
        }
        self.sync_default_output_path();
        cx.notify();
    }

    fn add_manual_source(&mut self, cx: &mut Context<Self>) {
        let raw = self.manual_source_input.trim();
        if raw.is_empty() {
            return;
        }
        let path = expand_tilde_str(raw);
        if !path.exists() {
            self.feedback_is_error = true;
            self.feedback = format!("路径不存在: {}", path.display());
            cx.notify();
            return;
        }
        self.clear_feedback();
        if !self.selected_sources.contains(&path) {
            self.selected_sources.push(path);
        }
        self.manual_source_input.clear();
        self.sync_default_output_path();
        cx.notify();
    }

    fn set_create_format(&mut self, format: CreateFormat, cx: &mut Context<Self>) {
        self.create_format = format;
        if !self.output_path_edited {
            self.sync_default_output_path();
        } else if !self.output_path_input.trim().is_empty() {
            let current = PathBuf::from(self.output_path_input.trim());
            let name = current
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("archive");
            let stem = ArchiveFormat::strip_extension(name);
            let updated_name = format!("{stem}{}", format.extension());
            let updated = match current.parent().filter(|p| !p.as_os_str().is_empty()) {
                Some(parent) => parent.join(updated_name),
                None => PathBuf::from(updated_name),
            };
            self.output_path_input = updated.display().to_string();
        }
        cx.notify();
    }

    fn sync_default_output_path(&mut self) {
        if !self.output_path_edited {
            self.output_path_input =
                archive::default_output_archive_path(&self.selected_sources, self.create_format)
                    .display()
                    .to_string();
        }
    }

    fn start_create(&mut self, cx: &mut Context<Self>) {
        if self.creating {
            return;
        }
        if self.selected_sources.is_empty() && !self.manual_source_input.trim().is_empty() {
            self.add_manual_source(cx);
        }
        if self.selected_sources.is_empty() {
            self.feedback_is_error = true;
            self.feedback = "请至少勾选一个文件或文件夹".into();
            cx.notify();
            return;
        }
        let format = self.create_format;
        let sources = self.selected_sources.clone();
        let output = if self.output_path_input.trim().is_empty() {
            archive::default_output_archive_path(&sources, format)
        } else {
            expand_tilde_str(self.output_path_input.trim())
        };

        self.active_field = ActiveField::None;
        self.creating = true;
        self.last_reveal_path = None;
        self.clear_feedback();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let created = archive::create_archive(&sources, &output, format)?;
                    let size = std::fs::metadata(&created).map_or(0, |m| m.len());
                    let recent = build_recent_items(archive::scan_recent_archives());
                    Ok::<(PathBuf, u64, Vec<RecentArchiveItem>), String>((created, size, recent))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.creating = false;
                match result {
                    Ok((created, size, recent)) => {
                        let name = created
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("归档")
                            .to_string();
                        app.recent_archives = recent;
                        app.last_reveal_path = Some(created);
                        app.feedback_is_error = false;
                        app.feedback = format!("已创建 {name} · {}", format_bytes(size));
                    }
                    Err(err) => {
                        app.feedback_is_error = true;
                        app.feedback = err;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reveal_in_files(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.last_reveal_path.clone() else {
            return;
        };
        let dir = if target.is_dir() {
            target
        } else {
            target
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(files::home_dir)
        };
        self.store.update(cx, |s, cx| {
            s.files_initial_dir = Some(dir.clone());
            cx.notify();
        });
        if self.store.read(cx).files_handle.is_none() {
            open_files_window(&self.store, cx);
            cx.notify();
        } else {
            let dir_bg = dir;
            let store_bg = self.store.clone();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move { files::open_with_default_app(&dir_bg) })
                    .await;
                let _ = this.update(cx, |_, cx| {
                    if res.is_err() {
                        open_files_window(&store_bg, cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn filtered_entry_indices(&self) -> Vec<usize> {
        let needle = self.entry_filter.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| needle.is_empty() || e.path.to_ascii_lowercase().contains(&needle))
            .take(300)
            .map(|(idx, _)| idx)
            .collect()
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let visible = self.filtered_entry_indices();
        if visible.is_empty() {
            return;
        }
        let next = match self
            .selected_entry
            .and_then(|sel| visible.iter().position(|&idx| idx == sel))
        {
            Some(pos) => {
                let max_pos = visible.len().saturating_sub(1) as isize;
                let clamped = (pos as isize + delta).clamp(0, max_pos) as usize;
                visible[clamped]
            }
            None if delta >= 0 => visible[0],
            None => *visible.last().unwrap_or(&visible[0]),
        };
        self.selected_entry = Some(next);
        cx.notify();
    }

    fn active_buffer_mut(&mut self) -> Option<&mut String> {
        match self.active_field {
            ActiveField::None => None,
            ActiveField::ArchivePath => Some(&mut self.archive_path_input),
            ActiveField::EntryFilter => Some(&mut self.entry_filter),
            ActiveField::ExtractDest => Some(&mut self.extract_dest_input),
            ActiveField::ManualSource => Some(&mut self.manual_source_input),
            ActiveField::OutputPath => Some(&mut self.output_path_input),
        }
    }

    fn paste_into_active_field(&mut self, cx: &mut Context<Self>) {
        let field = self.active_field;
        if field == ActiveField::None {
            return;
        }
        cx.spawn(async move |this, cx| {
            let text = cx
                .background_executor()
                .spawn(async move { clipboard::read_wayland_clipboard() })
                .await;
            if let Some(clip) = text {
                let clean = clip.replace(['\r', '\n'], "");
                if clean.is_empty() {
                    return;
                }
                let _ = this.update(cx, |app, cx| {
                    if app.active_field == field
                        && let Some(buf) = app.active_buffer_mut()
                    {
                        buf.push_str(&clean);
                        if field == ActiveField::OutputPath {
                            app.output_path_edited = true;
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control {
            if key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q") {
                let store = self.store.clone();
                close_builtin_window(&store, catalog::ARCHIVE_ID, window, cx);
                return;
            }
            if key.eq_ignore_ascii_case("o") {
                self.activate_open_prompt(cx);
                return;
            }
            if key.eq_ignore_ascii_case("n") {
                self.switch_to_create(cx);
                return;
            }
            if key.eq_ignore_ascii_case("r") {
                self.refresh_recent(cx);
                self.load_quick_candidates(cx);
                return;
            }
            if key.eq_ignore_ascii_case("f")
                && self.mode == ArchiveMode::Inspect
                && self.loaded_archive.is_some()
            {
                self.active_field = ActiveField::EntryFilter;
                cx.notify();
                return;
            }
            if key.eq_ignore_ascii_case("e")
                && self.mode == ArchiveMode::Inspect
                && self.loaded_archive.is_some()
            {
                self.start_extract(cx);
                return;
            }
        }

        if self.active_field != ActiveField::None {
            if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("v") {
                self.paste_into_active_field(cx);
                return;
            }
            if ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("u") {
                let field = self.active_field;
                if let Some(buf) = self.active_buffer_mut() {
                    buf.clear();
                    if field == ActiveField::OutputPath {
                        self.output_path_edited = false;
                    }
                    cx.notify();
                }
                return;
            }
            let field = self.active_field;
            let result = self
                .active_buffer_mut()
                .map_or(KeyEditResult::Ignored, |buf| apply_text_key(buf, ev));
            match result {
                KeyEditResult::Escape => {
                    self.active_field = ActiveField::None;
                    if field == ActiveField::ArchivePath
                        && self.archive_path_input.trim().is_empty()
                    {
                        self.show_path_bar = false;
                    }
                    cx.notify();
                }
                KeyEditResult::Submit => match field {
                    ActiveField::ArchivePath => {
                        let raw = self.archive_path_input.trim().to_string();
                        self.open_archive_path(PathBuf::from(raw), cx);
                    }
                    ActiveField::ManualSource => {
                        self.add_manual_source(cx);
                    }
                    ActiveField::EntryFilter
                    | ActiveField::ExtractDest
                    | ActiveField::OutputPath => {
                        self.active_field = ActiveField::None;
                        cx.notify();
                    }
                    ActiveField::None => {}
                },
                KeyEditResult::Changed => {
                    if field == ActiveField::OutputPath {
                        self.output_path_edited = !self.output_path_input.trim().is_empty();
                    }
                    cx.notify();
                }
                KeyEditResult::Ignored => {}
            }
            return;
        }

        match key {
            "escape" => {
                if self.show_path_bar {
                    self.show_path_bar = false;
                    cx.notify();
                } else if !self.entry_filter.is_empty() {
                    self.entry_filter.clear();
                    cx.notify();
                } else if self.mode == ArchiveMode::Create {
                    self.mode = ArchiveMode::Inspect;
                    self.clear_feedback();
                    cx.notify();
                }
            }
            "/" if self.mode == ArchiveMode::Inspect && self.loaded_archive.is_some() => {
                self.active_field = ActiveField::EntryFilter;
                cx.notify();
            }
            "down" if self.mode == ArchiveMode::Inspect && self.loaded_archive.is_some() => {
                self.move_selection(1, cx);
            }
            "up" if self.mode == ArchiveMode::Inspect && self.loaded_archive.is_some() => {
                self.move_selection(-1, cx);
            }
            _ => {}
        }
    }

    fn render_top_toolbar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let toolbar_bg = if tokens.dark {
            0x141C2FD4
        } else {
            0xF8FAFCDE
        };
        let hover = tokens.pill_hover_bg;

        let mode_segments = vec![
            seg_tab(
                "archive-tab-open",
                "打开归档…",
                self.mode == ArchiveMode::Inspect,
                tokens,
                cx.listener(|this, _, _, cx| {
                    if this.mode != ArchiveMode::Inspect {
                        this.mode = ArchiveMode::Inspect;
                        this.active_field = ActiveField::None;
                        this.clear_feedback();
                        cx.notify();
                    } else if this.show_path_bar {
                        this.show_path_bar = false;
                        if this.active_field == ActiveField::ArchivePath {
                            this.active_field = ActiveField::None;
                        }
                        cx.notify();
                    } else {
                        this.activate_open_prompt(cx);
                    }
                }),
            )
            .into_any_element(),
            seg_tab(
                "archive-tab-create",
                "新建归档…",
                self.mode == ArchiveMode::Create,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.switch_to_create(cx);
                }),
            )
            .into_any_element(),
        ];

        let summary_text = self.loaded_archive.as_ref().map(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("归档");
            format!(
                "{} · {} 项 · {}",
                truncate_chars(name, 28),
                self.entries.len(),
                format_bytes(self.loaded_file_size)
            )
        });

        let search_active = self.active_field == ActiveField::EntryFilter;
        let search_border = if search_active {
            tokens.accent_text
        } else {
            tokens.hairline
        };
        let search_display: SharedString = if search_active {
            format!("{}▏", self.entry_filter).into()
        } else if self.entry_filter.is_empty() {
            "搜索".into()
        } else {
            self.entry_filter.clone().into()
        };
        let search_fg = if self.entry_filter.is_empty() && !search_active {
            tokens.text_muted
        } else {
            tokens.text_primary
        };

        div()
            .w_full()
            .h(px(44.0))
            .px(px(16.0))
            .bg(rgba(toolbar_bg))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(segmented_bar(mode_segments, tokens))
            .when(
                self.mode == ArchiveMode::Inspect && self.loaded_archive.is_some(),
                |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .children(summary_text.map(|summary| {
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(summary)
                            }))
                            .child(
                                div()
                                    .w(px(180.0))
                                    .h(px(28.0))
                                    .px(px(10.0))
                                    .rounded(px(7.5))
                                    .bg(rgba(tokens.pill_inactive_bg))
                                    .border_1()
                                    .border_color(rgba(search_border))
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .id("archive-search-input")
                                            .flex_1()
                                            .min_w_0()
                                            .h_full()
                                            .cursor_pointer()
                                            .overflow_hidden()
                                            .flex()
                                            .items_center()
                                            .text_size(px(12.0))
                                            .text_color(rgba(search_fg))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.active_field = ActiveField::EntryFilter;
                                                cx.notify();
                                            }))
                                            .child(search_display),
                                    )
                                    .when(!self.entry_filter.is_empty(), |box_el| {
                                        box_el.child(
                                            div()
                                                .id("archive-search-clear")
                                                .px(px(4.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .hover(move |s| s.bg(rgba(hover)))
                                                .cursor_pointer()
                                                .text_size(px(11.5))
                                                .text_color(rgba(tokens.text_muted))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.entry_filter.clear();
                                                    cx.notify();
                                                }))
                                                .child("×"),
                                        )
                                    }),
                            )
                            .child(action_button(
                                "archive-toolbar-extract",
                                if self.extracting {
                                    "解压中…"
                                } else {
                                    "解压…"
                                },
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| this.start_extract(cx)),
                            )),
                    )
                },
            )
            .into_any_element()
    }

    fn render_path_bar(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let bar_bg = if tokens.dark {
            0x111829CC
        } else {
            0xF4F7FBE6
        };

        div()
            .w_full()
            .h(px(40.0))
            .px(px(18.0))
            .bg(rgba(bar_bg))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_secondary))
                    .child("路径:"),
            )
            .child(render_input_box(
                "archive-path-input",
                &self.archive_path_input,
                "归档文件路径",
                self.active_field == ActiveField::ArchivePath,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.active_field = ActiveField::ArchivePath;
                    cx.notify();
                }),
            ))
            .child(action_button(
                "archive-path-open",
                if self.loading_entries {
                    "打开中…"
                } else {
                    "打开"
                },
                true,
                tokens,
                cx.listener(|this, _, _, cx| {
                    let raw = this.archive_path_input.trim().to_string();
                    this.open_archive_path(PathBuf::from(raw), cx);
                }),
            ))
            .child(action_button(
                "archive-path-cancel",
                "取消",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.show_path_bar = false;
                    if this.active_field == ActiveField::ArchivePath {
                        this.active_field = ActiveField::None;
                    }
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    fn render_inspect_mode(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .when(self.show_path_bar, |el| {
                el.child(self.render_path_bar(tokens, cx))
            })
            .child(if self.loading_entries {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(rgba(tokens.text_muted))
                    .child("正在读取归档…")
                    .into_any_element()
            } else if self.loaded_archive.is_none() {
                self.render_empty_state(tokens, cx)
            } else {
                self.render_file_table_and_dest_bar(tokens, cx)
            })
            .into_any_element()
    }

    fn render_empty_state(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let hover = tokens.pill_hover_bg;
        let lid_bg = if tokens.dark {
            0x283552CC
        } else {
            0xE2E8F0E6
        };
        let body_bg = if tokens.dark {
            0x1E2942CC
        } else {
            0xEDF2F7F0
        };
        let box_border = if tokens.dark {
            0x64748B55
        } else {
            0x94A3B866
        };
        let slot_bg = if tokens.dark {
            0x94A3B888
        } else {
            0x64748B70
        };
        let err_fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };

        div()
            .id("archive-empty-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(24.0))
            .py(px(28.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            // Minimal geometric archive box graphic (3 div shapes)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .w(px(52.0))
                            .h(px(11.0))
                            .rounded(px(3.5))
                            .bg(rgba(lid_bg))
                            .border_1()
                            .border_color(rgba(box_border)),
                    )
                    .child(
                        div()
                            .w(px(46.0))
                            .h(px(32.0))
                            .rounded(px(6.0))
                            .bg(rgba(body_bg))
                            .border_1()
                            .border_color(rgba(box_border))
                            .pt(px(8.0))
                            .flex()
                            .items_start()
                            .justify_center()
                            .child(
                                div()
                                    .w(px(16.0))
                                    .h(px(3.5))
                                    .rounded_full()
                                    .bg(rgba(slot_bg)),
                            ),
                    ),
            )
            .child(
                div()
                    .mt(px(16.0))
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(tokens.text_primary))
                    .child("选择归档文件或打包文件夹"),
            )
            .child(
                div()
                    .mt(px(5.0))
                    .text_size(px(12.5))
                    .text_color(rgba(tokens.text_muted))
                    .child("支持 .tar.gz、.tar.xz、.zip 与 .7z 格式"),
            )
            .child(
                div()
                    .mt(px(18.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(action_button(
                        "archive-empty-open",
                        "打开归档…",
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| this.activate_open_prompt(cx)),
                    ))
                    .child(action_button(
                        "archive-empty-create",
                        "新建归档…",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| this.switch_to_create(cx)),
                    )),
            )
            .when(
                self.feedback_is_error && !self.feedback.is_empty(),
                |el| {
                    el.child(
                        div()
                            .mt(px(12.0))
                            .text_size(px(12.0))
                            .text_color(rgba(err_fg))
                            .child(self.feedback.clone()),
                    )
                },
            )
            .when(!self.recent_archives.is_empty(), |el| {
                el.child(
                    div()
                        .mt(px(26.0))
                        .w(px(420.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(4.0))
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgba(tokens.text_muted))
                                .child("最近归档"),
                        )
                        .child(
                            div()
                                .rounded(px(10.0))
                                .bg(rgba(tokens.widget_bg))
                                .border_1()
                                .border_color(rgba(tokens.hairline))
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .children(self.recent_archives.iter().take(5).enumerate().map(
                                    |(idx, item)| {
                                        let path_click = item.path.clone();
                                        div()
                                            .id(("archive-recent-item", idx))
                                            .px(px(14.0))
                                            .py(px(8.5))
                                            .when(idx > 0, |row| {
                                                row.border_t_1()
                                                    .border_color(rgba(tokens.hairline))
                                            })
                                            .hover(move |s| s.bg(rgba(hover)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(10.0))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_archive_path(path_click.clone(), cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .text_size(px(12.5))
                                                    .text_color(rgba(tokens.text_primary))
                                                    .child(truncate_chars(&item.name, 34)),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .text_size(px(11.5))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child(item.meta.clone())
                                                    .child("›"),
                                            )
                                    },
                                )),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_file_table_and_dest_bar(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let visible_indices = self.filtered_entry_indices();
        let unsafe_count = self
            .entries
            .iter()
            .filter(|e| !archive::validate_archive_entry_path(&e.path))
            .count();
        let format_supported = self
            .loaded_format
            .is_none_or(|f| self.tools.supports_format(f));

        let hover = tokens.pill_hover_bg;
        let warn_fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };
        let header_bg = if tokens.dark {
            0xFFFFFF06
        } else {
            0x0F172A05
        };
        let zebra_bg = if tokens.dark {
            0xFFFFFF06
        } else {
            0x0F172A04
        };
        let dest_bar_bg = if tokens.dark {
            0x141C2FD4
        } else {
            0xF8FAFCDE
        };

        let notice = if !format_supported {
            Some("当前系统未安装所需解压工具".to_string())
        } else if unsafe_count > 0 {
            Some(format!(
                "发现 {unsafe_count} 个越界路径条目，解压时将自动拦截"
            ))
        } else {
            None
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .children(notice.map(|msg| {
                div()
                    .px(px(18.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .text_size(px(11.5))
                    .text_color(rgba(warn_fg))
                    .child(msg)
            }))
            // Clean borderless Finder-style table header: 名称 | 大小
            .child(
                div()
                    .w_full()
                    .h(px(28.0))
                    .px(px(18.0))
                    .bg(rgba(header_bg))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_muted))
                    .child(div().flex_1().min_w_0().pl(px(18.0)).child("名称"))
                    .child(div().w(px(96.0)).flex().justify_end().child("大小")),
            )
            // Alternating Finder-style rows
            .child(
                div()
                    .id("archive-table-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(visible_indices.is_empty(), |el| {
                        el.child(
                            div()
                                .py(px(48.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.5))
                                .text_color(rgba(tokens.text_muted))
                                .child(if self.entry_filter.is_empty() {
                                    "归档内没有文件"
                                } else {
                                    "无匹配结果"
                                }),
                        )
                    })
                    .children(visible_indices.into_iter().enumerate().map(
                        |(row_idx, entry_idx)| {
                            let entry = &self.entries[entry_idx];
                            let safe = archive::validate_archive_entry_path(&entry.path);
                            let selected = self.selected_entry == Some(entry_idx);
                            let row_bg = if selected {
                                tokens.accent_fill
                            } else if row_idx % 2 == 1 {
                                zebra_bg
                            } else {
                                0x00000000
                            };
                            let row_fg = if selected {
                                tokens.accent_text
                            } else {
                                tokens.text_primary
                            };
                            let size_text = if entry.is_dir {
                                "—".to_string()
                            } else {
                                format_bytes(entry.size)
                            };
                            let glyph = if !safe {
                                "●"
                            } else if entry.is_dir {
                                "›"
                            } else {
                                ""
                            };
                            let glyph_fg = if !safe {
                                warn_fg
                            } else if selected {
                                tokens.accent_text
                            } else {
                                tokens.text_muted
                            };

                            div()
                                .id(("archive-entry-row", row_idx))
                                .w_full()
                                .px(px(18.0))
                                .py(px(6.5))
                                .bg(rgba(row_bg))
                                .hover(move |s| s.bg(rgba(hover)))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected_entry = Some(entry_idx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .w(px(12.0))
                                                .flex()
                                                .justify_center()
                                                .text_size(px(12.0))
                                                .text_color(rgba(glyph_fg))
                                                .child(glyph),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .text_size(px(12.5))
                                                .font_weight(if entry.is_dir {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(rgba(row_fg))
                                                .child(entry.path.clone()),
                                        )
                                        .when(!safe, |name_row| {
                                            name_row.child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(rgba(warn_fg))
                                                    .child("路径受限"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .w(px(96.0))
                                        .flex()
                                        .justify_end()
                                        .text_size(px(11.5))
                                        .text_color(rgba(if selected {
                                            tokens.accent_text
                                        } else {
                                            tokens.text_muted
                                        }))
                                        .child(size_text),
                                )
                        },
                    )),
            )
            // Docked Bottom Destination Bar (44px): 解压至: <path> + primary 解压 button
            .child(
                div()
                    .w_full()
                    .h(px(44.0))
                    .px(px(18.0))
                    .bg(rgba(dest_bar_bg))
                    .border_t_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_secondary))
                            .child("解压至:"),
                    )
                    .child(render_input_box(
                        "archive-dest-input",
                        &self.extract_dest_input,
                        "目标文件夹",
                        self.active_field == ActiveField::ExtractDest,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.active_field = ActiveField::ExtractDest;
                            cx.notify();
                        }),
                    ))
                    .when(
                        self.feedback_is_error && !self.feedback.is_empty(),
                        |bar| {
                            bar.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(warn_fg))
                                    .child(truncate_chars(&self.feedback, 28)),
                            )
                        },
                    )
                    .when(
                        !self.feedback_is_error && self.last_reveal_path.is_some(),
                        |bar| {
                            bar.child(action_button(
                                "archive-dest-reveal",
                                "在文件中显示",
                                false,
                                tokens,
                                cx.listener(|this, _, _, cx| this.reveal_in_files(cx)),
                            ))
                        },
                    )
                    .child(action_button(
                        "archive-dest-extract",
                        if self.extracting {
                            "解压中…"
                        } else {
                            "解压"
                        },
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| this.start_extract(cx)),
                    )),
            )
            .into_any_element()
    }

    fn render_create_mode(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let hover = tokens.pill_hover_bg;
        let create_supported = self.tools.supports_create(self.create_format);
        let warn_fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };
        let zebra_bg = if tokens.dark {
            0xFFFFFF05
        } else {
            0x0F172A04
        };
        let check_on_bg = if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF };

        let all_page_picked = !self.quick_candidates.is_empty()
            && self
                .quick_candidates
                .iter()
                .all(|i| self.selected_sources.contains(&i.path));

        let qdir_tabs: Vec<AnyElement> = QuickDir::ALL
            .iter()
            .enumerate()
            .map(|(idx, &qd)| {
                seg_tab(
                    ("archive-qdir-tab", idx),
                    qd.label(),
                    self.quick_dir == qd,
                    tokens,
                    cx.listener(move |this, _, _, cx| {
                        this.quick_dir = qd;
                        this.load_quick_candidates(cx);
                        cx.notify();
                    }),
                )
                .into_any_element()
            })
            .collect();

        let format_tabs: Vec<AnyElement> = vec![
            seg_tab(
                "archive-fmt-targz",
                ".tar.gz",
                self.create_format == CreateFormat::TarGz,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.set_create_format(CreateFormat::TarGz, cx);
                }),
            )
            .flex_1()
            .flex()
            .justify_center()
            .into_any_element(),
            seg_tab(
                "archive-fmt-zip",
                ".zip",
                self.create_format == CreateFormat::Zip,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.set_create_format(CreateFormat::Zip, cx);
                }),
            )
            .flex_1()
            .flex()
            .justify_center()
            .into_any_element(),
        ];

        let created_archive = self
            .last_reveal_path
            .as_ref()
            .filter(|p| ArchiveFormat::from_path(p).is_some())
            .cloned();

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            // Left Pane: Location switcher + manual path + borderless checklist
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_r_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(18.0))
                            .pt(px(14.0))
                            .pb(px(10.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(segmented_bar(qdir_tabs, tokens))
                            .when(!self.quick_candidates.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("archive-select-all")
                                        .px(px(8.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .hover(move |s| s.bg(rgba(hover)))
                                        .cursor_pointer()
                                        .text_size(px(12.0))
                                        .text_color(rgba(tokens.accent_text))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_all_quick_candidates(cx);
                                        }))
                                        .child(if all_page_picked {
                                            "取消全选"
                                        } else {
                                            "全选"
                                        }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .px(px(18.0))
                            .pb(px(12.0))
                            .border_b_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(render_input_box(
                                "archive-manual-src-input",
                                &self.manual_source_input,
                                "文件或文件夹路径",
                                self.active_field == ActiveField::ManualSource,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.active_field = ActiveField::ManualSource;
                                    cx.notify();
                                }),
                            ))
                            .child(action_button(
                                "archive-manual-src-add",
                                "添加",
                                false,
                                tokens,
                                cx.listener(|this, _, _, cx| this.add_manual_source(cx)),
                            )),
                    )
                    .child(
                        div()
                            .id("archive-cand-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .when(self.quick_candidates.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py(px(44.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.5))
                                        .text_color(rgba(tokens.text_muted))
                                        .child("此文件夹为空"),
                                )
                            })
                            .children(self.quick_candidates.iter().enumerate().map(
                                |(idx, item)| {
                                    let picked = self.selected_sources.contains(&item.path);
                                    let item_path = item.path.clone();
                                    let row_bg = if picked {
                                        tokens.accent_fill
                                    } else if idx % 2 == 1 {
                                        zebra_bg
                                    } else {
                                        0x00000000
                                    };
                                    let row_fg = if picked {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_primary
                                    };
                                    let check_bg = if picked {
                                        check_on_bg
                                    } else {
                                        tokens.pill_inactive_bg
                                    };
                                    let check_border = if picked {
                                        check_on_bg
                                    } else {
                                        tokens.hairline
                                    };

                                    div()
                                        .id(("archive-cand-row", idx))
                                        .px(px(18.0))
                                        .py(px(7.0))
                                        .bg(rgba(row_bg))
                                        .hover(move |s| s.bg(rgba(hover)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_source(item_path.clone(), cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .w(px(16.0))
                                                        .h(px(16.0))
                                                        .rounded(px(4.5))
                                                        .bg(rgba(check_bg))
                                                        .border_1()
                                                        .border_color(rgba(check_border))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgba(0xFFFFFFFF))
                                                        .child(if picked { "✓" } else { "" }),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .overflow_hidden()
                                                        .text_size(px(12.5))
                                                        .font_weight(if item.is_dir {
                                                            FontWeight::MEDIUM
                                                        } else {
                                                            FontWeight::NORMAL
                                                        })
                                                        .text_color(rgba(row_fg))
                                                        .child(item.name.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(rgba(tokens.text_muted))
                                                .child(if item.is_dir {
                                                    "文件夹".into()
                                                } else {
                                                    format_bytes(item.size)
                                                }),
                                        )
                                },
                            )),
                    ),
            )
            // Right Pane: Selected items + Format + Save path + Actions
            .child(
                div()
                    .w(px(320.0))
                    .h_full()
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(tokens.text_primary))
                                            .child("已选项目"),
                                    )
                                    .when(!self.selected_sources.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(rgba(tokens.text_muted))
                                                .child(format!(
                                                    "{} 项",
                                                    self.selected_sources.len()
                                                )),
                                        )
                                    }),
                            )
                            .when(!self.selected_sources.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("archive-staged-clear")
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .hover(move |s| s.bg(rgba(hover)))
                                        .cursor_pointer()
                                        .text_size(px(11.5))
                                        .text_color(rgba(tokens.text_muted))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.selected_sources.clear();
                                            this.sync_default_output_path();
                                            cx.notify();
                                        }))
                                        .child("清空"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("archive-staged-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .rounded(px(9.0))
                            .bg(rgba(tokens.widget_bg))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .flex_col()
                            .when(self.selected_sources.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .py(px(32.0))
                                        .px(px(12.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.0))
                                        .text_color(rgba(tokens.text_muted))
                                        .child("从左侧勾选文件或文件夹"),
                                )
                            })
                            .children(self.selected_sources.iter().enumerate().map(|(idx, p)| {
                                let name = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .map(|s| truncate_chars(s, 28))
                                    .unwrap_or_else(|| p.display().to_string());
                                let rm_path = p.clone();
                                div()
                                    .id(("archive-staged-row", idx))
                                    .px(px(12.0))
                                    .py(px(7.0))
                                    .when(idx > 0, |row| {
                                        row.border_t_1().border_color(rgba(tokens.hairline))
                                    })
                                    .hover(move |s| s.bg(rgba(hover)))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_source(rm_path.clone(), cx);
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .text_size(px(12.0))
                                            .text_color(rgba(tokens.text_primary))
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child("×"),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgba(tokens.text_secondary))
                                            .child("格式"),
                                    )
                                    .when(!create_supported, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(rgba(warn_fg))
                                                .child("缺少打包工具"),
                                        )
                                    }),
                            )
                            .child(segmented_bar(format_tabs, tokens)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(tokens.text_secondary))
                                    .child("存储为"),
                            )
                            .child(
                                div().w_full().flex().child(render_input_box(
                                    "archive-output-input",
                                    &self.output_path_input,
                                    "输出归档路径",
                                    self.active_field == ActiveField::OutputPath,
                                    tokens,
                                    cx.listener(|this, _, _, cx| {
                                        this.active_field = ActiveField::OutputPath;
                                        cx.notify();
                                    }),
                                )),
                            ),
                    )
                    .when(!self.feedback.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(rgba(if self.feedback_is_error {
                                            warn_fg
                                        } else {
                                            tokens.text_muted
                                        }))
                                        .child(self.feedback.clone()),
                                )
                                .when(!self.feedback_is_error, |sub| {
                                    sub.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .children(created_archive.map(|arch| {
                                                action_button(
                                                    "archive-created-open",
                                                    "打开",
                                                    false,
                                                    tokens,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.open_archive_path(arch.clone(), cx);
                                                    }),
                                                )
                                            }))
                                            .when(self.last_reveal_path.is_some(), |row| {
                                                row.child(action_button(
                                                    "archive-created-reveal",
                                                    "在文件中显示",
                                                    false,
                                                    tokens,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.reveal_in_files(cx);
                                                    }),
                                                ))
                                            }),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .pt(px(2.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(action_button(
                                "archive-create-cancel",
                                "取消",
                                false,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.mode = ArchiveMode::Inspect;
                                    this.active_field = ActiveField::None;
                                    this.clear_feedback();
                                    cx.notify();
                                }),
                            ))
                            .child(action_button(
                                "archive-create-submit",
                                if self.creating { "处理中…" } else { "新建" },
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| this.start_create(cx)),
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Focusable for ArchiveApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_archive_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<ArchiveApp>>> {
    open_standard_window(
        "归档实用工具",
        "tandem-archive",
        900.0,
        580.0,
        move |window, cx| ArchiveApp::new(store, window, cx),
        cx,
    )
}

impl Render for ArchiveApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();

        let toolbar = self.render_top_toolbar(&tokens, cx);
        let workspace = match self.mode {
            ArchiveMode::Inspect => self.render_inspect_mode(&tokens, cx),
            ArchiveMode::Create => self.render_create_mode(&tokens, cx),
        };

        let body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(workspace)
            .into_any_element();

        single_canvas_shell(
            window,
            "archive",
            "归档实用工具",
            controls,
            &tokens,
            None,
            body,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::ARCHIVE_ID, window, cx)
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

fn render_input_box<F>(
    id: impl Into<ElementId>,
    value: &str,
    placeholder: &'static str,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let border = if active {
        tokens.accent_text
    } else {
        tokens.hairline
    };
    let hover = tokens.pill_hover_bg;
    let display: SharedString = if active {
        format!("{value}▏").into()
    } else if value.is_empty() {
        placeholder.into()
    } else {
        value.to_string().into()
    };
    let fg = if value.is_empty() && !active {
        tokens.text_muted
    } else {
        tokens.text_primary
    };

    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(28.0))
        .px(px(10.0))
        .rounded(px(7.5))
        .bg(rgba(tokens.pill_inactive_bg))
        .border_1()
        .border_color(rgba(border))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .overflow_hidden()
        .flex()
        .items_center()
        .text_size(px(12.0))
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(display)
        .into_any_element()
}

fn build_recent_items(paths: Vec<PathBuf>) -> Vec<RecentArchiveItem> {
    let home = files::home_dir();
    let downloads = home.join("Downloads");
    let desktop = home.join("Desktop");
    let documents = home.join("Documents");

    paths
        .into_iter()
        .map(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("归档")
                .to_string();
            let loc = if path.starts_with(&downloads) {
                "下载"
            } else if path.starts_with(&desktop) {
                "桌面"
            } else if path.starts_with(&documents) {
                "文档"
            } else {
                "主目录"
            };
            let meta = match std::fs::metadata(&path) {
                Ok(m) => format!("{loc} · {}", format_bytes(m.len())),
                Err(_) => loc.to_string(),
            };
            RecentArchiveItem { path, name, meta }
        })
        .collect()
}

fn expand_tilde_str(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        files::home_dir()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        files::home_dir().join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}

fn expand_tilde_path(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(s) => expand_tilde_str(s),
        None => path.to_path_buf(),
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let cut: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}
