//! WacOS-Inspired Multi-Page TandemOS System Settings Center (`Settings`).
//!
//! Architecture ported from WacOS `settings_view.rs` + `settings_model.rs`:
//! - Frosted `NATIVE_FROST` left navigation sidebar with live search & icon badges
//! - Apple-HIG grouped inset cards with 1px hairline row dividers
//! - Native pill Toggle Switches (`40×22px`), `−/+` precision sliders, and
//!   visual 2×3 Theme Gallery + Appearance Mode thumbnails
//! - Six pages: 外观与主题, 透明度与液态玻璃, 桌面与底栏, 网络与声音, 渲染引擎, 关于本机.

use crate::{
    chrome::{WINDOW_HEADER_HEIGHT, window_header, window_resize_handles},
    glass_util,
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    RenderImage, SharedString, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, div, img, prelude::*, px, rgb, rgba, size,
};
use std::sync::Arc;
use tandem_core::{
    catalog::Application,
    connectivity::{ConnectivityAction, ConnectivityStatus},
    settings::{RendererPreference, ShellSettings},
    theme::{DesktopTheme, ThemeTokens, WindowControlsStyle},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsPage {
    Appearance,
    Transparency,
    DesktopDock,
    Connectivity,
    Renderer,
    About,
}

impl SettingsPage {
    const ALL: &'static [SettingsPage] = &[
        Self::Appearance,
        Self::Transparency,
        Self::DesktopDock,
        Self::Connectivity,
        Self::Renderer,
        Self::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Appearance => "外观与主题",
            Self::Transparency => "透明度与玻璃",
            Self::DesktopDock => "桌面与底栏",
            Self::Connectivity => "网络与声音",
            Self::Renderer => "渲染引擎",
            Self::About => "关于本机",
        }
    }

    fn badge_glyph(self) -> &'static str {
        match self {
            Self::Appearance => "◐",
            Self::Transparency => "✦",
            Self::DesktopDock => "▭",
            Self::Connectivity => "◎",
            Self::Renderer => "◈",
            Self::About => "i",
        }
    }

    fn badge_color(self) -> u32 {
        match self {
            Self::Appearance => 0x2F80EDFF,
            Self::Transparency => 0x7C5CFCFF,
            Self::DesktopDock => 0x239F7EFF,
            Self::Connectivity => 0x0A84FFFF,
            Self::Renderer => 0xE67E22FF,
            Self::About => 0x64748BFF,
        }
    }

    fn keywords(self) -> &'static str {
        match self {
            Self::Appearance => "外观 主题 壁纸 晴空 瓷白 银白 羊脂 樱雾 青瓷 棱镜 深色 浅色 夜间",
            Self::Transparency => "透明 玻璃 模糊 折射 色散 阴影 边框 焦点 动态",
            Self::DesktopDock => "桌面 底栏 dock 放大 图标 尺寸 窗控 按钮 时钟 平铺 浮窗 固定",
            Self::Connectivity => "网络 wifi 蓝牙 声音 音频 输出 扬声器 耳机",
            Self::Renderer => "渲染 引擎 gpui wgpu skia vulkan opengl cpu 性能",
            Self::About => "关于 本机 系统 内核 cpu 内存 合成器 wayland 配置",
        }
    }
}

struct MachineInfo {
    hostname: String,
    os_name: String,
    kernel: String,
    cpu: String,
    mem_gib: String,
}

impl MachineInfo {
    fn read() -> Self {
        let hostname = std::fs::read_to_string("/etc/hostname")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "tandem-linux".into());
        let os_name = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.strip_prefix("PRETTY_NAME=")
                        .map(|v| v.trim_matches('"').to_string())
                })
            })
            .unwrap_or_else(|| "TandemOS (Debian 13)".into());
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| "Linux".into());
        let cpu = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    l.strip_prefix("model name")
                        .and_then(|r| r.split_once(':'))
                        .map(|(_, v)| v.trim().to_string())
                })
            })
            .unwrap_or_else(|| "x86_64 Processor".into());
        let mem_gib = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| {
                s.lines().find_map(|l| {
                    let kb: f64 = l
                        .strip_prefix("MemTotal:")?
                        .split_whitespace()
                        .next()?
                        .parse()
                        .ok()?;
                    Some(format!("{:.1} GiB", kb / 1024.0 / 1024.0))
                })
            })
            .unwrap_or_else(|| "--".into());
        Self {
            hostname,
            os_name,
            kernel,
            cpu,
            mem_gib,
        }
    }
}

