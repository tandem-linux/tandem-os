//! Built-in TandemOS `预览` (`preview`) GPUI application.
//!
//! Spatial Archetype: macOS Preview Studio Mat & A4 Document Stage (`1000 × 660`, `single_canvas_shell`)
//! - Window Header: active filename (e.g. `README.md`) or `预览` when empty.
//! - Unified Top Toolbar (`40px` tall):
//!   - Left: `[ 边栏 ]` toggle + `[ 打开… ]` button
//!   - Center: `[ ‹  1 / N  › ]` (multi-page PDFs only) + `[ −  100%  + ]`
//!   - Right: `[ 页面 | 文本 ]` (PDFs only) + quiet `搜索` input (`150px`)
//! - Workspace Below Toolbar:
//!   - Collapsible Left Thumbnail Sidebar (`148px` wide) showing centered miniature page/image
//!     cards with the short filename (`11.5px`) centered underneath
//!   - Center Neutral Studio Gray Mat (`0xEBEEF3FF` light / `0x0C1018FF` dark) with an elevated
//!     A4 Document Sheet (`36px` padding, soft shadow) or clean image frame rendering pure content.

use crate::{
    apps::common::{
        KeyEditResult, action_button, apply_text_key, close_builtin_window, open_standard_window,
        single_canvas_shell,
    },
    icons::rgba_to_render_image,
    state::ShellStore,
};
use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, KeyDownEvent, ObjectFit, RenderImage, SharedString, Stateful,
    Window, WindowHandle, div, img, point, prelude::*, px, rgba,
};
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use tandem_core::{
    apps::preview::{
        self, ImageInfo, PdfDocumentInfo, PdfPageHit, PreviewFileItem, PreviewKind, TextDocument,
        ZoomMode,
    },
    catalog, clipboard, files,
    theme::ThemeTokens,
};

const WINDOW_WIDTH: f32 = 1000.0;
const WINDOW_HEIGHT: f32 = 660.0;
const TOOLBAR_HEIGHT: f32 = 40.0;
const PATH_BAR_HEIGHT: f32 = 36.0;
const THUMB_RAIL_WIDTH: f32 = 148.0;
const PAPER_MAX_WIDTH: f32 = 720.0;

const STUDIO_MAT_LIGHT: u32 = 0xEBEEF3FF;
const STUDIO_MAT_DARK: u32 = 0x0C1018FF;
const SHEET_BG_LIGHT: u32 = 0xFFFFFFFF;
const SHEET_BG_DARK: u32 = 0x161D2EFF;

const PAPER_RADIUS: f32 = 6.0;
const PHOTO_RADIUS: f32 = 8.0;

