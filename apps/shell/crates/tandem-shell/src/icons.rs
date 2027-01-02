//! Native third-party icon & crisp minimalist vector SVG symbol cache for GPUI.
//! Premultiplied downscaling & BGRA straight-alpha conversion adapted from
//! WacOS `wacos-gpui/src/images.rs`.

use gpui::RenderImage;
use image::{DynamicImage, Frame, RgbaImage, imageops::FilterType};
use std::{collections::HashMap, path::Path, sync::Arc};
use tandem_core::{
    catalog::{self, Application},
    tray::TrayItem,
};

const BRAND_MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
  <path d="m5 23 7-14m-1 14 7-14m-1 14 7-14" stroke="currentColor" stroke-width="3.0" stroke-linecap="round" fill="none"/>
</svg>"##;

static ICON_FILES_PNG: &[u8] = include_bytes!("../../../assets/icons/files.png");
static ICON_NOTES_PNG: &[u8] = include_bytes!("../../../assets/icons/notes.png");
static ICON_SETTINGS_PNG: &[u8] = include_bytes!("../../../assets/icons/settings.png");
static ICON_TERMINAL_PNG: &[u8] = include_bytes!("../../../assets/icons/terminal.png");
static ICON_LAUNCHER_PNG: &[u8] = include_bytes!("../../../assets/icons/launcher.png");

fn load_embedded_png(bytes: &[u8], max_dim: u32) -> Option<Arc<RenderImage>> {
    let img = image::load_from_memory(bytes).ok()?;
    Some(rgba_to_render_image(downscale_if_needed(img, max_dim)))
}

/// Minimalist 24x24 vector UI icons rendered at 2x HiDPI for TopBar, Widgets,
/// and Drawer controls — zero awkward text labels on the menu bar.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum UiIcon {
    LayoutFloat,
    LayoutTile,
    Tray,
    ThemePalette,
    Globe,
    WifiOn,
    WifiOff,
    VolumeMute,
    VolumeLow,
    VolumeHigh,
    BatteryFull,
    BatteryMid,
    BatteryLow,
    BatteryCharging,
    ControlCenter,
    MusicNote,
}