pub struct SettingsApp {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    page: SettingsPage,
    query: String,
    machine: MachineInfo,
}

impl SettingsApp {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |this, store, cx| {
            let jump_about = store.update(cx, |s, _| std::mem::take(&mut s.settings_initial_about));
            if jump_about {
                this.page = SettingsPage::About;
            }
            cx.notify();
        })
        .detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let start_about = store.update(cx, |s, _| std::mem::take(&mut s.settings_initial_about));
        Self {
            store,
            focus_handle,
            page: if start_about {
                SettingsPage::About
            } else {
                SettingsPage::Appearance
            },
            query: String::new(),
            machine: MachineInfo::read(),
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.control && (key == "w" || key == "q") {
            self.store.update(cx, |s, _| s.settings_handle = None);
            window.remove_window();
            return;
        }
        match key {
            "escape" => {
                if !self.query.is_empty() {
                    self.query.clear();
                    cx.notify();
                } else {
                    self.store.update(cx, |s, _| s.settings_handle = None);
                    window.remove_window();
                }
            }
            "backspace" => {
                self.query.pop();
                cx.notify();
            }
            _ => {
                if !ev.keystroke.modifiers.control
                    && !ev.keystroke.modifiers.alt
                    && !ev.keystroke.modifiers.platform
                    && let Some(ch) = ev.keystroke.key_char.as_deref()
                    && !ch.is_empty()
                    && !ch.chars().all(|c| c.is_control())
                {
                    self.query.push_str(ch);
                    let q = self.query.trim().to_ascii_lowercase();
                    if let Some(&first_match) = SettingsPage::ALL
                        .iter()
                        .find(|p| p.title().to_ascii_lowercase().contains(&q) || p.keywords().contains(&q))
                    {
                        self.page = first_match;
                    }
                    cx.notify();
                }
            }
        }
    }
}

