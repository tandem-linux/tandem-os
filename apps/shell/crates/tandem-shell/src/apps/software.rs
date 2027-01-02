//! Built-in TandemOS `软件中心` (`software`) GPUI application.
//!
//! Apple Human Interface Guidelines (macOS App Store) spatial layout:
//! - `app_shell_layout` (`1040 × 660`) with `184px` frosted left navigation sidebar
//! - Left sidebar: minimal `"搜索"` input and calm navigation rows (`探索`, `已安装`, `更新`, `本地安装包`)
//! - Main canvas:
//!   - Calm featured hero card (`精选推荐` / `原生 Wayland 生产力套件`) + subtle category pills
//!   - Ultra-clean 2-column lockup grid with rounded app icon tiles, app name, 1-line muted
//!     summary, and a single App Store capsule action (`获取` / `更新` / `已安装` / `移除`)
//!   - Expandable bottom detail drawer revealing package ID, version, disk size, full description,
//!     and action controls

use crate::{
    apps::common::{
        KeyEditResult, action_button, app_shell_layout, apply_text_key, close_builtin_window,
        danger_button, format_bytes, open_standard_window, seg_tab, segmented_bar, surface_card,
    },
    state::ShellStore,
};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, RenderImage, SharedString, Stateful, Window, WindowHandle, div, img,
    linear_color_stop, linear_gradient, prelude::*, px, rgba,
};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use tandem_core::{
    apps::software::{
        ActionOutcome, CatalogPackage, DebPackageInfo, InstalledPackage, PackageAction,
        SoftwareHistory, SoftwareSnapshot, UpgradablePackage, enrich_catalog_packages,
        filter_featured, filter_installed, filter_upgradable, inspect_deb_file, run_package_action,
        search_apt_packages,
    },
    catalog::{self, Application},
    clipboard::write_wayland_clipboard,
    theme::ThemeTokens,
};

const STORE_WINDOW_WIDTH: f32 = 1040.0;
const STORE_WINDOW_HEIGHT: f32 = 660.0;
const STORE_RAIL_WIDTH: f32 = 184.0;
const INSTALLED_RENDER_LIMIT: usize = 120;
const SEARCH_RESULT_LIMIT: usize = 60;

const CATEGORY_PILLS: &[(&str, &[&str])] = &[
    ("全部", &[]),
    ("浏览器", &["网络浏览"]),
    ("开发", &["开发工具"]),
    ("图像", &["图像与设计"]),
    ("影音", &["影音媒体"]),
    ("办公", &["办公效率"]),
    ("工具", &["安全与效率", "系统工具"]),
];

type IconMap = HashMap<String, Arc<RenderImage>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SoftwarePage {
    Featured,
    Installed,
    Updates,
    LocalDeb,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputTarget {
    None,
    Search,
    DebPath,
}

/// Package currently inspected in the bottom detail drawer.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SelectedPackage {
    package: String,
    display_name: String,
    category: String,
    fallback_description: String,
}

/// Normalized view model for rendering an item in the 2-column App Store grid.
#[derive(Clone)]
struct AppTileData {
    package: String,
    display_name: String,
    category: String,
    summary: String,
    full_description: String,
    installed: bool,
    upgradable: bool,
}

/// Distinct static `ElementId` namespaces and action mode per 2-column grid view.
#[derive(Clone, Copy)]
struct TileGridSpec {
    row: &'static str,
    tile: &'static str,
    action: &'static str,
    remove_when_installed: bool,
}

pub struct SoftwareApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    page: SoftwarePage,
    snapshot: SoftwareSnapshot,
    history: SoftwareHistory,
    history_path: PathBuf,
    loading: bool,
    searching: bool,
    busy_action: Option<String>,
    selected_category: &'static str,
    installed_sort_by_size: bool,
    input_target: InputTarget,
    search_query: String,
    active_search_term: Option<String>,
    search_results: Vec<CatalogPackage>,
    search_error: Option<String>,
    deb_path_input: String,
    deb_inspecting: bool,
    inspected_deb: Option<DebPackageInfo>,
    deb_error: Option<String>,
    selected_pkg: Option<SelectedPackage>,
    last_outcome: Option<ActionOutcome>,
}

