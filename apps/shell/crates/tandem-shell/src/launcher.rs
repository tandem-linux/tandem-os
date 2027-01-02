//! `///` Dual-Mode Visual App Grid & Smart Search Launcher (`zwlr_layer_shell_v1` `Layer::Overlay`).
//!
//! Ported from WacOS `spotlight_layout.rs` + `wacos-gpui`:
//! - **Empty query (Apps Grid mode)**: XDG category filter chips (`全部` / `开发` /
//!   `网络` / `办公` / `实用` / `影音` / `系统`) + 6-column visual icon grid with
//!   2D keyboard navigation (`←/→/↑/↓`, `Tab` switch category, `Enter` launch).
//! - **Typed query (Smart Search mode)**: instant built-in Math Calculator hero
//!   card (Enter copies answer), Best-Match hero card, plus grouped Apps,
//!   System Actions (Themes, Screenshot, Tiling, Lock), and Home Files.

use crate::{
    apps, glass_util,
    state::{
        ShellStore, open_files_window, open_settings_window, toggle_right_drawer,
    },
};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    RenderImage, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, div, img,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};
use std::{path::PathBuf, sync::Arc};
use tandem_core::{calc, catalog::Application, clipboard, files};

const GRID_COLS: usize = 6;
const GRID_PAGE_ROWS: usize = 4;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum AppCategory {
    #[default]
    All,
    Dev,
    Network,
    Office,
    Utility,
    Media,
    System,
}

impl AppCategory {
    const ALL: &'static [AppCategory] = &[
        Self::All,
        Self::Dev,
        Self::Network,
        Self::Office,
        Self::Utility,
        Self::Media,
        Self::System,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Dev => "开发",
            Self::Network => "网络",
            Self::Office => "办公",
            Self::Utility => "实用",
            Self::Media => "影音",
            Self::System => "系统",
        }
    }

    fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    fn matches_app(self, app: &Application) -> bool {
        if self == Self::All {
            return true;
        }
        let cats: Vec<String> = app
            .categories
            .iter()
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let has = |keys: &[&str]| {
            cats.iter()
                .any(|c| keys.iter().any(|k| c.contains(k)))
        };
        match self {
            Self::All => true,
            Self::Dev => has(&["development", "ide", "programming", "terminal"]),
            Self::Network => has(&["network", "webbrowser", "email", "chat", "remote"]),
            Self::Office => has(&["office", "texteditor", "document", "calendar"]),
            Self::Utility => has(&["utility", "filemanager", "accessories", "archiving"]),
            Self::Media => has(&["audiovideo", "audio", "video", "graphics", "music", "photo"]),
            Self::System => has(&["system", "settings", "preferences", "monitor"]),
        }
    }
}

#[derive(Clone)]
enum LauncherItem {
    Calc {
        expr: String,
        result: String,
    },
    App {
        id: String,
        name: String,
        subtitle: String,
    },
    Command {
        id: &'static str,
        label: &'static str,
        subtitle: &'static str,
    },
    File {
        name: String,
        path: PathBuf,
        is_dir: bool,
    },
}

pub struct LauncherOverlay {
    store: Entity<ShellStore>,
    layer_shell_mode: bool,
    focus_handle: FocusHandle,
    query: String,
    category: AppCategory,
    selected: usize,
    scroll_row: usize,
    file_hits: Vec<files::FileEntry>,
}

