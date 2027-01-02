//! Shared TandemOS V4 Liquid Glass window archetypes and tactile controls
//! for first-party built-in GPUI applications.
#![allow(dead_code)]
//!
//! Aligns with `files_app.rs` and `settings_app.rs`:
//! - Independent full-width frosted top titlebar (`WINDOW_HEADER_HEIGHT = 38.0`)
//! - Multiple domain-specific spatial archetypes (split sidebar, 3-pane master-detail,
//!   single full-bleed canvas, right-rail studio, and full-glass floating HUD)
//! - WacOS / TandemOS V4 tactile controls (`ios_toggle`, `segmented_tabs`, `color_badge`,
//!   `grouped_card`, high-contrast `progress_bar`).

use crate::{
    chrome::{WINDOW_HEADER_HEIGHT, window_header, window_resize_handles},
    glass_util,
    state::ShellStore,
};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Div, ElementId, Entity, FontWeight, KeyDownEvent,
    SharedString, Stateful, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowHandle, WindowOptions, div, prelude::*, px, rgb, rgba, size,
};
use tandem_core::theme::{ThemeTokens, WindowControlsStyle};

/// Keyboard text-edit event classification for inline input fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEditResult {
    Changed,
    Submit,
    Escape,
    Ignored,
}

/// Apply standard text-entry keystrokes (Backspace / Escape / Enter / printable UTF-8)
/// to a `String` buffer.
pub fn apply_text_key(buf: &mut String, ev: &KeyDownEvent) -> KeyEditResult {
    let key = ev.keystroke.key.as_str();
    match key {
        "escape" => KeyEditResult::Escape,
        "enter" => KeyEditResult::Submit,
        "backspace" => {
            buf.pop();
            KeyEditResult::Changed
        }
        _ => {
            if !ev.keystroke.modifiers.control
                && !ev.keystroke.modifiers.alt
                && !ev.keystroke.modifiers.platform
                && let Some(ch) = ev.keystroke.key_char.as_deref()
                && !ch.is_empty()
                && !ch.chars().all(|c| c.is_control())
            {
                buf.push_str(ch);
                KeyEditResult::Changed
            } else {
                KeyEditResult::Ignored
            }
        }
    }
}

/// Open a standard centered TandemOS Wayland CSD blurred window for a built-in app.
pub fn open_standard_window<V: gpui::Render + 'static>(
    title: impl Into<SharedString>,
    wayland_app_id: &str,
    width: f32,
    height: f32,
    build_view: impl FnOnce(&mut Window, &mut gpui::Context<V>) -> V + 'static,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<V>>> {
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Blurred,
        focus: true,
        app_id: Some(wayland_app_id.to_string()),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        cx.new(|cx| build_view(window, cx))
    })
}

/// Unregister a built-in window from `ShellStore` and close it cleanly.
pub fn close_builtin_window(
    store: &Entity<ShellStore>,
    desktop_id: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    store.update(cx, |s, cx| {
        s.builtin_windows.remove(desktop_id);
        cx.notify();
    });
    window.remove_window();
}