impl UiIcon {
    fn svg(self) -> &'static str {
        match self {
            // Overlapping floating rounded windows
            Self::LayoutFloat => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <rect x="3" y="4" width="12" height="10" rx="2.5"/>
  <path d="M9 14v3.5A2.5 2.5 0 0 0 11.5 20h7A2.5 2.5 0 0 0 21 17.5v-5A2.5 2.5 0 0 0 18.5 10H15"/>
</svg>"##,
            // Split-grid automatic tiling panes
            Self::LayoutTile => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <rect x="3" y="4" width="18" height="16" rx="2.8"/>
  <line x1="11.5" y1="4" x2="11.5" y2="20"/>
  <line x1="11.5" y1="12" x2="21" y2="12"/>
</svg>"##,
            // Compact system tray apps box
            Self::Tray => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <rect x="4" y="4" width="6.5" height="6.5" rx="1.8"/>
  <rect x="13.5" y="4" width="6.5" height="6.5" rx="1.8"/>
  <rect x="4" y="13.5" width="6.5" height="6.5" rx="1.8"/>
  <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.8"/>
</svg>"##,
            // Theme palette / optical crystal swatch icon
            Self::ThemePalette => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="8.5"/>
  <path d="M12 3.5a8.5 8.5 0 0 1 0 17V3.5z" fill="currentColor" fill-opacity="0.22"/>
  <circle cx="8.8" cy="10" r="1.15" fill="currentColor" stroke="none"/>
  <circle cx="8.8" cy="14.2" r="1.15" fill="currentColor" stroke="none"/>
</svg>"##,
            // Clean globe icon for input method / language switcher
            Self::Globe => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="8.5"/>
  <ellipse cx="12" cy="12" rx="3.8" ry="8.5"/>
  <line x1="3.8" y1="12" x2="20.2" y2="12"/>
</svg>"##,
            // Wi-Fi connected arcs
            Self::WifiOn => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.95" stroke-linecap="round" stroke-linejoin="round">
  <path d="M2.8 8.8a13.2 13.2 0 0 1 18.4 0"/>
  <path d="M6.2 12.6a8.4 8.4 0 0 1 11.6 0"/>
  <path d="M9.6 16.2a3.8 3.8 0 0 1 4.8 0"/>
  <circle cx="12" cy="19.2" r="1.2" fill="currentColor" stroke="none"/>
</svg>"##,
            // Wi-Fi disabled with clean slash
            Self::WifiOff => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <path d="M3.2 9.1a13.2 13.2 0 0 1 5.2-3.1"/>
  <path d="M13.5 5.4a13.2 13.2 0 0 1 7.3 3.7"/>
  <path d="M6.5 12.8a8.4 8.4 0 0 1 3.7-2.2"/>
  <path d="M15.8 11.1a8.4 8.4 0 0 1 2 1.5"/>
  <circle cx="12" cy="19.2" r="1.2" fill="currentColor" stroke="none"/>
  <line x1="3.5" y1="3.5" x2="20.5" y2="20.5"/>
</svg>"##,
            Self::VolumeMute => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <path d="M11 5.5 6.5 9H3.5v6h3l4.5 3.5V5.5z"/>
  <line x1="15.5" y1="9.5" x2="20.5" y2="14.5"/>
  <line x1="20.5" y1="9.5" x2="15.5" y2="14.5"/>
</svg>"##,
            Self::VolumeLow => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <path d="M11 5.5 6.5 9H3.5v6h3l4.5 3.5V5.5z"/>
  <path d="M15.2 9.2a4.4 4.4 0 0 1 0 5.6"/>
</svg>"##,
            Self::VolumeHigh => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <path d="M11 5.5 6.5 9H3.5v6h3l4.5 3.5V5.5z"/>
  <path d="M15.0 9.2a4.4 4.4 0 0 1 0 5.6"/>
  <path d="M18.0 6.4a8.2 8.2 0 0 1 0 11.2"/>
</svg>"##,
            Self::BatteryFull => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.5" y="7" width="16.5" height="10" rx="2.5"/>
  <rect x="5" y="9.4" width="11.5" height="5.2" rx="1.1" fill="currentColor" stroke="none"/>
  <line x1="21.5" y1="10.2" x2="21.5" y2="13.8" stroke-width="2.1"/>
</svg>"##,
            Self::BatteryMid => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.5" y="7" width="16.5" height="10" rx="2.5"/>
  <rect x="5" y="9.4" width="7.2" height="5.2" rx="1.1" fill="currentColor" stroke="none"/>
  <line x1="21.5" y1="10.2" x2="21.5" y2="13.8" stroke-width="2.1"/>
</svg>"##,
            Self::BatteryLow => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.5" y="7" width="16.5" height="10" rx="2.5"/>
  <rect x="5" y="9.4" width="3.2" height="5.2" rx="0.9" fill="#E05252" stroke="none"/>
  <line x1="21.5" y1="10.2" x2="21.5" y2="13.8" stroke-width="2.1"/>
</svg>"##,
            Self::BatteryCharging => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.5" y="7" width="16.5" height="10" rx="2.5"/>
  <path d="M11.6 8.8 8.8 12.4h2.5l-0.9 2.8 3.2-3.8h-2.5l0.5-2.6z" fill="currentColor" stroke="none"/>
  <line x1="21.5" y1="10.2" x2="21.5" y2="13.8" stroke-width="2.1"/>
</svg>"##,
            // Iconic dual horizontal toggle switches (Control Center)
            Self::ControlCenter => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
  <rect x="3" y="5" width="18" height="5.6" rx="2.8"/>
  <circle cx="15.8" cy="7.8" r="1.6" fill="currentColor" stroke="none"/>
  <rect x="3" y="13.4" width="18" height="5.6" rx="2.8"/>
  <circle cx="8.2" cy="16.2" r="1.6" fill="currentColor" stroke="none"/>
</svg>"##,
            Self::MusicNote => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
  <path d="M9 17.5V6.5l10-2v11"/>
  <circle cx="6.8" cy="17.5" r="2.2"/>
  <circle cx="16.8" cy="15.5" r="2.2"/>
</svg>"##,
        }
    }
}

