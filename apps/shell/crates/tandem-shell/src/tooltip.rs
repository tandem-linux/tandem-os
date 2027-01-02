//! Cross-surface Wayland `Layer::Overlay` floating frosted-glass Tooltip pill.
//!
//! GPUI's built-in `.tooltip()` renders inside the owning surface's bounds and
//! would be clipped by the 34px `TopBar` or 64px `TandemDeck` layer surfaces.
//! This lightweight overlay opens lazily only while an icon is hovered and
//! closes immediately when hover ends, so it never steals pointer input from
//! windows below the TopBar or above the Deck.

use crate::{glass_util, state::ShellStore};
use gpui::{
    App, Context, Entity, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions, div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};

const DECK_PAD_X: f32 = 100.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TooltipEdge {
    TopBar,
    BottomDeck,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellTooltip {
    pub id: String,
    pub text: String,
    /// Horizontal center X in logical coordinates relative to the owning layer.
    pub anchor_x: f32,
    /// Owning window logical width (used to center the bottom Deck tooltip strip).
    pub owner_width: f32,
    pub edge: TooltipEdge,
}

pub struct TooltipOverlay {
    store: Entity<ShellStore>,
    edge: TooltipEdge,
    last_theme: (tandem_core::theme::DesktopTheme, bool),
}

impl TooltipOverlay {
    pub fn new(store: Entity<ShellStore>, edge: TooltipEdge, cx: &mut Context<Self>) -> Self {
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
        Self {
            store,
            edge,
            last_theme,
        }
    }
}

pub fn open_tooltip_layer(
    store: Entity<ShellStore>,
    edge: TooltipEdge,
    owner_width: f32,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<TooltipOverlay>>> {
    let (anchor, margin, width_px, namespace) = match edge {
        TooltipEdge::TopBar => (
            Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            Some((px(4.0), px(0.0), px(0.0), px(0.0))),
            0.0,
            "tandem-tooltip-top",
        ),
        TooltipEdge::BottomDeck => (
            Anchor::BOTTOM,
            Some((px(0.0), px(0.0), px(82.0), px(0.0))),
            (owner_width + DECK_PAD_X * 2.0).clamp(480.0, 1180.0),
            "tandem-tooltip-deck",
        ),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(width_px), px(52.0)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: namespace.into(),
            layer: Layer::Overlay,
            anchor,
            exclusive_zone: None,
            exclusive_edge: None,
            margin,
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        app_id: Some("tandem-shell-tooltip".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| TooltipOverlay::new(store, edge, cx))
    })
}

/// Rough logical pixel width estimate for centering & edge clamping (CJK + ASCII).
fn estimate_pill_width(text: &str) -> f32 {
    let mut w = 24.0_f32;
    for ch in text.chars() {
        if ch.is_ascii() {
            w += 6.9;
        } else {
            w += 12.2;
        }
    }
    w.clamp(60.0, 400.0)
}

impl Render for TooltipOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let Some(tip) = state.active_tooltip.as_ref().filter(|t| t.edge == self.edge) else {
            window.set_glass_pieces(&[]);
            return div().size_full();
        };

        let vp_w = f32::from(window.viewport_size().width).max(360.0);
        let pill_w = estimate_pill_width(&tip.text);
        let center_x = match self.edge {
            TooltipEdge::TopBar => tip.anchor_x,
            TooltipEdge::BottomDeck => {
                // Both Deck and BottomDeck TooltipOverlay are Anchor::BOTTOM centered.
                let deck_offset = ((vp_w - tip.owner_width) * 0.5).max(0.0);
                deck_offset + tip.anchor_x
            }
        };
        let left = (center_x - pill_w * 0.5).clamp(10.0, (vp_w - pill_w - 10.0).max(10.0));

        window.set_glass_pieces(&[glass_util::menu_piece(
            left,
            4.0,
            pill_w,
            28.0,
            10.0,
            tokens.dark,
            &tokens.drawer_glass,
        )]);

        let tip_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.drawer_glass.tint_rgba,
            true,
        ));
        let text = tip.text.clone();
        div()
            .relative()
            .w_full()
            .h(px(52.0))
            .child(
                div()
                    .absolute()
                    .top(px(4.0))
                    .left(px(left))
                    .w(px(pill_w))
                    .h(px(28.0))
                    .px(px(10.0))
                    .rounded(px(10.0))
                    .bg(tip_bg)
                    .border_1()
                    .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
                    .shadow(glass_util::floating_overlay_shadows(tokens.dark))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgba(tokens.text_primary))
                    .overflow_hidden()
                    .child(text),
            )
    }
}