impl SoftwareApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let history_path = SoftwareHistory::default_path();
        let history = SoftwareHistory::load(&history_path);
        let deb_path_input = history
            .recent_deb_paths
            .first()
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        let mut app = Self {
            store,
            focus_handle,
            page: SoftwarePage::Featured,
            snapshot: SoftwareSnapshot::default(),
            history,
            history_path,
            loading: true,
            searching: false,
            busy_action: None,
            selected_category: CATEGORY_PILLS[0].0,
            installed_sort_by_size: false,
            input_target: InputTarget::None,
            search_query: String::new(),
            active_search_term: None,
            search_results: Vec::new(),
            search_error: None,
            deb_path_input,
            deb_inspecting: false,
            inspected_deb: None,
            deb_error: None,
            selected_pkg: None,
            last_outcome: None,
        };
        app.refresh_snapshot(cx);
        app
    }

    fn save_history(&self) {
        let _ = self.history.save(&self.history_path);
    }

    fn select_package(&mut self, next: SelectedPackage, toggle_if_same: bool, cx: &mut Context<Self>) {
        if toggle_if_same
            && self
                .selected_pkg
                .as_ref()
                .is_some_and(|cur| cur.package == next.package)
        {
            self.selected_pkg = None;
        } else {
            self.selected_pkg = Some(next);
        }
        cx.notify();
    }

    fn refresh_snapshot(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let snap = cx
                .background_executor()
                .spawn(async move { SoftwareSnapshot::load() })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.snapshot = snap;
                app.loading = false;
                app.history.touch_refresh();
                app.save_history();
                if !app.search_results.is_empty() {
                    enrich_catalog_packages(
                        &mut app.search_results,
                        &app.snapshot.installed,
                        &app.snapshot.upgradable,
                    );
                }
                if app.deb_path_input.is_empty()
                    && let Some(first_deb) = app.snapshot.discovered_debs.first()
                {
                    app.deb_path_input = first_deb.display().to_string();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search_query.clear();
        self.active_search_term = None;
        self.search_results.clear();
        self.search_error = None;
        self.searching = false;
        cx.notify();
    }

    fn run_apt_search(&mut self, raw_query: String, cx: &mut Context<Self>) {
        let query = raw_query.trim().to_string();
        if query.is_empty() {
            self.clear_search(cx);
            return;
        }
        self.search_query = query.clone();
        if !self.snapshot.backends.apt_cache {
            self.active_search_term = Some(query);
            self.search_results.clear();
            self.search_error = Some("未检测到 apt-cache，无法检索在线软件源".into());
            cx.notify();
            return;
        }

        self.history.record_search(&query);
        self.save_history();
        self.searching = true;
        self.search_error = None;
        self.active_search_term = Some(query.clone());
        cx.notify();

        let installed = self.snapshot.installed.clone();
        let upgradable = self.snapshot.upgradable.clone();
        cx.spawn(async move |this, cx| {
            let query_bg = query.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    search_apt_packages(&query_bg, &installed, &upgradable, SEARCH_RESULT_LIMIT)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.active_search_term.as_deref() != Some(query.as_str()) {
                    return;
                }
                app.searching = false;
                match result {
                    Ok(items) => {
                        app.search_results = items;
                        app.search_error = None;
                    }
                    Err(err) => {
                        app.search_results.clear();
                        app.search_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn inspect_deb(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if path.as_os_str().is_empty() {
            return;
        }
        self.page = SoftwarePage::LocalDeb;
        self.active_search_term = None;
        self.selected_pkg = None;
        self.deb_path_input = path.display().to_string();
        self.deb_inspecting = true;
        self.deb_error = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { inspect_deb_file(&path) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.deb_inspecting = false;
                match result {
                    Ok(info) => {
                        app.history.record_deb_path(info.path.clone());
                        app.save_history();
                        app.inspected_deb = Some(info);
                        app.deb_error = None;
                    }
                    Err(err) => {
                        app.inspected_deb = None;
                        app.deb_error = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn trigger_action(&mut self, action: PackageAction, cx: &mut Context<Self>) {
        if self.busy_action.is_some() {
            return;
        }
        self.busy_action = Some(action.label());
        cx.notify();

        let backends = self.snapshot.backends;
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { run_package_action(&action, &backends) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.busy_action = None;
                let succeeded = outcome.succeeded;
                app.last_outcome = Some(outcome);
                if succeeded {
                    app.refresh_snapshot(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy_command(&mut self, command: String, cx: &mut Context<Self>) {
        self.store.read(cx).clipboard.push(command.clone());
        cx.notify();

        cx.spawn(async move |_, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { write_wayland_clipboard(&command) })
                .await;
        })
        .detach();
    }

    fn collect_visible_icons(&self, cx: &mut Context<Self>) -> IconMap {
        let mut names: Vec<String> = self
            .snapshot
            .featured
            .iter()
            .map(|p| p.package.clone())
            .collect();

        if self.active_search_term.is_some() {
            names.extend(self.search_results.iter().map(|p| p.package.clone()));
        } else {
            match self.page {
                SoftwarePage::Featured => {}
                SoftwarePage::Installed => {
                    for pkg in filter_installed(
                        &self.snapshot.installed,
                        &self.search_query,
                        self.installed_sort_by_size,
                        INSTALLED_RENDER_LIMIT,
                    ) {
                        names.push(pkg.name.clone());
                    }
                }
                SoftwarePage::Updates => {
                    for pkg in filter_upgradable(&self.snapshot.upgradable, &self.search_query) {
                        names.push(pkg.name.clone());
                    }
                }
                SoftwarePage::LocalDeb => {
                    if let Some(deb) = &self.inspected_deb {
                        names.push(deb.package.clone());
                    }
                }
            }
        }
        if let Some(sel) = &self.selected_pkg {
            names.push(sel.package.clone());
        }

        self.store.update(cx, |s, _| {
            let apps = &s.apps;
            let icons = &mut s.icons;
            let mut map = HashMap::new();
            for pkg in names {
                if map.contains_key(&pkg) {
                    continue;
                }
                if let Some(app) = find_matching_app(apps, &pkg)
                    && let Some(image) = icons.app_icon(app)
                {
                    map.insert(pkg, image);
                }
            }
            map
        })
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control
            && (key.eq_ignore_ascii_case("w") || key.eq_ignore_ascii_case("q"))
        {
            close_builtin_window(&self.store, catalog::SOFTWARE_ID, window, cx);
            return;
        }
        if (ev.keystroke.modifiers.control && key.eq_ignore_ascii_case("r")) || key == "f5" {
            self.refresh_snapshot(cx);
            return;
        }

        match self.input_target {
            InputTarget::Search => {
                match apply_text_key(&mut self.search_query, ev) {
                    KeyEditResult::Changed => {
                        if self.search_query.trim().is_empty() {
                            self.active_search_term = None;
                            self.search_results.clear();
                            self.search_error = None;
                        }
                        cx.notify();
                    }
                    KeyEditResult::Submit => {
                        let q = self.search_query.clone();
                        self.run_apt_search(q, cx);
                    }
                    KeyEditResult::Escape => {
                        if !self.search_query.is_empty() || self.active_search_term.is_some() {
                            self.clear_search(cx);
                        } else {
                            self.input_target = InputTarget::None;
                            cx.notify();
                        }
                    }
                    KeyEditResult::Ignored => {}
                }
                return;
            }
            InputTarget::DebPath => {
                match apply_text_key(&mut self.deb_path_input, ev) {
                    KeyEditResult::Changed => cx.notify(),
                    KeyEditResult::Submit => {
                        let raw = self.deb_path_input.trim().to_string();
                        if !raw.is_empty() {
                            self.inspect_deb(PathBuf::from(raw), cx);
                        }
                    }
                    KeyEditResult::Escape => {
                        self.input_target = InputTarget::None;
                        cx.notify();
                    }
                    KeyEditResult::Ignored => {}
                }
                return;
            }
            InputTarget::None => {}
        }

        if !ev.keystroke.modifiers.control
            && !ev.keystroke.modifiers.alt
            && (key == "/" || ev.keystroke.key_char.as_deref() == Some("/"))
        {
            self.input_target = InputTarget::Search;
            cx.notify();
        } else if key == "escape"
            && (self.active_search_term.is_some() || !self.search_query.is_empty())
        {
            self.clear_search(cx);
        } else if key == "escape" && self.selected_pkg.is_some() {
            self.selected_pkg = None;
            cx.notify();
        }
    }
}

impl Focusable for SoftwareApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_software_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<SoftwareApp>>> {
    open_standard_window(
        "软件中心",
        "tandem-software",
        STORE_WINDOW_WIDTH,
        STORE_WINDOW_HEIGHT,
        move |window, cx| SoftwareApp::new(store, window, cx),
        cx,
    )
}

impl Render for SoftwareApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, controls) = {
            let state = self.store.read(cx);
            (state.tokens(), state.window_controls_style())
        };
        let icons = self.collect_visible_icons(cx);
        let store_close = self.store.clone();

        let sidebar_body = self.render_store_rail(&tokens, cx);
        let main_body = self.render_showcase_pane(&icons, &tokens, cx);

        app_shell_layout(
            window,
            "software",
            "软件中心",
            "",
            STORE_RAIL_WIDTH,
            controls,
            &tokens,
            sidebar_body,
            main_body,
            move |_, window, cx| {
                close_builtin_window(&store_close, catalog::SOFTWARE_ID, window, cx);
            },
        )
        .track_focus(&self.focus_handle)
        .on_key_down(cx.listener(Self::on_key_down))
    }
}

impl SoftwareApp {
    /// Left `184px` sidebar: minimal `"搜索"` input and calm navigation rows.
    fn render_store_rail(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> AnyElement {
        let search_focused = self.input_target == InputTarget::Search;
        let has_query = !self.search_query.is_empty();
        let showing_search = self.active_search_term.is_some();
        let search_border = if search_focused {
            tokens.accent_text
        } else {
            tokens.hairline
        };
        let search_label = if search_focused {
            format!("{}|", self.search_query)
        } else if has_query {
            self.search_query.clone()
        } else {
            "搜索".into()
        };

        let updates_count = self.snapshot.upgradable.len();
        let updates_badge = (updates_count > 0).then(|| updates_count.to_string());
        let hover_bg = tokens.pill_hover_bg;

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            // Minimal search field
            .child(
                div()
                    .id("sw-rail-search")
                    .w_full()
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgba(tokens.pill_inactive_bg))
                    .border_1()
                    .border_color(rgba(search_border))
                    .hover(move |s| s.bg(rgba(hover_bg)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.input_target = InputTarget::Search;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(rgba(if has_query || search_focused {
                                tokens.text_primary
                            } else {
                                tokens.text_muted
                            }))
                            .child(search_label),
                    )
                    .when(has_query || showing_search, |el| {
                        el.child(
                            div()
                                .id("sw-rail-search-clear")
                                .px(px(4.0))
                                .py(px(1.0))
                                .rounded_full()
                                .hover(move |s| s.bg(rgba(hover_bg)))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(rgba(tokens.text_muted))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.clear_search(cx);
                                }))
                                .child("×"),
                        )
                    }),
            )
            // Subtle click-to-search suggestion row when query text is present
            .when(!self.search_query.trim().is_empty(), |el| {
                let q = self.search_query.clone();
                el.child(
                    div()
                        .id("sw-rail-apt-go")
                        .w_full()
                        .px(px(10.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(rgba(tokens.pill_inactive_bg))
                        .hover(move |s| s.bg(rgba(hover_bg)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.5))
                        .text_color(rgba(tokens.accent_text))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_apt_search(q.clone(), cx);
                        }))
                        .child(if self.searching {
                            "正在搜索…"
                        } else {
                            "搜索软件源"
                        })
                        .child("›"),
                )
            })
            // Clean App Store navigation rows
            .child(
                div()
                    .pt(px(2.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.5))
                    .child(store_nav_row(
                        "sw-nav-featured",
                        "探索",
                        None,
                        !showing_search && self.page == SoftwarePage::Featured,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.page = SoftwarePage::Featured;
                            this.active_search_term = None;
                            this.input_target = InputTarget::None;
                            cx.notify();
                        }),
                    ))
                    .child(store_nav_row(
                        "sw-nav-installed",
                        "已安装",
                        None,
                        !showing_search && self.page == SoftwarePage::Installed,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.page = SoftwarePage::Installed;
                            this.active_search_term = None;
                            this.input_target = InputTarget::None;
                            cx.notify();
                        }),
                    ))
                    .child(store_nav_row(
                        "sw-nav-updates",
                        "更新",
                        updates_badge,
                        !showing_search && self.page == SoftwarePage::Updates,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.page = SoftwarePage::Updates;
                            this.active_search_term = None;
                            this.input_target = InputTarget::None;
                            cx.notify();
                        }),
                    ))
                    .child(store_nav_row(
                        "sw-nav-localdeb",
                        "本地安装包",
                        None,
                        !showing_search && self.page == SoftwarePage::LocalDeb,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.page = SoftwarePage::LocalDeb;
                            this.active_search_term = None;
                            this.input_target = InputTarget::None;
                            cx.notify();
                        }),
                    )),
            )
            .into_any_element()
    }

    fn render_showcase_pane(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let page_content = if self.active_search_term.is_some() {
            self.render_search_showcase(icons, tokens, cx)
        } else {
            match self.page {
                SoftwarePage::Featured => self.render_featured_showcase(icons, tokens, cx),
                SoftwarePage::Installed => self.render_installed_showcase(icons, tokens, cx),
                SoftwarePage::Updates => self.render_updates_showcase(icons, tokens, cx),
                SoftwarePage::LocalDeb => self.render_local_deb_showcase(icons, tokens, cx),
            }
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when_some(self.render_action_banner(tokens, cx), |el, banner| {
                el.child(banner)
            })
            .child(
                div()
                    .id("sw-main-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(22.0))
                    .py(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(page_content),
            )
            .when_some(self.render_detail_drawer(icons, tokens, cx), |el, drawer| {
                el.child(drawer)
            })
            .into_any_element()
    }

    fn render_action_banner(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> Option<AnyElement> {
        if let Some(label) = &self.busy_action {
            return Some(
                div()
                    .px(px(22.0))
                    .py(px(8.5))
                    .bg(rgba(tokens.accent_fill))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.accent_text))
                    .child(format!("正在{label}…"))
                    .into_any_element(),
            );
        }

        let outcome = self.last_outcome.as_ref()?;
        let dot_color = if outcome.succeeded {
            tokens.status_ok
        } else {
            0xF59E0BFF
        };
        let cmd_preview = outcome.command_preview.clone();
        let has_cmd = !cmd_preview.is_empty();
        let tail = outcome.output_tail.clone();

        Some(
            div()
                .px(px(22.0))
                .py(px(9.0))
                .bg(rgba(tokens.widget_bg))
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .flex_shrink_0()
                                        .bg(rgba(dot_color)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.0))
                                        .text_color(rgba(tokens.text_primary))
                                        .child(outcome.summary.clone()),
                                ),
                        )
                        .when(!tail.is_empty(), |el| {
                            el.child(
                                div()
                                    .pl(px(15.0))
                                    .text_size(px(11.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .truncate()
                                    .child(tail),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .when(has_cmd, |el| {
                            el.child(action_button(
                                "sw-outcome-copy",
                                "复制命令",
                                outcome.needs_manual_run,
                                tokens,
                                cx.listener(move |this, _, _, cx| {
                                    this.copy_command(cmd_preview.clone(), cx);
                                }),
                            ))
                        })
                        .child(action_button(
                            "sw-outcome-close",
                            "完成",
                            false,
                            tokens,
                            cx.listener(|this, _, _, cx| {
                                this.last_outcome = None;
                                cx.notify();
                            }),
                        )),
                )
                .into_any_element(),
        )
    }

    /// `探索`: calm featured hero card + clean category bar + 2-column App Store grid.
    fn render_featured_showcase(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let base = filter_featured(&self.snapshot.featured, "全部", &self.search_query);
        let allowed_cats = CATEGORY_PILLS
            .iter()
            .find(|(label, _)| *label == self.selected_category)
            .map(|(_, cats)| *cats)
            .unwrap_or(&[]);
        let tiles: Vec<AppTileData> = base
            .into_iter()
            .filter(|pkg| allowed_cats.is_empty() || allowed_cats.contains(&pkg.category.as_str()))
            .map(tile_from_catalog)
            .collect();

        let hover_bg = tokens.pill_hover_bg;

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(self.render_hero_card(tokens, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .children(
                        CATEGORY_PILLS
                            .iter()
                            .copied()
                            .enumerate()
                            .map(|(idx, (label, _))| {
                                let active = self.selected_category == label;
                                let chip_bg = if active {
                                    solid_accent_blue(tokens)
                                } else if tokens.dark {
                                    0xFFFFFF14
                                } else {
                                    0x0F172A0B
                                };
                                let chip_fg = if active {
                                    0xFFFFFFFF
                                } else {
                                    tokens.text_secondary
                                };
                                div()
                                    .id(("sw-cat-chip", idx))
                                    .px(px(13.0))
                                    .py(px(5.0))
                                    .rounded_full()
                                    .bg(rgba(chip_bg))
                                    .when(!active, |el| el.hover(move |s| s.bg(rgba(hover_bg))))
                                    .cursor_pointer()
                                    .text_size(px(12.0))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(rgba(chip_fg))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_category = label;
                                        cx.notify();
                                    }))
                                    .child(label)
                            }),
                    ),
            )
            .when(self.loading && tiles.is_empty(), |el| {
                el.child(
                    div()
                        .py(px(24.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("正在加载应用目录…"),
                )
            })
            .when(!self.loading && tiles.is_empty(), |el| {
                el.child(
                    div()
                        .py(px(24.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("没有匹配的应用"),
                )
            })
            .when(!tiles.is_empty(), |el| {
                el.child(self.render_tile_grid(
                    TileGridSpec {
                        row: "sw-feat-row",
                        tile: "sw-feat-tile",
                        action: "sw-feat-act",
                        remove_when_installed: false,
                    },
                    tiles,
                    icons,
                    tokens,
                    cx,
                ))
            })
            .into_any_element()
    }

    fn render_hero_card(&self, tokens: &ThemeTokens, cx: &Context<Self>) -> Div {
        let (grad_start, grad_end) = if tokens.dark {
            (rgba(0x1E40AFF2), rgba(0x172554F5))
        } else {
            (rgba(0x1D4ED8F2), rgba(0x1E3A8AF2))
        };

        let first_featured = self
            .snapshot
            .featured
            .iter()
            .find(|p| p.package == "foot")
            .or_else(|| self.snapshot.featured.first())
            .map(|pkg| SelectedPackage {
                package: pkg.package.clone(),
                display_name: pkg.display_name.clone(),
                category: pkg.category.clone(),
                fallback_description: pkg.description.clone(),
            });

        div()
            .w_full()
            .px(px(24.0))
            .py(px(22.0))
            .rounded(px(16.0))
            .bg(linear_gradient(
                135.0,
                linear_color_stop(grad_start, 0.0),
                linear_color_stop(grad_end, 1.0),
            ))
            .border_1()
            .border_color(rgba(0x60A5FA38))
            .flex()
            .items_end()
            .justify_between()
            .gap(px(20.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xBFDBFEFF))
                            .child("精选推荐"),
                    )
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xFFFFFFFF))
                            .child("原生 Wayland 生产力套件"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(rgba(0xE0E7FFEB))
                            .child("专为现代桌面调优的日常办公、开发与影音创作应用。"),
                    ),
            )
            .child(
                div()
                    .id("sw-hero-browse")
                    .flex_shrink_0()
                    .px(px(16.0))
                    .py(px(6.5))
                    .rounded_full()
                    .bg(rgba(0xFFFFFFFF))
                    .hover(|s| s.bg(rgba(0xEFF6FFFF)))
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0x1D4ED8FF))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let already_all = this.selected_category == CATEGORY_PILLS[0].0
                            && this.search_query.is_empty();
                        this.selected_category = CATEGORY_PILLS[0].0;
                        this.search_query.clear();
                        this.active_search_term = None;
                        this.input_target = InputTarget::None;
                        if already_all && let Some(sel) = &first_featured {
                            this.select_package(sel.clone(), true, cx);
                            return;
                        }
                        cx.notify();
                    }))
                    .child("浏览列表"),
            )
    }

    /// Live `apt-cache search` results rendered in the 2-column App Store grid.
    fn render_search_showcase(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let term = self.active_search_term.as_deref().unwrap_or("");
        let tiles: Vec<AppTileData> = self.search_results.iter().map(tile_from_catalog).collect();

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(format!("“{term}”")),
                            )
                            .when(!self.searching, |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(rgba(tokens.text_muted))
                                        .child(format!("{} 项结果", self.search_results.len())),
                                )
                            }),
                    )
                    .child(action_button(
                        "sw-search-back",
                        "完成",
                        false,
                        tokens,
                        cx.listener(|this, _, _, cx| this.clear_search(cx)),
                    )),
            )
            .when(self.searching, |el| {
                el.child(
                    div()
                        .py(px(24.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("正在搜索…"),
                )
            })
            .when_some(self.search_error.as_ref(), |el, err| {
                el.child(
                    div()
                        .py(px(16.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_secondary))
                        .child(err.clone()),
                )
            })
            .when(
                !self.searching && self.search_error.is_none() && tiles.is_empty(),
                |el| {
                    el.child(
                        div()
                            .py(px(24.0))
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("未找到匹配的软件包"),
                    )
                },
            )
            .when(!tiles.is_empty(), |el| {
                el.child(self.render_tile_grid(
                    TileGridSpec {
                        row: "sw-srch-row",
                        tile: "sw-srch-tile",
                        action: "sw-srch-act",
                        remove_when_installed: false,
                    },
                    tiles,
                    icons,
                    tokens,
                    cx,
                ))
            })
            .into_any_element()
    }

    /// `已安装`: plain muted footprint summary + segmented sort + 2-column grid.
    fn render_installed_showcase(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let total_bytes = self.snapshot.total_installed_bytes();
        let all_matching = filter_installed(
            &self.snapshot.installed,
            &self.search_query,
            self.installed_sort_by_size,
            usize::MAX,
        );
        let total_matching = all_matching.len();

        let tiles: Vec<AppTileData> = all_matching
            .into_iter()
            .take(INSTALLED_RENDER_LIMIT)
            .map(|pkg| {
                let is_upgradable = self
                    .snapshot
                    .upgradable
                    .iter()
                    .any(|u| u.name == pkg.name);
                tile_from_installed(pkg, is_upgradable, self.installed_sort_by_size)
            })
            .collect();

        let sort_tabs = vec![
            seg_tab(
                "sw-sort-name",
                "名称",
                !self.installed_sort_by_size,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.installed_sort_by_size = false;
                    cx.notify();
                }),
            )
            .into_any_element(),
            seg_tab(
                "sw-sort-size",
                "大小",
                self.installed_sort_by_size,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.installed_sort_by_size = true;
                    cx.notify();
                }),
            )
            .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .pb(px(10.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child("已安装"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(format!(
                                        "{} 项 · {}",
                                        self.snapshot.installed.len(),
                                        format_bytes(total_bytes)
                                    )),
                            ),
                    )
                    .child(segmented_bar(sort_tabs, tokens)),
            )
            .when(self.loading && self.snapshot.installed.is_empty(), |el| {
                el.child(
                    div()
                        .py(px(24.0))
                        .text_size(px(12.5))
                        .text_color(rgba(tokens.text_muted))
                        .child("正在读取已安装列表…"),
                )
            })
            .when(
                !self.loading && !self.snapshot.backends.has_apt_stack() && tiles.is_empty(),
                |el| {
                    el.child(
                        div()
                            .py(px(24.0))
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("未检测到软件包管理器"),
                    )
                },
            )
            .when(
                !self.loading && self.snapshot.backends.has_apt_stack() && tiles.is_empty(),
                |el| {
                    el.child(
                        div()
                            .py(px(24.0))
                            .text_size(px(12.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("没有匹配的已安装软件包"),
                    )
                },
            )
            .when(!tiles.is_empty(), |el| {
                el.child(self.render_tile_grid(
                    TileGridSpec {
                        row: "sw-inst-row",
                        tile: "sw-inst-tile",
                        action: "sw-inst-act",
                        remove_when_installed: true,
                    },
                    tiles,
                    icons,
                    tokens,
                    cx,
                ))
            })
            .when(total_matching > INSTALLED_RENDER_LIMIT, |el| {
                el.child(
                    div()
                        .pt(px(4.0))
                        .text_size(px(11.5))
                        .text_color(rgba(tokens.text_muted))
                        .child(format!(
                            "已显示前 {INSTALLED_RENDER_LIMIT} 项 · 共 {total_matching} 项"
                        )),
                )
            })
            .into_any_element()
    }

    /// `更新`: calm Software Update header + 2-column upgradable package grid.
    fn render_updates_showcase(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let filtered = filter_upgradable(&self.snapshot.upgradable, &self.search_query);
        let total_updates = self.snapshot.upgradable.len();

        let tiles: Vec<AppTileData> = filtered
            .into_iter()
            .map(|item| {
                let installed_desc = self
                    .snapshot
                    .find_installed(&item.name)
                    .map(|p| p.description.as_str())
                    .unwrap_or("");
                tile_from_upgradable(item, installed_desc)
            })
            .collect();

        let status_subtitle = if self.loading {
            "正在检查可用更新…".to_string()
        } else if total_updates == 0 {
            "所有软件包均为最新版本".to_string()
        } else {
            format!("{total_updates} 项可用更新")
        };

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .pb(px(12.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child("软件更新"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(status_subtitle),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .when(total_updates > 0, |el| {
                                el.child(action_button(
                                    "sw-upd-all",
                                    "全部更新",
                                    true,
                                    tokens,
                                    cx.listener(|this, _, _, cx| {
                                        this.trigger_action(PackageAction::UpgradeAll, cx);
                                    }),
                                ))
                            })
                            .child(action_button(
                                "sw-upd-index",
                                "检查更新",
                                total_updates == 0,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    this.trigger_action(PackageAction::UpdateIndex, cx);
                                }),
                            )),
                    ),
            )
            .when(!tiles.is_empty(), |el| {
                el.child(self.render_tile_grid(
                    TileGridSpec {
                        row: "sw-upd-row",
                        tile: "sw-upd-tile",
                        action: "sw-upd-act",
                        remove_when_installed: false,
                    },
                    tiles,
                    icons,
                    tokens,
                    cx,
                ))
            })
            .into_any_element()
    }

    /// `本地安装包`: clean `.deb` path bar + single-surface package inspector + discovered packages.
    fn render_local_deb_showcase(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> AnyElement {
        let editing = self.input_target == InputTarget::DebPath;
        let path_border = if editing {
            tokens.accent_text
        } else {
            tokens.hairline
        };
        let path_text = if editing {
            format!("{}|", self.deb_path_input)
        } else if !self.deb_path_input.is_empty() {
            self.deb_path_input.clone()
        } else {
            "输入安装包路径".into()
        };

        let discovered = self.snapshot.discovered_debs.clone();
        let extra_recent: Vec<PathBuf> = self
            .history
            .recent_deb_paths
            .iter()
            .filter(|p| !discovered.contains(p))
            .cloned()
            .collect();

        let mut deb_rows: Vec<AnyElement> = Vec::with_capacity(discovered.len().div_ceil(2));
        let mut iter = discovered.into_iter().enumerate();
        let mut row_idx = 0usize;
        while let Some((idx_a, path_a)) = iter.next() {
            let right_cell = if let Some((idx_b, path_b)) = iter.next() {
                self.render_discovered_deb_tile(idx_b, path_b, tokens, cx)
                    .into_any_element()
            } else {
                div().flex_1().min_w_0().into_any_element()
            };
            deb_rows.push(
                div()
                    .id(("sw-deb-row", row_idx))
                    .flex()
                    .gap(px(20.0))
                    .child(self.render_discovered_deb_tile(idx_a, path_a, tokens, cx))
                    .child(right_cell)
                    .into_any_element(),
            );
            row_idx += 1;
        }

        div()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(
                div()
                    .pb(px(12.0))
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .child("本地安装包"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("sw-deb-path-box")
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(32.0))
                                    .px(px(10.0))
                                    .rounded(px(8.0))
                                    .bg(rgba(tokens.pill_inactive_bg))
                                    .border_1()
                                    .border_color(rgba(path_border))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.input_target = InputTarget::DebPath;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(12.0))
                                            .text_color(rgba(
                                                if editing || !self.deb_path_input.is_empty() {
                                                    tokens.text_primary
                                                } else {
                                                    tokens.text_muted
                                                },
                                            ))
                                            .child(path_text),
                                    ),
                            )
                            .child(action_button(
                                "sw-deb-inspect-btn",
                                if self.deb_inspecting { "读取中…" } else { "打开" },
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    let raw = this.deb_path_input.trim().to_string();
                                    if raw.is_empty() {
                                        this.input_target = InputTarget::DebPath;
                                        cx.notify();
                                    } else {
                                        this.inspect_deb(PathBuf::from(raw), cx);
                                    }
                                }),
                            )),
                    ),
            )
            .when_some(self.deb_error.as_ref(), |el, err| {
                el.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_secondary))
                        .child(err.clone()),
                )
            })
            .when_some(self.inspected_deb.as_ref(), |el, info| {
                el.child(self.render_deb_info_card(info, icons, tokens, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_secondary))
                            .child("已发现的安装包"),
                    )
                    .when(deb_rows.is_empty(), |el| {
                        el.child(
                            div()
                                .py(px(12.0))
                                .text_size(px(12.0))
                                .text_color(rgba(tokens.text_muted))
                                .child("未发现本地安装包"),
                        )
                    })
                    .children(deb_rows),
            )
            .when(!extra_recent.is_empty(), |el| {
                el.child(
                    div()
                        .pt(px(4.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgba(tokens.text_muted))
                                .child("最近打开"),
                        )
                        .children(extra_recent.into_iter().enumerate().map(|(idx, path)| {
                            let label = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string();
                            action_button(
                                ("sw-deb-recent", idx),
                                label,
                                false,
                                tokens,
                                cx.listener(move |this, _, _, cx| {
                                    this.inspect_deb(path.clone(), cx);
                                }),
                            )
                        })),
                )
            })
            .into_any_element()
    }

    fn render_discovered_deb_tile(
        &self,
        idx: usize,
        path: PathBuf,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let file_name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let parent_dir = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let is_active = self
            .inspected_deb
            .as_ref()
            .is_some_and(|d| d.path == path);
        let hover_bg = tokens.pill_hover_bg;
        let capsule_bg = if tokens.dark { 0xFFFFFF18 } else { 0x0F172A0D };

        div()
            .id(("sw-deb-disc", idx))
            .flex_1()
            .min_w_0()
            .px(px(10.0))
            .py(px(10.5))
            .rounded(px(11.0))
            .bg(rgba(if is_active {
                tokens.accent_fill
            } else {
                0x00000000
            }))
            .border_b_1()
            .border_color(rgba(if is_active {
                0x00000000
            } else {
                tokens.hairline
            }))
            .hover(move |s| s.bg(rgba(hover_bg)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.inspect_deb(path.clone(), cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(11.0))
                    .child(render_app_icon_tile(None, &file_name, 40.0, tokens))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(file_name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(parent_dir),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(13.0))
                    .py(px(4.5))
                    .rounded_full()
                    .bg(rgba(capsule_bg))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_secondary))
                    .child("打开"),
            )
    }

    fn render_deb_info_card(
        &self,
        info: &DebPackageInfo,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> Div {
        let installed_match = self.snapshot.find_installed(&info.package);
        let install_action = PackageAction::InstallLocalDeb(info.path.clone());
        let copy_cmd = install_action.preview_command();
        let icon = icons.get(&info.package).cloned();

        let mut meta_parts = vec![info.version.clone()];
        if !info.architecture.is_empty() {
            meta_parts.push(info.architecture.clone());
        }
        meta_parts.push(format_bytes(info.file_size_bytes));
        if info.installed_size_kb > 0 {
            meta_parts.push(format!("安装后 {}", format_bytes(info.installed_size_bytes())));
        }
        if let Some(inst) = installed_match {
            meta_parts.push(format!("已安装 {}", inst.version));
        }

        surface_card(tokens)
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(render_app_icon_tile(icon, &info.package, 44.0, tokens))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(tokens.text_primary))
                                            .child(info.package.clone()),
                                    )
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child(meta_parts.join(" · ")),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(action_button(
                                "sw-deb-install-btn",
                                "安装",
                                true,
                                tokens,
                                cx.listener(move |this, _, _, cx| {
                                    this.trigger_action(install_action.clone(), cx);
                                }),
                            ))
                            .child(action_button(
                                "sw-deb-copy-btn",
                                "复制命令",
                                false,
                                tokens,
                                cx.listener(move |this, _, _, cx| {
                                    this.copy_command(copy_cmd.clone(), cx);
                                }),
                            )),
                    ),
            )
            .when(!info.summary.is_empty() || !info.long_description.is_empty(), |el| {
                el.child(
                    div()
                        .pt(px(12.0))
                        .border_t_1()
                        .border_color(rgba(tokens.hairline))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .when(!info.summary.is_empty(), |sub| {
                            sub.child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(info.summary.clone()),
                            )
                        })
                        .when(!info.long_description.is_empty(), |sub| {
                            sub.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgba(tokens.text_secondary))
                                    .child(info.long_description.clone()),
                            )
                        }),
                )
            })
    }

    /// Pairs items into rows of 2 side-by-side borderless App Store lockups with `1px` hairlines.
    fn render_tile_grid(
        &self,
        spec: TileGridSpec,
        tiles: Vec<AppTileData>,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> Div {
        let mut rows: Vec<AnyElement> = Vec::with_capacity(tiles.len().div_ceil(2));
        let mut iter = tiles.into_iter().enumerate();
        let mut row_idx = 0usize;

        while let Some((idx_a, tile_a)) = iter.next() {
            let right_cell = if let Some((idx_b, tile_b)) = iter.next() {
                self.render_app_tile(spec, idx_b, tile_b, icons, tokens, cx)
                    .into_any_element()
            } else {
                div().flex_1().min_w_0().into_any_element()
            };
            rows.push(
                div()
                    .id((spec.row, row_idx))
                    .flex()
                    .gap(px(20.0))
                    .child(self.render_app_tile(spec, idx_a, tile_a, icons, tokens, cx))
                    .child(right_cell)
                    .into_any_element(),
            );
            row_idx += 1;
        }

        div().flex().flex_col().gap(px(2.0)).children(rows)
    }

    /// Ultra-clean App Store lockup row:
    /// Rounded icon tile + App Name + 1-line muted description + ONE App Store pill button.
    fn render_app_tile(
        &self,
        spec: TileGridSpec,
        idx: usize,
        tile: AppTileData,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let is_selected = self
            .selected_pkg
            .as_ref()
            .is_some_and(|sel| sel.package == tile.package);
        let icon = icons.get(&tile.package).cloned();

        let sel_payload = SelectedPackage {
            package: tile.package.clone(),
            display_name: tile.display_name.clone(),
            category: tile.category.clone(),
            fallback_description: tile.full_description.clone(),
        };
        let sel_for_btn = sel_payload.clone();

        let (capsule_label, direct_action, is_primary_blue) = if tile.upgradable {
            ("更新", Some(PackageAction::Upgrade(tile.package.clone())), true)
        } else if !tile.installed {
            ("获取", Some(PackageAction::Install(tile.package.clone())), true)
        } else if spec.remove_when_installed {
            ("移除", Some(PackageAction::Remove(tile.package.clone())), false)
        } else {
            ("已安装", None, false)
        };

        let (cap_bg, cap_hover, cap_fg) = if is_primary_blue {
            if tokens.dark {
                (0x0A84FFFF, 0x3399FFFF, 0xFFFFFFFF)
            } else {
                (0x007AFFFF, 0x0066DBFF, 0xFFFFFFFF)
            }
        } else {
            let subtle_bg = if tokens.dark { 0xFFFFFF18 } else { 0x0F172A0D };
            (subtle_bg, tokens.pill_hover_bg, tokens.text_secondary)
        };

        let hover_bg = tokens.pill_hover_bg;

        div()
            .id((spec.tile, idx))
            .flex_1()
            .min_w_0()
            .px(px(10.0))
            .py(px(10.5))
            .rounded(px(11.0))
            .bg(rgba(if is_selected {
                tokens.accent_fill
            } else {
                0x00000000
            }))
            .border_b_1()
            .border_color(rgba(if is_selected {
                0x00000000
            } else {
                tokens.hairline
            }))
            .hover(move |s| s.bg(rgba(hover_bg)))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_package(sel_payload.clone(), true, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(render_app_icon_tile(icon, &tile.display_name, 42.0, tokens))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_primary))
                                    .child(tile.display_name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(tile.summary),
                            ),
                    ),
            )
            .child(
                div()
                    .id((spec.action, idx))
                    .flex_shrink_0()
                    .px(px(14.5))
                    .py(px(4.5))
                    .rounded_full()
                    .bg(rgba(cap_bg))
                    .hover(move |s| s.bg(rgba(cap_hover)))
                    .cursor_pointer()
                    .text_size(px(11.5))
                    .font_weight(if is_primary_blue {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(rgba(cap_fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(action) = &direct_action {
                            this.select_package(sel_for_btn.clone(), false, cx);
                            this.trigger_action(action.clone(), cx);
                        } else {
                            this.select_package(sel_for_btn.clone(), true, cx);
                        }
                    }))
                    .child(capsule_label),
            )
    }

    /// Expandable bottom detail drawer showing package ID, version, disk size,
    /// full description, and crisp action buttons.
    fn render_detail_drawer(
        &self,
        icons: &IconMap,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let sel = self.selected_pkg.as_ref()?;
        let featured_entry = self
            .snapshot
            .featured
            .iter()
            .find(|p| p.package == sel.package);
        let installed_entry = self.snapshot.find_installed(&sel.package);
        let upgradable_entry = self
            .snapshot
            .upgradable
            .iter()
            .find(|u| u.name == sel.package);

        let is_installed =
            installed_entry.is_some() || featured_entry.is_some_and(|f| f.installed);
        let is_upgradable = upgradable_entry.is_some();

        let mut meta_parts: Vec<String> = vec![sel.package.clone()];
        if !sel.category.is_empty() {
            meta_parts.push(sel.category.clone());
        }
        match (installed_entry, upgradable_entry) {
            (Some(inst), Some(upg)) => {
                meta_parts.push(format!("{} → {}", inst.version, upg.new_version));
            }
            (Some(inst), None) => {
                meta_parts.push(inst.version.clone());
            }
            (None, Some(upg)) => {
                meta_parts.push(upg.new_version.clone());
            }
            (None, None) => {
                if let Some(ver) = featured_entry.and_then(|f| f.installed_version.as_ref()) {
                    meta_parts.push(ver.clone());
                }
            }
        }
        if let Some(bytes) = installed_entry
            .filter(|i| i.installed_size_kb > 0)
            .map(InstalledPackage::size_bytes)
            .or_else(|| featured_entry.and_then(CatalogPackage::size_bytes))
        {
            meta_parts.push(format_bytes(bytes));
        }

        let full_desc = if !sel.fallback_description.is_empty() {
            sel.fallback_description.clone()
        } else if let Some(inst) = installed_entry
            && !inst.description.is_empty()
        {
            inst.description.clone()
        } else {
            "暂无详细描述".into()
        };

        let cli_preview = if is_upgradable {
            PackageAction::Upgrade(sel.package.clone()).preview_command()
        } else if is_installed {
            PackageAction::Remove(sel.package.clone()).preview_command()
        } else {
            PackageAction::Install(sel.package.clone()).preview_command()
        };

        let icon = icons.get(&sel.package).cloned();
        let pkg_name = sel.package.clone();
        let drawer_bg = if tokens.dark { 0x141B2DF5 } else { 0xF5F8FCF8 };
        let hover_bg = tokens.pill_hover_bg;

        let primary_action_btn = if is_upgradable {
            let target = pkg_name.clone();
            Some(action_button(
                "sw-drawer-upgrade",
                "更新",
                true,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.trigger_action(PackageAction::Upgrade(target.clone()), cx);
                }),
            ))
        } else if !is_installed {
            let target = pkg_name.clone();
            Some(action_button(
                "sw-drawer-install",
                "获取",
                true,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.trigger_action(PackageAction::Install(target.clone()), cx);
                }),
            ))
        } else {
            None
        };

        let remove_action_btn = is_installed.then(|| {
            let target = pkg_name.clone();
            danger_button(
                "sw-drawer-remove",
                "移除",
                tokens,
                cx.listener(move |this, _, _, cx| {
                    this.trigger_action(PackageAction::Remove(target.clone()), cx);
                }),
            )
        });

        Some(
            div()
                .id("sw-detail-drawer")
                .w_full()
                .px(px(22.0))
                .py(px(14.0))
                .bg(rgba(drawer_bg))
                .border_t_1()
                .border_color(rgba(tokens.hairline))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(render_app_icon_tile(icon, &sel.display_name, 40.0, tokens))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.5))
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(14.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgba(tokens.text_primary))
                                                .child(sel.display_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(11.5))
                                                .text_color(rgba(tokens.text_muted))
                                                .child(meta_parts.join(" · ")),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .when_some(primary_action_btn, |el, btn| el.child(btn))
                                .when_some(remove_action_btn, |el, btn| el.child(btn))
                                .child(action_button(
                                    "sw-drawer-copy",
                                    "复制命令",
                                    false,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        this.copy_command(cli_preview.clone(), cx);
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("sw-drawer-close")
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded_full()
                                        .bg(rgba(tokens.pill_inactive_bg))
                                        .hover(move |s| s.bg(rgba(hover_bg)))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(14.0))
                                        .text_color(rgba(tokens.text_secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.selected_pkg = None;
                                            cx.notify();
                                        }))
                                        .child("×"),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_secondary))
                        .child(full_desc),
                )
                .into_any_element(),
        )
    }
}