impl LauncherOverlay {
    pub fn new(
        store: Entity<ShellStore>,
        layer_shell_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            store,
            layer_shell_mode,
            focus_handle,
            query: String::new(),
            category: AppCategory::All,
            selected: 0,
            scroll_row: 0,
            file_hits: Vec::new(),
        }
    }

    fn is_grid_mode(&self) -> bool {
        self.query.trim().is_empty()
    }

    fn refresh_file_hits(&mut self) {
        let q = self.query.trim();
        if q.len() >= 2 {
            self.file_hits = files::search_directory(&files::home_dir(), q, 5);
        } else {
            self.file_hits.clear();
        }
    }

    fn grid_apps(&self, cx: &Context<Self>) -> Vec<Application> {
        let state = self.store.read(cx);
        state
            .apps
            .iter()
            .filter(|app| self.category.matches_app(app))
            .cloned()
            .collect()
    }

    fn build_search_results(&self, cx: &Context<Self>) -> Vec<LauncherItem> {
        let q_raw = self.query.trim();
        let q = q_raw.to_ascii_lowercase();
        let state = self.store.read(cx);
        let mut out = Vec::new();

        // 0. Live Calculator Hero Card
        if let Some(ans) = calc::evaluate(q_raw) {
            out.push(LauncherItem::Calc {
                expr: q_raw.to_string(),
                result: ans,
            });
        }

        // 1. Matching applications (prefix matches ranked first)
        let mut app_matches: Vec<(u8, &Application)> = state
            .apps
            .iter()
            .filter_map(|app| {
                let nl = app.name.to_ascii_lowercase();
                let il = app.id.to_ascii_lowercase();
                let dl = app.description.to_ascii_lowercase();
                if nl.starts_with(&q) {
                    Some((0, app))
                } else if nl.contains(&q) || il.contains(&q) {
                    Some((1, app))
                } else if dl.contains(&q) {
                    Some((2, app))
                } else {
                    None
                }
            })
            .collect();
        app_matches.sort_by_key(|(rank, a)| (*rank, a.name.to_ascii_lowercase()));

        for (_, app) in app_matches.into_iter().take(6) {
            out.push(LauncherItem::App {
                id: app.id.clone(),
                name: app.name.clone(),
                subtitle: if !app.description.is_empty() {
                    app.description.clone()
                } else if app.is_builtin() {
                    "内置应用".into()
                } else {
                    app.id.trim_end_matches(".desktop").to_string()
                },
            });
        }

        // 2. Built-in desktop commands
        let commands = [
            ("cmd-theme", "切换液态玻璃主题", "在 6 套精选瓷白/棱镜主题之间循环切换"),
            ("cmd-shot", "截取桌面屏幕", "保存全屏 PNG 到 ~/Pictures/Screenshots 并复制路径"),
            ("cmd-drawer", "打开控制与通知中心", "Wi-Fi / 蓝牙 / 音频输出 / 亮度 / 通知 / 剪贴板"),
            ("cmd-tiling", "切换窗口浮窗 / 平铺模式", "实时切换当前工作区布局模式"),
            ("cmd-files", "打开文件管理 Files", "原生文件浏览、废纸篓与撤销"),
            ("cmd-settings", "打开系统设置 Settings", "主题、液态玻璃光学、GPUI 渲染引擎与底栏"),
            ("cmd-software", "打开软件中心 Software", "浏览与安装 APT/Flatpak 应用、检查系统更新"),
            ("cmd-monitor", "打开系统监视器 Monitor", "查看 CPU/内存/网络与 Tandem 服务进程"),
            ("cmd-capture", "打开截图与录屏 Capture", "全屏/区域截图、延时拍摄与 Wayland 录屏"),
            ("cmd-disks", "打开磁盘与存储 Disks", "块设备分区、挂载、弹出与磁盘空间分析"),
            ("cmd-archive", "打开归档管理器 Archive", "压缩包浏览、解压与 tar/zip 打包"),
            ("cmd-keyring", "打开密码与密钥 Keyring", "SSH/GPG 密钥、网络凭据与密钥环管理"),
            ("cmd-preview", "打开通用预览 Preview", "PDF 文档阅读、图片查看与快速检索"),
            ("cmd-videos", "打开视频播放器 Videos", "本地视频库、元数据探测与硬件播放"),
            ("cmd-editor", "打开文本编辑器 Editor", "多标签轻量文本与代码编辑"),
            ("cmd-tasks", "打开待办与提醒 Tasks", "清单分组、优先级与本地到期提醒"),
            ("cmd-clock", "打开时钟与专注 Clock", "世界时钟、闹钟、番茄专注与秒表"),
            ("cmd-assistant", "打开 AI 任务中心 Assistant", "意图规划、步骤审批、回执与逆序撤销"),
            ("cmd-audit", "打开权限与审计中心 Audit", "Agent 授权边界、ACI 沙盒插件与审计日志"),
            ("cmd-models", "打开本地模型中心 Models", "Qwen3/BGE/CLIP 权重与本机算力调度"),
            ("cmd-reload", "重启桌面壳", "不退出已打开应用，立即生效新渲染引擎"),
            ("cmd-lock", "锁定屏幕", "立即锁定当前桌面会话"),
            ("cmd-suspend", "睡眠", "挂起当前主机"),
            ("cmd-logout", "注销当前会话", "退出当前 TandemOS 桌面会话返回登录页"),
            ("cmd-reboot", "重新启动", "重启计算机"),
            ("cmd-poweroff", "关机", "关闭计算机"),
        ];
        for (id, label, subtitle) in commands {
            if label.to_ascii_lowercase().contains(&q)
                || subtitle.to_ascii_lowercase().contains(&q)
                || id.contains(&q)
            {
                out.push(LauncherItem::Command {
                    id,
                    label,
                    subtitle,
                });
            }
        }

        // 3. Home file matches
        for f in &self.file_hits {
            out.push(LauncherItem::File {
                name: f.name.clone(),
                path: f.path.clone(),
                is_dir: f.is_dir,
            });
        }

        out.truncate(10);
        out
    }

    fn close_self(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| {
            s.launcher_handle = None;
            s.launcher_open = false;
            s.touch_overlay();
            cx.notify();
        });
        if self.layer_shell_mode {
            window.remove_window();
        }
    }

    fn execute_item(&mut self, item: LauncherItem, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let layer_mode = self.layer_shell_mode;
        match item {
            LauncherItem::Calc { expr, result } => {
                let _ = clipboard::write_wayland_clipboard(&result);
                store.update(cx, |s, cx| {
                    s.notifications.push_local(
                        "计算器",
                        &format!("{expr} = {result}"),
                        "计算结果已复制到剪贴板",
                    );
                    cx.notify();
                });
            }
            LauncherItem::App { id, .. } => {
                if !apps::open_builtin_app(&id, &store, cx) {
                    store.update(cx, |s, cx| s.activate_or_launch_app(&id, cx));
                }
            }
            LauncherItem::Command { id, .. } => match id {
                "cmd-files" => open_files_window(&store, cx),
                "cmd-settings" => open_settings_window(&store, cx),
                "cmd-software" => {
                    apps::open_builtin_app(tandem_core::catalog::SOFTWARE_ID, &store, cx);
                }
                "cmd-monitor" => {
                    apps::open_builtin_app(tandem_core::catalog::MONITOR_ID, &store, cx);
                }
                "cmd-capture" => {
                    apps::open_builtin_app(tandem_core::catalog::CAPTURE_ID, &store, cx);
                }
                "cmd-disks" => {
                    apps::open_builtin_app(tandem_core::catalog::DISKS_ID, &store, cx);
                }
                "cmd-archive" => {
                    apps::open_builtin_app(tandem_core::catalog::ARCHIVE_ID, &store, cx);
                }
                "cmd-keyring" => {
                    apps::open_builtin_app(tandem_core::catalog::KEYRING_ID, &store, cx);
                }
                "cmd-preview" => {
                    apps::open_builtin_app(tandem_core::catalog::PREVIEW_ID, &store, cx);
                }
                "cmd-videos" => {
                    apps::open_builtin_app(tandem_core::catalog::VIDEOS_ID, &store, cx);
                }
                "cmd-editor" => {
                    apps::open_builtin_app(tandem_core::catalog::EDITOR_ID, &store, cx);
                }
                "cmd-tasks" => {
                    apps::open_builtin_app(tandem_core::catalog::TASKS_ID, &store, cx);
                }
                "cmd-clock" => {
                    apps::open_builtin_app(tandem_core::catalog::CLOCK_ID, &store, cx);
                }
                "cmd-assistant" => {
                    apps::open_builtin_app(tandem_core::catalog::ASSISTANT_ID, &store, cx);
                }
                "cmd-audit" => {
                    apps::open_builtin_app(tandem_core::catalog::AUDIT_ID, &store, cx);
                }
                "cmd-models" => {
                    apps::open_builtin_app(tandem_core::catalog::MODELS_ID, &store, cx);
                }
                "cmd-tiling" => store.update(cx, |s, cx| s.toggle_tiling(cx)),
                "cmd-theme" => store.update(cx, |s, cx| s.cycle_theme(cx)),
                "cmd-shot" => {
                    self.close_self(window, cx);
                    store.update(cx, |s, cx| s.capture_screenshot(cx));
                    return;
                }
                "cmd-drawer" => toggle_right_drawer(&store, layer_mode, cx),
                "cmd-reload" => store.update(cx, |s, _| s.restart_shell_in_place()),
                "cmd-lock" => store.update(cx, |s, cx| s.lock_screen(cx)),
                "cmd-suspend" => store.update(cx, |s, cx| s.suspend_system(cx)),
                "cmd-logout" => store.update(cx, |s, cx| s.logout_session(cx)),
                "cmd-reboot" => store.update(cx, |s, cx| s.reboot_system(cx)),
                "cmd-poweroff" => store.update(cx, |s, cx| s.poweroff_system(cx)),
                _ => {}
            },
            LauncherItem::File { path, is_dir, .. } => {
                if is_dir {
                    store.update(cx, |s, cx| {
                        s.files_initial_dir = Some(path.clone());
                        cx.notify();
                    });
                    open_files_window(&store, cx);
                } else {
                    let _ = files::open_with_default_app(&path);
                }
            }
        }
        self.close_self(window, cx);
    }

    fn ensure_grid_row_visible(&mut self) {
        let row = self.selected / GRID_COLS;
        if row < self.scroll_row {
            self.scroll_row = row;
        } else if row >= self.scroll_row + GRID_PAGE_ROWS {
            self.scroll_row = row + 1 - GRID_PAGE_ROWS;
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if key == "escape" {
            self.close_self(window, cx);
            return;
        }

        if self.is_grid_mode() {
            let apps = self.grid_apps(cx);
            let len = apps.len();
            match key {
                "tab" => {
                    self.category = self.category.next();
                    self.selected = 0;
                    self.scroll_row = 0;
                    cx.notify();
                    return;
                }
                "right" if len > 0 => {
                    self.selected = (self.selected + 1).min(len - 1);
                    self.ensure_grid_row_visible();
                    cx.notify();
                    return;
                }
                "left" if len > 0 => {
                    self.selected = self.selected.saturating_sub(1);
                    self.ensure_grid_row_visible();
                    cx.notify();
                    return;
                }
                "down" if len > 0 => {
                    if self.selected + GRID_COLS < len {
                        self.selected += GRID_COLS;
                        self.ensure_grid_row_visible();
                    }
                    cx.notify();
                    return;
                }
                "up" if len > 0 => {
                    if self.selected >= GRID_COLS {
                        self.selected -= GRID_COLS;
                        self.ensure_grid_row_visible();
                    }
                    cx.notify();
                    return;
                }
                "enter" => {
                    if let Some(app) = apps.into_iter().nth(self.selected) {
                        self.execute_item(
                            LauncherItem::App {
                                id: app.id,
                                name: app.name,
                                subtitle: app.description,
                            },
                            window,
                            cx,
                        );
                    }
                    return;
                }
                _ => {}
            }
        } else {
            match key {
                "backspace" => {
                    self.query.pop();
                    self.selected = 0;
                    self.scroll_row = 0;
                    self.refresh_file_hits();
                    cx.notify();
                    return;
                }
                "down" => {
                    let len = self.build_search_results(cx).len();
                    if len > 0 {
                        self.selected = (self.selected + 1) % len;
                        cx.notify();
                    }
                    return;
                }
                "up" => {
                    let len = self.build_search_results(cx).len();
                    if len > 0 {
                        self.selected = (self.selected + len - 1) % len;
                        cx.notify();
                    }
                    return;
                }
                "enter" => {
                    let results = self.build_search_results(cx);
                    if let Some(item) = results.into_iter().nth(self.selected) {
                        self.execute_item(item, window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }

        if !ev.keystroke.modifiers.control
            && !ev.keystroke.modifiers.alt
            && !ev.keystroke.modifiers.platform
            && let Some(ch) = ev.keystroke.key_char.as_deref()
            && !ch.is_empty()
            && !ch.chars().all(|c| c.is_control())
        {
            self.query.push_str(ch);
            self.selected = 0;
            self.scroll_row = 0;
            self.refresh_file_hits();
            cx.notify();
        }
    }
}

impl Focusable for LauncherOverlay {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_launcher_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<LauncherOverlay>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(0.0), px(0.0)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-launcher".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: true,
        app_id: Some("tandem-shell-launcher".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        cx.new(|cx| LauncherOverlay::new(store, true, window, cx))
    })
}

impl Render for LauncherOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, settings, brand) = self.store.update(cx, |s, _| {
            let t = s.tokens();
            (t, s.settings.clone(), s.icons.brand_mark(t.dark))
        });

        let vp = window.viewport_size();
        let vw = f32::from(vp.width).max(760.0);
        let vh = f32::from(vp.height).max(600.0);
        let card_w = 724.0_f32;
        let card_h = 528.0_f32;
        let card_x = ((vw - card_w) * 0.5).max(16.0).round();
        let card_y = (((vh - card_h) * 0.36).clamp(64.0, 176.0))
            .min((vh - card_h - 110.0).max(46.0))
            .round();

        if self.layer_shell_mode {
            let piece = glass_util::liquid_piece(
                card_x,
                card_y,
                card_w,
                card_h,
                tokens.window_radius,
                tokens.dark,
                &tokens.drawer_glass,
                &settings,
                false,
            );
            window.set_glass_pieces(&[piece]);
        }

        let overlay_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.drawer_glass.tint_rgba,
            self.layer_shell_mode,
        ));
        let query_display = if self.query.is_empty() {
            "搜索应用、系统命令、主目录文件，或直接输入算式（如 1920/2）…".to_string()
        } else {
            self.query.clone()
        };
        let query_empty = self.query.is_empty();
        let grid_mode = self.is_grid_mode();

        let body_el: AnyElement = if grid_mode {
            let apps = self.grid_apps(cx);
            let total_rows = apps.len().div_ceil(GRID_COLS);
            let max_scroll = total_rows.saturating_sub(GRID_PAGE_ROWS);
            if self.scroll_row > max_scroll {
                self.scroll_row = max_scroll;
            }
            let start = self.scroll_row * GRID_COLS;
            let visible_apps: Vec<(usize, Application, Option<Arc<RenderImage>>)> =
                self.store.update(cx, |s, _| {
                    apps.into_iter()
                        .enumerate()
                        .skip(start)
                        .take(GRID_COLS * GRID_PAGE_ROWS)
                        .map(|(idx, app)| {
                            let icon = s.icons.app_icon(&app);
                            (idx, app, icon)
                        })
                        .collect()
                });

            let rows: Vec<_> = visible_apps
                .chunks(GRID_COLS)
                .map(|c| c.to_vec())
                .collect();

            let page_hint = if total_rows > GRID_PAGE_ROWS {
                format!(
                    "第 {}-{} 行 / 共 {} 行（↑↓ 翻页 · Tab 切换分类）",
                    self.scroll_row + 1,
                    (self.scroll_row + GRID_PAGE_ROWS).min(total_rows),
                    total_rows
                )
            } else {
                "方向键选择 · Tab 切换分类 · Enter 启动 · Esc 关闭".into()
            };

            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(10.0))
                // Category filter chips (WacOS Spotlight Apps bar)
                .child(
                    div()
                        .px(px(14.0))
                        .pt(px(10.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children(AppCategory::ALL.iter().copied().enumerate().map(|(i, cat)| {
                            let active = self.category == cat;
                            div()
                                .id(("launch-cat", i))
                                .px(px(11.0))
                                .py(px(4.5))
                                .rounded_full()
                                .bg(rgba(if active {
                                    tokens.accent_fill
                                } else {
                                    tokens.pill_inactive_bg
                                }))
                                .border_1()
                                .border_color(rgba(tokens.hairline))
                                .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .font_weight(if active {
                                    gpui::FontWeight::SEMIBOLD
                                } else {
                                    gpui::FontWeight::NORMAL
                                })
                                .text_color(rgba(if active {
                                    tokens.accent_text
                                } else {
                                    tokens.text_secondary
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.category = cat;
                                    this.selected = 0;
                                    this.scroll_row = 0;
                                    cx.notify();
                                }))
                                .child(cat.label())
                        })),
                )
                // 6-column visual App Grid
                .child(
                    div()
                        .flex_1()
                        .px(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .children(rows.into_iter().map(|row| {
                            div()
                                .w_full()
                                .flex()
                                .gap(px(6.0))
                                .children(row.into_iter().map(|(idx, app, icon)| {
                                    let active = idx == self.selected;
                                    let app_id = app.id.clone();
                                    let app_name = app.name.clone();
                                    let app_desc = app.description.clone();
                                    let short_name: String = if app.name.chars().count() > 10 {
                                        format!("{}…", app.name.chars().take(9).collect::<String>())
                                    } else {
                                        app.name.clone()
                                    };
                                    let letter = app
                                        .name
                                        .chars()
                                        .next()
                                        .map(|c| c.to_uppercase().to_string())
                                        .unwrap_or_else(|| "A".into());
                                    div()
                                        .id(("grid-app", idx))
                                        .w(px(110.0))
                                        .h(px(86.0))
                                        .p(px(6.0))
                                        .rounded(px(14.0))
                                        .bg(rgba(if active {
                                            tokens.accent_fill
                                        } else {
                                            0x00000000
                                        }))
                                        .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                        .cursor_pointer()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.0))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.execute_item(
                                                LauncherItem::App {
                                                    id: app_id.clone(),
                                                    name: app_name.clone(),
                                                    subtitle: app_desc.clone(),
                                                },
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(if let Some(image) = icon {
                                            img(image).w(px(44.0)).h(px(44.0)).into_any_element()
                                        } else {
                                            div()
                                                .w(px(44.0))
                                                .h(px(44.0))
                                                .rounded(px(12.0))
                                                .bg(rgba(tokens.pill_inactive_bg))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(16.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .child(letter)
                                                .into_any_element()
                                        })
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_weight(if active {
                                                    gpui::FontWeight::SEMIBOLD
                                                } else {
                                                    gpui::FontWeight::NORMAL
                                                })
                                                .text_color(rgba(if active {
                                                    tokens.accent_text
                                                } else {
                                                    tokens.text_primary
                                                }))
                                                .child(short_name),
                                        )
                                }))
                        })),
                )
                // Footer hint
                .child(
                    div()
                        .px(px(16.0))
                        .py(px(8.0))
                        .border_t_1()
                        .border_color(rgba(tokens.hairline))
                        .text_size(px(11.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(page_hint),
                )
                .into_any_element()
        } else {
            let results = self.build_search_results(cx);
            let selected_idx = self.selected.min(results.len().saturating_sub(1));
            let icons: Vec<Option<Arc<RenderImage>>> = self.store.update(cx, |s, _| {
                results
                    .iter()
                    .map(|item| match item {
                        LauncherItem::App { id, .. } => s
                            .apps
                            .iter()
                            .find(|a| a.id == *id)
                            .cloned()
                            .and_then(|a| s.icons.app_icon(&a)),
                        _ => None,
                    })
                    .collect()
            });

            div()
                .flex_1()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(results.into_iter().zip(icons).enumerate().map(
                    |(idx, (item, icon))| {
                        let active = idx == selected_idx;
                        let is_hero = idx == 0;
                        let item_for_click = item.clone();
                        let (badge, title, subtitle) = match &item {
                            LauncherItem::Calc { expr, result } => (
                                "计算",
                                format!("= {result}"),
                                format!("{expr} · 回车复制结果"),
                            ),
                            LauncherItem::App { name, subtitle, .. } => {
                                ("应用", name.clone(), subtitle.clone())
                            }
                            LauncherItem::Command {
                                label, subtitle, ..
                            } => ("命令", (*label).to_string(), (*subtitle).to_string()),
                            LauncherItem::File {
                                name, path, is_dir, ..
                            } => (
                                if *is_dir { "目录" } else { "文件" },
                                name.clone(),
                                path.display().to_string(),
                            ),
                        };

                        div()
                            .id(("launcher-row", idx))
                            .w_full()
                            .px(px(12.0))
                            .py(px(if is_hero { 10.0 } else { 7.0 }))
                            .rounded(px(if is_hero { 15.0 } else { 11.0 }))
                            .bg(rgba(if active {
                                tokens.accent_fill
                            } else if is_hero {
                                tokens.card_glass.tint_rgba
                            } else {
                                0x00000000
                            }))
                            .border_1()
                            .border_color(rgba(if is_hero || active {
                                tokens.hairline
                            } else {
                                0x00000000
                            }))
                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.execute_item(item_for_click.clone(), window, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(if let Some(image) = icon {
                                        let sz = if is_hero { 34.0 } else { 22.0 };
                                        img(image).w(px(sz)).h(px(sz)).into_any_element()
                                    } else {
                                        div()
                                            .px(px(7.0))
                                            .py(px(3.0))
                                            .rounded(px(7.0))
                                            .bg(rgba(tokens.pill_inactive_bg))
                                            .text_size(px(10.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child(badge)
                                            .into_any_element()
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_size(px(if is_hero { 15.0 } else { 13.0 }))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(rgba(if active {
                                                        tokens.accent_text
                                                    } else {
                                                        tokens.text_primary
                                                    }))
                                                    .child(title),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(rgba(if active {
                                                        tokens.accent_text
                                                    } else {
                                                        tokens.text_muted
                                                    }))
                                                    .child(subtitle),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgba(if active {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_muted
                                    }))
                                    .child(if active { "↵ 打开" } else { badge }),
                            )
                    },
                ))
                .into_any_element()
        };

        // Full-screen transparent backdrop: clicking outside dismisses Launcher (macOS-style).
        div()
            .id("launcher-backdrop")
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.close_self(window, cx);
                }),
            )
            .child(
                div()
                    .id("launcher-card")
                    .absolute()
                    .left(px(card_x))
                    .top(px(card_y))
                    .w(px(card_w))
                    .h(px(card_h))
                    .rounded(px(tokens.window_radius))
                    .bg(overlay_bg)
                    .when(!self.layer_shell_mode, |d| {
                        d.border_1()
                            .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
                    })
                    .shadow(glass_util::floating_overlay_shadows(tokens.dark))
                    .flex()
                    .flex_col()
                    .text_color(rgba(tokens.text_primary))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // Search input header bar
                    .child(
                        div()
                            .w_full()
                            .h(px(54.0))
                            .px(px(16.0))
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
                                    .children(brand.map(|i| img(i).w(px(18.0)).h(px(18.0))))
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .text_color(rgba(if query_empty {
                                                tokens.text_muted
                                            } else {
                                                tokens.text_primary
                                            }))
                                            .child(query_display),
                                    ),
                            )
                            .child(
                                div()
                                    .id("launcher-close")
                                    .px(px(9.0))
                                    .py(px(3.5))
                                    .rounded_full()
                                    .bg(rgba(tokens.pill_inactive_bg))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .text_color(rgba(tokens.text_secondary))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_self(window, cx);
                                    }))
                                    .child("ESC"),
                            ),
                    )
                    .child(body_el),
            )
    }
}
