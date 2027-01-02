//! V4 Right Control & Notification Center (`zwlr_layer_shell_v1` `Layer::Overlay`).
//!
//! Combines WacOS Control Center connectivity detail subpages (Wi-Fi networks,
//! Bluetooth devices + battery, PipeWire/PulseAudio output sinks, one-click
//! desktop screenshot) with TandemOS V4 white/6-theme liquid glass:
//! - Live System Telemetry + Settings / Screenshot / Lock
//! - Split Quick Capsules (left toggles power, right `›` opens Wi-Fi / BT details)
//! - One-click 6-Theme Swatch Bar
//! - Continuous-drag precision sliders (Brightness & Volume + `输出 ›` audio picker)
//! - MPRIS Media Strip, live SNI System Tray, grouped Notifications, and Clipboard history.

use crate::{
    chrome::window_header,
    glass_util,
    state::{ShellStore, open_settings_window},
};
use gpui::{
    AnyElement, App, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    SharedString, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind,
    WindowOptions, div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};
use tandem_core::{
    clipboard,
    connectivity::{ConnectivityAction, ConnectivityStatus},
    media::MediaAction,
    theme::{DesktopTheme, ThemeTokens},
};

const SLIDER_TRACK_W: f32 = 214.0;
const SLIDER_LEFT_OFFSET: f32 = 52.0;
const DRAWER_W: f32 = 356.0;
const DRAWER_H: f32 = 784.0;
const DRAWER_PAD_LEFT: f32 = 22.0;
const DRAWER_PAD_TOP: f32 = 6.0;
const DRAWER_PAD_RIGHT: f32 = 12.0;
const DRAWER_PAD_BOTTOM: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveSlider {
    Brightness,
    Volume,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DetailSubpage {
    Wifi,
    Bluetooth,
    Audio,
}

pub struct RightDrawer {
    store: Entity<ShellStore>,
    layer_shell_mode: bool,
    dragging: Option<ActiveSlider>,
    detail: Option<DetailSubpage>,
}

impl RightDrawer {
    pub fn new(store: Entity<ShellStore>, layer_shell_mode: bool, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self {
            store,
            layer_shell_mode,
            dragging: None,
            detail: None,
        }
    }

    fn open_detail(&mut self, subpage: DetailSubpage, cx: &mut Context<Self>) {
        self.detail = Some(subpage);
        self.store.update(cx, |s, cx| s.refresh_connectivity(cx));
        cx.notify();
    }

    fn apply_slider_x(&self, slider: ActiveSlider, x_px: f32, cx: &mut Context<Self>) {
        let left_origin = SLIDER_LEFT_OFFSET
            + if self.layer_shell_mode {
                DRAWER_PAD_LEFT
            } else {
                0.0
            };
        let ratio = ((x_px - left_origin) / SLIDER_TRACK_W).clamp(0.0, 1.0);
        self.store.update(cx, |s, cx| match slider {
            ActiveSlider::Brightness => s.set_brightness(ratio.max(0.05), cx),
            ActiveSlider::Volume => s.set_volume(ratio, cx),
        });
    }
}

pub fn open_drawer_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<RightDrawer>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(
                px(DRAWER_W + DRAWER_PAD_LEFT + DRAWER_PAD_RIGHT),
                px(DRAWER_H + DRAWER_PAD_TOP + DRAWER_PAD_BOTTOM),
            ),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-drawer".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::RIGHT,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: true,
        app_id: Some("tandem-shell-drawer".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| RightDrawer::new(store, true, cx))
    })
}

