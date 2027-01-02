//! TandemOS V4 configurable Window Header Chrome & Wayland CSD move/resize handles.
//!
//! Defaults to `WindowControlsStyle::RightMinimal` (quiet monochrome right-side
//! controls, zero macOS trade-dress). Users can optionally switch to
//! `WindowControlsStyle::LeftClassic` in Appearance settings.

use gpui::{
    AnyElement, CursorStyle, MouseButton, MouseDownEvent, ResizeEdge, SharedString, Stateful,
    Window, div, prelude::*, px, rgba,
};
use tandem_core::theme::{ThemeTokens, WindowControlsStyle};

pub const WINDOW_HEADER_HEIGHT: f32 = 38.0;

pub fn window_header<F>(
    id_prefix: &'static str,
    title: impl Into<SharedString>,
    style: WindowControlsStyle,
    tokens: &ThemeTokens,
    on_close: F,
) -> Stateful<gpui::Div>
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
{
    let title_el = div()
        .text_size(px(13.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgba(tokens.text_primary))
        .child(title.into());

    let controls = render_controls(id_prefix, style, tokens, on_close);

    let bar = div()
        .id((id_prefix, 1_usize))
        .w_full()
        .h(px(WINDOW_HEADER_HEIGHT))
        .px(px(14.0))
        .flex()
        .items_center()
        .justify_between()
        .on_mouse_down(MouseButton::Left, |ev: &MouseDownEvent, window, _| {
            if ev.click_count >= 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |ev: &MouseDownEvent, window, _| {
            window.show_window_menu(ev.position);
        });

    match style {
        WindowControlsStyle::RightMinimal => bar.child(title_el).child(controls),
        WindowControlsStyle::LeftClassic => bar.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(controls)
                .child(title_el),
        ),
    }
}

/// Invisible 8-way Wayland CSD edge & corner resize hitboxes.
/// Attach via `.children(window_resize_handles("prefix"))` on a `.relative()` root container.
pub fn window_resize_handles(id_prefix: &'static str) -> Vec<AnyElement> {
    let edge_px = px(6.0);
    let corner_px = px(10.0);

    let make_edge = |idx: usize, edge: ResizeEdge, cursor: CursorStyle| {
        div()
            .id((id_prefix, 100 + idx))
            .absolute()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    };

    vec![
        // Edges (between corners so corners take priority)
        make_edge(0, ResizeEdge::Top, CursorStyle::ResizeUpDown)
            .top_0()
            .left(corner_px)
            .right(corner_px)
            .h(edge_px)
            .into_any_element(),
        make_edge(1, ResizeEdge::Bottom, CursorStyle::ResizeUpDown)
            .bottom_0()
            .left(corner_px)
            .right(corner_px)
            .h(edge_px)
            .into_any_element(),
        make_edge(2, ResizeEdge::Left, CursorStyle::ResizeLeftRight)
            .left_0()
            .top(corner_px)
            .bottom(corner_px)
            .w(edge_px)
            .into_any_element(),
        make_edge(3, ResizeEdge::Right, CursorStyle::ResizeLeftRight)
            .right_0()
            .top(corner_px)
            .bottom(corner_px)
            .w(edge_px)
            .into_any_element(),
        // Corners
        make_edge(4, ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight)
            .top_0()
            .left_0()
            .w(corner_px)
            .h(corner_px)
            .into_any_element(),
        make_edge(5, ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft)
            .top_0()
            .right_0()
            .w(corner_px)
            .h(corner_px)
            .into_any_element(),
        make_edge(
            6,
            ResizeEdge::BottomLeft,
            CursorStyle::ResizeUpRightDownLeft,
        )
        .bottom_0()
        .left_0()
        .w(corner_px)
        .h(corner_px)
        .into_any_element(),
        make_edge(
            7,
            ResizeEdge::BottomRight,
            CursorStyle::ResizeUpLeftDownRight,
        )
        .bottom_0()
        .right_0()
        .w(corner_px)
        .h(corner_px)
        .into_any_element(),
    ]
}

fn render_controls<F>(
    id_prefix: &'static str,
    style: WindowControlsStyle,
    tokens: &ThemeTokens,
    on_close: F,
) -> AnyElement
where
    F: Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
{
    match style {
        WindowControlsStyle::RightMinimal => {
            let btn_bg = rgba(tokens.pill_inactive_bg);
            let btn_hover = rgba(tokens.pill_hover_bg);
            let fg = rgba(tokens.text_secondary);
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id((id_prefix, 10_usize))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(btn_bg)
                        .border_1()
                        .border_color(rgba(tokens.hairline))
                        .hover(move |s| s.bg(btn_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(fg)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.minimize_window())
                        .child("−"),
                )
                .child(
                    div()
                        .id((id_prefix, 11_usize))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(btn_bg)
                        .border_1()
                        .border_color(rgba(tokens.hairline))
                        .hover(move |s| s.bg(btn_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .text_color(fg)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, window, _| window.zoom_window())
                        .child("□"),
                )
                .child(
                    div()
                        .id((id_prefix, 12_usize))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded_full()
                        .bg(btn_bg)
                        .border_1()
                        .border_color(rgba(tokens.hairline))
                        .hover(move |s| s.bg(btn_hover))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.0))
                        .text_color(fg)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(on_close)
                        .child("×"),
                )
                .into_any_element()
        }
        WindowControlsStyle::LeftClassic => div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .child(
                div()
                    .id((id_prefix, 20_usize))
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(rgba(0xFF5F56EE))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(on_close),
            )
            .child(
                div()
                    .id((id_prefix, 21_usize))
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(rgba(0xFFBD2EEE))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                div()
                    .id((id_prefix, 22_usize))
                    .w(px(12.0))
                    .h(px(12.0))
                    .rounded_full()
                    .bg(rgba(0x27C93FEE))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .into_any_element(),
    }
}
