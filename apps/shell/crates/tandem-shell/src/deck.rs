//! V4 Bottom Tandem Deck (`zwlr_layer_shell_v1` `Layer::Top`, anchored bottom).
//!
//! Studio Liquid Glass floating dock engineered for macOS-grade proportions & depth:
//! - True `~70%` icon-to-capsule fill ratio (`42px` icons in a `60px` capsule)
//!   with soft contact shadows underneath every icon and dual-layer elevation
//!   shadows beneath the floating glass pill.
//! - Dedicated `18px` top headroom so hovered icons smoothly swell (`+10px`)
//!   and float upward (`+8px`) in a Gaussian magnification wave above the rim.
//! - Backed by compositor-level `tandem_glass_v1` physical Snell refraction,
//!   RGB chromatic dispersion, and Dual-Kawase backdrop blur without double whitewash.
//! - Unpinned running productivity apps appear in a trailing group (resident
//!   TopBar tray apps like Deskflow/RustDesk/Fcitx stay in the TopBar instead).

use crate::{
    apps,
    deck_menu::DeckMenuTarget,
    glass_util,
    state::{
        ShellStore, clear_tooltip, close_deck_context_menu, hide_tooltip, open_deck_context_menu,
        show_tooltip, toggle_launcher_overlay,
    },
    tooltip::{ShellTooltip, TooltipEdge},
};
use gpui::{
    App, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, RenderImage, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions, div,
    img,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};
use std::sync::Arc;
use tandem_core::catalog::Application;

const DECK_HEADROOM_TOP: f32 = 20.0;
const DECK_SHADOW_BOTTOM: f32 = 16.0;
const DECK_SURFACE_H: f32 = 98.0;
const HOVER_SIGMA_SLOTS: f32 = 1.35;
const HOVER_CUTOFF_SLOTS: f32 = 2.6;
const MAX_HOVER_GROW_PX: f32 = 10.0;
const MAX_HOVER_LIFT_PX: f32 = 8.0;

pub struct TandemDeck {
    store: Entity<ShellStore>,
    layer_shell_mode: bool,
    pointer_x: Option<f32>,
}

impl TandemDeck {
    pub fn new(store: Entity<ShellStore>, layer_shell_mode: bool, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self {
            store,
            layer_shell_mode,
            pointer_x: None,
        }
    }
}

pub fn open_deck_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<TandemDeck>>> {
    let app_count = store.read(cx).deck_apps.len().max(5);
    let width = (app_count as f32 * 56.0 + 280.0).clamp(520.0, 1240.0);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(width), px(DECK_SURFACE_H)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-deck".into(),
            layer: Layer::Top,
            anchor: Anchor::BOTTOM,
            exclusive_zone: None,
            exclusive_edge: None,
            margin: Some((px(0.0), px(0.0), px(0.0), px(0.0))),
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        app_id: Some("tandem-shell-deck".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| TandemDeck::new(store, true, cx))
    })
}

enum DeckSlot {
    App {
        app: Application,
        pinned: bool,
        running: bool,
        minimized: bool,
        icon: Option<Arc<RenderImage>>,
    },
    Separator,
    Launcher {
        icon: Option<Arc<RenderImage>>,
        active: bool,
    },
}

/// Smooth macOS Gaussian hover proximity `[0.0..=1.0]` evaluated against
/// unscaled slot centers so neighboring icons glide upward in a liquid wave.
fn compute_hover_weights(
    slots: &[DeckSlot],
    slot_w: f32,
    gap: f32,
    vp_w: f32,
    pointer_x: Option<f32>,
    magnify: bool,
) -> Vec<f32> {
    let item_w = |s: &DeckSlot| match s {
        DeckSlot::Separator => 14.0,
        DeckSlot::App { .. } | DeckSlot::Launcher { .. } => slot_w,
    };
    let total_w: f32 = slots.iter().map(item_w).sum::<f32>()
        + gap * slots.len().saturating_sub(1) as f32
        + 24.0;
    let start_x = ((vp_w - total_w) * 0.5).max(0.0) + 12.0;
    let unit = slot_w + gap;

    let mut cursor = start_x;
    let mut weights = Vec::with_capacity(slots.len());
    for slot in slots {
        let w = item_w(slot);
        let center = cursor + w * 0.5;
        cursor += w + gap;
        let mut weight = 0.0_f32;
        if magnify
            && let Some(px_x) = pointer_x
            && !matches!(slot, DeckSlot::Separator)
        {
            let dist = (px_x - center).abs() / unit.max(1.0);
            if dist < HOVER_CUTOFF_SLOTS {
                let norm = dist / HOVER_SIGMA_SLOTS;
                weight = (-norm * norm).exp();
            }
        }
        weights.push(weight);
    }
    weights
}