impl Render for RightDrawer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let settings = state.settings.clone();
        let controls_style = state.window_controls_style();
        let connectivity = state.connectivity.clone();
        let conn_loading = state.connectivity_loading;
        let last_notice = state.last_notice.clone();

        if self.layer_shell_mode {
            let piece = glass_util::liquid_piece(
                DRAWER_PAD_LEFT,
                DRAWER_PAD_TOP,
                DRAWER_W,
                DRAWER_H,
                tokens.window_radius,
                tokens.dark,
                &tokens.drawer_glass,
                &settings,
                false,
            );
            window.set_glass_pieces(&[piece]);
        }

        let layer_mode = self.layer_shell_mode;
        let drawer_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.drawer_glass.tint_rgba,
            layer_mode,
        ));
        let store_close = self.store.clone();

        // WacOS-style in-panel detail subpage for Wi-Fi / Bluetooth / Audio Output
        if let Some(subpage) = self.detail {
            let wifi_on = state.system.wifi == Some(true);
            let bt_on = state.system.bluetooth == Some(true);
            return self
                .render_detail_subpage(
                    subpage,
                    &tokens,
                    controls_style,
                    drawer_bg,
                    wifi_on,
                    bt_on,
                    &connectivity,
                    conn_loading,
                    last_notice.as_deref(),
                    cx,
                )
                .into_any_element();
        }

        let wifi_on = state.system.wifi == Some(true);
        let wifi_sub = if wifi_on && !state.system.wifi_name.is_empty() {
            state.system.wifi_name.clone()
        } else if wifi_on {
            "已开启".into()
        } else {
            "已关闭".into()
        };
        let bt_on = state.system.bluetooth == Some(true);
        let bt_connected = connectivity
            .bluetooth
            .devices
            .iter()
            .find(|d| d.connected == Some(true))
            .map(|d| d.name.clone());
        let bt_sub = if !bt_on {
            "已关闭".into()
        } else if let Some(name) = bt_connected {
            name
        } else {
            "已开启".into()
        };
        let tiling_on = state.compositor.active_tiling_enabled();
        let dnd_on = state.notifications.do_not_disturb();
        let volume = state.system.volume.unwrap_or(0.55).clamp(0.0, 1.0);
        let brightness = state.brightness.value.unwrap_or(0.75).clamp(0.05, 1.0);

        let cpu_text = state
            .system
            .telemetry
            .cpu_percent
            .map(|c| format!("CPU {c}%"))
            .unwrap_or_else(|| "CPU --".into());
        let mem_text = match (
            state.system.telemetry.mem_used_gib,
            state.system.telemetry.mem_total_gib,
        ) {
            (Some(u), Some(t)) => format!("RAM {u:.1} / {t:.0} GB"),
            _ => "RAM --".into(),
        };
        let comp_name = state.compositor.kind.label();

        let media_title = state
            .media
            .player
            .as_ref()
            .map(|p| {
                if p.title.is_empty() {
                    p.identity.clone()
                } else {
                    p.title.clone()
                }
            })
            .unwrap_or_else(|| "无正在播放的媒体".into());
        let media_sub = state
            .media
            .player
            .as_ref()
            .map(|p| p.artists.join(", "))
            .unwrap_or_default();

        let tray_items = state.tray.snapshot();
        let notif_groups = state.notifications.grouped_history();
        let notif_total = state.notifications.total_count();
        let clip_items = state.clipboard.snapshot();

        let store_wifi = self.store.clone();
        let store_bt = self.store.clone();
        let store_tile = self.store.clone();
        let store_dnd = self.store.clone();
        let store_shot = self.store.clone();
        let store_settings = self.store.clone();
        let store_lock = self.store.clone();
        let store_logout = self.store.clone();
        let store_prev = self.store.clone();
        let store_play = self.store.clone();
        let store_next = self.store.clone();
        let store_clear_notif = self.store.clone();

        let card = div()
            .w(px(DRAWER_W))
            .min_h(px(DRAWER_H))
            .rounded(px(tokens.window_radius))
            .bg(drawer_bg)
            .when(!self.layer_shell_mode, |d| {
                d.border_1()
                    .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
            })
            .shadow(glass_util::floating_overlay_shadows(tokens.dark))
            .flex()
            .flex_col()
            .gap(px(9.0))
            .pb(px(14.0))
            .text_color(rgba(tokens.text_primary))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if let Some(slider) = this.dragging {
                    this.apply_slider_x(slider, f32::from(ev.position.x), cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, _| {
                    this.dragging = None;
                }),
            )
            // Header
            .child(window_header(
                "drawer-hdr",
                "控制与通知中心",
                controls_style,
                &tokens,
                move |_, window, cx| {
                    store_close.update(cx, |s, cx| {
                        s.drawer_handle = None;
                        s.drawer_open = false;
                        s.touch_overlay();
                        cx.notify();
                    });
                    if layer_mode {
                        window.remove_window();
                    }
                },
            ))
            // 1. Telemetry + Quick Utility Actions
            .child(
                div()
                    .mx(px(12.0))
                    .p(px(11.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(format!("SYSTEM · {comp_name}")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(format!("{cpu_text}  ·  {mem_text}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(small_pill("drawer-open-settings", "设置", &tokens, move |_, _, cx| {
                                open_settings_window(&store_settings, cx);
                            }))
                            .child(small_pill("drawer-lock", "锁屏", &tokens, move |_, _, cx| {
                                store_lock.update(cx, |s, cx| s.lock_screen(cx));
                            }))
                            .child(small_pill("drawer-logout", "注销", &tokens, move |_, _, cx| {
                                store_logout.update(cx, |s, cx| s.logout_session(cx));
                            })),
                    ),
            )
            // 2. WacOS Split Connectivity Capsules (left toggles power, right › opens details)
            .child(
                div()
                    .mx(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(
                        div()
                            .flex()
                            .gap(px(7.0))
                            .child(split_capsule(
                                "ctrl-wifi",
                                "Wi-Fi",
                                wifi_sub,
                                wifi_on,
                                &tokens,
                                move |_, _, cx| {
                                    store_wifi.update(cx, |s, cx| s.toggle_wifi(cx));
                                },
                                cx.listener(|this, _, _, cx| {
                                    this.open_detail(DetailSubpage::Wifi, cx);
                                }),
                            ))
                            .child(split_capsule(
                                "ctrl-bt",
                                "蓝牙",
                                bt_sub,
                                bt_on,
                                &tokens,
                                move |_, _, cx| {
                                    store_bt.update(cx, |s, cx| s.toggle_bluetooth(cx));
                                },
                                cx.listener(|this, _, _, cx| {
                                    this.open_detail(DetailSubpage::Bluetooth, cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(7.0))
                            .child(toggle_pill(
                                "ctrl-shot",
                                "截取屏幕",
                                false,
                                &tokens,
                                move |_, window, cx| {
                                    store_shot.update(cx, |s, cx| {
                                        s.drawer_handle = None;
                                        s.drawer_open = false;
                                        s.touch_overlay();
                                        s.capture_screenshot(cx);
                                    });
                                    if layer_mode {
                                        window.remove_window();
                                    }
                                },
                            ))
                            .child(toggle_pill(
                                "ctrl-tile",
                                if tiling_on { "自动平铺" } else { "自由浮窗" },
                                tiling_on,
                                &tokens,
                                move |_, _, cx| {
                                    store_tile.update(cx, |s, cx| s.toggle_tiling(cx));
                                },
                            ))
                            .child(toggle_pill(
                                "ctrl-dnd",
                                if dnd_on { "勿扰 · 开" } else { "勿扰" },
                                dnd_on,
                                &tokens,
                                move |_, _, cx| {
                                    store_dnd.update(cx, |s, cx| {
                                        s.notifications.set_do_not_disturb(!dnd_on);
                                        cx.notify();
                                    });
                                },
                            )),
                    ),
            )
            // 2b. One-click 6-Theme Swatch Selector
            .child(
                div()
                    .mx(px(12.0))
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_secondary))
                            .child(format!("主题 · {}", tokens.theme.name())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .children(DesktopTheme::ALL.iter().copied().enumerate().map(|(i, th)| {
                                let active = tokens.theme == th;
                                let [sw0, sw1, _] = th.swatches();
                                let store = self.store.clone();
                                div()
                                    .id(("drawer-theme-swatch", i))
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .rounded_full()
                                    .bg(rgba(sw0))
                                    .border_2()
                                    .border_color(rgba(if active {
                                        tokens.running_dot
                                    } else {
                                        sw1
                                    }))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .on_click(move |_, _, cx| {
                                        store.update(cx, |s, cx| s.set_theme(th, cx));
                                    })
                                    .child(
                                        div()
                                            .w(px(8.0))
                                            .h(px(8.0))
                                            .rounded_full()
                                            .bg(rgba(sw1)),
                                    )
                            })),
                    ),
            )
            // 3. Continuous-Drag Precision Sliders (Brightness + Volume with `输出 ›` picker)
            .child(
                div()
                    .mx(px(12.0))
                    .p(px(11.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(self.slider_row(
                        "bright",
                        "☀",
                        brightness,
                        ActiveSlider::Brightness,
                        &tokens,
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(rgba(tokens.text_muted))
                                            .child("声音"),
                                    )
                                    .child(
                                        div()
                                            .id("cc-audio-detail")
                                            .px(px(7.0))
                                            .py(px(1.5))
                                            .rounded_full()
                                            .bg(rgba(tokens.pill_inactive_bg))
                                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                            .cursor_pointer()
                                            .text_size(px(10.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.open_detail(DetailSubpage::Audio, cx);
                                            }))
                                            .child("输出设备 ›"),
                                    ),
                            )
                            .child(self.slider_row(
                                "vol",
                                "♪",
                                volume,
                                ActiveSlider::Volume,
                                &tokens,
                                cx,
                            )),
                    ),
            )
            // 4. Media Strip
            .child(
                div()
                    .mx(px(12.0))
                    .p(px(11.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(media_title),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child(if media_sub.is_empty() {
                                        "MPRIS 媒体会话".into()
                                    } else {
                                        media_sub
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(media_btn("m-prev", "«", &tokens, move |_, _, cx| {
                                store_prev
                                    .update(cx, |s, cx| s.media_action(MediaAction::Previous, cx));
                            }))
                            .child(media_btn("m-play", "▶", &tokens, move |_, _, cx| {
                                store_play
                                    .update(cx, |s, cx| s.media_action(MediaAction::PlayPause, cx));
                            }))
                            .child(media_btn("m-next", "»", &tokens, move |_, _, cx| {
                                store_next
                                    .update(cx, |s, cx| s.media_action(MediaAction::Next, cx));
                            })),
                    ),
            )
            // 5. SNI System Tray Items
            .children((!tray_items.is_empty()).then(|| {
                div()
                    .mx(px(12.0))
                    .p(px(11.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_muted))
                            .child("系统托盘 (SNI)"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .children(tray_items.into_iter().enumerate().map(|(i, item)| {
                                let label = item.title.clone();
                                let store = self.store.clone();
                                div()
                                    .id(("sni-item", i))
                                    .px(px(10.0))
                                    .py(px(4.5))
                                    .rounded_full()
                                    .bg(rgba(tokens.pill_inactive_bg))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .on_click(move |_, _, cx| {
                                        store.update(cx, |s, cx| s.activate_tray(item.clone(), cx));
                                    })
                                    .child(label)
                            })),
                    )
            }))
            // 6. Real Grouped Notifications Center
            .child(
                div()
                    .mx(px(12.0))
                    .p(px(11.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_muted))
                                    .child(format!("通知中心 ({notif_total})")),
                            )
                            .children((notif_total > 0).then(|| {
                                div()
                                    .id("notif-clear-all")
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded_full()
                                    .bg(rgba(tokens.pill_inactive_bg))
                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .on_click(move |_, _, cx| {
                                        store_clear_notif.update(cx, |s, cx| {
                                            s.notifications.clear_all();
                                            cx.notify();
                                        });
                                    })
                                    .child("全部清除")
                            })),
                    )
                    .child(if notif_groups.is_empty() {
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_muted))
                            .child("暂无未读通知（D-Bus 通知服务已就绪）")
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .children(notif_groups.into_iter().take(4).map(|group| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(rgba(tokens.text_secondary))
                                            .child(group.app_name),
                                    )
                                    .children(group.items.into_iter().take(2).map(|item| {
                                        div()
                                            .px(px(9.0))
                                            .py(px(6.0))
                                            .rounded(px(10.0))
                                            .bg(rgba(tokens.pill_inactive_bg))
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .child(item.summary),
                                            )
                                            .children((!item.body.is_empty()).then(|| {
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child(item.body)
                                            }))
                                    }))
                            }))
                            .into_any_element()
                    }),
            )
            // 7. Recent Clipboard History
            .children((!clip_items.is_empty()).then(|| {
                div()
                    .mx(px(12.0))
                    .p(px(11.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_muted))
                            .child("剪贴板历史（点击回填）"),
                    )
                    .children(clip_items.into_iter().take(3).map(|item| {
                        let full = item.text.clone();
                        div()
                            .id(("clip", item.id as usize))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .bg(rgba(tokens.pill_inactive_bg))
                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                            .cursor_pointer()
                            .text_size(px(11.0))
                            .text_color(rgba(tokens.text_secondary))
                            .on_click(move |_, _, _| {
                                let _ = clipboard::write_wayland_clipboard(&full);
                            })
                            .child(item.preview)
                    }))
            }));

        if self.layer_shell_mode {
            div()
                .size_full()
                .pl(px(DRAWER_PAD_LEFT))
                .pt(px(DRAWER_PAD_TOP))
                .child(card)
                .into_any_element()
        } else {
            card.into_any_element()
        }
    }
}