/// Archetype 1: Split Frosted Sidebar Shell (matches `files_app.rs` & `settings_app.rs`).
/// Independent full-width frosted top titlebar + frosted left sidebar + opaque content canvas.
#[allow(clippy::too_many_arguments)]
pub fn app_shell_layout<F>(
    window: &Window,
    id_prefix: &'static str,
    header_title: impl Into<SharedString>,
    sidebar_title: impl Into<SharedString>,
    sidebar_width: f32,
    controls_style: WindowControlsStyle,
    tokens: &ThemeTokens,
    sidebar_body: AnyElement,
    main_body: AnyElement,
    on_close: F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    glass_util::submit_split_window_frost(window, WINDOW_HEADER_HEIGHT, sidebar_width, tokens);

    let canvas_bg = rgba(tokens.window_canvas_bg);
    let frost_bg = rgba(glass_util::compositor_overlay_tint(
        tokens.sidebar_frost.tint_rgba,
        true,
    ));
    let sidebar_label = sidebar_title.into();

    div()
        .relative()
        .size_full()
        .rounded(px(tokens.window_radius))
        .border_1()
        .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
        .overflow_hidden()
        .flex()
        .flex_col()
        .text_color(rgba(tokens.text_primary))
        .child(
            div()
                .w_full()
                .bg(frost_bg)
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .child(window_header(
                    id_prefix,
                    header_title,
                    controls_style,
                    tokens,
                    on_close,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .w(px(sidebar_width))
                        .h_full()
                        .bg(frost_bg)
                        .border_r_1()
                        .border_color(rgba(tokens.hairline))
                        .px(px(12.0))
                        .py(px(10.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .when(!sidebar_label.is_empty(), |el| {
                            el.child(
                                div()
                                    .px(px(8.0))
                                    .pb(px(4.0))
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(tokens.text_muted))
                                    .child(sidebar_label),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(sidebar_body),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(canvas_bg)
                        .flex()
                        .flex_col()
                        .child(main_body),
                ),
        )
        .children(window_resize_handles(id_prefix))
}

/// Archetype 2: Single Full-Bleed Canvas Shell (NO left sidebar).
/// Independent full-width frosted top titlebar + custom full-width body (ideal for
/// Activity Monitor tables, Clock instruments, Archive toolbars, Video cinema theater,
/// Audit matrices, and Compute racks).
#[allow(clippy::too_many_arguments)]
pub fn single_canvas_shell<F>(
    window: &Window,
    id_prefix: &'static str,
    header_title: impl Into<SharedString>,
    controls_style: WindowControlsStyle,
    tokens: &ThemeTokens,
    canvas_bg_override: Option<u32>,
    body: AnyElement,
    on_close: F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let vp = window.viewport_size();
    let vw = f32::from(vp.width).max(320.0);
    let vh = f32::from(vp.height).max(240.0);
    let r = tokens.window_radius;
    window.set_glass_pieces(&[glass_util::frost_piece(
        0.0,
        0.0,
        vw,
        (WINDOW_HEADER_HEIGHT + r).min(vh),
        r,
        tokens.dark,
        &tokens.sidebar_frost,
    )]);

    let frost_bg = rgba(if let Some(bg_ov) = canvas_bg_override {
        (bg_ov & 0xFFFFFF00) | 0xEC
    } else {
        glass_util::compositor_overlay_tint(tokens.sidebar_frost.tint_rgba, true)
    });
    let canvas_bg = rgba(canvas_bg_override.unwrap_or(tokens.window_canvas_bg));

    div()
        .relative()
        .size_full()
        .rounded(px(tokens.window_radius))
        .border_1()
        .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
        .overflow_hidden()
        .flex()
        .flex_col()
        .text_color(rgba(tokens.text_primary))
        .child(
            div()
                .w_full()
                .bg(frost_bg)
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .child(window_header(
                    id_prefix,
                    header_title,
                    controls_style,
                    tokens,
                    on_close,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .bg(canvas_bg)
                .flex()
                .flex_col()
                .child(body),
        )
        .children(window_resize_handles(id_prefix))
}

/// Archetype 3: 3-Pane Master-Detail Vault / Inspector Shell.
/// Frosted left category rail + middle selectable list column + right detail sheet.
#[allow(clippy::too_many_arguments)]
pub fn three_pane_shell<F>(
    window: &Window,
    id_prefix: &'static str,
    header_title: impl Into<SharedString>,
    rail_width: f32,
    middle_width: f32,
    controls_style: WindowControlsStyle,
    tokens: &ThemeTokens,
    left_rail: AnyElement,
    middle_list: AnyElement,
    right_inspector: AnyElement,
    on_close: F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    glass_util::submit_split_window_frost(window, WINDOW_HEADER_HEIGHT, rail_width, tokens);

    let frost_bg = rgba(glass_util::compositor_overlay_tint(
        tokens.sidebar_frost.tint_rgba,
        true,
    ));
    let mid_bg = rgba(if tokens.dark {
        0x141926F4
    } else {
        0xF5F7FBF6
    });
    let canvas_bg = rgba(tokens.window_canvas_bg);

    div()
        .relative()
        .size_full()
        .rounded(px(tokens.window_radius))
        .border_1()
        .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
        .overflow_hidden()
        .flex()
        .flex_col()
        .text_color(rgba(tokens.text_primary))
        .child(
            div()
                .w_full()
                .bg(frost_bg)
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .child(window_header(
                    id_prefix,
                    header_title,
                    controls_style,
                    tokens,
                    on_close,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .w(px(rail_width))
                        .h_full()
                        .bg(frost_bg)
                        .border_r_1()
                        .border_color(rgba(tokens.hairline))
                        .p(px(10.0))
                        .flex()
                        .flex_col()
                        .child(left_rail),
                )
                .child(
                    div()
                        .w(px(middle_width))
                        .h_full()
                        .bg(mid_bg)
                        .border_r_1()
                        .border_color(rgba(tokens.hairline))
                        .flex()
                        .flex_col()
                        .child(middle_list),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(canvas_bg)
                        .flex()
                        .flex_col()
                        .child(right_inspector),
                ),
        )
        .children(window_resize_handles(id_prefix))
}

/// Archetype 4: Main Stage + Right Frosted Inspector Rail Shell (AI Copilot / Studio).
/// Independent top frosted header + left primary workspace + right frosted rail.
#[allow(clippy::too_many_arguments)]
pub fn right_rail_shell<F>(
    window: &Window,
    id_prefix: &'static str,
    header_title: impl Into<SharedString>,
    right_rail_width: f32,
    controls_style: WindowControlsStyle,
    tokens: &ThemeTokens,
    main_stage: AnyElement,
    right_rail: AnyElement,
    on_close: F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let vp = window.viewport_size();
    let vw = f32::from(vp.width).max(480.0);
    let vh = f32::from(vp.height).max(320.0);
    let r = tokens.window_radius;
    let header_piece = glass_util::frost_piece(
        0.0,
        0.0,
        vw,
        (WINDOW_HEADER_HEIGHT + r).min(vh),
        r,
        tokens.dark,
        &tokens.sidebar_frost,
    );
    let rail_x = (vw - right_rail_width - r).max(0.0);
    let rail_piece = glass_util::frost_piece(
        rail_x,
        0.0,
        (vw - rail_x).max(right_rail_width),
        vh,
        r,
        tokens.dark,
        &tokens.sidebar_frost,
    );
    window.set_glass_pieces(&[header_piece, rail_piece]);

    let frost_bg = rgba(glass_util::compositor_overlay_tint(
        tokens.sidebar_frost.tint_rgba,
        true,
    ));
    let canvas_bg = rgba(tokens.window_canvas_bg);

    div()
        .relative()
        .size_full()
        .rounded(px(tokens.window_radius))
        .border_1()
        .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
        .overflow_hidden()
        .flex()
        .flex_col()
        .text_color(rgba(tokens.text_primary))
        .child(
            div()
                .w_full()
                .bg(frost_bg)
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .child(window_header(
                    id_prefix,
                    header_title,
                    controls_style,
                    tokens,
                    on_close,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(canvas_bg)
                        .flex()
                        .flex_col()
                        .child(main_stage),
                )
                .child(
                    div()
                        .w(px(right_rail_width))
                        .h_full()
                        .bg(frost_bg)
                        .border_l_1()
                        .border_color(rgba(tokens.hairline))
                        .flex()
                        .flex_col()
                        .child(right_rail),
                ),
        )
        .children(window_resize_handles(id_prefix))
}

/// Archetype 5: Full Translucent Liquid-Glass Floating HUD Shell (Capture Studio / Utility HUD).
#[allow(clippy::too_many_arguments)]
pub fn floating_hud_shell<F>(
    window: &Window,
    id_prefix: &'static str,
    header_title: impl Into<SharedString>,
    controls_style: WindowControlsStyle,
    tokens: &ThemeTokens,
    settings: &tandem_core::settings::ShellSettings,
    body: AnyElement,
    on_close: F,
) -> Div
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    glass_util::submit_window_liquid_glass(
        window,
        0.0,
        0.0,
        tokens.window_radius,
        tokens.dark,
        &tokens.drawer_glass,
        settings,
        true,
    );

    let hud_tint = rgba(if tokens.dark {
        0x101626D8
    } else {
        0xF4F7FCE6
    });

    div()
        .relative()
        .size_full()
        .rounded(px(tokens.window_radius))
        .bg(hud_tint)
        .border_1()
        .border_color(rgba(glass_util::glass_outer_border(tokens.dark)))
        .overflow_hidden()
        .flex()
        .flex_col()
        .text_color(rgba(tokens.text_primary))
        .child(
            div()
                .w_full()
                .border_b_1()
                .border_color(rgba(tokens.hairline))
                .child(window_header(
                    id_prefix,
                    header_title,
                    controls_style,
                    tokens,
                    on_close,
                )),
        )
        .child(div().flex_1().min_h_0().flex().flex_col().child(body))
        .children(window_resize_handles(id_prefix))
}

/// Colored squircle glyph badge (matches `settings_app.rs` 22x22 sidebar icon badges).
pub fn color_badge(glyph: impl Into<SharedString>, bg_rgba: u32, size_px: f32) -> Div {
    div()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px((size_px * 0.29).round()))
        .bg(rgba(bg_rgba))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size_px * 0.52).round()))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xffffff))
        .child(glyph.into())
}

/// WacOS / TandemOS V4 tactile pill Toggle Switch (`40×22px`).
pub fn ios_toggle<F>(
    id: impl Into<ElementId>,
    on: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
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
}

/// Frosted segmented control bar container + pill item (`seg_pill`).
pub fn segmented_bar(children: Vec<AnyElement>, tokens: &ThemeTokens) -> Div {
    let track = if tokens.dark {
        0xFFFFFF12
    } else {
        0x0F172A0E
    };
    div()
        .p(px(3.0))
        .rounded(px(11.0))
        .bg(rgba(track))
        .border_1()
        .border_color(rgba(tokens.hairline))
        .flex()
        .items_center()
        .gap(px(3.0))
        .children(children)
}

pub fn seg_tab<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if active {
        if tokens.dark {
            0x2A3654FF
        } else {
            0xFFFFFFFF
        }
    } else {
        0x00000000
    };
    let fg = if active {
        tokens.text_primary
    } else {
        tokens.text_secondary
    };
    let hover = tokens.pill_hover_bg;
    div()
        .id(id)
        .px(px(12.0))
        .py(px(5.0))
        .rounded(px(8.5))
        .bg(rgba(bg))
        .when(active, |el| el.border_1().border_color(rgba(tokens.hairline)))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .text_size(px(12.0))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label.into())
}

