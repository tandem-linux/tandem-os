//! Bridge between `tandem-core` V4 `GlassOpticalSpec` + user `ShellSettings`
//! and `gpui::TandemGlassPiece` (`tandem_glass_v1` compositor protocol).

use gpui::{
    BoxShadow, Hsla, TANDEM_GLASS_CORNER_CIRCULAR, TANDEM_GLASS_CORNER_SQUIRCLE,
    TANDEM_GLASS_FLAG_CHROMATIC, TANDEM_GLASS_FLAG_CLEAR_BORDER, TANDEM_GLASS_FLAG_DARK,
    TANDEM_GLASS_MODE_FROST, TANDEM_GLASS_MODE_LIQUID, TANDEM_GLASS_MODE_MENU, TandemGlassPiece,
    Window, point, px, rgba,
};
use tandem_core::{settings::ShellSettings, theme::GlassOpticalSpec};

/// Convert GPUI `0xRRGGBBAA` packed RGBA into `tandem_glass_v1` `0xAARRGGBB`.
pub fn rgba_to_argb(rgba: u32) -> u32 {
    let r = (rgba >> 24) & 0xFF;
    let g = (rgba >> 16) & 0xFF;
    let b = (rgba >> 8) & 0xFF;
    let a = rgba & 0xFF;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Build a full-surface physical liquid glass piece honoring user settings.
#[allow(clippy::too_many_arguments)]
pub fn liquid_piece(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    dark: bool,
    spec: &GlassOpticalSpec,
    settings: &ShellSettings,
    squircle: bool,
) -> TandemGlassPiece {
    let mut flags = 0_u32;
    if dark {
        flags |= TANDEM_GLASS_FLAG_DARK;
    }
    if spec.chromatic && settings.glass_chromatic {
        flags |= TANDEM_GLASS_FLAG_CHROMATIC;
    }
    let scale_ref = if settings.glass_refraction <= 0.01 {
        0.0
    } else {
        (spec.refraction * (settings.glass_refraction / 0.72)).clamp(0.0, 1.0)
    };
    let sigma = (spec.blur_sigma * (settings.glass_blur_sigma / 8.0)).clamp(0.0, 32.0);
    TandemGlassPiece {
        x,
        y,
        width,
        height,
        radius,
        corner_style: if squircle {
            TANDEM_GLASS_CORNER_SQUIRCLE
        } else {
            TANDEM_GLASS_CORNER_CIRCULAR
        },
        mode: TANDEM_GLASS_MODE_LIQUID,
        flags,
        blur_sigma: sigma,
        refraction: scale_ref,
        saturation: spec.saturation,
        tint_argb: rgba_to_argb(spec.tint_rgba),
        border_strength: spec.border_strength,
        specular: spec.specular,
        pointer_x: -1.0,
        pointer_y: -1.0,
        opacity: 1.0,
    }
}

/// Build a native sidebar / header frost piece (mode = `NATIVE_FROST`).
pub fn frost_piece(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    dark: bool,
    spec: &GlassOpticalSpec,
) -> TandemGlassPiece {
    let mut flags = TANDEM_GLASS_FLAG_CLEAR_BORDER;
    if dark {
        flags |= TANDEM_GLASS_FLAG_DARK;
    }
    TandemGlassPiece {
        x,
        y,
        width,
        height,
        radius,
        corner_style: TANDEM_GLASS_CORNER_CIRCULAR,
        mode: TANDEM_GLASS_MODE_FROST,
        flags,
        blur_sigma: spec.blur_sigma,
        refraction: 0.0,
        saturation: spec.saturation,
        tint_argb: rgba_to_argb(spec.tint_rgba),
        border_strength: spec.border_strength,
        specular: spec.specular,
        pointer_x: -1.0,
        pointer_y: -1.0,
        opacity: 1.0,
    }
}

/// Build a clean menu / toast notification glass card (mode = `MENU_CARD`).
pub fn menu_piece(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    dark: bool,
    spec: &GlassOpticalSpec,
) -> TandemGlassPiece {
    let flags = if dark { TANDEM_GLASS_FLAG_DARK } else { 0 };
    TandemGlassPiece {
        x,
        y,
        width,
        height,
        radius,
        corner_style: TANDEM_GLASS_CORNER_CIRCULAR,
        mode: TANDEM_GLASS_MODE_MENU,
        flags,
        blur_sigma: spec.blur_sigma,
        refraction: 0.0,
        saturation: spec.saturation,
        tint_argb: rgba_to_argb(spec.tint_rgba),
        border_strength: spec.border_strength,
        specular: spec.specular,
        pointer_x: -1.0,
        pointer_y: -1.0,
        opacity: 1.0,
    }
}

/// Submit a single full-window liquid glass piece when running as a Wayland surface.
#[allow(clippy::too_many_arguments)]
pub fn submit_window_liquid_glass(
    window: &Window,
    inset_x: f32,
    inset_y: f32,
    radius: f32,
    dark: bool,
    spec: &GlassOpticalSpec,
    settings: &ShellSettings,
    squircle: bool,
) {
    let vp = window.viewport_size();
    let w = (f32::from(vp.width) - inset_x * 2.0).max(0.0);
    let h = (f32::from(vp.height) - inset_y * 2.0).max(0.0);
    if w < 2.0 || h < 2.0 {
        return;
    }
    let piece = liquid_piece(inset_x, inset_y, w, h, radius, dark, spec, settings, squircle);
    window.set_glass_pieces(&[piece]);
}

/// Submit seamless compositor `NATIVE_FROST` glass behind both the independent
/// full-width top titlebar (`0..vw, 0..header_height`) and the left sidebar
/// (`0..sidebar_width, header_height..vh`), matching outer `window_radius` on
/// all frosted outer corners while the right content canvas covers the inner seam.
pub fn submit_split_window_frost(
    window: &Window,
    header_height: f32,
    sidebar_width: f32,
    tokens: &tandem_core::theme::ThemeTokens,
) {
    let vp = window.viewport_size();
    let vw = f32::from(vp.width).max(320.0);
    let vh = f32::from(vp.height).max(240.0);
    let r = tokens.window_radius;
    let header = frost_piece(
        0.0,
        0.0,
        vw,
        (header_height + r).min(vh),
        r,
        tokens.dark,
        &tokens.sidebar_frost,
    );
    let sidebar = frost_piece(
        0.0,
        0.0,
        (sidebar_width + r).min(vw),
        vh,
        r,
        tokens.dark,
        &tokens.sidebar_frost,
    );
    window.set_glass_pieces(&[header, sidebar]);
}

/// Dim a packed `0xRRGGBBAA` tint when the compositor is already providing the
/// primary physical glass pass (`tandem_glass_v1`), preventing double-whitewash
/// so Snell refraction, chromatic dispersion, and wallpaper caustics remain crisp.
pub fn compositor_overlay_tint(tint_rgba: u32, layer_shell_mode: bool) -> u32 {
    if !layer_shell_mode {
        return tint_rgba;
    }
    let alpha = tint_rgba & 0xFF;
    let reduced = ((alpha as f32) * 0.08).round().clamp(0.0, 18.0) as u32;
    (tint_rgba & 0xFFFFFF00) | reduced
}

/// Delicate outer glass edge border that keeps light porcelain capsules crisply
/// separated from bright wallpapers without heavy dark outlines.
pub fn glass_outer_border(dark: bool) -> u32 {
    if dark {
        0xFFFFFF2E
    } else {
        0x0F172A20
    }
}

/// Multi-layer elevation shadow for the floating bottom Tandem Deck capsule.
pub fn floating_deck_shadows(dark: bool) -> Vec<BoxShadow> {
    let (ambient, contact) = if dark {
        (rgba(0x00000078), rgba(0x00000050))
    } else {
        (rgba(0x0F172A28), rgba(0x0F172A18))
    };
    vec![
        BoxShadow {
            color: Hsla::from(ambient),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(22.0),
            spread_radius: px(-2.0),
            inset: false,
        },
        BoxShadow {
            color: Hsla::from(contact),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

/// Multi-layer elevation shadow for floating LayerShell overlays (Menus,
/// Control Center, Launcher, Toasts, Tooltips).
pub fn floating_overlay_shadows(dark: bool) -> Vec<BoxShadow> {
    let (ambient, contact) = if dark {
        (rgba(0x00000084), rgba(0x00000054))
    } else {
        (rgba(0x0F172A24), rgba(0x0F172A14))
    };
    vec![
        BoxShadow {
            color: Hsla::from(ambient),
            offset: point(px(0.0), px(10.0)),
            blur_radius: px(26.0),
            spread_radius: px(-4.0),
            inset: false,
        },
        BoxShadow {
            color: Hsla::from(contact),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(7.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

/// Subtle grounding contact shadow beneath Dock & Launcher app icons.
pub fn icon_contact_shadows(dark: bool) -> Vec<BoxShadow> {
    let col = if dark {
        rgba(0x00000060)
    } else {
        rgba(0x0F172A22)
    };
    vec![BoxShadow {
        color: Hsla::from(col),
        offset: point(px(0.0), px(3.0)),
        blur_radius: px(7.0),
        spread_radius: px(-1.0),
        inset: false,
    }]
}