impl RightDrawer {
    #[allow(clippy::too_many_arguments)]
    fn render_detail_subpage(
        &self,
        subpage: DetailSubpage,
        tokens: &ThemeTokens,
        controls_style: tandem_core::theme::WindowControlsStyle,
        drawer_bg: gpui::Rgba,
        wifi_on: bool,
        bt_on: bool,
        connectivity: &ConnectivityStatus,
        loading: bool,
        notice: Option<&str>,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let layer_mode = self.layer_shell_mode;
        let store_close = self.store.clone();
        let store_refresh = self.store.clone();
        let store_power = self.store.clone();

        let (title, power_toggle) = match subpage {
            DetailSubpage::Wifi => ("Wi-Fi 网络", Some(wifi_on)),
            DetailSubpage::Bluetooth => ("蓝牙设备", Some(bt_on)),
            DetailSubpage::Audio => ("声音输出设备", None),
        };

        let body: AnyElement = match subpage {
            DetailSubpage::Wifi => {
                if connectivity.wifi.networks.is_empty() {
                    div()
                        .p(px(12.0))
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(if loading {
                            "正在读取附近 Wi-Fi 列表…"
                        } else if !wifi_on {
                            "Wi-Fi 已关闭，点击右上角开关即可启用"
                        } else {
                            "未检测到可用 Wi-Fi 热点"
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .children(
                            connectivity
                                .wifi
                                .networks
                                .iter()
                                .filter(|n| !n.ssid.is_empty())
                                .take(14)
                                .enumerate()
                                .map(|(i, net)| {
                                    let net_clone = net.clone();
                                    let store = self.store.clone();
                                    let ssid = net.ssid.clone();
                                    let sig = net
                                        .signal
                                        .map(|s| format!("{s}%"))
                                        .unwrap_or_else(|| "--".into());
                                    let sec = if net.security.is_empty() || net.security == "--" {
                                        "开放".to_string()
                                    } else {
                                        net.security.clone()
                                    };
                                    let saved = !net.saved_profile_uuids.is_empty();
                                    let active = net.active;
                                    let status = if active {
                                        "已连接".to_string()
                                    } else if saved {
                                        format!("已保存 · {sig}")
                                    } else {
                                        format!("{sec} · {sig}")
                                    };
                                    div()
                                        .id(("wifi-row", i))
                                        .px(px(11.0))
                                        .py(px(8.0))
                                        .rounded(px(12.0))
                                        .bg(rgba(if active {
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
                                        .justify_between()
                                        .on_click(move |_, _, cx| {
                                            if active {
                                                return;
                                            }
                                            let lbl = format!("连接 Wi-Fi {}", net_clone.ssid);
                                            store.update(cx, |s, cx| {
                                                s.run_connectivity_action(
                                                    ConnectivityAction::ConnectWifi {
                                                        network: net_clone.clone(),
                                                        profile_uuid: None,
                                                    },
                                                    lbl,
                                                    cx,
                                                );
                                            });
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(1.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(rgba(if active {
                                                            tokens.accent_text
                                                        } else {
                                                            tokens.text_primary
                                                        }))
                                                        .child(ssid),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(rgba(if active {
                                                            tokens.accent_text
                                                        } else {
                                                            tokens.text_muted
                                                        }))
                                                        .child(status),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(rgba(if active {
                                                    tokens.accent_text
                                                } else {
                                                    tokens.text_secondary
                                                }))
                                                .child(if active { "✓" } else { "连接" }),
                                        )
                                }),
                        )
                        .into_any_element()
                }
            }
            DetailSubpage::Bluetooth => {
                if connectivity.bluetooth.devices.is_empty() {
                    div()
                        .p(px(12.0))
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(if loading {
                            "正在读取已配对蓝牙设备…"
                        } else if !bt_on {
                            "蓝牙已关闭，点击右上角开关即可启用"
                        } else {
                            "暂无已配对蓝牙设备"
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .children(
                            connectivity
                                .bluetooth
                                .devices
                                .iter()
                                .take(14)
                                .enumerate()
                                .map(|(i, dev)| {
                                    let connected = dev.connected == Some(true);
                                    let name = if dev.name.is_empty() {
                                        dev.address.clone()
                                    } else {
                                        dev.name.clone()
                                    };
                                    let sub = match (connected, dev.battery) {
                                        (true, Some(bat)) => format!("已连接 · 电量 {bat}%"),
                                        (true, None) => "已连接".into(),
                                        (false, _) if dev.paired == Some(true) => "已配对 · 未连接".into(),
                                        _ => dev.address.clone(),
                                    };
                                    let addr = dev.address.clone();
                                    let name_act = name.clone();
                                    let store = self.store.clone();
                                    div()
                                        .id(("bt-row", i))
                                        .px(px(11.0))
                                        .py(px(8.0))
                                        .rounded(px(12.0))
                                        .bg(rgba(if connected {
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
                                        .justify_between()
                                        .on_click(move |_, _, cx| {
                                            let (action, lbl) = if connected {
                                                (
                                                    ConnectivityAction::DisconnectBluetooth {
                                                        address: addr.clone(),
                                                    },
                                                    format!("断开 {name_act}"),
                                                )
                                            } else {
                                                (
                                                    ConnectivityAction::ConnectBluetooth {
                                                        address: addr.clone(),
                                                    },
                                                    format!("连接 {name_act}"),
                                                )
                                            };
                                            store.update(cx, |s, cx| {
                                                s.run_connectivity_action(action, lbl, cx);
                                            });
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(1.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
                                                        .text_color(rgba(if connected {
                                                            tokens.accent_text
                                                        } else {
                                                            tokens.text_primary
                                                        }))
                                                        .child(name),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(rgba(if connected {
                                                            tokens.accent_text
                                                        } else {
                                                            tokens.text_muted
                                                        }))
                                                        .child(sub),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(rgba(if connected {
                                                    tokens.accent_text
                                                } else {
                                                    tokens.text_secondary
                                                }))
                                                .child(if connected { "断开" } else { "连接" }),
                                        )
                                }),
                        )
                        .into_any_element()
                }
            }
            DetailSubpage::Audio => {
                if connectivity.audio.sinks.is_empty() {
                    div()
                        .p(px(12.0))
                        .text_size(px(12.0))
                        .text_color(rgba(tokens.text_muted))
                        .child(if loading {
                            "正在读取 PipeWire 音频输出设备…"
                        } else {
                            "未检测到可用音频输出设备"
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .children(connectivity.audio.sinks.iter().take(12).enumerate().map(
                            |(i, sink)| {
                                let active = sink.is_default == Some(true);
                                let sink_name = sink.name.clone();
                                let desc = sink.description.clone();
                                let desc_act = desc.clone();
                                let vol_txt = sink
                                    .volume
                                    .map(|v| format!("{}%", (v * 100.0).round() as u32))
                                    .unwrap_or_default();
                                let sub = if active {
                                    format!("当前默认输出 · {vol_txt}")
                                } else {
                                    format!("点击设为默认 · {vol_txt}")
                                };
                                let store = self.store.clone();
                                div()
                                    .id(("audio-row", i))
                                    .px(px(11.0))
                                    .py(px(8.0))
                                    .rounded(px(12.0))
                                    .bg(rgba(if active {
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
                                    .justify_between()
                                    .on_click(move |_, _, cx| {
                                        if active {
                                            return;
                                        }
                                        store.update(cx, |s, cx| {
                                            s.run_connectivity_action(
                                                ConnectivityAction::SetDefaultSink {
                                                    name: sink_name.clone(),
                                                },
                                                format!("切换音频到 {desc_act}"),
                                                cx,
                                            );
                                        });
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(rgba(if active {
                                                        tokens.accent_text
                                                    } else {
                                                        tokens.text_primary
                                                    }))
                                                    .child(desc),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(rgba(if active {
                                                        tokens.accent_text
                                                    } else {
                                                        tokens.text_muted
                                                    }))
                                                    .child(sub),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(rgba(if active {
                                                tokens.accent_text
                                            } else {
                                                tokens.text_secondary
                                            }))
                                            .child(if active { "✓" } else { "" }),
                                    )
                            },
                        ))
                        .into_any_element()
                }
            }
        };

        let card = div()
            .w(px(DRAWER_W))
            .min_h(px(DRAWER_H))
            .rounded(px(tokens.window_radius))
            .bg(drawer_bg)
            .when(!self.layer_shell_mode, |d| {
                d.border_1()
                    .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
            })
            .shadow(glass_util::floating_overlay_shadows(tokens.dark))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .pb(px(14.0))
            .text_color(rgba(tokens.text_primary))
            .child(window_header(
                "drawer-detail-hdr",
                title,
                controls_style,
                tokens,
                move |_, window, cx| {
                    store_close.update(cx, |s, cx| {
                        s.drawer_handle = None;
                        s.drawer_open = false;
                        s.touch_overlay();
                        cx.notify();
                    });
                    if layer_mode {
                        window.remove_window();
                    }
                },
            ))
            // Subpage action bar: ← 返回 + 刷新 + 开关
            .child(
                div()
                    .mx(px(12.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("detail-back")
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded_full()
                            .bg(rgba(tokens.pill_inactive_bg))
                            .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.detail = None;
                                cx.notify();
                            }))
                            .child("‹ 返回控制中心"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(small_pill(
                                "detail-refresh",
                                if loading { "刷新中…" } else { "刷新" },
                                tokens,
                                move |_, _, cx| {
                                    store_refresh.update(cx, |s, cx| s.refresh_connectivity(cx));
                                },
                            ))
                            .children(power_toggle.map(|is_on| {
                                div()
                                    .id("detail-power")
                                    .px(px(10.0))
                                    .py(px(4.5))
                                    .rounded_full()
                                    .bg(rgba(if is_on {
                                        tokens.accent_fill
                                    } else {
                                        tokens.pill_inactive_bg
                                    }))
                                    .text_color(rgba(if is_on {
                                        tokens.accent_text
                                    } else {
                                        tokens.text_primary
                                    }))
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .on_click(move |_, _, cx| {
                                        store_power.update(cx, |s, cx| match subpage {
                                            DetailSubpage::Wifi => s.toggle_wifi(cx),
                                            DetailSubpage::Bluetooth => s.toggle_bluetooth(cx),
                                            DetailSubpage::Audio => {}
                                        });
                                    })
                                    .child(if is_on { "已开启" } else { "已关闭" })
                            })),
                    ),
            )
            .child(
                div()
                    .mx(px(12.0))
                    .p(px(10.0))
                    .rounded(px(tokens.card_radius))
                    .bg(rgba(tokens.card_glass.tint_rgba))
                    .border_1()
                    .border_color(rgba(tokens.card_glass.rim_rgba))
                    .child(body),
            )
            .children(notice.map(|msg| {
                div()
                    .mx(px(14.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .bg(rgba(tokens.pill_inactive_bg))
                    .text_size(px(11.0))
                    .text_color(rgba(tokens.text_secondary))
                    .child(msg.to_string())
            }));

        if self.layer_shell_mode {
            div()
                .size_full()
                .pl(px(DRAWER_PAD_LEFT))
                .pt(px(DRAWER_PAD_TOP))
                .child(card)
        } else {
            card
        }
    }

    fn slider_row(
        &self,
        id: &'static str,
        glyph: &'static str,
        value: f32,
        slider: ActiveSlider,
        tokens: &ThemeTokens,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let fill_w = (value.clamp(0.0, 1.0) * SLIDER_TRACK_W).round();
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .w(px(16.0))
                    .text_size(px(12.0))
                    .text_color(rgba(tokens.text_secondary))
                    .child(glyph),
            )
            .child(
                div()
                    .id(id)
                    .relative()
                    .w(px(SLIDER_TRACK_W))
                    .h(px(22.0))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            this.dragging = Some(slider);
                            this.apply_slider_x(slider, f32::from(ev.position.x), cx);
                        }),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.0))
                            .rounded_full()
                            .bg(rgba(tokens.pill_inactive_bg))
                            .child(
                                div()
                                    .w(px(fill_w))
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgba(tokens.accent_fill)),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px((fill_w - 8.0).clamp(0.0, SLIDER_TRACK_W - 16.0)))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded_full()
                            .bg(rgba(if tokens.dark {
                                0xFFFFFF54
                            } else {
                                0xFFFFFFEB
                            }))
                            .border_1()
                            .border_color(rgba(tokens.deck_glass.rim_rgba)),
                    ),
            )
            .child(
                div()
                    .w(px(32.0))
                    .text_size(px(11.0))
                    .text_color(rgba(tokens.text_muted))
                    .child(format!("{}%", (value * 100.0).round() as u32)),
            )
    }
}

/// WacOS-style split connectivity capsule: left circle toggles power, right
/// area + `›` opens the Wi-Fi / Bluetooth detail subpage.
#[allow(clippy::too_many_arguments)]
fn split_capsule<F1, F2>(
    id: &'static str,
    title: &'static str,
    subtitle: String,
    active: bool,
    tokens: &ThemeTokens,
    on_toggle: F1,
    on_detail: F2,
) -> impl IntoElement
where
    F1: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    F2: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .flex_1()
        .min_w_0()
        .p(px(6.0))
        .rounded(px(18.0))
        .bg(rgba(tokens.card_glass.tint_rgba))
        .border_1()
        .border_color(rgba(tokens.card_glass.rim_rgba))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .id((id, 1_usize))
                .w(px(30.0))
                .h(px(30.0))
                .rounded_full()
                .bg(rgba(if active {
                    tokens.accent_fill
                } else {
                    tokens.pill_inactive_bg
                }))
                .border_1()
                .border_color(rgba(tokens.hairline))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgba(if active {
                    tokens.accent_text
                } else {
                    tokens.text_secondary
                }))
                .on_click(on_toggle)
                .child(if active { "●" } else { "○" }),
        )
        .child(
            div()
                .id((id, 2_usize))
                .flex_1()
                .min_w_0()
                .pr(px(4.0))
                .py(px(2.0))
                .rounded(px(10.0))
                .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .on_click(on_detail)
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgba(tokens.text_primary))
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(rgba(tokens.text_muted))
                                .overflow_hidden()
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgba(tokens.text_muted))
                        .child("›"),
                ),
        )
}

fn small_pill<F>(
    id: &'static str,
    label: &'static str,
    tokens: &ThemeTokens,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .px(px(9.0))
        .py(px(4.5))
        .rounded_full()
        .bg(rgba(tokens.pill_inactive_bg))
        .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
        .cursor_pointer()
        .text_size(px(11.0))
        .on_click(on_click)
        .child(label)
}

fn toggle_pill<F>(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .flex_1()
        .px(px(10.0))
        .py(px(7.5))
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
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgba(if active {
            tokens.accent_text
        } else {
            tokens.text_primary
        }))
        .on_click(on_click)
        .child(label.into())
}

fn media_btn<F>(
    id: &'static str,
    label: &'static str,
    tokens: &ThemeTokens,
    on_click: F,
) -> impl IntoElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
{
    div()
        .id(id)
        .w(px(26.0))
        .h(px(26.0))
        .rounded_full()
        .bg(rgba(tokens.pill_inactive_bg))
        .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.0))
        .on_click(on_click)
        .child(label)
}
