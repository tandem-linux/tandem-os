//! Floating `Layer::Overlay` right-click context menu for bottom Tandem Deck icons.
//!
//! Opens lazily above the clicked Deck icon and closes immediately on action or
//! pointer leave, providing Open/Focus, Minimize/Restore, Pin/Unpin, and Close.

use crate::{
    apps, glass_util,
    state::ShellStore,
};
use gpui::{
    App, Context, Entity, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions, div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};

#[derive(Clone, Debug)]
pub struct DeckMenuTarget {
    pub app_id: String,
    pub app_name: String,
    pub running: bool,
    pub minimized: bool,
    pub pinned: bool,
    pub anchor_x: f32,
    pub owner_width: f32,
}

pub struct DeckContextMenu {
    store: Entity<ShellStore>,
}

impl DeckContextMenu {
    pub fn new(store: Entity<ShellStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }
}

pub fn open_deck_menu_layer(
    store: Entity<ShellStore>,
    owner_width: f32,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<DeckContextMenu>>> {
    let strip_w = (owner_width + 220.0).clamp(520.0, 1440.0);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(strip_w), px(208.0)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-deck-menu".into(),
            layer: Layer::Overlay,
            anchor: Anchor::BOTTOM,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: Some((px(0.0), px(0.0), px(84.0), px(0.0))),
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        app_id: Some("tandem-shell-deck-menu".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| DeckContextMenu::new(store, cx))
    })
}

impl Render for DeckContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let Some(target) = state.deck_menu_target.clone() else {
            window.set_glass_pieces(&[]);
            return div().id("deck-menu-empty").size_full();
        };

        let vp_w = f32::from(window.viewport_size().width).max(520.0);
        let menu_w = 188.0_f32;
        let row_count = 2 + usize::from(target.running) * 2; // Open + Pin + (Min + Close if running)
        let menu_h = 34.0 + row_count as f32 * 30.0 + 12.0;
        let deck_offset = ((vp_w - target.owner_width) * 0.5).max(0.0);
        let center_x = deck_offset + target.anchor_x;
        let left = (center_x - menu_w * 0.5).clamp(16.0, (vp_w - menu_w - 16.0).max(16.0));
        let top = (188.0 - menu_h).max(4.0);

        window.set_glass_pieces(&[glass_util::menu_piece(
            left,
            top,
            menu_w,
            menu_h,
            14.0,
            tokens.dark,
            &tokens.drawer_glass,
        )]);

        let menu_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.drawer_glass.tint_rgba,
            true,
        ));

        let store_bg = self.store.clone();
        let store_open = self.store.clone();
        let store_min = self.store.clone();
        let store_pin = self.store.clone();
        let store_close = self.store.clone();
        let id_open = target.app_id.clone();
        let id_min = target.app_id.clone();
        let id_pin = target.app_id.clone();
        let id_close = target.app_id.clone();
        let hover_bg = tokens.pill_hover_bg;

        type MenuClickFn = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>;
        let menu_row = |id: &'static str,
                        label: &'static str,
                        text_color: u32,
                        on_click: MenuClickFn| {
            div()
                .id(id)
                .w_full()
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(8.0))
                .hover(move |s| s.bg(rgba(hover_bg)))
                .cursor_pointer()
                .flex()
                .items_center()
                .text_size(px(12.0))
                .text_color(rgba(text_color))
                .on_click(move |ev, w, cx| on_click(ev, w, cx))
                .child(label)
        };

        let dismiss = |store: &Entity<ShellStore>, window: &mut Window, cx: &mut App| {
            store.update(cx, |s, cx| {
                s.deck_menu_target = None;
                s.deck_menu_handle = None;
                cx.notify();
            });
            window.remove_window();
        };

        div()
            .id("deck-menu-backdrop")
            .relative()
            .size_full()
            .on_click(move |_, window, cx| {
                dismiss(&store_bg, window, cx);
            })
            .child(
                div()
                    .id("deck-menu-card")
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(menu_w))
                    .p(px(6.0))
                    .rounded(px(14.0))
                    .bg(menu_bg)
                    .border_1()
                    .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
                    .shadow(glass_util::floating_overlay_shadows(tokens.dark))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .border_b_1()
                            .border_color(rgba(tokens.hairline))
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgba(tokens.text_muted))
                            .overflow_hidden()
                            .child(target.app_name),
                    )
                    .child(menu_row(
                        "dm-open",
                        if target.running {
                            "聚焦 / 打开"
                        } else {
                            "启动应用"
                        },
                        tokens.text_primary,
                        Box::new(move |_, window, cx| {
                            dismiss(&store_open, window, cx);
                            if !apps::open_builtin_app(&id_open, &store_open, cx) {
                                store_open
                                    .update(cx, |s, cx| s.activate_or_launch_app(&id_open, cx));
                            }
                        }),
                    ))
                    .children(target.running.then(|| {
                        menu_row(
                            "dm-min",
                            if target.minimized {
                                "恢复窗口"
                            } else {
                                "最小化窗口"
                            },
                            tokens.text_primary,
                            Box::new(move |_, window, cx| {
                                dismiss(&store_min, window, cx);
                                store_min
                                    .update(cx, |s, cx| s.toggle_minimize_app(&id_min, cx));
                            }),
                        )
                    }))
                    .child(menu_row(
                        "dm-pin",
                        if target.pinned {
                            "从任务栏取消固定"
                        } else {
                            "固定到任务栏"
                        },
                        tokens.text_primary,
                        Box::new(move |_, window, cx| {
                            dismiss(&store_pin, window, cx);
                            store_pin.update(cx, |s, cx| s.toggle_deck_pin(&id_pin, cx));
                        }),
                    ))
                    .children(target.running.then(|| {
                        let danger = if tokens.dark { 0xFF7B7BFF } else { 0xC62828FF };
                        menu_row(
                            "dm-close",
                            "关闭窗口",
                            danger,
                            Box::new(move |_, window, cx| {
                                dismiss(&store_close, window, cx);
                                if !apps::close_builtin_app(&id_close, &store_close, cx) {
                                    store_close
                                        .update(cx, |s, cx| s.close_app_windows(&id_close, cx));
                                }
                            }),
                        )
                    })),
            )
    }
}