fn solid_accent_blue(tokens: &ThemeTokens) -> u32 {
    if tokens.dark { 0x0A84FFFF } else { 0x007AFFFF }
}

/// Clean left sidebar navigation row with optional count badge (used only for pending updates).
fn store_nav_row<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    count_pill: Option<String>,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active {
        tokens.accent_fill
    } else {
        0x00000000
    };
    let fg = if active {
        tokens.accent_text
    } else {
        tokens.text_primary
    };
    let count_bg = if active {
        if tokens.dark { 0xFFFFFF26 } else { 0x00000014 }
    } else {
        tokens.pill_inactive_bg
    };
    let hover_bg = tokens.pill_hover_bg;

    div()
        .id(id)
        .px(px(10.0))
        .py(px(6.5))
        .rounded(px(8.5))
        .bg(rgba(bg))
        .hover(move |s| s.bg(rgba(hover_bg)))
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
                .text_size(px(12.5))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(rgba(fg))
                .child(label.into()),
        )
        .when_some(count_pill, |el, txt| {
            el.child(
                div()
                    .px(px(6.5))
                    .py(px(1.0))
                    .rounded_full()
                    .bg(rgba(count_bg))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(fg))
                    .child(txt),
            )
        })
}

/// Clean rounded app icon tile: renders real XDG desktop icon when available,
/// falling back to a calm frosted squircle with a single typographic initial.
fn render_app_icon_tile(
    icon: Option<Arc<RenderImage>>,
    display_name: &str,
    size_px: f32,
    tokens: &ThemeTokens,
) -> Div {
    let radius = (size_px * 0.25).round();
    if let Some(image) = icon {
        return div()
            .w(px(size_px))
            .h(px(size_px))
            .flex_shrink_0()
            .rounded(px(radius))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(img(image).w(px(size_px)).h(px(size_px)));
    }

    let initial = display_name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "○".to_string());

    div()
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .rounded(px(radius))
        .bg(rgba(tokens.pill_inactive_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size_px * 0.38).round()))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(tokens.text_secondary))
        .child(initial)
}