/// Apple-HIG button (`primary = true` uses solid macOS accent blue + pure white text;
/// `primary = false` uses quiet understated control surface).
pub fn action_button<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let (bg, hover, fg) = if primary {
        if tokens.dark {
            (0x0A84FFFF, 0x3399FFFF, 0xFFFFFFFF)
        } else {
            (0x007AFFFF, 0x0066DBFF, 0xFFFFFFFF)
        }
    } else {
        (
            tokens.pill_inactive_bg,
            tokens.pill_hover_bg,
            tokens.text_primary,
        )
    };
    div()
        .id(id)
        .px(px(12.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .bg(rgba(bg))
        .when(!primary, |el| el.border_1().border_color(rgba(tokens.hairline)))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .text_size(px(12.0))
        .font_weight(if primary {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label.into())
}

/// Destructive / high-attention red pill button (e.g. Force Quit, Emergency Revoke).
pub fn danger_button<F>(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tokens: &ThemeTokens,
    on_click: F,
) -> Stateful<Div>
where
    F: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let bg = if tokens.dark { 0xEF444438 } else { 0xEF44441F };
    let hover = if tokens.dark { 0xEF444455 } else { 0xEF444432 };
    let fg = if tokens.dark { 0xFCA5A5FF } else { 0xB91C1CFF };
    let border = if tokens.dark { 0xEF444466 } else { 0xDC262640 };
    div()
        .id(id)
        .px(px(11.0))
        .py(px(5.5))
        .rounded(px(9.0))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(border))
        .hover(move |s| s.bg(rgba(hover)))
        .cursor_pointer()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgba(fg))
        .on_click(on_click)
        .child(label.into())
}

