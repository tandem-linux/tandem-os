//! V4 Icon-First Top Bar (`zwlr_layer_shell_v1` `Layer::Top`, `exclusive_zone = 34px`).
//!
//! Uses crisp 2x vector SVG icons instead of noisy text labels, with floating
//! cross-surface Liquid Glass text tooltips on hover for every control:
//! - Left: `///` Launcher icon + friendly active app name + workspace chips + Float/Tile icon
//! - Center: ambient media note + track title (hidden cleanly when idle)
//! - Right: SNI Tray icon + Theme switcher icon + IME Globe icon + Wi-Fi icon +
//!   Volume icon + Battery icon + Control Center icon + numeric `HH:MM` clock.

use crate::{
    glass_util,
    icons::UiIcon,
    state::{
        ShellStore, clear_tooltip, hide_tooltip, show_tooltip, toggle_right_drawer,
        toggle_system_menu,
    },
    tooltip::{ShellTooltip, TooltipEdge},
};
use gpui::{
    App, Context, Entity, RenderImage, Window, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowKind, WindowOptions, div, img,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    linear_color_stop, linear_gradient,
    prelude::*,
    px, rgba, size,
};
use std::sync::Arc;
use tandem_core::system_status::{BatteryState, ImeState};

pub struct TopBar {
    store: Entity<ShellStore>,
    layer_shell_mode: bool,
}

impl TopBar {
    pub fn new(store: Entity<ShellStore>, layer_shell_mode: bool, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self {
            store,
            layer_shell_mode,
        }
    }
}

pub fn open_topbar_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<TopBar>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(0.0), px(34.0)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-topbar".into(),
            layer: Layer::Top,
            anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: Some(px(34.0)),
            exclusive_edge: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        app_id: Some("tandem-shell-topbar".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| TopBar::new(store, true, cx))
    })
}