impl Render for TandemDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tokens, settings, dark, slots) = self.store.update(cx, |store, _| {
            let tokens = store.tokens();
            let settings = store.settings.clone();
            let dark = store.dark;
            let launcher_art = store
                .icons
                .launcher_icon()
                .or_else(|| store.icons.brand_mark(dark));

            let mut slots = Vec::new();
            let pinned_apps = store.deck_apps.clone();
            for app in pinned_apps {
                let wins = store.compositor.windows_for_app(&app.id);
                let running = !wins.is_empty() || store.is_builtin_running(&app.id);
                let minimized = !wins.is_empty() && wins.iter().all(|w| w.minimized);
                let icon = store.icons.app_icon(&app);
                slots.push(DeckSlot::App {
                    app,
                    pinned: true,
                    running,
                    minimized,
                    icon,
                });
            }

            let extra_running = store.unpinned_running_apps();
            if !extra_running.is_empty() {
                slots.push(DeckSlot::Separator);
                for (app, minimized) in extra_running {
                    let icon = store.icons.app_icon(&app);
                    slots.push(DeckSlot::App {
                        app,
                        pinned: false,
                        running: true,
                        minimized,
                        icon,
                    });
                }
            }

            slots.push(DeckSlot::Separator);
            slots.push(DeckSlot::Launcher {
                icon: launcher_art,
                active: store.launcher_open,
            });
            (tokens, settings, dark, slots)
        });

        // macOS-grade ~70% icon-to-capsule proportion (42px art inside 60px capsule by default).
        let base_art = (settings.deck_icon_size.clamp(38.0, 50.0) - 2.0).clamp(36.0, 48.0);
        let slot_w = base_art + 8.0;
        let plate_h = (base_art + 18.0).clamp(56.0, 66.0);
        let gap = 4.0_f32;

        let vp = window.viewport_size();
        let vw = f32::from(vp.width).max(520.0);
        let vh = f32::from(vp.height).max(DECK_SURFACE_H);
        let magnify = settings.deck_magnify && !settings.reduce_motion;

        if self.layer_shell_mode && !window.is_window_hovered() {
            if self.pointer_x.is_some() {
                self.pointer_x = None;
            }
            if self
                .store
                .read(cx)
                .active_tooltip
                .as_ref()
                .is_some_and(|t| t.edge == TooltipEdge::BottomDeck)
            {
                let store_clear = self.store.clone();
                cx.defer(move |cx| clear_tooltip(&store_clear, cx));
            }
        }

        let weights = compute_hover_weights(&slots, slot_w, gap, vw, self.pointer_x, magnify);
        let mut pill_w = 24.0_f32;
        for (idx, slot) in slots.iter().enumerate() {
            if idx > 0 {
                pill_w += gap;
            }
            pill_w += match slot {
                DeckSlot::Separator => 14.0,
                DeckSlot::App { .. } | DeckSlot::Launcher { .. } => slot_w,
            };
        }
        let pill_w = pill_w.min(vw - 32.0).round();
        let gx = ((vw - pill_w) * 0.5).max(0.0).round();
        let gy = (vh - DECK_SHADOW_BOTTOM - plate_h)
            .max(DECK_HEADROOM_TOP * 0.5)
            .round();

        if self.layer_shell_mode {
            let piece = glass_util::liquid_piece(
                gx,
                gy,
                pill_w,
                plate_h,
                tokens.deck_radius,
                dark,
                &tokens.deck_glass,
                &settings,
                false,
            );
            window.set_glass_pieces(&[piece]);
        }

        let store_root = self.store.clone();
        let layer_mode = self.layer_shell_mode;
        let deck_bg = rgba(glass_util::compositor_overlay_tint(
            tokens.deck_glass.tint_rgba,
            layer_mode,
        ));
        let icon_shadows = glass_util::icon_contact_shadows(dark);

        div()
            .id("deck-root")
            .relative()
            .w_full()
            .h_full()
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                let x = f32::from(ev.position.x);
                if this.pointer_x.is_none_or(|prev| (prev - x).abs() > 1.0) {
                    this.pointer_x = Some(x);
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(move |this, hovered, _, cx| {
                if !*hovered {
                    if this.pointer_x.take().is_some() {
                        cx.notify();
                    }
                    clear_tooltip(&store_root, cx);
                }
            }))
            // Floating frosted glass capsule plate with real dual-layer elevation shadow.
            // Compositor `tandem_glass_v1` draws the 4x4 subpixel circular bevel & rim on the
            // exact same integer rect + radius, so keep GPUI's border subtle and concentric.
            .child(
                div()
                    .absolute()
                    .left(px(gx))
                    .top(px(gy))
                    .w(px(pill_w))
                    .h(px(plate_h))
                    .rounded(px(tokens.deck_radius))
                    .bg(deck_bg)
                    .shadow(glass_util::floating_deck_shadows(dark)),
            )
            // Icons row anchored to the capsule floor so lifted icons glide cleanly into top headroom
            .child(
                div()
                    .absolute()
                    .left(px(gx))
                    .top_0()
                    .w(px(pill_w))
                    .h(px(gy + plate_h))
                    .px(px(12.0))
                    .pb(px(4.0))
                    .flex()
                    .items_end()
                    .justify_center()
                    .gap(px(gap))
                    .children(slots.into_iter().zip(weights).enumerate().map(
                        |(idx, (slot, weight))| match slot {
                            DeckSlot::Separator => div()
                                .w(px(14.0))
                                .h(px(plate_h - 8.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    div()
                                        .w(px(1.0))
                                        .h(px(plate_h * 0.54))
                                        .bg(rgba(tokens.hairline)),
                                )
                                .into_any_element(),
                            DeckSlot::App {
                                app,
                                pinned,
                                running,
                                minimized,
                                icon,
                            } => {
                                let art_sz = base_art + MAX_HOVER_GROW_PX * weight;
                                let lift_y = MAX_HOVER_LIFT_PX * weight;
                                let app_id = app.id.clone();
                                let app_id_r = app.id.clone();
                                let app_name = app.name.clone();
                                let app_name_r = app.name.clone();
                                let fallback_letter = app
                                    .name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_else(|| "A".into());
                                let store = self.store.clone();
                                let store_h = self.store.clone();
                                let store_r = self.store.clone();
                                let tip_id = format!("deck-app-{idx}");
                                let shadows = icon_shadows.clone();

                                div()
                                    .id(("deck-app", idx))
                                    .w(px(slot_w))
                                    .h(px(gy + plate_h - 4.0))
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(3.0))
                                    .on_hover(move |hovered, window, cx| {
                                        if *hovered {
                                            let x = f32::from(window.mouse_position().x);
                                            let w = f32::from(window.viewport_size().width);
                                            show_tooltip(
                                                &store_h,
                                                ShellTooltip {
                                                    id: tip_id.clone(),
                                                    text: app_name.clone(),
                                                    anchor_x: x,
                                                    owner_width: w,
                                                    edge: TooltipEdge::BottomDeck,
                                                },
                                                layer_mode,
                                                cx,
                                            );
                                        } else {
                                            hide_tooltip(&store_h, &tip_id, cx);
                                        }
                                    })
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        move |ev: &MouseDownEvent, window, cx| {
                                            clear_tooltip(&store_r, cx);
                                            let target = DeckMenuTarget {
                                                app_id: app_id_r.clone(),
                                                app_name: app_name_r.clone(),
                                                running,
                                                minimized,
                                                pinned,
                                                anchor_x: f32::from(ev.position.x),
                                                owner_width: f32::from(window.viewport_size().width),
                                            };
                                            open_deck_context_menu(
                                                &store_r,
                                                target,
                                                layer_mode,
                                                cx,
                                            );
                                        },
                                    )
                                    .on_click(move |_, _, cx| {
                                        clear_tooltip(&store, cx);
                                        close_deck_context_menu(&store, cx);
                                        if !apps::open_builtin_app(&app_id, &store, cx) {
                                            store.update(cx, |s, cx| {
                                                s.activate_or_launch_app(&app_id, cx);
                                            });
                                        }
                                    })
                                    .child(
                                        div()
                                            .mb(px(lift_y))
                                            .w(px(art_sz))
                                            .h(px(art_sz))
                                            .rounded(px(art_sz * 0.23))
                                            .shadow(shadows)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(if let Some(image) = icon {
                                                img(image)
                                                    .w(px(art_sz))
                                                    .h(px(art_sz))
                                                    .into_any_element()
                                            } else {
                                                div()
                                                    .w(px(art_sz))
                                                    .h(px(art_sz))
                                                    .rounded(px(art_sz * 0.23))
                                                    .bg(rgba(if dark {
                                                        0x333B4EEE
                                                    } else {
                                                        0xDCE5F5EE
                                                    }))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .text_size(px(15.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(rgba(tokens.text_primary))
                                                    .child(fallback_letter)
                                                    .into_any_element()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .w(px(if minimized {
                                                9.0
                                            } else if running {
                                                6.0
                                            } else {
                                                4.0
                                            }))
                                            .h(px(3.0))
                                            .rounded_full()
                                            .bg(rgba(if minimized {
                                                0xF5B952F0
                                            } else if running {
                                                tokens.running_dot
                                            } else {
                                                0x00000000
                                            })),
                                    )
                                    .into_any_element()
                            }
                            DeckSlot::Launcher { icon, active } => {
                                let art_sz = base_art + MAX_HOVER_GROW_PX * weight;
                                let lift_y = MAX_HOVER_LIFT_PX * weight;
                                let store_h = self.store.clone();
                                let store_c = self.store.clone();
                                let shadows = icon_shadows.clone();
                                div()
                                    .id("deck-tandem-launcher")
                                    .w(px(slot_w))
                                    .h(px(gy + plate_h - 4.0))
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(3.0))
                                    .on_hover(move |hovered, window, cx| {
                                        if *hovered {
                                            let x = f32::from(window.mouse_position().x);
                                            let w = f32::from(window.viewport_size().width);
                                            show_tooltip(
                                                &store_h,
                                                ShellTooltip {
                                                    id: "deck-tandem-launcher".into(),
                                                    text: "应用启动器（网格与搜索）".into(),
                                                    anchor_x: x,
                                                    owner_width: w,
                                                    edge: TooltipEdge::BottomDeck,
                                                },
                                                layer_mode,
                                                cx,
                                            );
                                        } else {
                                            hide_tooltip(&store_h, "deck-tandem-launcher", cx);
                                        }
                                    })
                                    .on_click(move |_, _, cx| {
                                        clear_tooltip(&store_c, cx);
                                        close_deck_context_menu(&store_c, cx);
                                        toggle_launcher_overlay(&store_c, layer_mode, cx);
                                    })
                                    .child(
                                        div()
                                            .mb(px(lift_y))
                                            .w(px(art_sz))
                                            .h(px(art_sz))
                                            .rounded(px(art_sz * 0.23))
                                            .shadow(shadows)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .children(icon.map(|i| img(i).w(px(art_sz)).h(px(art_sz)))),
                                    )
                                    .child(
                                        div()
                                            .w(px(if active { 10.0 } else { 4.0 }))
                                            .h(px(3.0))
                                            .rounded_full()
                                            .bg(rgba(if active {
                                                tokens.running_dot
                                            } else {
                                                0x00000000
                                            })),
                                    )
                                    .into_any_element()
                            }
                        },
                    )),
            )
    }
}
