//! TandemOS Top-Left System Menu (`Layer::Overlay`, anchored directly under `///`).
//!
//! Uses a compact `246×314px` layer surface (26× smaller than a fullscreen overlay
//! so hover transitions stay locked at 60 FPS on integrated GPUs) and dismisses on
//! focus loss, Escape, clicking `///`, or clicking the desktop background.

use crate::{
    glass_util,
    state::{
        ShellStore, open_settings_about, open_settings_window, toggle_launcher_overlay,
    },
};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions, div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};

const MENU_W: f32 = 242.0;
const MENU_H: f32 = 313.0;
const SHADOW_PAD_LEFT: f32 = 8.0;
const SHADOW_PAD_TOP: f32 = 4.0;
const SHADOW_PAD_RIGHT: f32 = 24.0;
const SHADOW_PAD_BOTTOM: f32 = 26.0;

pub struct SystemMenuOverlay {
    store: Entity<ShellStore>,
    focus_handle: FocusHandle,
    was_active: bool,
    last_theme: (tandem_core::theme::DesktopTheme, bool),
}

impl SystemMenuOverlay {
    pub fn new(store: Entity<ShellStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let last_theme = {
            let s = store.read(cx);
            (s.theme, s.dark)
        };
        cx.observe(&store, |this, store, cx| {
            let s = store.read(cx);
            let next = (s.theme, s.dark);
            if next != this.last_theme {
                this.last_theme = next;
                cx.notify();
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                this.dismiss(window, cx);
            }
        })
        .detach();
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        Self {
            store,
            focus_handle,
            was_active: window.is_window_active(),
            last_theme,
        }
    }

    fn dismiss(&self, window: &mut Window, cx: &mut App) {
        self.store.update(cx, |s, cx| {
            s.system_menu_open = false;
            s.system_menu_handle = None;
            s.touch_overlay();
            cx.notify();
        });
        window.remove_window();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key.as_str() == "escape" {
            self.dismiss(window, cx);
        }
    }
}

impl Focusable for SystemMenuOverlay {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn open_system_menu_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<SystemMenuOverlay>>> {
    // TopBar already reserves exclusive_zone=34px, so a 4px top margin places
    // the menu right underneath the `///` trigger without double-counting 34px.
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(
                px(MENU_W + SHADOW_PAD_LEFT + SHADOW_PAD_RIGHT),
                px(MENU_H + SHADOW_PAD_TOP + SHADOW_PAD_BOTTOM),
            ),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-system-menu".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::LEFT,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: true,
        app_id: Some("tandem-shell-system-menu".into()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        cx.new(|cx| SystemMenuOverlay::new(store, window, cx))
    })
}

impl Render for SystemMenuOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.store.read(cx).tokens();

        window.set_glass_pieces(&[glass_util::menu_piece(
            SHADOW_PAD_LEFT,
            SHADOW_PAD_TOP,
            MENU_W,
            MENU_H,
            14.0,
            tokens.dark,
            &tokens.drawer_glass,
        )]);

        let menu_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.drawer_glass.tint_rgba,
            true,
        ));
        let hover_bg = tokens.pill_hover_bg;
        let text_primary = tokens.text_primary;
        let text_muted = tokens.text_muted;
        let danger = if tokens.dark { 0xFF6B6BFF } else { 0xD93838FF };
        let hairline = tokens.hairline;

        let store_about = self.store.clone();
        let store_settings = self.store.clone();
        let store_launcher = self.store.clone();
        let store_reload = self.store.clone();
        let store_lock = self.store.clone();
        let store_suspend = self.store.clone();
        let store_logout = self.store.clone();
        let store_reboot = self.store.clone();
        let store_poweroff = self.store.clone();

        let close_self = |store: &Entity<ShellStore>, window: &mut Window, cx: &mut App| {
            store.update(cx, |s, cx| {
                s.system_menu_open = false;
                s.system_menu_handle = None;
                s.touch_overlay();
                cx.notify();
            });
            window.remove_window();
        };

        type RowClick = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
        let row = |id: &'static str,
                   label: &'static str,
                   hint: &'static str,
                   color: u32,
                   on_click: RowClick| {
            div()
                .id(id)
                .w_full()
                .h(px(31.0))
                .px(px(11.0))
                .rounded(px(8.0))
                .hover(move |s| s.bg(rgba(hover_bg)))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |ev, w, cx| on_click(ev, w, cx))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgba(color))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgba(text_muted))
                        .child(hint),
                )
        };

        let divider = || div().w_full().my(px(5.0)).h(px(1.0)).bg(rgba(hairline));

        div()
            .id("sysmenu-root")
            .size_full()
            .pl(px(SHADOW_PAD_LEFT))
            .pt(px(SHADOW_PAD_TOP))
            .child(
                div()
                    .id("sysmenu-card")
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .w(px(MENU_W))
                    .h(px(MENU_H))
                    .p(px(6.0))
                    .rounded(px(14.0))
                    .bg(menu_bg)
                    .border_1()
                    .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
                    .shadow(glass_util::floating_overlay_shadows(tokens.dark))
                    .flex()
                    .flex_col()
            .child(row(
                "sys-about",
                "关于本机",
                "TandemOS",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_about, window, cx);
                    open_settings_about(&store_about, cx);
                }),
            ))
            .child(row(
                "sys-settings",
                "系统设置…",
                "",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_settings, window, cx);
                    open_settings_window(&store_settings, cx);
                }),
            ))
            .child(row(
                "sys-launcher",
                "应用启动器",
                "",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_launcher, window, cx);
                    toggle_launcher_overlay(&store_launcher, true, cx);
                }),
            ))
            .child(divider())
            .child(row(
                "sys-reload",
                "重启桌面壳",
                "不关闭应用",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_reload, window, cx);
                    store_reload.update(cx, |s, _| s.restart_shell_in_place());
                }),
            ))
            .child(row(
                "sys-lock",
                "锁定屏幕",
                "",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_lock, window, cx);
                    store_lock.update(cx, |s, cx| s.lock_screen(cx));
                }),
            ))
            .child(row(
                "sys-suspend",
                "睡眠",
                "",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_suspend, window, cx);
                    store_suspend.update(cx, |s, cx| s.suspend_system(cx));
                }),
            ))
            .child(divider())
            .child(row(
                "sys-logout",
                "注销当前会话…",
                "",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_logout, window, cx);
                    store_logout.update(cx, |s, cx| s.logout_session(cx));
                }),
            ))
            .child(row(
                "sys-reboot",
                "重新启动…",
                "",
                text_primary,
                Box::new(move |_, window, cx| {
                    close_self(&store_reboot, window, cx);
                    store_reboot.update(cx, |s, cx| s.reboot_system(cx));
                }),
            ))
            .child(row(
                "sys-poweroff",
                "关机…",
                "",
                danger,
                Box::new(move |_, window, cx| {
                    close_self(&store_poweroff, window, cx);
                    store_poweroff.update(cx, |s, cx| s.poweroff_system(cx));
                }),
            )),
        )
    }
}