fn friendly_app_name(app_id: &str, title: &str) -> String {
    let lower = app_id.trim().to_ascii_lowercase();
    match lower.as_str() {
        "" => {
            let t = title.trim();
            if t.is_empty() {
                "TandemOS".into()
            } else {
                truncate_chars(t, 20)
            }
        }
        "tandem-settings" => "设置".into(),
        "tandem-files" => "文件".into(),
        "google-chrome" | "chromium" | "chromium-browser" => "Chrome".into(),
        "firefox" | "firefox-esr" => "Firefox".into(),
        "foot" | "kitty" | "alacritty" | "wezterm" | "org.gnome.terminal" => "终端".into(),
        "code" | "code-oss" => "VS Code".into(),
        "antigravity" => "Antigravity".into(),
        "rustdesk" => "RustDesk".into(),
        _ => {
            let tail = app_id.rsplit('.').next().unwrap_or(app_id);
            let clean = tail.trim_end_matches(".desktop");
            let mut chars = clean.chars();
            match chars.next() {
                Some(first) => {
                    let cap = format!("{}{}", first.to_uppercase(), chars.as_str());
                    truncate_chars(&cap, 18)
                }
                None => "TandemOS".into(),
            }
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

#[allow(clippy::too_many_arguments)]
fn icon_button<F>(
    id: &'static str,
    icon: Option<Arc<RenderImage>>,
    icon_w: f32,
    icon_h: f32,
    active_bg: Option<u32>,
    dot_color: Option<u32>,
    tooltip_text: String,
    store: Entity<ShellStore>,
    layer_mode: bool,
    hover_bg: u32,
    on_click: F,
) -> gpui::Stateful<gpui::Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    let store_hover = store.clone();
    let store_click = store;
    div()
        .id(id)
        .relative()
        .w(px(26.0))
        .h(px(24.0))
        .rounded(px(7.0))
        .bg(rgba(active_bg.unwrap_or(0x00000000)))
        .hover(move |s| s.bg(rgba(hover_bg)))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .on_hover(move |hovered, window, cx| {
            if *hovered {
                let x = f32::from(window.mouse_position().x);
                let w = f32::from(window.viewport_size().width);
                show_tooltip(
                    &store_hover,
                    ShellTooltip {
                        id: id.into(),
                        text: tooltip_text.clone(),
                        anchor_x: x,
                        owner_width: w,
                        edge: TooltipEdge::TopBar,
                    },
                    layer_mode,
                    cx,
                );
            } else {
                hide_tooltip(&store_hover, id, cx);
            }
        })
        .on_click(move |ev, window, cx| {
            clear_tooltip(&store_click, cx);
            on_click(ev, window, cx);
        })
        .children(icon.map(|image| img(image).w(px(icon_w)).h(px(icon_h))))
        .children(dot_color.map(|color| {
            div()
                .absolute()
                .top(px(3.0))
                .right(px(3.0))
                .w(px(5.0))
                .h(px(5.0))
                .rounded_full()
                .bg(rgba(color))
        }))
}

impl Render for TopBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (
            tokens,
            settings,
            theme,
            brand_icon,
            active_app,
            active_app_tip,
            tiling_enabled,
            media_short,
            media_tip,
            tray_items,
            ime_active,
            ime_tip,
            wifi_tip,
            vol_tip,
            bat_tip,
            notif_count,
            control_tip,
            clock,
            date_tip,
            ic_layout,
            ic_music,
            ic_theme,
            ic_globe,
            ic_wifi,
            ic_vol,
            ic_bat,
            ic_ctrl,
        ) = self.store.update(cx, |state, _| {
            let tokens = state.tokens();
            let settings = state.settings.clone();
            let theme = state.theme;
            let brand_icon = state.icons.brand_mark(tokens.dark);

            let (active_app, active_app_tip) = match state.topbar_focused_window() {
                Some(w) => {
                    let friendly = friendly_app_name(&w.app_id, &w.title);
                    let tip = if !w.title.trim().is_empty() {
                        format!("当前窗口：{}", truncate_chars(w.title.trim(), 36))
                    } else {
                        format!("当前应用：{friendly}")
                    };
                    (friendly, tip)
                }
                None => ("TandemOS".into(), "TandemOS 桌面".into()),
            };

            let tiling_enabled = state.compositor.active_tiling_enabled();
            let (media_short, media_tip) = match state.media.player.as_ref() {
                Some(p) => {
                    let full = p.display_summary();
                    (
                        Some(truncate_chars(&full, 24)),
                        format!("正在播放：{full}"),
                    )
                }
                None => (None, String::new()),
            };

            let tray_items: Vec<_> = state
                .tray
                .snapshot()
                .into_iter()
                .filter(|item| {
                    // Fcitx already has our dedicated IME Globe icon in TopBar.
                    let id_l = item.id.to_ascii_lowercase();
                    let title_l = item.title.to_ascii_lowercase();
                    !id_l.contains("fcitx") && !title_l.contains("输入法")
                })
                .map(|item| {
                    let label = if !item.title.trim().is_empty() {
                        item.title.clone()
                    } else {
                        item.id.clone()
                    };
                    let tip = format!("{label}（点击打开/激活）");
                    let icon = state.icons.tray_icon(&item, tokens.text_primary);
                    (item, tip, icon)
                })
                .collect();

            let ime_active = matches!(state.system.ime, Some(ImeState::Active));
            let ime_tip = match state.system.ime {
                Some(ImeState::Active) => "输入法：中文（点击切换）".into(),
                Some(ImeState::Inactive) => "输入法：英文（点击切换）".into(),
                None => "输入法切换".into(),
            };

            let wifi_on = state.system.wifi == Some(true);
            let wifi_tip = match state.system.wifi {
                Some(true) if !state.system.wifi_name.is_empty() => {
                    format!("Wi-Fi：已连接 {}", state.system.wifi_name)
                }
                Some(true) => "Wi-Fi：已开启".into(),
                Some(false) => "Wi-Fi：已关闭".into(),
                None => "网络状态".into(),
            };

            let muted = state.system.muted == Some(true);
            let vol = state.system.volume;
            let vol_kind = if muted || vol.is_some_and(|v| v <= 0.01) {
                UiIcon::VolumeMute
            } else if vol.is_some_and(|v| v < 0.5) {
                UiIcon::VolumeLow
            } else {
                UiIcon::VolumeHigh
            };
            let vol_tip = if muted {
                "音量：已静音".into()
            } else if let Some(v) = vol {
                format!("音量：{}%", (v * 100.0).round() as u32)
            } else {
                "音量控制".into()
            };

            let (bat_kind, bat_tip) = match state.system.battery.as_ref() {
                Some(b) => {
                    let charging = matches!(b.state, BatteryState::Charging)
                        || (matches!(b.state, BatteryState::Full) && b.ac_online);
                    let icon = if charging {
                        UiIcon::BatteryCharging
                    } else if b.percent <= 20 {
                        UiIcon::BatteryLow
                    } else if b.percent <= 65 {
                        UiIcon::BatteryMid
                    } else {
                        UiIcon::BatteryFull
                    };
                    let tip = match b.state {
                        BatteryState::Charging => format!("电量：{}%（充电中）", b.percent),
                        BatteryState::Full if b.ac_online => {
                            format!("电量：{}%（已充满 · 外接电源）", b.percent)
                        }
                        BatteryState::Discharging => format!("电量：{}%（使用电池）", b.percent),
                        _ => format!("电量：{}%", b.percent),
                    };
                    (icon, tip)
                }
                None => (UiIcon::BatteryCharging, "电源：已接通外接电源".into()),
            };

            let notif_count = state.notifications.total_count();
            let control_tip = if notif_count > 0 {
                format!("控制中心与通知（{notif_count} 条通知）")
            } else {
                "控制中心与通知".into()
            };

            let ink = tokens.text_primary;
            let layout_ink = if tiling_enabled {
                tokens.accent_text
            } else {
                ink
            };
            let ic_layout = state.icons.ui_icon(
                if tiling_enabled {
                    UiIcon::LayoutTile
                } else {
                    UiIcon::LayoutFloat
                },
                layout_ink,
            );
            let ic_music = state.icons.ui_icon(UiIcon::MusicNote, tokens.text_secondary);
            let ic_theme = state.icons.ui_icon(UiIcon::ThemePalette, ink);
            let ic_globe = state.icons.ui_icon(UiIcon::Globe, ink);
            let ic_wifi = state.icons.ui_icon(
                if wifi_on {
                    UiIcon::WifiOn
                } else {
                    UiIcon::WifiOff
                },
                ink,
            );
            let ic_vol = state.icons.ui_icon(vol_kind, ink);
            let ic_bat = state.icons.ui_icon(bat_kind, ink);
            let ic_ctrl = state.icons.ui_icon(UiIcon::ControlCenter, ink);

            (
                tokens,
                settings,
                theme,
                brand_icon,
                active_app,
                active_app_tip,
                tiling_enabled,
                media_short,
                media_tip,
                tray_items,
                ime_active,
                ime_tip,
                wifi_tip,
                vol_tip,
                bat_tip,
                notif_count,
                control_tip,
                state.topbar_clock_label.clone(),
                state.date_tooltip_label.clone(),
                ic_layout,
                ic_music,
                ic_theme,
                ic_globe,
                ic_wifi,
                ic_vol,
                ic_bat,
                ic_ctrl,
            )
        });

        if self.layer_shell_mode
            && !window.is_window_hovered()
            && self
                .store
                .read(cx)
                .active_tooltip
                .as_ref()
                .is_some_and(|t| t.edge == TooltipEdge::TopBar)
        {
            let store_clear = self.store.clone();
            cx.defer(move |cx| clear_tooltip(&store_clear, cx));
        }

        if self.layer_shell_mode {
            glass_util::submit_window_liquid_glass(
                window,
                0.0,
                0.0,
                0.0,
                tokens.dark,
                &tokens.topbar_glass,
                &settings,
                false,
            );
        }

        let layer_mode = self.layer_shell_mode;
        let bar_bg = if layer_mode {
            let (top_glaze, bot_glaze) = if tokens.dark {
                (rgba(0xFFFFFF18), rgba(0x09102030))
            } else {
                (rgba(0xFFFFFF54), rgba(0xD3E0F232))
            };
            linear_gradient(
                180.0,
                linear_color_stop(top_glaze, 0.0),
                linear_color_stop(bot_glaze, 1.0),
            )
        } else {
            rgba(tokens.topbar_glass.tint_rgba).into()
        };
        let bottom_border = if tokens.dark {
            0xFFFFFF2A
        } else {
            0x0F172A24
        };
        let bottom_glint = if tokens.dark {
            0xFFFFFF1C
        } else {
            0xFFFFFFB8
        };
        let hover_bg = tokens.pill_hover_bg;

        let store_root = self.store.clone();
        let store_brand = self.store.clone();
        let store_app_hover = self.store.clone();
        let store_tile = self.store.clone();
        let store_media_hover = self.store.clone();
        let store_theme = self.store.clone();
        let store_ime = self.store.clone();
        let store_wifi = self.store.clone();
        let store_vol = self.store.clone();
        let store_bat = self.store.clone();
        let store_ctrl = self.store.clone();
        let store_clock = self.store.clone();
        let store_clock_hover = self.store.clone();

        let layout_tip = if tiling_enabled {
            "窗口布局：自动平铺（点击切换自由浮窗）".to_string()
        } else {
            "窗口布局：自由浮窗（点击切换自动平铺）".to_string()
        };
        let theme_tip = format!("主题：{}（点击切换下一个主题）", theme.name());
        let date_tip_hover = date_tip.clone();

        div()
            .id("topbar-root")
            .relative()
            .w_full()
            .h(px(tokens.topbar_height))
            .px(px(12.0))
            .bg(bar_bg)
            .border_b_1()
            .border_color(rgba(bottom_border))
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(12.0))
            .text_color(rgba(tokens.text_primary))
            .on_hover(move |hovered, _, cx| {
                if !*hovered {
                    clear_tooltip(&store_root, cx);
                }
            })
            // Subtle bottom inner specular catch-light matching the bottom Deck's optical rim
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(px(1.0))
                    .bg(rgba(bottom_glint)),
            )
            // Left: /// launcher icon + friendly active app + layout icon
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(icon_button(
                        "topbar-brand",
                        brand_icon,
                        16.0,
                        16.0,
                        self.store.read(cx).system_menu_open.then_some(tokens.accent_fill),
                        None,
                        "TandemOS 系统菜单（关于 / 重启桌面 / 注销 / 关机）".into(),
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            toggle_system_menu(&store_brand, layer_mode, cx);
                        },
                    ))
                    .child(
                        div()
                            .id("topbar-active-app")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(6.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .on_hover(move |hovered, window, cx| {
                                if *hovered {
                                    let x = f32::from(window.mouse_position().x);
                                    let w = f32::from(window.viewport_size().width);
                                    show_tooltip(
                                        &store_app_hover,
                                        ShellTooltip {
                                            id: "topbar-active-app".into(),
                                            text: active_app_tip.clone(),
                                            anchor_x: x,
                                            owner_width: w,
                                            edge: TooltipEdge::TopBar,
                                        },
                                        layer_mode,
                                        cx,
                                    );
                                } else {
                                    hide_tooltip(&store_app_hover, "topbar-active-app", cx);
                                }
                            })
                            .child(active_app),
                    )
                    .child(div().mx(px(2.0)).w(px(1.0)).h(px(12.0)).bg(rgba(tokens.hairline)))
                    .child(icon_button(
                        "topbar-layout",
                        ic_layout,
                        15.0,
                        15.0,
                        tiling_enabled.then_some(tokens.accent_fill),
                        None,
                        layout_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            store_tile.update(cx, |s, cx| s.toggle_tiling(cx));
                        },
                    )),
            )
            // Center: balanced date & time anchor (+ optional compact media pill beside it)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("topbar-clock")
                            .px(px(10.0))
                            .h(px(24.0))
                            .rounded(px(7.0))
                            .hover(move |s| s.bg(rgba(hover_bg)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_size(px(12.5))
                            .on_hover(move |hovered, window, cx| {
                                if *hovered {
                                    let x = f32::from(window.mouse_position().x);
                                    let w = f32::from(window.viewport_size().width);
                                    show_tooltip(
                                        &store_clock_hover,
                                        ShellTooltip {
                                            id: "topbar-clock".into(),
                                            text: date_tip_hover.clone(),
                                            anchor_x: x,
                                            owner_width: w,
                                            edge: TooltipEdge::TopBar,
                                        },
                                        layer_mode,
                                        cx,
                                    );
                                } else {
                                    hide_tooltip(&store_clock_hover, "topbar-clock", cx);
                                }
                            })
                            .on_click(move |_, _, cx| {
                                clear_tooltip(&store_clock, cx);
                                toggle_right_drawer(&store_clock, layer_mode, cx);
                            })
                            .child(clock),
                    )
                    .children(media_short.map(|summary| {
                        div()
                            .id("topbar-media")
                            .px(px(9.0))
                            .py(px(2.5))
                            .rounded_full()
                            .bg(rgba(tokens.pill_inactive_bg))
                            .border_1()
                            .border_color(rgba(tokens.hairline))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_size(px(11.0))
                            .text_color(rgba(tokens.text_secondary))
                            .on_hover(move |hovered, window, cx| {
                                if *hovered {
                                    let x = f32::from(window.mouse_position().x);
                                    let w = f32::from(window.viewport_size().width);
                                    show_tooltip(
                                        &store_media_hover,
                                        ShellTooltip {
                                            id: "topbar-media".into(),
                                            text: media_tip.clone(),
                                            anchor_x: x,
                                            owner_width: w,
                                            edge: TooltipEdge::TopBar,
                                        },
                                        layer_mode,
                                        cx,
                                    );
                                } else {
                                    hide_tooltip(&store_media_hover, "topbar-media", cx);
                                }
                            })
                            .children(ic_music.map(|i| img(i).w(px(12.5)).h(px(12.5))))
                            .child(summary)
                    })),
            )
            // Right: individual SNI tray app icons (Deskflow, RustDesk, etc.) + system status icons
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(3.0))
                    .children(tray_items.into_iter().enumerate().map(|(idx, (item, tip, icon))| {
                        let store_h = self.store.clone();
                        let store_c = self.store.clone();
                        let tip_id = format!("topbar-sni-{idx}");
                        let tip_id_h = tip_id.clone();
                        div()
                            .id(("topbar-sni", idx))
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(7.0))
                            .hover(move |s| s.bg(rgba(hover_bg)))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_hover(move |hovered, window, cx| {
                                if *hovered {
                                    let x = f32::from(window.mouse_position().x);
                                    let w = f32::from(window.viewport_size().width);
                                    show_tooltip(
                                        &store_h,
                                        ShellTooltip {
                                            id: tip_id_h.clone(),
                                            text: tip.clone(),
                                            anchor_x: x,
                                            owner_width: w,
                                            edge: TooltipEdge::TopBar,
                                        },
                                        layer_mode,
                                        cx,
                                    );
                                } else {
                                    hide_tooltip(&store_h, &tip_id_h, cx);
                                }
                            })
                            .on_click(move |_, _, cx| {
                                clear_tooltip(&store_c, cx);
                                store_c.update(cx, |s, cx| s.activate_tray(item.clone(), cx));
                            })
                            .children(icon.map(|image| img(image).w(px(15.5)).h(px(15.5))))
                    }))
                    .child(icon_button(
                        "topbar-theme",
                        ic_theme,
                        15.0,
                        15.0,
                        None,
                        None,
                        theme_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            store_theme.update(cx, |s, cx| s.cycle_theme(cx));
                        },
                    ))
                    .child(icon_button(
                        "topbar-ime",
                        ic_globe,
                        15.0,
                        15.0,
                        None,
                        ime_active.then_some(tokens.running_dot),
                        ime_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            store_ime.update(cx, |s, cx| s.toggle_ime(cx));
                        },
                    ))
                    .child(icon_button(
                        "topbar-wifi",
                        ic_wifi,
                        15.5,
                        15.5,
                        None,
                        None,
                        wifi_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            toggle_right_drawer(&store_wifi, layer_mode, cx);
                        },
                    ))
                    .child(icon_button(
                        "topbar-vol",
                        ic_vol,
                        15.5,
                        15.5,
                        None,
                        None,
                        vol_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            toggle_right_drawer(&store_vol, layer_mode, cx);
                        },
                    ))
                    .child(icon_button(
                        "topbar-bat",
                        ic_bat,
                        17.5,
                        17.5,
                        None,
                        None,
                        bat_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            toggle_right_drawer(&store_bat, layer_mode, cx);
                        },
                    ))
                    .child(icon_button(
                        "topbar-ctrl",
                        ic_ctrl,
                        15.0,
                        15.0,
                        None,
                        (notif_count > 0).then_some(tokens.running_dot),
                        control_tip,
                        self.store.clone(),
                        layer_mode,
                        hover_bg,
                        move |_, _, cx| {
                            toggle_right_drawer(&store_ctrl, layer_mode, cx);
                        },
                    )),
            )
    }
}