const MAX_PREVIEW_TEXTURE_DIM: u32 = 2200;
const THUMB_MAX_DIM: u32 = 148;
const MAX_THUMB_DECODE_FILES: usize = 12;
const MAX_SVG_FILE_BYTES: u64 = 4 * 1024 * 1024;
const INITIAL_VISIBLE_LINES: usize = 400;
const VISIBLE_LINES_STEP: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputFocus {
    None,
    Path,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PdfViewMode {
    Rendered,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RailMode {
    Files,
    PdfPages,
}

struct DecodedBitmap {
    image: Arc<RenderImage>,
    natural_width: u32,
    natural_height: u32,
}

struct LoadedPdf {
    info: PdfDocumentInfo,
    current_page: u32,
    view_mode: PdfViewMode,
    page_image: Option<DecodedBitmap>,
    page_text: String,
    render_error: Option<String>,
    text_error: Option<String>,
    page_loading: bool,
    doc_hits: Vec<PdfPageHit>,
    searching_doc: bool,
}

struct LoadedImage {
    info: ImageInfo,
    bitmap: Option<DecodedBitmap>,
    decode_error: Option<String>,
}

struct LoadedText {
    doc: TextDocument,
    lines: Vec<String>,
    visible_limit: usize,
    matched_line_numbers: HashSet<usize>,
    total_match_count: usize,
}

enum PreviewContent {
    Empty,
    Loading,
    Pdf(LoadedPdf),
    Image(LoadedImage),
    Text(LoadedText),
    Unsupported {
        path: PathBuf,
        file_size: u64,
        reason: String,
    },
    Error {
        path: PathBuf,
        message: String,
    },
}

struct PdfPagePayload {
    bitmap: Result<DecodedBitmap, String>,
    text: Result<String, String>,
}

struct RecentScanResult {
    items: Vec<PreviewFileItem>,
    thumbnails: HashMap<PathBuf, Arc<RenderImage>>,
}

pub struct PreviewApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    recent_files: Vec<PreviewFileItem>,
    thumbnails: HashMap<PathBuf, Arc<RenderImage>>,
    scanning_recent: bool,
    show_thumbnails: bool,
    rail_mode: RailMode,
    path_bar_open: bool,
    selected_path: Option<PathBuf>,
    content: PreviewContent,
    zoom: ZoomMode,
    input_focus: InputFocus,
    path_input: String,
    search_query: String,
    load_seq: u64,
    page_seq: u64,
    search_seq: u64,
}

impl PreviewApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let mut app = Self {
            store,
            focus_handle,
            recent_files: Vec::new(),
            thumbnails: HashMap::new(),
            scanning_recent: false,
            show_thumbnails: true,
            rail_mode: RailMode::Files,
            path_bar_open: false,
            selected_path: None,
            content: PreviewContent::Empty,
            zoom: ZoomMode::Fit,
            input_focus: InputFocus::None,
            path_input: String::new(),
            search_query: String::new(),
            load_seq: 0,
            page_seq: 0,
            search_seq: 0,
        };
        app.refresh_recent_files(cx);
        app
    }

    fn refresh_recent_files(&mut self, cx: &mut Context<Self>) {
        self.scanning_recent = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let scan = cx
                .background_executor()
                .spawn(async move { discover_files_with_samples_and_thumbs() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.scanning_recent = false;
                app.recent_files = scan.items;
                app.thumbnails = scan.thumbnails;
                if app.selected_path.is_none()
                    && let Some(first) = app.recent_files.first().cloned()
                {
                    app.open_path(first.path, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_path_bar(&mut self, cx: &mut Context<Self>) {
        if self.path_bar_open {
            self.path_bar_open = false;
            if self.input_focus == InputFocus::Path {
                self.input_focus = InputFocus::None;
            }
        } else {
            self.path_bar_open = true;
            self.input_focus = InputFocus::Path;
        }
        cx.notify();
    }

    fn open_from_path_input(&mut self, cx: &mut Context<Self>) {
        let raw = self.path_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        let resolved = preview::resolve_input_path(&raw);
        self.input_focus = InputFocus::None;
        self.path_bar_open = false;
        self.open_path(resolved, cx);
    }

    fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.load_seq = self.load_seq.wrapping_add(1);
        self.page_seq = self.page_seq.wrapping_add(1);
        self.search_seq = self.search_seq.wrapping_add(1);
        let seq = self.load_seq;

        self.selected_path = Some(path.clone());
        self.path_input = path.display().to_string();
        self.zoom = ZoomMode::Fit;
        self.rail_mode = RailMode::Files;
        self.input_focus = InputFocus::None;
        self.content = PreviewContent::Loading;
        cx.notify();

        let query_snapshot = self.search_query.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { load_preview_content(&path, &query_snapshot) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.load_seq != seq {
                    return;
                }
                if let PreviewContent::Image(img_doc) = &loaded
                    && let Some(bmp) = &img_doc.bitmap
                {
                    app.thumbnails
                        .entry(img_doc.info.path.clone())
                        .or_insert_with(|| bmp.image.clone());
                }
                let is_pdf = matches!(loaded, PreviewContent::Pdf(_));
                app.content = loaded;
                if is_pdf && !app.search_query.trim().is_empty() {
                    app.trigger_pdf_doc_search(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn go_to_pdf_page(&mut self, target_page: u32, cx: &mut Context<Self>) {
        let (path, clamped) = match &mut self.content {
            PreviewContent::Pdf(pdf) => {
                let total = pdf.info.metadata.pages.max(1);
                let clamped = target_page.clamp(1, total);
                if clamped == pdf.current_page && !pdf.page_loading {
                    return;
                }
                pdf.current_page = clamped;
                pdf.page_loading = true;
                (pdf.info.path.clone(), clamped)
            }
            _ => return,
        };

        self.page_seq = self.page_seq.wrapping_add(1);
        let page_seq = self.page_seq;
        let load_seq = self.load_seq;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let payload = cx
                .background_executor()
                .spawn(async move { load_pdf_page(&path, clamped) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.load_seq != load_seq || app.page_seq != page_seq {
                    return;
                }
                if let PreviewContent::Pdf(pdf) = &mut app.content {
                    pdf.page_loading = false;
                    match payload.bitmap {
                        Ok(bmp) => {
                            pdf.page_image = Some(bmp);
                            pdf.render_error = None;
                        }
                        Err(err) => {
                            pdf.page_image = None;
                            pdf.render_error = Some(err);
                            if pdf.view_mode == PdfViewMode::Rendered {
                                pdf.view_mode = PdfViewMode::Text;
                            }
                        }
                    }
                    match payload.text {
                        Ok(text) => {
                            pdf.page_text = text;
                            pdf.text_error = None;
                        }
                        Err(err) => {
                            pdf.page_text.clear();
                            pdf.text_error = Some(err);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn step_pdf_page(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let PreviewContent::Pdf(pdf) = &self.content {
            let next = (i64::from(pdf.current_page) + i64::from(delta)).max(1) as u32;
            self.go_to_pdf_page(next, cx);
        }
    }

    fn set_pdf_view_mode(&mut self, mode: PdfViewMode, cx: &mut Context<Self>) {
        if let PreviewContent::Pdf(pdf) = &mut self.content {
            pdf.view_mode = mode;
            cx.notify();
        }
    }

    fn on_search_query_changed(&mut self, cx: &mut Context<Self>) {
        match &mut self.content {
            PreviewContent::Text(txt) => {
                recompute_text_matches(txt, &self.search_query);
                cx.notify();
            }
            PreviewContent::Pdf(_) => {
                self.trigger_pdf_doc_search(cx);
                cx.notify();
            }
            _ => cx.notify(),
        }
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_query.clear();
        self.search_seq = self.search_seq.wrapping_add(1);
        match &mut self.content {
            PreviewContent::Text(txt) => {
                recompute_text_matches(txt, "");
            }
            PreviewContent::Pdf(pdf) => {
                pdf.doc_hits.clear();
                pdf.searching_doc = false;
            }
            _ => {}
        }
        cx.notify();
    }

    fn trigger_pdf_doc_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query.trim().to_string();
        let (path, total_pages) = match &mut self.content {
            PreviewContent::Pdf(pdf) => {
                if query.is_empty() {
                    pdf.doc_hits.clear();
                    pdf.searching_doc = false;
                    return;
                }
                pdf.searching_doc = true;
                (pdf.info.path.clone(), pdf.info.metadata.pages)
            }
            _ => return,
        };

        self.search_seq = self.search_seq.wrapping_add(1);
        let seq = self.search_seq;
        let load_seq = self.load_seq;

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { preview::search_pdf_pages(&path, total_pages, &query) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.load_seq != load_seq || app.search_seq != seq {
                    return;
                }
                if let PreviewContent::Pdf(pdf) = &mut app.content {
                    pdf.searching_doc = false;
                    match result {
                        Ok(hits) => pdf.doc_hits = hits,
                        Err(_) => pdf.doc_hits.clear(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_current_externally(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.selected_path.clone() else {
            return;
        };
        cx.spawn(async move |_, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { files::open_with_default_app(&path) })
                .await;
        })
        .detach();
    }

    fn paste_clipboard_into_active_input(&mut self, cx: &mut Context<Self>) {
        let target = self.input_focus;
        if target == InputFocus::None {
            return;
        }
        cx.spawn(async move |this, cx| {
            let clip = cx
                .background_executor()
                .spawn(async move { clipboard::read_wayland_clipboard() })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.input_focus != target {
                    return;
                }
                if let Some(raw) = clip
                    && let Some(first_line) = raw.lines().next()
                {
                    let trimmed = first_line.trim();
                    if !trimmed.is_empty() {
                        match target {
                            InputFocus::Path => app.path_input = trimmed.to_string(),
                            InputFocus::Search => {
                                app.search_query.push_str(trimmed);
                                app.on_search_query_changed(cx);
                            }
                            InputFocus::None => {}
                        }
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn viewer_viewport(&self, window: &Window) -> (f32, f32) {
        let vp = window.viewport_size();
        let rail_w = if self.show_thumbnails {
            THUMB_RAIL_WIDTH
        } else {
            0.0
        };
        let path_h = if self.path_bar_open {
            PATH_BAR_HEIGHT
        } else {
            0.0
        };
        let avail_w = (f32::from(vp.width) - rail_w - 64.0).max(240.0);
        let avail_h = (f32::from(vp.height) - 38.0 - TOOLBAR_HEIGHT - path_h - 64.0).max(200.0);
        let fit_w = if self.zoom.is_fit() {
            avail_w.min(PAPER_MAX_WIDTH - 24.0)
        } else {
            avail_w
        };
        (fit_w, avail_h)
    }

    fn active_bitmap_dimensions(&self) -> Option<(f32, f32)> {
        match &self.content {
            PreviewContent::Image(img_doc) => img_doc
                .bitmap
                .as_ref()
                .map(|b| (b.natural_width as f32, b.natural_height as f32)),
            PreviewContent::Pdf(pdf) if pdf.view_mode == PdfViewMode::Rendered => pdf
                .page_image
                .as_ref()
                .map(|b| (b.natural_width as f32, b.natural_height as f32)),
            _ => None,
        }
    }

    fn effective_zoom_scale(&self, viewport: (f32, f32)) -> f32 {
        if let Some((nw, nh)) = self.active_bitmap_dimensions() {
            self.zoom.effective_scale(nw, nh, viewport.0, viewport.1)
        } else {
            self.zoom.effective_scale(1000.0, 1000.0, 1000.0, 1000.0)
        }
    }

    fn paper_zoom_factor(&self) -> f32 {
        match self.zoom {
            ZoomMode::Fit => 1.0,
            ZoomMode::Custom(scale) => scale.clamp(0.75, 1.75),
        }
    }

    fn zoom_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        let cur = self.effective_zoom_scale(self.viewer_viewport(window));
        self.zoom = self.zoom.zoom_in(cur);
        cx.notify();
    }

    fn zoom_out(&mut self, window: &Window, cx: &mut Context<Self>) {
        let cur = self.effective_zoom_scale(self.viewer_viewport(window));
        self.zoom = self.zoom.zoom_out(cur);
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let key_char = ev.keystroke.key_char.as_deref();

        if ctrl && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q")) {
            close_builtin_window(&self.store, catalog::PREVIEW_ID, window, cx);
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("f") {
            self.input_focus = InputFocus::Search;
            cx.notify();
            return;
        }
        if ctrl && (key.eq_ignore_ascii_case("o") || key.eq_ignore_ascii_case("l")) {
            self.path_bar_open = true;
            self.input_focus = InputFocus::Path;
            cx.notify();
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("b") {
            self.show_thumbnails = !self.show_thumbnails;
            cx.notify();
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("r") {
            self.refresh_recent_files(cx);
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("v") && self.input_focus != InputFocus::None {
            self.paste_clipboard_into_active_input(cx);
            return;
        }

        match self.input_focus {
            InputFocus::Path => {
                match apply_text_key(&mut self.path_input, ev) {
                    KeyEditResult::Changed => cx.notify(),
                    KeyEditResult::Submit => self.open_from_path_input(cx),
                    KeyEditResult::Escape => {
                        self.input_focus = InputFocus::None;
                        self.path_bar_open = false;
                        cx.notify();
                    }
                    KeyEditResult::Ignored => {}
                }
                return;
            }
            InputFocus::Search => {
                match apply_text_key(&mut self.search_query, ev) {
                    KeyEditResult::Changed => self.on_search_query_changed(cx),
                    KeyEditResult::Submit => {
                        self.trigger_pdf_doc_search(cx);
                        self.input_focus = InputFocus::None;
                        cx.notify();
                    }
                    KeyEditResult::Escape => {
                        self.input_focus = InputFocus::None;
                        cx.notify();
                    }
                    KeyEditResult::Ignored => {}
                }
                return;
            }
            InputFocus::None => {}
        }

        if key == "left" || key == "pageup" {
            self.step_pdf_page(-1, cx);
        } else if key == "right" || key == "pagedown" {
            self.step_pdf_page(1, cx);
        } else if key == "+" || key == "=" || key_char == Some("+") {
            self.zoom_in(window, cx);
        } else if key == "-" || key_char == Some("-") {
            self.zoom_out(window, cx);
        } else if key == "0" {
            self.zoom = ZoomMode::reset_actual();
            cx.notify();
        } else if key.eq_ignore_ascii_case("f") {
            self.zoom = ZoomMode::Fit;
            cx.notify();
        } else if key == "/" || key_char == Some("/") {
            self.input_focus = InputFocus::Search;
            cx.notify();
        } else if key == "escape" {
            if self.path_bar_open {
                self.path_bar_open = false;
                cx.notify();
            } else if !self.search_query.is_empty() {
                self.clear_search(cx);
            }
        }
    }

    fn search_compact_count(&self) -> Option<String> {
        if self.search_query.trim().is_empty() {
            return None;
        }
        match &self.content {
            PreviewContent::Text(txt) => Some(format!("{}", txt.total_match_count)),
            PreviewContent::Pdf(pdf) => {
                if pdf.searching_doc {
                    Some("…".into())
                } else if !pdf.doc_hits.is_empty() {
                    let total: usize = pdf.doc_hits.iter().map(|h| h.match_count).sum();
                    Some(format!("{total}"))
                } else {
                    let hits = preview::search_text_matches(&pdf.page_text, &self.search_query);
                    Some(format!("{}", preview::count_total_matches(&hits)))
                }
            }
            _ => None,
        }
    }

    /// Unified Top Toolbar (`40px` tall) — calm and sparse like macOS Preview.
    fn render_toolbar(
        &self,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bar_bg = if tokens.dark {
            0x121826F6
        } else {
            0xF7F9FCF8
        };
        let group_bg = if tokens.dark {
            0xFFFFFF0D
        } else {
            0x0F172A09
        };

        let multi_page_pdf = match &self.content {
            PreviewContent::Pdf(pdf) if pdf.info.metadata.pages > 1 => {
                Some((pdf.current_page.max(1), pdf.info.metadata.pages))
            }
            _ => None,
        };
        let pdf_view_mode = match &self.content {
            PreviewContent::Pdf(pdf) => Some(pdf.view_mode),
            _ => None,
        };

        let effective_scale = self.effective_zoom_scale(viewport);
        let zoom_label = self.zoom.percent_label(effective_scale);
        let search_focused = self.input_focus == InputFocus::Search;
        let search_count = self.search_compact_count();

        // Left: subtle [ 边栏 ] toggle + [ 打开… ] button
        let left_cluster = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(toolbar_btn(
                "preview-toggle-thumbs",
                "边栏",
                self.show_thumbnails,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.show_thumbnails = !this.show_thumbnails;
                    cx.notify();
                }),
            ))
            .child(toolbar_btn(
                "preview-open-path-pill",
                "打开…",
                self.path_bar_open,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.toggle_path_bar(cx);
                }),
            ));

        // Center: [ ‹  1 / N  › ] (multi-page PDFs only) + [ −  100%  + ]
        let center_cluster = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .children(multi_page_pdf.map(|(cur_page, total_pages)| {
                let can_prev = cur_page > 1;
                let can_next = cur_page < total_pages;
                div()
                    .h(px(26.0))
                    .px(px(2.0))
                    .rounded(px(6.5))
                    .bg(rgba(group_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(toolbar_step_btn(
                        "preview-page-prev",
                        "‹",
                        can_prev,
                        tokens,
                        cx.listener(|this, _, _, cx| this.step_pdf_page(-1, cx)),
                    ))
                    .child(
                        div()
                            .px(px(6.0))
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_secondary))
                            .whitespace_nowrap()
                            .child(format!("{cur_page} / {total_pages}")),
                    )
                    .child(toolbar_step_btn(
                        "preview-page-next",
                        "›",
                        can_next,
                        tokens,
                        cx.listener(|this, _, _, cx| this.step_pdf_page(1, cx)),
                    ))
            }))
            .child(
                div()
                    .h(px(26.0))
                    .px(px(2.0))
                    .rounded(px(6.5))
                    .bg(rgba(group_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(toolbar_step_btn(
                        "preview-zoom-out",
                        "−",
                        true,
                        tokens,
                        cx.listener(|this, _, window, cx| this.zoom_out(window, cx)),
                    ))
                    .child(
                        div()
                            .id("preview-zoom-reset")
                            .min_w(px(46.0))
                            .h(px(22.0))
                            .px(px(6.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .hover({
                                let hover = tokens.pill_hover_bg;
                                move |s| s.bg(rgba(hover))
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.zoom = if this.zoom.is_fit() {
                                    ZoomMode::reset_actual()
                                } else {
                                    ZoomMode::Fit
                                };
                                cx.notify();
                            }))
                            .child(zoom_label),
                    )
                    .child(toolbar_step_btn(
                        "preview-zoom-in",
                        "+",
                        true,
                        tokens,
                        cx.listener(|this, _, window, cx| this.zoom_in(window, cx)),
                    )),
            );

        // Right: [ 页面 | 文本 ] (PDFs only) + quiet "搜索" input (150px)
        let search_border = if search_focused {
            tokens.accent_text
        } else {
            tokens.hairline
        };
        let search_bg = if tokens.dark {
            0x0C111CFF
        } else {
            0xFFFFFFFF
        };

        let right_cluster = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .children(pdf_view_mode.map(|mode| {
                div()
                    .h(px(26.0))
                    .p(px(2.0))
                    .rounded(px(6.5))
                    .bg(rgba(group_bg))
                    .border_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(mini_seg_chip(
                        "preview-mode-page",
                        "页面",
                        mode == PdfViewMode::Rendered,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.set_pdf_view_mode(PdfViewMode::Rendered, cx);
                        }),
                    ))
                    .child(mini_seg_chip(
                        "preview-mode-text",
                        "文本",
                        mode == PdfViewMode::Text,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.set_pdf_view_mode(PdfViewMode::Text, cx);
                        }),
                    ))
            }))
            .child(
                div()
                    .w(px(150.0))
                    .h(px(26.0))
                    .px(px(9.0))
                    .rounded(px(6.5))
                    .bg(rgba(search_bg))
                    .border_1()
                    .border_color(rgba(search_border))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("preview-search-pill")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .cursor_pointer()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .text_color(rgba(if self.search_query.is_empty() && !search_focused {
                                tokens.text_muted
                            } else {
                                tokens.text_primary
                            }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_focus = InputFocus::Search;
                                cx.notify();
                            }))
                            .child(if search_focused {
                                format!("{}▏", truncate_tail(&self.search_query, 11))
                            } else if self.search_query.is_empty() {
                                "搜索".to_string()
                            } else {
                                truncate_tail(&self.search_query, 12)
                            }),
                    )
                    .children(search_count.map(|cnt| {
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .text_color(rgba(tokens.text_muted))
                            .child(cnt)
                    }))
                    .children((!self.search_query.is_empty()).then(|| {
                        div()
                            .id("preview-search-clear")
                            .flex_shrink_0()
                            .px(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .hover(|s| s.bg(rgba(0x88888822)))
                            .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx)))
                            .child("×")
                    })),
            );

        div()
            .w_full()
            .h(px(TOOLBAR_HEIGHT))
            .px(px(12.0))
            .bg(rgba(bar_bg))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(left_cluster)
            .child(center_cluster)
            .child(right_cluster)
            .into_any_element()
    }

    /// Quiet inline path bar below the toolbar when `[ 打开… ]` or `Ctrl+O` is active.
    fn render_path_drawer(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        let drawer_bg = if tokens.dark {
            0x101624FA
        } else {
            0xF3F6FAFB
        };
        let input_bg = if tokens.dark {
            0x0B0F18FF
        } else {
            0xFFFFFFFF
        };
        let focused = self.input_focus == InputFocus::Path;
        let border = if focused {
            tokens.accent_text
        } else {
            tokens.hairline
        };

        div()
            .w_full()
            .h(px(PATH_BAR_HEIGHT))
            .px(px(12.0))
            .bg(rgba(drawer_bg))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .id("preview-path-input")
                    .flex_1()
                    .min_w_0()
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded(px(6.5))
                    .bg(rgba(input_bg))
                    .border_1()
                    .border_color(rgba(border))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(11.5))
                    .text_color(rgba(if self.path_input.is_empty() && !focused {
                        tokens.text_muted
                    } else {
                        tokens.text_primary
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.input_focus = InputFocus::Path;
                        cx.notify();
                    }))
                    .child(if focused {
                        format!("{}▏", truncate_tail(&self.path_input, 76))
                    } else if self.path_input.is_empty() {
                        "输入文件路径".to_string()
                    } else {
                        truncate_tail(&self.path_input, 78)
                    }),
            )
            .child(action_button(
                "preview-path-submit",
                "打开",
                true,
                tokens,
                cx.listener(|this, _, _, cx| this.open_from_path_input(cx)),
            ))
            .child(action_button(
                "preview-path-close",
                "取消",
                false,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.path_bar_open = false;
                    if this.input_focus == InputFocus::Path {
                        this.input_focus = InputFocus::None;
                    }
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    /// Left Thumbnail Sidebar (`148px` wide) — clean miniature page/image cards + short filenames.
    fn render_thumbnail_sidebar(
        &self,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rail_bg = if tokens.dark {
            0x101522F5
        } else {
            0xF2F4F8F8
        };

        let is_multi_page_pdf = matches!(
            &self.content,
            PreviewContent::Pdf(pdf) if pdf.info.metadata.pages > 1
        );
        let effective_rail_mode = if is_multi_page_pdf {
            self.rail_mode
        } else {
            RailMode::Files
        };

        let cards: Vec<AnyElement> = match effective_rail_mode {
            RailMode::PdfPages => {
                if let PreviewContent::Pdf(pdf) = &self.content {
                    let total = pdf.info.metadata.pages.clamp(1, 60);
                    (1..=total)
                        .map(|page_no| {
                            let idx = (page_no - 1) as usize;
                            let active = page_no == pdf.current_page;
                            let live_thumb = if active {
                                pdf.page_image.as_ref().map(|b| b.image.clone())
                            } else {
                                None
                            };
                            self.render_pdf_page_thumb_card(
                                idx, page_no, active, live_thumb, tokens, cx,
                            )
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            }
            RailMode::Files => {
                if self.recent_files.is_empty() {
                    vec![
                        div()
                            .py(px(24.0))
                            .w_full()
                            .flex()
                            .justify_center()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .child(if self.scanning_recent {
                                "正在加载…"
                            } else {
                                "暂无文稿"
                            })
                            .into_any_element(),
                    ]
                } else {
                    self.recent_files
                        .iter()
                        .enumerate()
                        .map(|(idx, item)| self.render_file_thumb_card(idx, item, tokens, cx))
                        .collect()
                }
            }
        };

        let group_bg = if tokens.dark {
            0xFFFFFF0D
        } else {
            0x0F172A09
        };

        div()
            .w(px(THUMB_RAIL_WIDTH))
            .h_full()
            .bg(rgba(rail_bg))
            .border_r_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .flex_col()
            .children(is_multi_page_pdf.then(|| {
                div()
                    .w_full()
                    .px(px(10.0))
                    .pt(px(8.0))
                    .pb(px(4.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .p(px(2.0))
                            .rounded(px(6.5))
                            .bg(rgba(group_bg))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(mini_seg_chip(
                                "preview-rail-files",
                                "文稿",
                                effective_rail_mode == RailMode::Files,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.rail_mode = RailMode::Files;
                                    cx.notify();
                                }),
                            ))
                            .child(mini_seg_chip(
                                "preview-rail-pages",
                                "页面",
                                effective_rail_mode == RailMode::PdfPages,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.rail_mode = RailMode::PdfPages;
                                    cx.notify();
                                }),
                            )),
                    )
            }))
            .child(
                div()
                    .id("preview-contact-rail-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .px(px(10.0))
                    .py(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .children(cards),
            )
            .into_any_element()
    }

    fn render_file_thumb_card(
        &self,
        idx: usize,
        item: &PreviewFileItem,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.selected_path.as_ref() == Some(&item.path);
        let thumb_img = self.thumbnails.get(&item.path).cloned().or_else(|| {
            if active
                && let PreviewContent::Pdf(pdf) = &self.content
            {
                pdf.page_image.as_ref().map(|b| b.image.clone())
            } else {
                None
            }
        });

        let item_bg = if active {
            tokens.accent_fill
        } else {
            0x00000000
        };
        let mini_sheet_bg = if tokens.dark {
            0x1C2538FF
        } else {
            0xFFFFFFFF
        };
        let mini_border = if active {
            tokens.accent_text
        } else {
            sheet_border_color(tokens.dark)
        };
        let rule_strong = if tokens.dark {
            0x94A3B85A
        } else {
            0x3341553D
        };
        let rule_soft = if tokens.dark {
            0x94A3B82B
        } else {
            0x64748B22
        };
        let hover_bg = tokens.pill_hover_bg;
        let path_click = item.path.clone();

        let preview_frame: AnyElement = if let Some(render_img) = thumb_img {
            let is_photo = item.kind == PreviewKind::Image;
            div()
                .w(px(if is_photo { 100.0 } else { 58.0 }))
                .h(px(74.0))
                .p(px(2.5))
                .rounded(px(if is_photo { 5.0 } else { 3.5 }))
                .bg(rgba(mini_sheet_bg))
                .border_1()
                .border_color(rgba(mini_border))
                .shadow(mini_thumb_shadows(tokens.dark))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(render_img)
                        .w_full()
                        .h_full()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element()
        } else if item.kind == PreviewKind::Image {
            div()
                .w(px(94.0))
                .h(px(66.0))
                .p(px(6.0))
                .rounded(px(5.0))
                .bg(rgba(mini_sheet_bg))
                .border_1()
                .border_color(rgba(mini_border))
                .shadow(mini_thumb_shadows(tokens.dark))
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .w(px(10.0))
                        .h(px(10.0))
                        .rounded_full()
                        .bg(rgba(rule_strong)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(18.0))
                        .rounded(px(3.0))
                        .bg(rgba(rule_soft)),
                )
                .into_any_element()
        } else {
            div()
                .w(px(58.0))
                .h(px(76.0))
                .p(px(8.0))
                .rounded(px(3.5))
                .bg(rgba(mini_sheet_bg))
                .border_1()
                .border_color(rgba(mini_border))
                .shadow(mini_thumb_shadows(tokens.dark))
                .flex()
                .flex_col()
                .gap(px(4.5))
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(3.0))
                        .rounded_full()
                        .bg(rgba(rule_strong)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w(px(34.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w(px(30.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w(px(36.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .into_any_element()
        };

        div()
            .id(("preview-thumb-card", idx))
            .w_full()
            .px(px(6.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(rgba(item_bg))
            .hover(move |s| {
                if active {
                    s
                } else {
                    s.bg(rgba(hover_bg))
                }
            })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_path(path_click.clone(), cx);
            }))
            .child(preview_frame)
            .child(
                div()
                    .max_w_full()
                    .text_size(px(11.5))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(rgba(if active {
                        tokens.accent_text
                    } else {
                        tokens.text_primary
                    }))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(truncate_chars(&item.name, 16)),
            )
            .into_any_element()
    }

    fn render_pdf_page_thumb_card(
        &self,
        idx: usize,
        page_no: u32,
        active: bool,
        live_thumb: Option<Arc<RenderImage>>,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item_bg = if active {
            tokens.accent_fill
        } else {
            0x00000000
        };
        let mini_sheet_bg = if tokens.dark {
            0x1C2538FF
        } else {
            0xFFFFFFFF
        };
        let mini_border = if active {
            tokens.accent_text
        } else {
            sheet_border_color(tokens.dark)
        };
        let rule_strong = if tokens.dark {
            0x94A3B85A
        } else {
            0x3341553D
        };
        let rule_soft = if tokens.dark {
            0x94A3B82B
        } else {
            0x64748B22
        };
        let hover_bg = tokens.pill_hover_bg;

        let inner: AnyElement = if let Some(bmp) = live_thumb {
            div()
                .w(px(58.0))
                .h(px(76.0))
                .p(px(2.0))
                .rounded(px(3.5))
                .bg(rgba(0xFFFFFFFF))
                .border_1()
                .border_color(rgba(mini_border))
                .shadow(mini_thumb_shadows(tokens.dark))
                .child(img(bmp).w_full().h_full().object_fit(ObjectFit::Contain))
                .into_any_element()
        } else {
            div()
                .w(px(58.0))
                .h(px(76.0))
                .p(px(8.0))
                .rounded(px(3.5))
                .bg(rgba(mini_sheet_bg))
                .border_1()
                .border_color(rgba(mini_border))
                .shadow(mini_thumb_shadows(tokens.dark))
                .flex()
                .flex_col()
                .gap(px(4.5))
                .child(
                    div()
                        .w(px(26.0))
                        .h(px(3.0))
                        .rounded_full()
                        .bg(rgba(rule_strong)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w(px(34.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .child(
                    div()
                        .w(px(30.0))
                        .h(px(2.5))
                        .rounded_full()
                        .bg(rgba(rule_soft)),
                )
                .into_any_element()
        };

        div()
            .id(("preview-page-card", idx))
            .w_full()
            .px(px(6.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(rgba(item_bg))
            .hover(move |s| if active { s } else { s.bg(rgba(hover_bg)) })
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.go_to_pdf_page(page_no, cx);
            }))
            .child(inner)
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(rgba(if active {
                        tokens.accent_text
                    } else {
                        tokens.text_secondary
                    }))
                    .child(format!("{page_no}")),
            )
            .into_any_element()
    }

    /// Center Neutral Studio Gray Mat (`0xEBEEF3FF` light / `0x0C1018FF` dark)
    /// containing the elevated A4 Document Sheet or clean image frame.
    fn render_studio_stage(
        &self,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mat_bg = if tokens.dark {
            STUDIO_MAT_DARK
        } else {
            STUDIO_MAT_LIGHT
        };

        let stage_inner: AnyElement = match &self.content {
            PreviewContent::Empty => self.render_empty_stage(tokens, cx),
            PreviewContent::Loading => {
                self.render_notice_sheet("正在加载…", None, None, tokens, cx)
            }
            PreviewContent::Image(loaded) => {
                self.render_image_stage(loaded, tokens, viewport, cx)
            }
            PreviewContent::Pdf(pdf) => self.render_pdf_stage(pdf, tokens, viewport, cx),
            PreviewContent::Text(txt) => self.render_text_paper_stage(txt, tokens, cx),
            PreviewContent::Unsupported {
                path,
                file_size,
                reason,
            } => {
                let detail = format!("{} · {}", reason, files::format_bytes(*file_size));
                self.render_notice_sheet(
                    &file_name_label(path),
                    Some(&detail),
                    Some("外部打开"),
                    tokens,
                    cx,
                )
            }
            PreviewContent::Error { path, message } => self.render_notice_sheet(
                &file_name_label(path),
                Some(message),
                Some("外部打开"),
                tokens,
                cx,
            ),
        };

        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .h_full()
            .bg(rgba(mat_bg))
            .flex()
            .flex_col()
            .child(stage_inner)
            .into_any_element()
    }

    fn render_empty_stage(&self, tokens: &ThemeTokens, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_muted))
                    .child("未选择文稿"),
            )
            .child(action_button(
                "preview-empty-open",
                "打开…",
                false,
                tokens,
                cx.listener(|this, _, _, cx| this.toggle_path_bar(cx)),
            ))
            .into_any_element()
    }

    fn render_notice_sheet(
        &self,
        heading: &str,
        detail: Option<&str>,
        external_btn_label: Option<&'static str>,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sheet_bg = if tokens.dark {
            SHEET_BG_DARK
        } else {
            SHEET_BG_LIGHT
        };
        let sheet_border = sheet_border_color(tokens.dark);

        div()
            .id("preview-status-stage-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p(px(32.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(440.0))
                    .rounded(px(PAPER_RADIUS))
                    .bg(rgba(sheet_bg))
                    .border_1()
                    .border_color(rgba(sheet_border))
                    .shadow(paper_sheet_shadows(tokens.dark))
                    .p(px(28.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child(heading.to_string()),
                    )
                    .children(detail.map(|body| {
                        div()
                            .text_size(px(12.0))
                            .text_color(rgba(tokens.text_muted))
                            .child(body.to_string())
                    }))
                    .children(external_btn_label.map(|label| {
                        div().pt(px(4.0)).flex().child(action_button(
                            "preview-status-external-open",
                            label,
                            false,
                            tokens,
                            cx.listener(|this, _, _, cx| this.open_current_externally(cx)),
                        ))
                    })),
            )
            .into_any_element()
    }

    /// Clean elevated image frame on the neutral studio gray mat (pure image content only).
    fn render_image_stage(
        &self,
        loaded: &LoadedImage,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(bmp) = &loaded.bitmap else {
            let err_text = loaded
                .decode_error
                .clone()
                .unwrap_or_else(|| "暂不支持此图像编码".into());
            let mut parts = vec![loaded.info.format.clone()];
            if let Some(dim) = loaded.info.dimensions_label() {
                parts.push(dim);
            }
            parts.push(files::format_bytes(loaded.info.file_size));
            let detail = format!("{} · {}", err_text, parts.join(" · "));
            return self.render_notice_sheet(
                &file_name_label(&loaded.info.path),
                Some(&detail),
                Some("外部打开"),
                tokens,
                cx,
            );
        };

        let scale = self.zoom.effective_scale(
            bmp.natural_width as f32,
            bmp.natural_height as f32,
            viewport.0,
            viewport.1,
        );
        let disp_w = (bmp.natural_width as f32 * scale).round().max(24.0);
        let disp_h = (bmp.natural_height as f32 * scale).round().max(24.0);
        let sheet_bg = if tokens.dark {
            SHEET_BG_DARK
        } else {
            SHEET_BG_LIGHT
        };
        let sheet_border = sheet_border_color(tokens.dark);
        let overflows = disp_w + 32.0 > viewport.0 || disp_h + 32.0 > viewport.1;

        let image_frame = div()
            .flex_shrink_0()
            .rounded(px(PHOTO_RADIUS))
            .bg(rgba(sheet_bg))
            .border_1()
            .border_color(rgba(sheet_border))
            .shadow(paper_sheet_shadows(tokens.dark))
            .p(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(bmp.image.clone())
                    .w(px(disp_w))
                    .h(px(disp_h))
                    .object_fit(ObjectFit::Contain),
            );

        let mut scroller = div()
            .id("preview-loupe-stage-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .overflow_scroll()
            .p(px(28.0))
            .flex();
        scroller = if overflows && !self.zoom.is_fit() {
            scroller.items_start().justify_start()
        } else {
            scroller.items_center().justify_center()
        };

        scroller.child(image_frame).into_any_element()
    }

    /// Elevated A4 PDF Stage — pure rendered page sheet or pure extracted text sheet.
    fn render_pdf_stage(
        &self,
        pdf: &LoadedPdf,
        tokens: &ThemeTokens,
        viewport: (f32, f32),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut container = div().flex_1().min_h_0().w_full().flex().flex_col();

        if !self.search_query.trim().is_empty() && !pdf.doc_hits.is_empty() {
            let strip_bg = if tokens.dark {
                0x131A29F2
            } else {
                0xF8FAFCF2
            };
            container = container.child(
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(5.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .bg(rgba(strip_bg))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.0))
                    .children(pdf.doc_hits.iter().take(12).enumerate().map(|(idx, hit)| {
                        let page = hit.page;
                        let is_current = page == pdf.current_page;
                        mini_seg_chip(
                            ("preview-pdf-hit", idx),
                            format!("第 {page} 页"),
                            is_current,
                            tokens,
                            cx.listener(move |this, _, _, cx| {
                                this.go_to_pdf_page(page, cx);
                            }),
                        )
                    })),
            );
        }

        if pdf.page_loading {
            return container
                .child(self.render_notice_sheet("正在加载页面…", None, None, tokens, cx))
                .into_any_element();
        }

        let sheet_bg = if tokens.dark {
            SHEET_BG_DARK
        } else {
            SHEET_BG_LIGHT
        };
        let sheet_border = sheet_border_color(tokens.dark);

        match pdf.view_mode {
            PdfViewMode::Rendered => {
                if let Some(bmp) = &pdf.page_image {
                    let scale = self.zoom.effective_scale(
                        bmp.natural_width as f32,
                        bmp.natural_height as f32,
                        viewport.0,
                        viewport.1,
                    );
                    let disp_w = (bmp.natural_width as f32 * scale).round().max(160.0);
                    let disp_h = (bmp.natural_height as f32 * scale).round().max(160.0);
                    let overflows_x = disp_w + 32.0 > viewport.0;

                    let pdf_sheet = div()
                        .flex_shrink_0()
                        .rounded(px(PAPER_RADIUS))
                        .bg(rgba(0xFFFFFFFF))
                        .border_1()
                        .border_color(rgba(sheet_border))
                        .shadow(paper_sheet_shadows(tokens.dark))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            img(bmp.image.clone())
                                .w(px(disp_w))
                                .h(px(disp_h))
                                .object_fit(ObjectFit::Contain),
                        );

                    let mut scroller = div()
                        .id("preview-pdf-render-scroll")
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .w_full()
                        .overflow_scroll()
                        .p(px(28.0))
                        .flex()
                        .items_start();
                    scroller = if overflows_x && !self.zoom.is_fit() {
                        scroller.justify_start()
                    } else {
                        scroller.justify_center()
                    };

                    container.child(scroller.child(pdf_sheet)).into_any_element()
                } else {
                    let err_msg = pdf
                        .render_error
                        .clone()
                        .unwrap_or_else(|| "页面光栅渲染不可用".into());
                    container
                        .child(
                            div()
                                .id("preview-pdf-fallback-scroll")
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_y_scroll()
                                .p(px(32.0))
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .w_full()
                                        .max_w(px(440.0))
                                        .rounded(px(PAPER_RADIUS))
                                        .bg(rgba(sheet_bg))
                                        .border_1()
                                        .border_color(rgba(sheet_border))
                                        .shadow(paper_sheet_shadows(tokens.dark))
                                        .p(px(28.0))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child("无法渲染页面"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(rgba(tokens.text_muted))
                                                .child(err_msg),
                                        )
                                        .child(
                                            div()
                                                .pt(px(4.0))
                                                .flex()
                                                .gap(px(8.0))
                                                .child(action_button(
                                                    "preview-pdf-fallback-text",
                                                    "查看文本",
                                                    true,
                                                    tokens,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.set_pdf_view_mode(
                                                            PdfViewMode::Text,
                                                            cx,
                                                        );
                                                    }),
                                                ))
                                                .child(action_button(
                                                    "preview-pdf-fallback-ext",
                                                    "外部打开",
                                                    false,
                                                    tokens,
                                                    cx.listener(|this, _, _, cx| {
                                                        this.open_current_externally(cx);
                                                    }),
                                                )),
                                        ),
                                ),
                        )
                        .into_any_element()
                }
            }
            PdfViewMode::Text => {
                let query = self.search_query.trim();
                let page_hits = preview::search_text_matches(&pdf.page_text, query);
                let matched_lines: HashSet<usize> =
                    page_hits.iter().map(|h| h.line_number).collect();
                let font_scale = self.paper_zoom_factor();
                let sheet_max_w = (PAPER_MAX_WIDTH * font_scale.max(1.0)).min(940.0);

                let body_el: AnyElement = if let Some(err) = &pdf.text_error {
                    div()
                        .py(px(24.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child(err.clone())
                        .into_any_element()
                } else if pdf.page_text.trim().is_empty() {
                    div()
                        .py(px(24.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("此页面无内嵌文本")
                        .into_any_element()
                } else {
                    let lines: Vec<&str> = pdf.page_text.lines().collect();
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .children(lines.into_iter().enumerate().map(|(idx, line)| {
                            let line_no = idx + 1;
                            let is_hit = matched_lines.contains(&line_no);
                            render_plain_text_line(
                                ("preview-pdf-line", idx),
                                line,
                                query,
                                is_hit,
                                font_scale,
                                tokens,
                            )
                        }))
                        .into_any_element()
                };

                let a4_sheet = div()
                    .w_full()
                    .max_w(px(sheet_max_w))
                    .min_h(px(480.0))
                    .rounded(px(PAPER_RADIUS))
                    .bg(rgba(sheet_bg))
                    .border_1()
                    .border_color(rgba(sheet_border))
                    .shadow(paper_sheet_shadows(tokens.dark))
                    .p(px(36.0))
                    .flex()
                    .flex_col()
                    .child(body_el);

                container
                    .child(
                        div()
                            .id("preview-pdf-text-scroll")
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_y_scroll()
                            .p(px(28.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(a4_sheet),
                    )
                    .into_any_element()
            }
        }
    }

    /// Elevated A4 Document Sheet (`rounded(6px)`, `36px` padding, `max_w(720px)`)
    /// rendering pure document content with zero metadata chrome inside the paper.
    fn render_text_paper_stage(
        &self,
        txt: &LoadedText,
        tokens: &ThemeTokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sheet_bg = if tokens.dark {
            SHEET_BG_DARK
        } else {
            SHEET_BG_LIGHT
        };
        let sheet_border = sheet_border_color(tokens.dark);
        let query = self.search_query.trim();
        let is_markdown = txt.doc.kind == PreviewKind::Markdown;
        let font_scale = self.paper_zoom_factor();
        let sheet_max_w = (PAPER_MAX_WIDTH * font_scale.max(1.0)).min(940.0);

        let total_lines = txt.lines.len();
        let shown_count = total_lines.min(txt.visible_limit);
        let remaining = total_lines.saturating_sub(shown_count);

        let mut line_in_fence = vec![false; total_lines];
        let mut line_is_fence_delim = vec![false; total_lines];
        if is_markdown {
            let mut inside = false;
            for (i, raw) in txt.lines.iter().enumerate() {
                let t = raw.trim_start();
                if t.starts_with("```") || t.starts_with("~~~") {
                    line_is_fence_delim[i] = true;
                    inside = !inside;
                } else {
                    line_in_fence[i] = inside;
                }
            }
        }

        let is_kv_sheet = !is_markdown && looks_like_key_value_doc(&txt.lines);

        let body_rows: Vec<AnyElement> = if shown_count == 0 {
            vec![
                div()
                    .py(px(24.0))
                    .text_size(px(12.5))
                    .text_color(rgba(tokens.text_muted))
                    .child("空白文稿")
                    .into_any_element(),
            ]
        } else {
            (0..shown_count)
                .map(|line_idx| {
                    let line_no = line_idx + 1;
                    let is_hit = !query.is_empty() && txt.matched_line_numbers.contains(&line_no);
                    render_typeset_page_line(
                        ("preview-page-line", line_idx),
                        &txt.lines[line_idx],
                        query,
                        is_hit,
                        is_markdown,
                        is_kv_sheet,
                        line_in_fence[line_idx],
                        line_is_fence_delim[line_idx],
                        font_scale,
                        tokens,
                    )
                    .into_any_element()
                })
                .collect()
        };

        let a4_sheet = div()
            .w_full()
            .max_w(px(sheet_max_w))
            .min_h(px(490.0))
            .rounded(px(PAPER_RADIUS))
            .bg(rgba(sheet_bg))
            .border_1()
            .border_color(rgba(sheet_border))
            .shadow(paper_sheet_shadows(tokens.dark))
            .p(px(36.0))
            .flex()
            .flex_col()
            .gap(px(3.5))
            .children(body_rows)
            .children((remaining > 0).then(|| {
                div().pt(px(16.0)).flex().justify_center().child(
                    action_button(
                        "preview-text-load-more",
                        "显示更多",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            if let PreviewContent::Text(loaded) = &mut this.content {
                                loaded.visible_limit += VISIBLE_LINES_STEP;
                                cx.notify();
                            }
                        }),
                    ),
                )
            }));

        div()
            .id("preview-paper-stage-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p(px(28.0))
            .flex()
            .flex_col()
            .items_center()
            .child(a4_sheet)
            .into_any_element()
    }
}

impl Focusable for PreviewApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_preview_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<PreviewApp>>> {
    open_standard_window(
        "预览",
        "tandem-preview",
        WINDOW_WIDTH,
        WINDOW_HEIGHT,
        move |window, cx| PreviewApp::new(store, window, cx),
        cx,
    )
}

impl Render for PreviewApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls = state.window_controls_style();
        let store_close = self.store.clone();
        let viewport = self.viewer_viewport(window);

        let header_title = match &self.selected_path {
            Some(path) => file_name_label(path),
            None => "预览".to_string(),
        };

        let body = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(self.render_toolbar(&tokens, viewport, cx))
            .children(
                self.path_bar_open
                    .then(|| self.render_path_drawer(&tokens, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .children(
                        self.show_thumbnails
                            .then(|| self.render_thumbnail_sidebar(&tokens, cx)),
                    )
                    .child(self.render_studio_stage(&tokens, viewport, cx)),
            )
            .into_any_element();

        single_canvas_shell(
            window,
            "preview",
            header_title,
            controls,
            &tokens,
            None,
            body,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::PREVIEW_ID, window, cx)
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

/// Discover recent user files first (`~/Documents`, `~/Pictures`, `~/Downloads`),
/// append built-in previewable sample documents (`README.md`, sample icon PNG, `/etc/os-release`)
/// deduplicated by canonical path, and pre-decode miniature thumbnails for image items.
fn discover_files_with_samples_and_thumbs() -> RecentScanResult {
    let mut items = preview::discover_recent_preview_files(48);
    let mut seen: HashSet<PathBuf> = items
        .iter()
        .map(|item| canonical_or_raw(&item.path))
        .collect();

    for (source_label, candidate) in builtin_sample_candidates() {
        if !candidate.is_file() {
            continue;
        }
        let canon = canonical_or_raw(&candidate);
        if !seen.insert(canon) {
            continue;
        }
        let kind = classify_file_kind(&candidate);
        if !kind.is_previewable() {
            continue;
        }
        let size = std::fs::metadata(&candidate).map_or(0, |m| m.len());
        let name = file_name_label(&candidate);
        items.push(PreviewFileItem {
            name,
            path: candidate,
            kind,
            size,
            modified_secs: 0,
            source_dir: source_label.to_string(),
        });
    }

    let mut thumbnails = HashMap::new();
    let mut decoded_count = 0usize;
    for item in &items {
        if decoded_count >= MAX_THUMB_DECODE_FILES {
            break;
        }
        if item.kind == PreviewKind::Image
            && let Ok(thumb) = decode_thumbnail_image(&item.path)
        {
            thumbnails.insert(item.path.clone(), thumb);
            decoded_count += 1;
        }
    }

    RecentScanResult { items, thumbnails }
}

fn builtin_sample_candidates() -> Vec<(&'static str, PathBuf)> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors().take(6) {
            roots.push(anc.to_path_buf());
            roots.push(anc.join("tandem-os"));
        }
    }
    let home = files::home_dir();
    roots.push(home.join("workspace/tandem-linux/tandem-os"));
    roots.push(home.join("tandem-os"));
    if let Some(manifest_repo) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4) {
        roots.push(manifest_repo.to_path_buf());
    }

    let mut out = Vec::new();
    if let Some(readme) = first_existing(&roots, "README.md") {
        out.push(("示例", readme));
    }
    if let Some(arch) = first_existing(&roots, "ARCHITECTURE.md") {
        out.push(("示例", arch));
    }
    if let Some(icon_png) = first_existing(&roots, "apps/shell/assets/icons/launcher.png")
        .or_else(|| first_existing(&roots, "apps/shell/assets/icons/files.png"))
    {
        out.push(("图像", icon_png));
    } else {
        let deb_logo = PathBuf::from("/usr/share/pixmaps/debian-logo.png");
        if deb_logo.is_file() {
            out.push(("图像", deb_logo));
        }
    }

    let os_release = PathBuf::from("/etc/os-release");
    if os_release.is_file() {
        out.push(("系统", os_release));
    } else {
        let usr_os_release = PathBuf::from("/usr/lib/os-release");
        if usr_os_release.is_file() {
            out.push(("系统", usr_os_release));
        }
    }

    out
}

fn first_existing(roots: &[PathBuf], rel: &str) -> Option<PathBuf> {
    roots
        .iter()
        .map(|r| r.join(rel))
        .find(|candidate| candidate.is_file())
}

fn canonical_or_raw(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Classify a file path using `PreviewKind::from_path` first, with a safe UTF-8 text
/// fallback for extensionless system/project documents such as `/etc/os-release` or `LICENSE`.
fn classify_file_kind(path: &Path) -> PreviewKind {
    let by_ext = PreviewKind::from_path(path);
    if by_ext != PreviewKind::Unsupported {
        return by_ext;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "os-release"
                | "lsb-release"
                | "hostname"
                | "hosts"
                | "fstab"
                | "issue"
                | "motd"
                | "readme"
                | "license"
                | "copying"
                | "makefile"
                | "dockerfile"
                | "containerfile"
                | "justfile"
        ) {
            return PreviewKind::Text;
        }
    }
    if let Ok(file) = File::open(path) {
        let mut sample = Vec::with_capacity(512);
        if file.take(512).read_to_end(&mut sample).is_ok()
            && !sample.is_empty()
            && !sample.contains(&0)
            && std::str::from_utf8(&sample).is_ok()
        {
            return PreviewKind::Text;
        }
    }
    PreviewKind::Unsupported
}

fn load_preview_content(path: &Path, active_query: &str) -> PreviewContent {
    if !path.exists() {
        return PreviewContent::Error {
            path: path.to_path_buf(),
            message: "找不到此文件".into(),
        };
    }
    if path.is_dir() {
        return PreviewContent::Error {
            path: path.to_path_buf(),
            message: "所选路径为文件夹".into(),
        };
    }

    let kind = classify_file_kind(path);
    match kind {
        PreviewKind::Pdf => match preview::inspect_pdf(path) {
            Ok(info) => {
                let page1 = load_pdf_page(path, 1);
                let (page_image, render_error, view_mode) = match page1.bitmap {
                    Ok(bmp) => (Some(bmp), None, PdfViewMode::Rendered),
                    Err(err) => (None, Some(err), PdfViewMode::Text),
                };
                let (page_text, text_error) = match page1.text {
                    Ok(txt) => (txt, None),
                    Err(err) => (String::new(), Some(err)),
                };
                PreviewContent::Pdf(LoadedPdf {
                    info,
                    current_page: 1,
                    view_mode,
                    page_image,
                    page_text,
                    render_error,
                    text_error,
                    page_loading: false,
                    doc_hits: Vec::new(),
                    searching_doc: false,
                })
            }
            Err(message) => PreviewContent::Error {
                path: path.to_path_buf(),
                message,
            },
        },
        PreviewKind::Image => match preview::inspect_image(path) {
            Ok(mut info) => match decode_image_file(path) {
                Ok(bmp) => {
                    if info.width.is_none() || info.height.is_none() {
                        info.width = Some(bmp.natural_width);
                        info.height = Some(bmp.natural_height);
                    }
                    PreviewContent::Image(LoadedImage {
                        info,
                        bitmap: Some(bmp),
                        decode_error: None,
                    })
                }
                Err(err) => PreviewContent::Image(LoadedImage {
                    info,
                    bitmap: None,
                    decode_error: Some(err),
                }),
            },
            Err(message) => PreviewContent::Error {
                path: path.to_path_buf(),
                message,
            },
        },
        PreviewKind::Markdown | PreviewKind::Text => match preview::read_text_document(path) {
            Ok(mut doc) => {
                if doc.kind == PreviewKind::Unsupported {
                    doc.kind = kind;
                }
                let lines = doc.content.lines().map(String::from).collect();
                let mut loaded = LoadedText {
                    doc,
                    lines,
                    visible_limit: INITIAL_VISIBLE_LINES,
                    matched_line_numbers: HashSet::new(),
                    total_match_count: 0,
                };
                recompute_text_matches(&mut loaded, active_query);
                PreviewContent::Text(loaded)
            }
            Err(message) => PreviewContent::Error {
                path: path.to_path_buf(),
                message,
            },
        },
        PreviewKind::Unsupported => {
            let file_size = std::fs::metadata(path).map_or(0, |m| m.len());
            PreviewContent::Unsupported {
                path: path.to_path_buf(),
                file_size,
                reason: "暂不支持此文件格式".into(),
            }
        }
    }
}

fn load_pdf_page(path: &Path, page: u32) -> PdfPagePayload {
    let bitmap = preview::render_pdf_page_to_png_bytes(path, page)
        .and_then(|bytes| decode_png_bytes(&bytes));
    let text = preview::extract_pdf_page_text(path, page);
    PdfPagePayload { bitmap, text }
}

fn recompute_text_matches(loaded: &mut LoadedText, query: &str) {
    let hits = preview::search_text_matches(&loaded.doc.content, query);
    loaded.total_match_count = preview::count_total_matches(&hits);
    loaded.matched_line_numbers = hits.into_iter().map(|h| h.line_number).collect();
}

fn dynamic_to_bitmap(img: DynamicImage, max_dim: u32) -> DecodedBitmap {
    let rgba = img.to_rgba8();
    let (natural_width, natural_height) = rgba.dimensions();
    let render_rgba = if natural_width > max_dim || natural_height > max_dim {
        let scale =
            (max_dim as f32 / natural_width as f32).min(max_dim as f32 / natural_height as f32);
        let nw = ((natural_width as f32 * scale).round() as u32).max(1);
        let nh = ((natural_height as f32 * scale).round() as u32).max(1);
        image::imageops::resize(&rgba, nw, nh, FilterType::Triangle)
    } else {
        rgba
    };
    DecodedBitmap {
        image: rgba_to_render_image(render_rgba),
        natural_width,
        natural_height,
    }
}

fn decode_thumbnail_image(path: &Path) -> Result<Arc<RenderImage>, String> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return decode_svg_file(path, THUMB_MAX_DIM as f32).map(|b| b.image);
    }
    let decoded = image::open(path).map_err(|e| e.to_string())?;
    Ok(dynamic_to_bitmap(decoded, THUMB_MAX_DIM).image)
}

fn decode_png_bytes(bytes: &[u8]) -> Result<DecodedBitmap, String> {
    let decoded =
        image::load_from_memory(bytes).map_err(|e| format!("解码 PDF 渲染页失败：{e}"))?;
    Ok(dynamic_to_bitmap(decoded, MAX_PREVIEW_TEXTURE_DIM))
}

fn decode_image_file(path: &Path) -> Result<DecodedBitmap, String> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return decode_svg_file(path, 1400.0);
    }
    let decoded = image::open(path).map_err(|e| format!("无法解码图像：{e}"))?;
    Ok(dynamic_to_bitmap(decoded, MAX_PREVIEW_TEXTURE_DIM))
}

fn decode_svg_file(path: &Path, max_target_side: f32) -> Result<DecodedBitmap, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("无法读取 SVG 文件：{e}"))?;
    if meta.len() > MAX_SVG_FILE_BYTES {
        return Err("SVG 文件超过 4 MB".into());
    }
    let svg = std::fs::read_to_string(path).map_err(|e| format!("读取 SVG 失败：{e}"))?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).map_err(|e| format!("解析 SVG 失败：{e}"))?;
    let tree_size = tree.size();
    let base_w = tree_size.width();
    let base_h = tree_size.height();
    if base_w <= 0.0 || base_h <= 0.0 {
        return Err("SVG 尺寸无效".into());
    }
    let max_side = base_w.max(base_h);
    let min_side = max_target_side.min(256.0);
    let scale = if max_side > max_target_side {
        max_target_side / max_side
    } else if max_side < min_side {
        min_side / max_side
    } else {
        1.0
    };
    let px_w = ((base_w * scale).round() as u32).max(1);
    let px_h = ((base_h * scale).round() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px_w, px_h)
        .ok_or_else(|| "创建 SVG 缓冲区失败".to_string())?;
    let transform =
        resvg::tiny_skia::Transform::from_scale(px_w as f32 / base_w, px_h as f32 / base_h);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut out = RgbaImage::new(px_w, px_h);
    for (dst, src) in out.pixels_mut().zip(pixmap.pixels()) {
        let a = src.alpha();
        if a == 0 {
            dst.0 = [0, 0, 0, 0];
        } else {
            let af = a as f32;
            let r = ((src.red() as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
            let g = ((src.green() as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
            let b = ((src.blue() as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
            dst.0 = [b, g, r, a];
        }
    }
    Ok(DecodedBitmap {
        image: Arc::new(RenderImage::new([Frame::new(out)])),
        natural_width: base_w.round().max(1.0) as u32,
        natural_height: base_h.round().max(1.0) as u32,
    })
}

/// Clean typeset line renderer for A4 paper documents (Markdown and structured/plain text).
#[allow(clippy::too_many_arguments)]
fn render_typeset_page_line(
    id: impl Into<ElementId>,
    raw_line: &str,
    query: &str,
    is_hit: bool,
    is_markdown: bool,
    is_kv_sheet: bool,
    in_code_fence: bool,
    is_fence_delim: bool,
    font_scale: f32,
    tokens: &ThemeTokens,
) -> Stateful<Div> {
    let hit_row_bg = if is_hit {
        if tokens.dark {
            0xFACC1524
        } else {
            0xFEF08A66
        }
    } else {
        0x00000000
    };

    if is_markdown && is_fence_delim {
        return div().id(id).w_full().h(px(3.0));
    }

    if is_markdown && in_code_fence {
        let code_bg = if is_hit {
            hit_row_bg
        } else if tokens.dark {
            0x0D1320DD
        } else {
            0xF4F6F9FF
        };
        let expanded = raw_line.replace('\t', "    ");
        return div()
            .id(id)
            .w_full()
            .px(px(12.0))
            .py(px(2.5))
            .rounded(px(4.0))
            .bg(rgba(code_bg))
            .child(render_highlighted_span(
                &expanded,
                query,
                is_hit,
                11.5 * font_scale,
                FontWeight::NORMAL,
                tokens.text_primary,
                tokens,
            ));
    }

    if is_kv_sheet
        && let Some((k, v)) = parse_kv_line(raw_line)
    {
        return div()
            .id(id)
            .w_full()
            .px(px(6.0))
            .py(px(6.0))
            .rounded(px(4.0))
            .bg(rgba(hit_row_bg))
            .border_b_1()
            .border_color(rgba(tokens.hairline))
            .flex()
            .items_start()
            .gap(px(16.0))
            .child(
                div()
                    .w(px(164.0))
                    .flex_shrink_0()
                    .child(render_highlighted_span(
                        k,
                        query,
                        is_hit,
                        11.5 * font_scale,
                        FontWeight::MEDIUM,
                        tokens.text_muted,
                        tokens,
                    )),
            )
            .child(div().flex_1().min_w_0().child(render_highlighted_span(
                v,
                query,
                is_hit,
                12.5 * font_scale,
                FontWeight::NORMAL,
                tokens.text_primary,
                tokens,
            )));
    }

    let trimmed = raw_line.trim_start();
    if is_markdown && (trimmed == "---" || trimmed == "***" || trimmed == "___") {
        return div()
            .id(id)
            .w_full()
            .py(px(8.0))
            .child(div().w_full().h(px(1.0)).bg(rgba(tokens.hairline)));
    }

    if is_markdown {
        if let Some(h1) = trimmed.strip_prefix("# ") {
            let cleaned = format_markdown_inline_for_page(h1);
            return div()
                .id(id)
                .w_full()
                .pt(px(4.0))
                .pb(px(8.0))
                .mb(px(4.0))
                .px(px(4.0))
                .rounded(px(4.0))
                .bg(rgba(hit_row_bg))
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .child(render_highlighted_span(
                    &cleaned,
                    query,
                    is_hit,
                    18.5 * font_scale,
                    FontWeight::BOLD,
                    tokens.text_primary,
                    tokens,
                ));
        }
        if let Some(h2) = trimmed.strip_prefix("## ") {
            let cleaned = format_markdown_inline_for_page(h2);
            return div()
                .id(id)
                .w_full()
                .pt(px(10.0))
                .pb(px(3.0))
                .px(px(4.0))
                .rounded(px(4.0))
                .bg(rgba(hit_row_bg))
                .child(render_highlighted_span(
                    &cleaned,
                    query,
                    is_hit,
                    15.0 * font_scale,
                    FontWeight::SEMIBOLD,
                    tokens.text_primary,
                    tokens,
                ));
        }
        if let Some(h3) = trimmed.strip_prefix("### ") {
            let cleaned = format_markdown_inline_for_page(h3);
            return div()
                .id(id)
                .w_full()
                .pt(px(6.0))
                .pb(px(2.0))
                .px(px(4.0))
                .rounded(px(4.0))
                .bg(rgba(hit_row_bg))
                .child(render_highlighted_span(
                    &cleaned,
                    query,
                    is_hit,
                    13.5 * font_scale,
                    FontWeight::SEMIBOLD,
                    tokens.text_primary,
                    tokens,
                ));
        }
        if let Some(quote) = trimmed.strip_prefix("> ") {
            let cleaned = format_markdown_inline_for_page(quote);
            return div()
                .id(id)
                .w_full()
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .bg(rgba(hit_row_bg))
                .border_l_2()
                .border_color(rgba(tokens.hairline))
                .child(render_highlighted_span(
                    &cleaned,
                    query,
                    is_hit,
                    12.5 * font_scale,
                    FontWeight::NORMAL,
                    tokens.text_secondary,
                    tokens,
                ));
        }
        if let Some(bullet) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent_spaces = raw_line.len().saturating_sub(trimmed.len());
            let left_pad = 6.0 + (indent_spaces.min(12) as f32) * 5.0;
            let cleaned = format_markdown_inline_for_page(bullet);
            return div()
                .id(id)
                .w_full()
                .pl(px(left_pad))
                .pr(px(4.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(rgba(hit_row_bg))
                .flex()
                .items_start()
                .gap(px(8.0))
                .child(
                    div()
                        .pt(px(2.5))
                        .flex_shrink_0()
                        .text_size(px(8.0 * font_scale))
                        .text_color(rgba(tokens.text_muted))
                        .child("●"),
                )
                .child(render_highlighted_span(
                    &cleaned,
                    query,
                    is_hit,
                    12.5 * font_scale,
                    FontWeight::NORMAL,
                    tokens.text_primary,
                    tokens,
                ));
        }
    }

    let cleaned = if is_markdown {
        format_markdown_inline_for_page(raw_line)
    } else if raw_line.contains('\t') {
        raw_line.replace('\t', "    ")
    } else {
        raw_line.to_string()
    };

    div()
        .id(id)
        .w_full()
        .px(px(4.0))
        .py(px(if cleaned.trim().is_empty() { 3.5 } else { 1.8 }))
        .rounded(px(4.0))
        .bg(rgba(hit_row_bg))
        .child(render_highlighted_span(
            &cleaned,
            query,
            is_hit,
            12.8 * font_scale,
            FontWeight::NORMAL,
            tokens.text_primary,
            tokens,
        ))
}

/// Clean extracted text line renderer for PDF `文本` mode.
fn render_plain_text_line(
    id: impl Into<ElementId>,
    line: &str,
    query: &str,
    is_hit: bool,
    font_scale: f32,
    tokens: &ThemeTokens,
) -> Stateful<Div> {
    let row_bg = if is_hit {
        if tokens.dark {
            0xFACC1524
        } else {
            0xFEF08A66
        }
    } else {
        0x00000000
    };

    let expanded;
    let display_line = if line.contains('\t') {
        expanded = line.replace('\t', "    ");
        expanded.as_str()
    } else {
        line
    };

    div()
        .id(id)
        .w_full()
        .px(px(4.0))
        .py(px(1.8))
        .rounded(px(4.0))
        .bg(rgba(row_bg))
        .child(render_highlighted_span(
            display_line,
            query,
            is_hit,
            12.5 * font_scale,
            FontWeight::NORMAL,
            tokens.text_primary,
            tokens,
        ))
}

fn render_highlighted_span(
    text: &str,
    query: &str,
    is_hit: bool,
    font_size: f32,
    font_weight: FontWeight,
    text_color: u32,
    tokens: &ThemeTokens,
) -> AnyElement {
    if is_hit && !query.is_empty() {
        let segments = split_highlight_segments(text, query);
        if segments.iter().any(|(_, m)| *m) {
            let highlight_bg = if tokens.dark {
                0xFACC1566
            } else {
                0xFDE047DD
            };
            let highlight_fg = if tokens.dark {
                0xFEF9C3FF
            } else {
                0x713F12FF
            };
            return div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .text_size(px(font_size))
                .font_weight(font_weight)
                .text_color(rgba(text_color))
                .children(segments.into_iter().map(|(seg, matched)| {
                    if matched {
                        div()
                            .px(px(2.5))
                            .rounded(px(3.0))
                            .bg(rgba(highlight_bg))
                            .text_color(rgba(highlight_fg))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(seg)
                    } else {
                        div().child(seg)
                    }
                }))
                .into_any_element();
        }
    }

    let display = if text.is_empty() { " " } else { text };
    div()
        .flex_1()
        .min_w_0()
        .text_size(px(font_size))
        .font_weight(font_weight)
        .text_color(rgba(text_color))
        .child(display.to_string())
        .into_any_element()
}

/// Strip inline Markdown `**bold**` markers and collapse `[label](url)` links to `label`
/// for clean editorial A4 typesetting without risking UTF-8 byte-slice panics.
fn format_markdown_inline_for_page(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            i += 2;
            continue;
        }
        if chars[i] == '['
            && let Some(close_br) = chars[i + 1..].iter().position(|&c| c == ']')
        {
            let after_br = i + 1 + close_br + 1;
            if after_br < chars.len()
                && chars[after_br] == '('
                && let Some(close_paren) = chars[after_br + 1..].iter().position(|&c| c == ')')
            {
                for &ch in &chars[i + 1..i + 1 + close_br] {
                    out.push(ch);
                }
                i = after_br + 1 + close_paren + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn looks_like_key_value_doc(lines: &[String]) -> bool {
    let mut non_empty = 0usize;
    let mut kv_count = 0usize;
    for line in lines.iter().take(40) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        non_empty += 1;
        if parse_kv_line(t).is_some() {
            kv_count += 1;
        }
    }
    non_empty >= 3 && kv_count * 4 >= non_empty * 3
}

fn parse_kv_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let (raw_k, raw_v) = trimmed.split_once('=')?;
    let k = raw_k.trim();
    if k.is_empty()
        || k.len() > 36
        || !k
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
    {
        return None;
    }
    let v = raw_v.trim();
    let unquoted = if (v.starts_with('"') && v.ends_with('"') && v.len() >= 2)
        || (v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2)
    {
        &v[1..v.len() - 1]
    } else {
        v
    };
    Some((k, unquoted))
}

fn toolbar_btn<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active {
        if tokens.dark {
            0x26324DFF
        } else {
            0x0F172A12
        }
    } else {
        tokens.pill_inactive_bg
    };
    let hover = tokens.pill_hover_bg;
    div()
        .id(id)
        .flex_shrink_0()
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(6.5))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .cursor_pointer()
        .hover(move |s| s.bg(rgba(hover)))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.5))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(tokens.text_primary))
        .on_click(on_click)
        .child(label.into())
}

fn toolbar_step_btn<F>(
    id: impl Into<ElementId>,
    label: &'static str,
    enabled: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let fg = if enabled {
        tokens.text_primary
    } else {
        tokens.text_muted
    };
    let hover = tokens.pill_hover_bg;
    div()
        .id(id)
        .w(px(24.0))
        .h(px(22.0))
        .rounded(px(5.0))
        .when(enabled, move |el| {
            el.cursor_pointer().hover(move |s| s.bg(rgba(hover)))
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label)
}

fn mini_seg_chip<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active {
        if tokens.dark {
            0x283552FF
        } else {
            0xFFFFFFFF
        }
    } else {
        0x00000000
    };
    let fg = if active {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let hover = tokens.pill_hover_bg;
    div()
        .id(id)
        .flex_shrink_0()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(rgba(bg))
        .when(active, |el| {
            el.border_1().border_color(rgba(tokens.hairline))
        })
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(rgba(hover))
            }
        })
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label.into())
}

fn sheet_border_color(dark: bool) -> u32 {
    if dark {
        0xFFFFFF22
    } else {
        0x0F172A1C
    }
}

fn paper_sheet_shadows(dark: bool) -> Vec<BoxShadow> {
    let (ambient, contact) = if dark {
        (rgba(0x0000007A), rgba(0x00000048))
    } else {
        (rgba(0x0F172A1C), rgba(0x0F172A10))
    };
    vec![
        BoxShadow {
            color: Hsla::from(ambient),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(28.0),
            spread_radius: px(-4.0),
            inset: false,
        },
        BoxShadow {
            color: Hsla::from(contact),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

fn mini_thumb_shadows(dark: bool) -> Vec<BoxShadow> {
    let col = if dark {
        rgba(0x00000055)
    } else {
        rgba(0x0F172A18)
    };
    vec![BoxShadow {
        color: Hsla::from(col),
        offset: point(px(0.0), px(2.0)),
        blur_radius: px(5.0),
        spread_radius: px(-1.0),
        inset: false,
    }]
}

fn file_name_label(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(String::from)
        .unwrap_or_else(|| path.display().to_string())
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn truncate_tail(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let skip = total.saturating_sub(max_chars);
    let tail: String = text.chars().skip(skip).collect();
    format!("…{tail}")
}

fn split_highlight_segments(line: &str, query: &str) -> Vec<(String, bool)> {
    let needle: Vec<char> = query.trim().chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return vec![(line.to_string(), false)];
    }
    let chars: Vec<char> = line.chars().collect();
    let n = needle.len();
    if chars.len() < n {
        return vec![(line.to_string(), false)];
    }
    let mut segments = Vec::new();
    let mut plain = String::new();
    let mut i = 0;
    while i < chars.len() {
        if i + n <= chars.len()
            && chars[i..i + n]
                .iter()
                .zip(&needle)
                .all(|(c, nc)| c.to_lowercase().next() == Some(*nc))
        {
            if !plain.is_empty() {
                segments.push((std::mem::take(&mut plain), false));
            }
            let matched: String = chars[i..i + n].iter().collect();
            segments.push((matched, true));
            i += n;
        } else {
            plain.push(chars[i]);
            i += 1;
        }
    }
    if !plain.is_empty() {
        segments.push((plain, false));
    }
    segments
}