pub fn rgba_to_render_image(mut rgba: RgbaImage) -> Arc<RenderImage> {
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2); // RGBA -> BGRA (straight alpha)
    }
    Arc::new(RenderImage::new([Frame::new(rgba)]))
}

fn downscale_if_needed(img: DynamicImage, max_dim: u32) -> RgbaImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w <= max_dim && h <= max_dim {
        return rgba;
    }
    let scale = (max_dim as f32 / w as f32).min(max_dim as f32 / h as f32);
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);

    let mut premul = rgba;
    for px in premul.pixels_mut() {
        let a = px.0[3] as u16;
        if a == 0 {
            px.0 = [0, 0, 0, 0];
        } else if a < 255 {
            px.0[0] = ((px.0[0] as u16 * a + 127) / 255) as u8;
            px.0[1] = ((px.0[1] as u16 * a + 127) / 255) as u8;
            px.0[2] = ((px.0[2] as u16 * a + 127) / 255) as u8;
        }
    }
    let mut resized = image::imageops::resize(&premul, nw, nh, FilterType::Triangle);
    for px in resized.pixels_mut() {
        let a = px.0[3];
        if a == 0 {
            px.0 = [0, 0, 0, 0];
        } else if a < 255 {
            let af = a as f32;
            px.0[0] = ((px.0[0] as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
            px.0[1] = ((px.0[1] as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
            px.0[2] = ((px.0[2] as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
        }
    }
    resized
}

pub fn render_svg_to_image(
    svg: &str,
    size_px: u32,
    tint_rgb: Option<[u8; 3]>,
) -> Option<Arc<RenderImage>> {
    let resolved = if let Some([r, g, b]) = tint_rgb {
        svg.replace("currentColor", &format!("#{r:02x}{g:02x}{b:02x}"))
    } else {
        svg.to_string()
    };
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&resolved, &opt).ok()?;
    let size = size_px.max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let tree_size = tree.size();
    if tree_size.width() <= 0.0 || tree_size.height() <= 0.0 {
        return None;
    }
    let scale = (size as f32 / tree_size.width()).min(size as f32 / tree_size.height());
    let tx = (size as f32 - tree_size.width() * scale) * 0.5;
    let ty = (size as f32 - tree_size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut out = RgbaImage::new(size, size);
    for (dst, src) in out.pixels_mut().zip(pixmap.pixels()) {
        let a = src.alpha();
        if a == 0 {
            dst.0 = [0, 0, 0, 0];
            continue;
        }
        // Preserve multi-color SVG strokes (e.g. red low-battery bar) by
        // un-premultiplying directly from the rendered tiny-skia pixmap.
        let af = a as f32;
        let r = ((src.red() as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
        let g = ((src.green() as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
        let b = ((src.blue() as f32 * 255.0) / af).round().clamp(0.0, 255.0) as u8;
        dst.0 = [b, g, r, a];
    }
    Some(Arc::new(RenderImage::new([Frame::new(out)])))
}

fn render_svg_monochrome(
    svg: &str,
    size_px: u32,
    tint_rgb: [u8; 3],
) -> Option<Arc<RenderImage>> {
    let resolved = svg.replace(
        "currentColor",
        &format!("#{:02x}{:02x}{:02x}", tint_rgb[0], tint_rgb[1], tint_rgb[2]),
    );
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&resolved, &opt).ok()?;
    let size = size_px.max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let tree_size = tree.size();
    if tree_size.width() <= 0.0 || tree_size.height() <= 0.0 {
        return None;
    }
    let scale = (size as f32 / tree_size.width()).min(size as f32 / tree_size.height());
    let tx = (size as f32 - tree_size.width() * scale) * 0.5;
    let ty = (size as f32 - tree_size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut out = RgbaImage::new(size, size);
    for (dst, src) in out.pixels_mut().zip(pixmap.pixels()) {
        let a = src.alpha();
        if a == 0 {
            dst.0 = [0, 0, 0, 0];
        } else {
            dst.0 = [tint_rgb[2], tint_rgb[1], tint_rgb[0], a];
        }
    }
    Some(Arc::new(RenderImage::new([Frame::new(out)])))
}

fn load_icon_file(path: &Path, max_dim: u32) -> Option<Arc<RenderImage>> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        let svg = std::fs::read_to_string(path).ok()?;
        return render_svg_to_image(&svg, max_dim, None);
    }
    let img = image::open(path).ok()?;
    Some(rgba_to_render_image(downscale_if_needed(img, max_dim)))
}

pub struct IconCache {
    icon_theme: String,
    app_icons: HashMap<String, Option<Arc<RenderImage>>>,
    tray_icons: HashMap<(String, u32), Option<Arc<RenderImage>>>,
    ui_icons: HashMap<(UiIcon, u32), Option<Arc<RenderImage>>>,
    brand_light: Option<Arc<RenderImage>>,
    brand_dark: Option<Arc<RenderImage>>,
    launcher_squircle: Option<Arc<RenderImage>>,
    studio_terminal: Option<Arc<RenderImage>>,
}

impl IconCache {
    pub fn new() -> Self {
        let icon_theme = std::env::var("TANDEM_ICON_THEME").unwrap_or_else(|_| "Papirus".into());
        Self {
            icon_theme,
            app_icons: HashMap::new(),
            tray_icons: HashMap::new(),
            ui_icons: HashMap::new(),
            brand_light: render_svg_to_image(BRAND_MARK_SVG, 48, Some([20, 24, 33])),
            brand_dark: render_svg_to_image(BRAND_MARK_SVG, 48, Some([245, 248, 255])),
            launcher_squircle: load_embedded_png(ICON_LAUNCHER_PNG, 128),
            studio_terminal: load_embedded_png(ICON_TERMINAL_PNG, 128),
        }
    }

    pub fn brand_mark(&self, dark: bool) -> Option<Arc<RenderImage>> {
        if dark {
            self.brand_dark.clone()
        } else {
            self.brand_light.clone()
        }
    }

    /// Studio 3D Liquid Glass `///` prism squircle icon for the bottom Deck Launcher.
    pub fn launcher_icon(&self) -> Option<Arc<RenderImage>> {
        self.launcher_squircle.clone()
    }

    /// Fetch (and lazily cache) a crisp 2x-rendered vector UI icon tinted to
    /// the given `0xRRGGBBAA` color.
    pub fn ui_icon(&mut self, icon: UiIcon, rgba: u32) -> Option<Arc<RenderImage>> {
        let rgb_key = rgba & 0xFFFFFF00;
        if let Some(cached) = self.ui_icons.get(&(icon, rgb_key)) {
            return cached.clone();
        }
        let rgb = [
            ((rgba >> 24) & 0xFF) as u8,
            ((rgba >> 16) & 0xFF) as u8,
            ((rgba >> 8) & 0xFF) as u8,
        ];
        let rendered = render_svg_to_image(icon.svg(), 36, Some(rgb));
        self.ui_icons.insert((icon, rgb_key), rendered.clone());
        rendered
    }

    /// Resolve an SNI StatusNotifierItem icon directly for the TopBar status area
    /// (supports direct file paths like `/run/user/.../tray-icon-rustdesk-0.png`,
    /// symbolic SVGs tinted to match theme ink, and freedesktop icon names).
    pub fn tray_icon(&mut self, item: &TrayItem, ink_rgba: u32) -> Option<Arc<RenderImage>> {
        let rgb_key = ink_rgba & 0xFFFFFF00;
        let cache_key = (
            format!("{}|{}|{}", item.icon_name, item.id, item.title),
            rgb_key,
        );
        if let Some(cached) = self.tray_icons.get(&cache_key) {
            return cached.clone();
        }
        let rgb = [
            ((ink_rgba >> 24) & 0xFF) as u8,
            ((ink_rgba >> 16) & 0xFF) as u8,
            ((ink_rgba >> 8) & 0xFF) as u8,
        ];

        let loaded = item.icon_path().and_then(|path| {
            let is_symbolic = item.icon_name.trim().ends_with("-symbolic")
                || path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains("-symbolic"));
            if is_symbolic
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
            {
                let svg = std::fs::read_to_string(&path).ok()?;
                render_svg_monochrome(&svg, 36, rgb)
            } else {
                load_icon_file(&path, 36)
            }
        });

        let final_img = loaded.or_else(|| self.ui_icon(UiIcon::Tray, ink_rgba));
        self.tray_icons.insert(cache_key, final_img.clone());
        final_img
    }

    pub fn app_icon(&mut self, app: &Application) -> Option<Arc<RenderImage>> {
        if let Some(cached) = self.app_icons.get(&app.id) {
            return cached.clone();
        }
        let lower_id = app.id.trim_end_matches(".desktop").to_ascii_lowercase();
        let is_terminal = matches!(
            lower_id.as_str(),
            "foot" | "footclient" | "foot-server" | "alacritty" | "kitty" | "wezterm"
        );
        let loaded = match app.id.as_str() {
            catalog::FILES_ID => load_embedded_png(ICON_FILES_PNG, 128),
            catalog::NOTES_ID => load_embedded_png(ICON_NOTES_PNG, 128),
            catalog::SETTINGS_ID => load_embedded_png(ICON_SETTINGS_PNG, 128),
            id if builtin_app_icon_svg(id).is_some() => {
                render_svg_to_image(builtin_app_icon_svg(id).unwrap(), 128, None)
            }
            _ if is_terminal => self.studio_terminal.clone(),
            _ => app
                .icon_path(&self.icon_theme)
                .and_then(|path| load_icon_file(&path, 128)),
        };
        self.app_icons.insert(app.id.clone(), loaded.clone());
        loaded
    }
}

/// Handcrafted TandemOS Liquid-Glass squircle SVG icons for all 14 first-party apps.
fn builtin_app_icon_svg(app_id: &str) -> Option<&'static str> {
    match app_id {
        catalog::SOFTWARE_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#3B82F6"/><stop offset="100%" stop-color="#1D4ED8"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <path d="M22 25h20l2.5 22h-25z" fill="#FFFFFF" fill-opacity="0.92"/>
  <path d="M26 25v-3a6 6 0 0 1 12 0v3" fill="none" stroke="#FFFFFF" stroke-width="3" stroke-linecap="round"/>
  <circle cx="32" cy="36" r="4" fill="#2563EB"/>
</svg>"##),
        catalog::MONITOR_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#10B981"/><stop offset="100%" stop-color="#047857"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <path d="M13 36h9l5-14 7 24 5-13h12" fill="none" stroke="#FFFFFF" stroke-width="3.6" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##),
        catalog::CAPTURE_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#F43F5E"/><stop offset="100%" stop-color="#BE123C"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <path d="M17 24v-5a2 2 0 0 1 2-2h5M40 17h5a2 2 0 0 1 2 2v5M47 40v5a2 2 0 0 1-2 2h-5M24 47h-5a2 2 0 0 1-2-2v-5" fill="none" stroke="#FFFFFF" stroke-width="3.2" stroke-linecap="round"/>
  <circle cx="32" cy="32" r="8" fill="#FFFFFF" fill-opacity="0.92"/>
</svg>"##),
        catalog::DISKS_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#64748B"/><stop offset="100%" stop-color="#334155"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <rect x="16" y="16" width="32" height="32" rx="6" fill="#FFFFFF" fill-opacity="0.92"/>
  <circle cx="32" cy="30" r="8" fill="none" stroke="#334155" stroke-width="3"/>
  <circle cx="32" cy="30" r="2.5" fill="#334155"/>
  <rect x="22" y="42" width="20" height="3" rx="1.5" fill="#0EA5E9"/>
</svg>"##),
        catalog::ARCHIVE_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#F59E0B"/><stop offset="100%" stop-color="#B45309"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <rect x="16" y="16" width="32" height="10" rx="3" fill="#FFFFFF" fill-opacity="0.95"/>
  <rect x="18" y="28" width="28" height="20" rx="4" fill="#FFFFFF" fill-opacity="0.88"/>
  <rect x="29" y="28" width="6" height="11" rx="2" fill="#B45309"/>
</svg>"##),
        catalog::KEYRING_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#0EA5E9"/><stop offset="100%" stop-color="#0369A1"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <circle cx="25" cy="32" r="9" fill="none" stroke="#FFFFFF" stroke-width="3.6"/>
  <path d="M34 32h15m-5 0v6m-5-6v4" fill="none" stroke="#FFFFFF" stroke-width="3.6" stroke-linecap="round"/>
</svg>"##),
        catalog::PREVIEW_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#6366F1"/><stop offset="100%" stop-color="#4338CA"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <rect x="18" y="14" width="28" height="36" rx="5" fill="#FFFFFF" fill-opacity="0.93"/>
  <circle cx="31" cy="29" r="6" fill="none" stroke="#4338CA" stroke-width="2.8"/>
  <path d="M36 34l5 5" stroke="#4338CA" stroke-width="2.8" stroke-linecap="round"/>
</svg>"##),
        catalog::VIDEOS_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#A855F7"/><stop offset="100%" stop-color="#6D28D9"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <polygon points="26,20 46,32 26,44" fill="#FFFFFF" fill-opacity="0.95"/>
</svg>"##),
        catalog::EDITOR_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#14B8A6"/><stop offset="100%" stop-color="#0F766E"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <path d="M19 22h26M19 31h20M19 40h14" stroke="#FFFFFF" stroke-width="3.4" stroke-linecap="round"/>
  <circle cx="43" cy="40" r="4" fill="#FFFFFF"/>
</svg>"##),
        catalog::TASKS_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#EC4899"/><stop offset="100%" stop-color="#BE185D"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <path d="M18 24l4 4 8-8M34 24h12M18 39l4 4 8-8M34 39h12" fill="none" stroke="#FFFFFF" stroke-width="3.3" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##),
        catalog::CLOCK_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#1E293B"/><stop offset="100%" stop-color="#0F172A"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.3" stroke-width="1.5"/>
  <circle cx="32" cy="32" r="17" fill="#FFFFFF" fill-opacity="0.95"/>
  <path d="M32 21v11l8 5" fill="none" stroke="#0F172A" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="32" cy="32" r="2.2" fill="#EF4444"/>
</svg>"##),
        catalog::ASSISTANT_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#2563EB"/><stop offset="50%" stop-color="#7C3AED"/><stop offset="100%" stop-color="#06B6D4"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.4" stroke-width="1.5"/>
  <path d="M18 44l9-24m3 24l9-24m3 24l6-16" fill="none" stroke="#FFFFFF" stroke-width="3.6" stroke-linecap="round"/>
</svg>"##),
        catalog::AUDIT_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#059669"/><stop offset="100%" stop-color="#0F766E"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <path d="M32 14l15 6v12c0 9.5-6.4 16.4-15 19-8.6-2.6-15-9.5-15-19V20z" fill="#FFFFFF" fill-opacity="0.92"/>
  <path d="M25 32l5 5 10-10" fill="none" stroke="#059669" stroke-width="3.4" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"##),
        catalog::MODELS_ID => Some(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#4F46E5"/><stop offset="100%" stop-color="#0EA5E9"/></linearGradient></defs>
  <rect x="4" y="4" width="56" height="56" rx="15" fill="url(#g)"/>
  <rect x="5.5" y="5.5" width="53" height="53" rx="13.8" fill="none" stroke="#FFFFFF" stroke-opacity="0.35" stroke-width="1.5"/>
  <rect x="20" y="20" width="24" height="24" rx="5" fill="#FFFFFF" fill-opacity="0.93"/>
  <rect x="26" y="26" width="12" height="12" rx="2.5" fill="#4F46E5"/>
  <path d="M26 14v5M38 14v5M26 45v5M38 45v5M14 26h5M14 38h5M45 26h5M45 38h5" stroke="#FFFFFF" stroke-width="3" stroke-linecap="round"/>
</svg>"##),
        _ => None,
    }
}