fn find_matching_app<'a>(apps: &'a [Application], package: &str) -> Option<&'a Application> {
    let lower = package.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    apps.iter().find(|app| {
        let id_stem = app.id.trim_end_matches(".desktop").to_ascii_lowercase();
        let exec_name = app
            .executable
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        id_stem == lower
            || exec_name == lower
            || id_stem.ends_with(&format!(".{lower}"))
            || (lower == "firefox-esr" && (id_stem.contains("firefox") || exec_name == "firefox"))
            || (lower == "obs-studio" && (id_stem.contains("obsproject") || exec_name == "obs"))
            || (lower.starts_with("libreoffice") && id_stem.starts_with("libreoffice"))
    })
}

fn tile_from_catalog(pkg: &CatalogPackage) -> AppTileData {
    let summary = if pkg.description.is_empty() {
        pkg.category.clone()
    } else {
        pkg.description.clone()
    };
    AppTileData {
        package: pkg.package.clone(),
        display_name: pkg.display_name.clone(),
        category: pkg.category.clone(),
        summary: summary.clone(),
        full_description: summary,
        installed: pkg.installed,
        upgradable: pkg.is_upgradable(),
    }
}

fn tile_from_installed(
    pkg: &InstalledPackage,
    is_upgradable: bool,
    emphasize_size: bool,
) -> AppTileData {
    let raw_desc = if pkg.description.is_empty() {
        "已安装软件包".to_string()
    } else {
        pkg.description.clone()
    };
    let summary = if emphasize_size && pkg.installed_size_kb > 0 {
        format!("{} · {raw_desc}", format_bytes(pkg.size_bytes()))
    } else {
        raw_desc.clone()
    };
    AppTileData {
        package: pkg.name.clone(),
        display_name: pkg.name.clone(),
        category: "已安装".into(),
        summary,
        full_description: raw_desc,
        installed: true,
        upgradable: is_upgradable,
    }
}

fn tile_from_upgradable(item: &UpgradablePackage, installed_desc: &str) -> AppTileData {
    let ver_diff = if item.current_version.is_empty() {
        item.new_version.clone()
    } else {
        format!("{} → {}", item.current_version, item.new_version)
    };
    let summary = if installed_desc.is_empty() {
        ver_diff
    } else {
        format!("{ver_diff} · {installed_desc}")
    };
    let full_description = if installed_desc.is_empty() {
        format!("可升级至 {}", item.new_version)
    } else {
        installed_desc.to_string()
    };
    AppTileData {
        package: item.name.clone(),
        display_name: item.name.clone(),
        category: item.suite.clone(),
        summary,
        full_description,
        installed: true,
        upgradable: true,
    }
}
