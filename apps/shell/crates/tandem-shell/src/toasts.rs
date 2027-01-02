//! Real-time `org.freedesktop.Notifications` toast popup overlay
//! (`zwlr_layer_shell_v1` `Layer::Overlay`, top-right below Top Bar).

use crate::{glass_util, state::ShellStore};
use gpui::{
    App, Context, Entity, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions, div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};

pub struct ToastOverlay {
    store: Entity<ShellStore>,
}

impl ToastOverlay {
    pub fn new(store: Entity<ShellStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

pub fn open_toast_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<ToastOverlay>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(382.0), px(410.0)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-toasts".into(),
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::RIGHT,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: Some((px(40.0), px(0.0), px(0.0), px(0.0))),
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        app_id: Some("tandem-shell-toasts".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| ToastOverlay::new(store, cx))
    })
}

impl Render for ToastOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let toasts = state.notifications.active_toasts();

        if toasts.is_empty() {
            window.set_glass_pieces(&[]);
            return div().w(px(1.0)).h(px(1.0));
        }

        let mut pieces = Vec::with_capacity(toasts.len());
        for i in 0..toasts.len() {
            pieces.push(glass_util::menu_piece(
                20.0,
                4.0 + (i as f32) * 94.0,
                348.0,
                86.0,
                16.0,
                tokens.dark,
                &tokens.drawer_glass,
            ));
        }
        window.set_glass_pieces(&pieces);

        let overlay_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.drawer_glass.tint_rgba,
            true,
        ));

        div()
            .w(px(382.0))
            .pt(px(4.0))
            .pl(px(20.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(toasts.into_iter().map(|n| {
                let id = n.id;
                let store = self.store.clone();
                div()
                    .id(("toast", id as usize))
                    .w(px(348.0))
                    .min_h(px(86.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(16.0))
                    .bg(overlay_bg)
                    .border_1()
                    .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
                    .shadow(glass_util::floating_overlay_shadows(tokens.dark))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .on_click(move |_, _, cx| {
                        store.update(cx, |s, cx| {
                            s.notifications.dismiss_toast(id);
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_muted))
                                    .child(n.app_name),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(rgba(tokens.text_muted))
                                    .child("点击收起"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_primary))
                            .overflow_hidden()
                            .child(n.summary),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgba(tokens.text_secondary))
                            .overflow_hidden()
                            .child(n.body),
                    )
            }))
    }
}