/// Rounded optical surface card for grouping content sections.
pub fn surface_card(tokens: &ThemeTokens) -> Div {
    div()
        .p(px(14.0))
        .rounded(px(tokens.card_radius))
        .bg(rgba(tokens.widget_bg))
        .border_1()
        .border_color(rgba(tokens.hairline))
}

/// Compact tag / status badge pill.
pub fn badge_pill(text: impl Into<SharedString>, accent: bool, tokens: &ThemeTokens) -> Div {
    let bg = if accent {
        tokens.accent_fill
    } else {
        tokens.pill_inactive_bg
    };
    let fg = if accent {
        tokens.accent_text
    } else {
        tokens.text_secondary
    };
    div()
        .px(px(8.0))
        .py(px(2.5))
        .rounded_full()
        .bg(rgba(bg))
        .text_size(px(11.0))
        .text_color(rgba(fg))
        .child(text.into())
}

/// Smooth horizontal progress / utilization bar (`fraction` clamped to `0.0..=1.0`)
/// with crisp track contrast in both light porcelain and dark obsidian themes.
pub fn progress_bar(fraction: f32, fill_rgba: u32, tokens: &ThemeTokens) -> Div {
    let pct = (fraction.clamp(0.0, 1.0) * 100.0).round();
    let track = if tokens.dark {
        0xFFFFFF1E
    } else {
        0x0F172A18
    };
    div()
        .w_full()
        .h(px(6.0))
        .rounded_full()
        .bg(rgba(track))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(pct / 100.0))
                .rounded_full()
                .bg(rgba(fill_rgba)),
        )
}

/// Clean bottom status strip inside an app window.
pub fn status_bar(
    left: impl Into<SharedString>,
    right: impl Into<SharedString>,
    tokens: &ThemeTokens,
) -> Div {
    div()
        .px(px(14.0))
        .py(px(6.0))
        .border_t_1()
        .border_color(rgba(tokens.hairline))
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(11.0))
        .text_color(rgba(tokens.text_muted))
        .child(left.into())
        .child(right.into())
}

/// Human-readable byte size formatting (`B`, `KB`, `MB`, `GB`, `TB`).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}