impl Focusable for SettingsApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_settings_app(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<SettingsApp>>> {
    let bounds = Bounds::centered(None, size(px(920.0), px(640.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from("系统设置 · TandemOS")),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Blurred,
        focus: true,
        app_id: Some("tandem-settings".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        cx.new(|cx| SettingsApp::new(store, window, cx))
    })
}

impl Render for SettingsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_page = self.page;
        let (
            tokens,
            settings,
            controls_style,
            app_icons,
            pinned_ids,
            comp_kind,
            ws_count,
            win_count,
            tiling_on,
            active_hint_on,
            active_renderer,
            config_path_text,
            wifi_on,
            wifi_name,
            bt_on,
            connectivity,
            conn_loading,
        ) = self.store.update(cx, |state, _| {
            let tokens = state.tokens();
            let settings = state.settings.clone();
            let controls_style = state.window_controls_style();
            let (pinned_ids, app_icons) = if active_page == SettingsPage::DesktopDock {
                let pinned: Vec<String> = state.deck_apps.iter().map(|a| a.id.clone()).collect();
                let icons: Vec<(Application, Option<Arc<RenderImage>>)> = state
                    .apps
                    .iter()
                    .take(18)
                    .cloned()
                    .map(|app| {
                        let ic = state.icons.app_icon(&app);
                        (app, ic)
                    })
                    .collect();
                (pinned, icons)
            } else {
                (Vec::new(), Vec::new())
            };
            let active_hint_on = state.compositor_active_hint_enabled();
            let connectivity = if active_page == SettingsPage::Connectivity {
                state.connectivity.clone()
            } else {
                ConnectivityStatus::default()
            };
            (
                tokens,
                settings,
                controls_style,
                app_icons,
                pinned_ids,
                state.compositor.kind.label(),
                state.compositor.workspaces.len(),
                state.compositor.windows.len(),
                state.compositor.active_tiling_enabled(),
                active_hint_on,
                state.active_renderer_label.clone(),
                state
                    .settings_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "~/.config/tandem/shell.json".into()),
                state.system.wifi == Some(true),
                state.system.wifi_name.clone(),
                state.system.bluetooth == Some(true),
                connectivity,
                state.connectivity_loading,
            )
        });

        glass_util::submit_split_window_frost(window, WINDOW_HEADER_HEIGHT, 224.0, &tokens);

        let canvas_bg = rgba(tokens.window_canvas_bg);
        let sidebar_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.sidebar_frost.tint_rgba,
            true,
        ));
        let store_close = self.store.clone();
        let q_lower = self.query.trim().to_ascii_lowercase();
        let visible_pages: Vec<SettingsPage> = SettingsPage::ALL
            .iter()
            .copied()
            .filter(|p| {
                q_lower.is_empty()
                    || p.title().to_ascii_lowercase().contains(&q_lower)
                    || p.keywords().contains(&q_lower)
            })
            .collect();

        div()
            .id("settings-root")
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
            // Independent full-width window titlebar across the entire top
            .child(
                div()
                    .w_full()
                    .bg(sidebar_bg)
                    .border_b_1()
                    .border_color(rgba(tokens.hairline))
                    .child(window_header(
                        "settings-hdr",
                        format!("系统设置 · {}", self.page.title()),
                        controls_style,
                        &tokens,
                        move |_, window, cx| {
                            store_close.update(cx, |s, _| s.settings_handle = None);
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
                    // Left frosted WacOS-style sidebar with live search & color-badged pages
                    .child(
                        div()
                            .w(px(224.0))
                            .h_full()
                            .bg(sidebar_bg)
                            .border_r_1()
                            .border_color(rgba(tokens.hairline))
                            .p(px(12.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            // Search bar
                            .child(
                                div()
                                    .w_full()
                                    .h(px(30.0))
                                    .px(px(10.0))
                                    .rounded(px(9.0))
                                    .bg(rgba(tokens.pill_inactive_bg))
                                    .border_1()
                                    .border_color(rgba(tokens.hairline))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(11.5))
                                    .text_color(rgba(if self.query.is_empty() {
                                        tokens.text_muted
                                    } else {
                                        tokens.text_primary
                                    }))
                                    .child(if self.query.is_empty() {
                                        "搜索设置项…".to_string()
                                    } else {
                                        self.query.clone()
                                    }),
                            )
                            // Navigation items
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .children(visible_pages.into_iter().map(|pg| {
                                        let active = self.page == pg;
                                        let store_conn = self.store.clone();
                                        div()
                                            .id(("settings-nav", pg as usize))
                                            .w_full()
                                            .px(px(9.0))
                                            .py(px(7.0))
                                            .rounded(px(10.0))
                                            .bg(rgba(if active {
                                                tokens.accent_fill
                                            } else {
                                                0x00000000
                                            }))
                                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .gap(px(9.0))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.page = pg;
                                                if pg == SettingsPage::Connectivity {
                                                    store_conn
                                                        .update(cx, |s, cx| s.refresh_connectivity(cx));
                                                }
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .w(px(22.0))
                                                    .h(px(22.0))
                                                    .rounded(px(6.5))
                                                    .bg(rgba(pg.badge_color()))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .child(pg.badge_glyph()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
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
                                                    .child(pg.title()),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .text_size(px(10.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(format!("TandemOS · {}", tokens.theme.name())),
                            ),
                    )
                    // Right content pane
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(canvas_bg)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("settings-scroll")
                                    .flex_1()
                                    .px(px(22.0))
                                    .py(px(16.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(14.0))
                                    .overflow_y_scroll()
                                    .child(match self.page {
                                SettingsPage::Appearance => {
                                    self.render_appearance(&tokens, &settings)
                                }
                                SettingsPage::Transparency => {
                                    self.render_transparency(&tokens, &settings, active_hint_on)
                                }
                                SettingsPage::DesktopDock => self.render_desktop_dock(
                                    &tokens,
                                    &settings,
                                    tiling_on,
                                    &app_icons,
                                    &pinned_ids,
                                ),
                                SettingsPage::Connectivity => self.render_connectivity(
                                    &tokens,
                                    wifi_on,
                                    &wifi_name,
                                    bt_on,
                                    &connectivity,
                                    conn_loading,
                                ),
                                SettingsPage::Renderer => {
                                    self.render_renderer(&tokens, &settings, &active_renderer)
                                }
                                SettingsPage::About => self.render_about(
                                    &tokens,
                                    comp_kind,
                                    ws_count,
                                    win_count,
                                    &active_renderer,
                                    &config_path_text,
                                ),
                            }),
                    ),
                    ),
            )
            .children(window_resize_handles("settings"))
    }
}

impl SettingsApp {
    fn render_appearance(&self, tokens: &ThemeTokens, settings: &ShellSettings) -> AnyElement {
        let active_theme = tokens.theme;
        let auto_night = settings.auto_night_dark;
        let s_auto = self.store.clone();
        let s_light = self.store.clone();
        let s_dark = self.store.clone();

        let render_row = |themes: &[DesktopTheme]| {
            div()
                .w_full()
                .flex()
                .gap(px(10.0))
                .children(themes.iter().copied().enumerate().map(|(i, theme)| {
                    let selected = active_theme == theme;
                    let [sw0, sw1, sw2] = theme.swatches();
                    let store = self.store.clone();
                    div()
                        .id((theme.id(), i))
                        .flex_1()
                        .p(px(10.0))
                        .rounded(px(14.0))
                        .bg(rgba(if selected {
                            tokens.accent_fill
                        } else {
                            tokens.pill_inactive_bg
                        }))
                        .border_1()
                        .border_color(rgba(if selected {
                            tokens.running_dot
                        } else {
                            tokens.hairline
                        }))
                        .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .on_click(move |_, _, cx| {
                            store.update(cx, |s, cx| s.set_theme(theme, cx));
                        })
                        .child(
                            div()
                                .w_full()
                                .h(px(32.0))
                                .rounded(px(9.0))
                                .overflow_hidden()
                                .border_1()
                                .border_color(rgba(tokens.hairline))
                                .flex()
                                .child(div().flex_1().h_full().bg(rgba(sw0)))
                                .child(div().w(px(38.0)).h_full().bg(rgba(sw1)))
                                .child(div().w(px(24.0)).h_full().bg(rgba(sw2))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgba(if selected {
                                            tokens.accent_text
                                        } else {
                                            tokens.text_primary
                                        }))
                                        .child(theme.name()),
                                )
                                .children(selected.then(|| {
                                    div()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(rgba(tokens.running_dot))
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(rgba(if selected {
                                    tokens.accent_text
                                } else {
                                    tokens.text_muted
                                }))
                                .child(theme.subtitle()),
                        )
                }))
        };

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(grouped_card(
                "精选液态玻璃主题",
                tokens,
                vec![
                    div()
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(render_row(&DesktopTheme::ALL[0..3]))
                        .child(render_row(&DesktopTheme::ALL[3..6]))
                        .into_any_element(),
                ],
            ))
            .child(grouped_card(
                "明暗外观与昼夜策略",
                tokens,
                vec![
                    inset_row(
                        "快速明暗倾向",
                        "切换默认瓷白或高光深海棱镜",
                        tokens,
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(seg_pill(
                                "ap-light",
                                "浅色瓷白",
                                !tokens.dark && !auto_night,
                                tokens,
                                move |_, _, cx| {
                                    s_light.update(cx, |s, cx| {
                                        s.set_theme(DesktopTheme::DaylightPorcelain, cx);
                                    });
                                },
                            ))
                            .child(seg_pill(
                                "ap-dark",
                                "深海棱镜",
                                tokens.dark && !auto_night,
                                tokens,
                                move |_, _, cx| {
                                    s_dark.update(cx, |s, cx| {
                                        s.set_theme(DesktopTheme::ObsidianPrism, cx);
                                    });
                                },
                            ))
                            .into_any_element(),
                    ),
                    inset_row(
                        "夜间自动切换深海棱镜",
                        "19:00–07:00 自动启用深色晶曜玻璃，白天恢复所选白系主题",
                        tokens,
                        ios_toggle("ap-auto-night", auto_night, tokens, move |_, _, cx| {
                            s_auto.update(cx, |s, cx| s.set_auto_night_dark(!auto_night, cx));
                        }),
                    ),
                ],
            ))
            .into_any_element()
    }

    fn render_transparency(
        &self,
        tokens: &ThemeTokens,
        settings: &ShellSettings,
        active_hint_on: bool,
    ) -> AnyElement {
        let s_blur_dec = self.store.clone();
        let s_blur_inc = self.store.clone();
        let s_refr_dec = self.store.clone();
        let s_refr_inc = self.store.clone();
        let s_chrom = self.store.clone();
        let s_motion = self.store.clone();
        let s_hint = self.store.clone();

        let blur = settings.glass_blur_sigma;
        let refr = settings.glass_refraction;

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(grouped_card(
                "合成器液态玻璃光学（tandem_glass_v1）",
                tokens,
                vec![
                    inset_row(
                        "模糊半径 (Blur σ)",
                        "控制顶栏、底栏与控制中心实时后景模糊柔和度",
                        tokens,
                        step_slider(
                            "tr-blur",
                            blur,
                            0.0,
                            24.0,
                            format!("{blur:.0} px"),
                            tokens,
                            move |_, _, cx| {
                                s_blur_dec.update(cx, |s, cx| s.set_glass_blur((blur - 2.0).max(0.0), cx));
                            },
                            move |_, _, cx| {
                                s_blur_inc.update(cx, |s, cx| s.set_glass_blur((blur + 2.0).min(24.0), cx));
                            },
                        ),
                    ),
                    inset_row(
                        "Snell 凸透镜折射强度",
                        "WacOS 解析折射曲线（n = 1.5），设为 0 为纯磨砂",
                        tokens,
                        step_slider(
                            "tr-refr",
                            refr,
                            0.0,
                            1.0,
                            format!("{}%", (refr * 100.0).round() as u32),
                            tokens,
                            move |_, _, cx| {
                                s_refr_dec.update(cx, |s, cx| {
                                    s.set_glass_refraction((refr - 0.12).max(0.0), cx);
                                });
                            },
                            move |_, _, cx| {
                                s_refr_inc.update(cx, |s, cx| {
                                    s.set_glass_refraction((refr + 0.12).min(1.0), cx);
                                });
                            },
                        ),
                    ),
                    inset_row(
                        "RGB ±10% 边缘色散",
                        "玻璃高光倒角处的细微棱镜分光效果",
                        tokens,
                        ios_toggle("tr-chrom", settings.glass_chromatic, tokens, move |_, _, cx| {
                            s_chrom.update(cx, |s, cx| s.toggle_glass_chromatic(cx));
                        }),
                    ),
                ],
            ))
            .child(grouped_card(
                "窗口边缘与动效克制",
                tokens,
                vec![
                    inset_row(
                        "窗口焦点彩色外框",
                        "关闭后所有窗口仅保留纯净阴影与后景模糊（推荐关闭）",
                        tokens,
                        ios_toggle("tr-active-hint", active_hint_on, tokens, move |_, _, cx| {
                            s_hint.update(cx, |s, cx| {
                                s.set_compositor_active_hint(!active_hint_on, cx);
                            });
                        }),
                    ),
                    inset_row(
                        "减弱动态效果",
                        "关闭悬停缩放动画以获得最静态平稳的体验",
                        tokens,
                        ios_toggle("tr-motion", settings.reduce_motion, tokens, move |_, _, cx| {
                            s_motion.update(cx, |s, cx| s.toggle_reduce_motion(cx));
                        }),
                    ),
                ],
            ))
            .into_any_element()
    }

    fn render_desktop_dock(
        &self,
        tokens: &ThemeTokens,
        settings: &ShellSettings,
        tiling_on: bool,
        app_icons: &[(Application, Option<Arc<RenderImage>>)],
        pinned_ids: &[String],
    ) -> AnyElement {
        let s_mag = self.store.clone();
        let s_tile = self.store.clone();
        let s_reset = self.store.clone();
        let s_ctrl_r = self.store.clone();
        let s_ctrl_l = self.store.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(grouped_card(
                "窗口布局",
                tokens,
                vec![
                    inset_row(
                        "当前工作区自动平铺",
                        "开启后窗口自动平铺排列，关闭为自由浮窗",
                        tokens,
                        ios_toggle("dd-tiling", tiling_on, tokens, move |_, _, cx| {
                            s_tile.update(cx, |s, cx| s.toggle_tiling(cx));
                        }),
                    ),
                    inset_row(
                        "窗口控制按钮位置",
                        "应用于独立顶栏两侧的窗口控制按钮样式",
                        tokens,
                        div()
                            .flex()
                            .gap(px(5.0))
                            .child(seg_pill(
                                "dd-ctrl-right",
                                WindowControlsStyle::RightMinimal.label(),
                                settings.window_controls == WindowControlsStyle::RightMinimal,
                                tokens,
                                move |_, _, cx| {
                                    s_ctrl_r.update(cx, |s, cx| {
                                        s.set_window_controls(WindowControlsStyle::RightMinimal, cx);
                                    });
                                },
                            ))
                            .child(seg_pill(
                                "dd-ctrl-left",
                                WindowControlsStyle::LeftClassic.label(),
                                settings.window_controls == WindowControlsStyle::LeftClassic,
                                tokens,
                                move |_, _, cx| {
                                    s_ctrl_l.update(cx, |s, cx| {
                                        s.set_window_controls(WindowControlsStyle::LeftClassic, cx);
                                    });
                                },
                            ))
                            .into_any_element(),
                    ),
                ],
            ))
            .child(grouped_card(
                "底部浮动任务栏 (Tandem Deck)",
                tokens,
                vec![
                    inset_row(
                        "胶囊内聚光微放大",
                        "悬停时在玻璃框内平滑微放并高光提示，图标绝不跳出边框",
                        tokens,
                        ios_toggle("dd-magnify", settings.deck_magnify, tokens, move |_, _, cx| {
                            s_mag.update(cx, |s, cx| s.toggle_deck_magnify(cx));
                        }),
                    ),
                    inset_row(
                        "图标基准尺寸",
                        "调节底栏图标大小与胶囊高度",
                        tokens,
                        div()
                            .flex()
                            .gap(px(5.0))
                            .children(
                                [(38.0_f32, "紧凑"), (44.0, "标准"), (50.0, "大号")]
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, (sz, lbl))| {
                                        let store = self.store.clone();
                                        seg_pill(
                                            ("dd-size", i),
                                            lbl,
                                            (settings.deck_icon_size - sz).abs() < 2.0,
                                            tokens,
                                            move |_, _, cx| {
                                                store.update(cx, |s, cx| {
                                                    s.set_deck_icon_size(sz, cx);
                                                });
                                            },
                                        )
                                    }),
                            )
                            .into_any_element(),
                    ),
                    div()
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child("底栏固定应用（点击增删）"),
                                )
                                .child(seg_pill(
                                    "dd-reset-pins",
                                    "恢复默认底栏",
                                    false,
                                    tokens,
                                    move |_, _, cx| {
                                        s_reset.update(cx, |s, cx| s.restore_default_deck(cx));
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(app_icons.iter().enumerate().map(|(i, (app, icon))| {
                                    let pinned = pinned_ids
                                        .iter()
                                        .any(|id| id.eq_ignore_ascii_case(&app.id));
                                    let app_id = app.id.clone();
                                    let store = self.store.clone();
                                    div()
                                        .id(("dd-pin", i))
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded_full()
                                        .bg(rgba(if pinned {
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
                                        .gap(px(5.0))
                                        .text_size(px(11.5))
                                        .text_color(rgba(if pinned {
                                            tokens.accent_text
                                        } else {
                                            tokens.text_primary
                                        }))
                                        .on_click(move |_, _, cx| {
                                            store.update(cx, |s, cx| s.toggle_deck_pin(&app_id, cx));
                                        })
                                        .children(
                                            icon.clone()
                                                .map(|ic| img(ic).w(px(14.0)).h(px(14.0))),
                                        )
                                        .child(app.name.clone())
                                })),
                        )
                        .into_any_element(),
                ],
            ))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_connectivity(
        &self,
        tokens: &ThemeTokens,
        wifi_on: bool,
        wifi_name: &str,
        bt_on: bool,
        connectivity: &ConnectivityStatus,
        loading: bool,
    ) -> AnyElement {
        let s_wifi = self.store.clone();
        let s_bt = self.store.clone();
        let s_refresh = self.store.clone();

        let wifi_desc = if !wifi_on {
            "已关闭".to_string()
        } else if !wifi_name.is_empty() {
            format!("已连接：{wifi_name}")
        } else {
            "已开启，可在控制中心选择热点".to_string()
        };

        let audio_rows: Vec<AnyElement> = if connectivity.audio.sinks.is_empty() {
            vec![
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(if loading {
                        "正在读取 PipeWire 音频设备…"
                    } else {
                        "点击右侧刷新以列出可用声音输出设备"
                    })
                    .into_any_element(),
            ]
        } else {
            connectivity
                .audio
                .sinks
                .iter()
                .take(6)
                .enumerate()
                .map(|(i, sink)| {
                    let active = sink.is_default == Some(true);
                    let name = sink.name.clone();
                    let desc = sink.description.clone();
                    let desc_act = desc.clone();
                    let store = self.store.clone();
                    inset_row(
                        desc,
                        if active { "当前默认输出" } else { "点击切换为默认输出" },
                        tokens,
                        seg_pill(
                            ("set-sink", i),
                            if active { "默认 ✓" } else { "切换" },
                            active,
                            tokens,
                            move |_, _, cx| {
                                if !active {
                                    store.update(cx, |s, cx| {
                                        s.run_connectivity_action(
                                            ConnectivityAction::SetDefaultSink {
                                                name: name.clone(),
                                            },
                                            format!("切换音频到 {desc_act}"),
                                            cx,
                                        );
                                    });
                                }
                            },
                        )
                        .into_any_element(),
                    )
                })
                .collect()
        };

        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(grouped_card(
                "无线网络与蓝牙",
                tokens,
                vec![
                    inset_row(
                        "Wi-Fi 无线网络",
                        wifi_desc,
                        tokens,
                        ios_toggle("conn-wifi", wifi_on, tokens, move |_, _, cx| {
                            s_wifi.update(cx, |s, cx| s.toggle_wifi(cx));
                        }),
                    ),
                    inset_row(
                        "蓝牙",
                        if bt_on {
                            format!("已开启（{} 个已知设备）", connectivity.bluetooth.devices.len())
                        } else {
                            "已关闭".into()
                        },
                        tokens,
                        ios_toggle("conn-bt", bt_on, tokens, move |_, _, cx| {
                            s_bt.update(cx, |s, cx| s.toggle_bluetooth(cx));
                        }),
                    ),
                    inset_row(
                        "刷新设备状态",
                        "重新读取 Wi-Fi、蓝牙与 PipeWire 音频设备",
                        tokens,
                        seg_pill(
                            "conn-refresh",
                            if loading { "刷新中…" } else { "立即刷新" },
                            false,
                            tokens,
                            move |_, _, cx| {
                                s_refresh.update(cx, |s, cx| s.refresh_connectivity(cx));
                            },
                        )
                        .into_any_element(),
                    ),
                ],
            ))
            .child(grouped_card("声音输出设备 (PipeWire)", tokens, audio_rows))
            .into_any_element()
    }

    fn render_renderer(
        &self,
        tokens: &ThemeTokens,
        settings: &ShellSettings,
        active_renderer: &str,
    ) -> AnyElement {
        let configured = settings.renderer;
        let s_reload = self.store.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(grouped_card(
                "GPUI 全局渲染引擎（已内置 wgpu + Skia 双后端）",
                tokens,
                vec![
                    inset_row(
                        "当前运行中的引擎",
                        "点击右侧按钮可原地重启桌面壳并立即切换，不关闭已打开应用",
                        tokens,
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded_full()
                                    .bg(rgba(tokens.accent_fill))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.accent_text))
                                    .child(active_renderer.to_string()),
                            )
                            .child(seg_pill(
                                "ren-apply-now",
                                "立即重启桌面壳生效",
                                false,
                                tokens,
                                move |_, _, cx| {
                                    s_reload.update(cx, |s, _| s.restart_shell_in_place());
                                },
                            ))
                            .into_any_element(),
                    ),
                    div()
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .child("选择全局默认渲染后端（写入 ~/.config/tandem/shell.json，重启桌面壳生效）"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(7.0))
                                .children(RendererPreference::ALL.iter().copied().enumerate().map(
                                    |(i, pref)| {
                                        let store = self.store.clone();
                                        seg_pill(
                                            ("ren-pref", i),
                                            pref.label(),
                                            configured == pref,
                                            tokens,
                                            move |_, _, cx| {
                                                store.update(cx, |s, cx| {
                                                    s.set_renderer_preference(pref, cx);
                                                });
                                            },
                                        )
                                    },
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgba(tokens.text_muted))
                                .child("提示：也可通过环境变量 GPUI_RENDERER=skia|wgpu 与 GPUI_SKIA_BACKEND=auto|vulkan|gl|cpu 临时覆盖。"),
                        )
                        .into_any_element(),
                ],
            ))
            .into_any_element()
    }

    fn render_about(
        &self,
        tokens: &ThemeTokens,
        comp_kind: &'static str,
        ws_count: usize,
        win_count: usize,
        active_renderer: &str,
        config_path_text: &str,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(grouped_card(
                "关于本机",
                tokens,
                vec![
                    kv_row("主机名", self.machine.hostname.clone(), tokens),
                    kv_row("操作系统", self.machine.os_name.clone(), tokens),
                    kv_row("内核版本", self.machine.kernel.clone(), tokens),
                    kv_row("处理器", self.machine.cpu.clone(), tokens),
                    kv_row("物理内存", self.machine.mem_gib.clone(), tokens),
                ],
            ))
            .child(grouped_card(
                "TandemOS 桌面运行时",
                tokens,
                vec![
                    kv_row("Wayland 合成器", format!("{comp_kind}（零 Sway）"), tokens),
                    kv_row("GPUI 渲染后端", active_renderer.to_string(), tokens),
                    kv_row("工作区 / 窗口", format!("{ws_count} 个工作区 · {win_count} 个窗口"), tokens),
                    kv_row("配置文件", config_path_text.to_string(), tokens),
                ],
            ))
            .into_any_element()
    }
}

/// Apple-HIG / WacOS grouped inset card with 1px hairline dividers between rows.
fn grouped_card(title: &'static str, tokens: &ThemeTokens, rows: Vec<AnyElement>) -> gpui::Div {
    let mut list = div()
        .w_full()
        .rounded(px(14.0))
        .bg(rgba(tokens.card_glass.tint_rgba))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .overflow_hidden()
        .flex()
        .flex_col();

    let count = rows.len();
    for (idx, row) in rows.into_iter().enumerate() {
        let mut wrap = div().w_full().child(row);
        if idx + 1 < count {
            wrap = wrap.border_b_1().border_color(rgba(tokens.hairline));
        }
        list = list.child(wrap);
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .pl(px(4.0))
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(tokens.text_muted))
                .child(title),
        )
        .child(list)
}

fn inset_row(
    label: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    tokens: &ThemeTokens,
    trailing: AnyElement,
) -> AnyElement {
    let detail_s: SharedString = detail.into();
    div()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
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
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(tokens.text_primary))
                        .child(label.into()),
                )
                .children((!detail_s.is_empty()).then(|| {
                    div()
                        .text_size(px(11.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(detail_s)
                })),
        )
        .child(trailing)
        .into_any_element()
}

fn kv_row(key: &'static str, value: String, tokens: &ThemeTokens) -> AnyElement {
    div()
        .w_full()
        .px(px(14.0))
        .py(px(9.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(12.5))
                .text_color(rgba(tokens.text_secondary))
                .child(key),
        )
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgba(tokens.text_primary))
                .child(value),
        )
        .into_any_element()
}

/// WacOS / iOS-style tactile pill Toggle Switch (`40×22px`).
fn ios_toggle<F>(
    id: &'static str,
    on: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> AnyElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let track_bg = if on {
        0x30C85AFF
    } else if tokens.dark {
        0x40475CFF
    } else {
        0xCBD2DEFF
    };
    div()
        .id(id)
        .w(px(40.0))
        .h(px(22.0))
        .p(px(2.0))
        .rounded_full()
        .bg(rgba(track_bg))
        .cursor_pointer()
        .flex()
        .items_center()
        .when(on, |el| el.justify_end())
        .on_click(on_click)
        .child(
            div()
                .w(px(18.0))
                .h(px(18.0))
                .rounded_full()
                .bg(rgb(0xffffff)),
        )
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn step_slider<F1, F2>(
    id: &'static str,
    value: f32,
    min: f32,
    max: f32,
    label: String,
    tokens: &ThemeTokens,
    on_dec: F1,
    on_inc: F2,
) -> AnyElement
where
    F1: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    F2: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let ratio = ((value - min) / (max - min).max(0.001)).clamp(0.0, 1.0);
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .id((id, 1_usize))
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(6.0))
                .bg(rgba(tokens.pill_inactive_bg))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .on_click(on_dec)
                .child("−"),
        )
        .child(
            div()
                .w(px(110.0))
                .h(px(6.0))
                .rounded_full()
                .bg(rgba(tokens.pill_inactive_bg))
                .child(
                    div()
                        .w(px(110.0 * ratio))
                        .h_full()
                        .rounded_full()
                        .bg(rgba(tokens.running_dot)),
                ),
        )
        .child(
            div()
                .id((id, 2_usize))
                .w(px(22.0))
                .h(px(22.0))
                .rounded(px(6.0))
                .bg(rgba(tokens.pill_inactive_bg))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .on_click(on_inc)
                .child("+"),
        )
        .child(
            div()
                .w(px(40.0))
                .text_size(px(11.5))
                .text_color(rgba(tokens.text_muted))
                .child(label),
        )
        .into_any_element()
}

fn seg_pill<I, F>(
    id: I,
    label: impl Into<SharedString>,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> impl IntoElement
where
    I: Into<gpui::ElementId>,
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .px(px(11.0))
        .py(px(5.0))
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
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(if active {
            tokens.accent_text
        } else {
            tokens.text_primary
        }))
        .on_click(on_click)
        .child(label.into())
}
