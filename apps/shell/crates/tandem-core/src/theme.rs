//! TandemOS V4 Design Tokens & Curated Multi-Theme System.
//!
//! White / porcelain liquid glass first (`DaylightPorcelain` default), plus
//! curated architectural light themes (`FrostSilver`, `WarmAlabaster`,
//! `BlossomMist`, `CeladonJade`) and high-specular smoked-crystal dark
//! (`ObsidianPrism`).

use serde::{Deserialize, Serialize};

/// Window control placement & visual style (user-configurable in Appearance).
/// Defaults to `RightMinimal` (clean monochrome right-side controls); users may
/// optionally opt into `LeftClassic` for top-left muscle memory.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowControlsStyle {
    /// TandemOS default: top-right minimal monochrome controls (`−`, `□`, `×`).
    #[default]
    RightMinimal,
    /// Optional user preference: top-left classic circular controls.
    LeftClassic,
}

impl WindowControlsStyle {
    pub fn label(self) -> &'static str {
        match self {
            Self::RightMinimal => "右侧极简（默认）",
            Self::LeftClassic => "左侧经典圆点",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::RightMinimal => Self::LeftClassic,
            Self::LeftClassic => Self::RightMinimal,
        }
    }
}

/// Curated TandemOS Liquid Glass visual themes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopTheme {
    /// Default: luminous pure-white porcelain liquid glass + sunlit glacial blue.
    #[default]
    DaylightPorcelain,
    /// Architectural cool satin-white + platinum silver minimalism.
    FrostSilver,
    /// Warm ivory alabaster glass + morning champagne sunlight.
    WarmAlabaster,
    /// Pearlescent milk-white + soft sakura-peach mist.
    BlossomMist,
    /// White-jade porcelain + pale Song-celadon mint.
    CeladonJade,
    /// High-specular smoked sapphire-obsidian crystal with luminous caustic rims.
    ObsidianPrism,
}

impl DesktopTheme {
    pub const ALL: &'static [DesktopTheme] = &[
        Self::DaylightPorcelain,
        Self::FrostSilver,
        Self::WarmAlabaster,
        Self::BlossomMist,
        Self::CeladonJade,
        Self::ObsidianPrism,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::DaylightPorcelain => "daylight_porcelain",
            Self::FrostSilver => "frost_silver",
            Self::WarmAlabaster => "warm_alabaster",
            Self::BlossomMist => "blossom_mist",
            Self::CeladonJade => "celadon_jade",
            Self::ObsidianPrism => "obsidian_prism",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::DaylightPorcelain => "晴空瓷白",
            Self::FrostSilver => "雾岚银白",
            Self::WarmAlabaster => "暖雾羊脂",
            Self::BlossomMist => "樱雾霞光",
            Self::CeladonJade => "青瓷玉露",
            Self::ObsidianPrism => "深海棱镜",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::DaylightPorcelain => "通透瓷白 · 日光冰蓝",
            Self::FrostSilver => "极简冷白 · 珠光银灰",
            Self::WarmAlabaster => "温润象牙 · 晨曦暖釉",
            Self::BlossomMist => "奶白珠光 · 柔和霞粉",
            Self::CeladonJade => "白玉青瓷 · 清透薄荷",
            Self::ObsidianPrism => "烟熏晶曜 · 锐利高光",
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::ObsidianPrism)
    }

    /// Three preview swatch colors (`0xRRGGBBFF`) for the theme gallery cards:
    /// `[background_base, accent_glow, glass_highlight]`.
    pub fn swatches(self) -> [u32; 3] {
        match self {
            Self::DaylightPorcelain => [0xEEF6FFFF, 0x6BB7FCFF, 0xFFFFFFFF],
            Self::FrostSilver => [0xF1F4F8FF, 0x94A3B8FF, 0xFFFFFFFE],
            Self::WarmAlabaster => [0xFBF6EDFF, 0xE6AD73FF, 0xFFFDF8FF],
            Self::BlossomMist => [0xFDF3F7FF, 0xEB9BC3FF, 0xFFFBFDFF],
            Self::CeladonJade => [0xEFFAF5FF, 0x68C7AAFF, 0xF8FFFCFF],
            Self::ObsidianPrism => [0x0D152BFF, 0x5B8CFFFF, 0x9ED8FFFF],
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|t| *t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn tokens(self) -> ThemeTokens {
        match self {
            Self::DaylightPorcelain => ThemeTokens::daylight_porcelain(),
            Self::FrostSilver => ThemeTokens::frost_silver(),
            Self::WarmAlabaster => ThemeTokens::warm_alabaster(),
            Self::BlossomMist => ThemeTokens::blossom_mist(),
            Self::CeladonJade => ThemeTokens::celadon_jade(),
            Self::ObsidianPrism => ThemeTokens::obsidian_prism(),
        }
    }
}

/// Optical parameters mirrored to `tandem_glass_v1` and WacOS `glass.frag`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassOpticalSpec {
    pub blur_sigma: f32,
    pub refraction: f32,
    pub saturation: f32,
    pub chromatic: bool,
    pub border_strength: f32,
    pub specular: f32,
    /// Straight-alpha RGBA tint packed as `0xRRGGBBAA` for GPUI `rgba()`.
    pub tint_rgba: u32,
    /// Hairline 0.5px–1px specular catch-light rim packed as `0xRRGGBBAA`.
    pub rim_rgba: u32,
}

/// V4 theme color and geometry tokens.
#[derive(Clone, Copy, Debug)]
pub struct ThemeTokens {
    pub theme: DesktopTheme,
    pub dark: bool,
    // Geometry (Apple HIG concentricity: R_in = R_out - pad)
    pub window_radius: f32,
    pub sidebar_radius: f32,
    pub card_radius: f32,
    pub deck_radius: f32,
    pub deck_height: f32,
    pub topbar_height: f32,

    // Tonal surfaces & text
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent_fill: u32,
    pub accent_text: u32,
    pub pill_inactive_bg: u32,
    pub pill_hover_bg: u32,
    pub hairline: u32,
    pub running_dot: u32,
    pub status_ok: u32,
    pub window_canvas_bg: u32,
    pub widget_bg: u32,
    pub tooltip_bg: u32,

    // Optical glass presets
    pub topbar_glass: GlassOpticalSpec,
    pub deck_glass: GlassOpticalSpec,
    pub drawer_glass: GlassOpticalSpec,
    pub card_glass: GlassOpticalSpec,
    pub sidebar_frost: GlassOpticalSpec,
}

impl ThemeTokens {
    pub fn for_theme(theme: DesktopTheme) -> Self {
        theme.tokens()
    }

    pub fn for_appearance(dark: bool) -> Self {
        if dark {
            Self::obsidian_prism()
        } else {
            Self::daylight_porcelain()
        }
    }

    pub fn daylight() -> Self {
        Self::daylight_porcelain()
    }

    pub fn obsidian() -> Self {
        Self::obsidian_prism()
    }

    /// Theme 1 (Default): Daylight Porcelain — luminous pure-white frosted liquid glass.
    pub fn daylight_porcelain() -> Self {
        Self {
            theme: DesktopTheme::DaylightPorcelain,
            dark: false,
            window_radius: 16.0,
            sidebar_radius: 12.0,
            card_radius: 16.0,
            deck_radius: 22.0,
            deck_height: 54.0,
            topbar_height: 34.0,

            text_primary: 0x0F172AFF,
            text_secondary: 0x334155FF,
            text_muted: 0x64748BFF,
            accent_fill: 0x4285F42E,
            accent_text: 0x1D4ED8FF,
            pill_inactive_bg: 0xFFFFFF78,
            pill_hover_bg: 0x0F172A12,
            hairline: 0x0F172A18,
            running_dot: 0x2563EBF5,
            status_ok: 0x10B981FF,
            window_canvas_bg: 0xFDFEFFFA,
            widget_bg: 0xFFFFFF8C,
            tooltip_bg: 0xFFFFFFB8,

            topbar_glass: GlassOpticalSpec {
                blur_sigma: 14.0,
                refraction: 0.48,
                saturation: 1.92,
                chromatic: true,
                border_strength: 0.86,
                specular: 0.96,
                tint_rgba: 0xECF3FC82,
                rim_rgba: 0xFFFFFFEA,
            },
            deck_glass: GlassOpticalSpec {
                blur_sigma: 10.0,
                refraction: 0.82,
                saturation: 1.95,
                chromatic: true,
                border_strength: 0.82,
                specular: 0.96,
                tint_rgba: 0xFFFFFF5A,
                rim_rgba: 0xFFFFFFEB,
            },
            drawer_glass: GlassOpticalSpec {
                blur_sigma: 14.0,
                refraction: 0.52,
                saturation: 1.88,
                chromatic: true,
                border_strength: 0.72,
                specular: 0.90,
                tint_rgba: 0xFFFFFFA0,
                rim_rgba: 0xFFFFFFE6,
            },
            card_glass: GlassOpticalSpec {
                blur_sigma: 8.0,
                refraction: 0.30,
                saturation: 1.65,
                chromatic: false,
                border_strength: 0.58,
                specular: 0.76,
                tint_rgba: 0xFFFFFF6E,
                rim_rgba: 0xFFFFFFCC,
            },
            sidebar_frost: GlassOpticalSpec {
                blur_sigma: 16.0,
                refraction: 0.0,
                saturation: 1.78,
                chromatic: false,
                border_strength: 0.64,
                specular: 0.72,
                tint_rgba: 0xF8FAFC92,
                rim_rgba: 0xFFFFFFD8,
            },
        }
    }

    /// Theme 2: Frost Silver — architectural cool satin-white + platinum silver.
    pub fn frost_silver() -> Self {
        let mut t = Self::daylight_porcelain();
        t.theme = DesktopTheme::FrostSilver;
        t.text_primary = 0x16181DFF;
        t.text_secondary = 0x454B57FF;
        t.text_muted = 0x6D7482FF;
        t.accent_fill = 0xCBD5E1E4;
        t.accent_text = 0x111827FF;
        t.running_dot = 0x334155F0;
        t.window_canvas_bg = 0xFAFAFCFA;
        t.widget_bg = 0xFFFFFFAE;
        t.topbar_glass.tint_rgba = 0xEBF0F784;
        t.deck_glass.tint_rgba = 0xF9FAFC5E;
        t.drawer_glass.tint_rgba = 0xFAFBFEA4;
        t.sidebar_frost.tint_rgba = 0xF3F5F898;
        t
    }

    /// Theme 3: Warm Alabaster — warm ivory porcelain + morning champagne glow.
    pub fn warm_alabaster() -> Self {
        let mut t = Self::daylight_porcelain();
        t.theme = DesktopTheme::WarmAlabaster;
        t.text_primary = 0x221C16FF;
        t.text_secondary = 0x52463BFF;
        t.text_muted = 0x7A6D60FF;
        t.accent_fill = 0xF2C692E2;
        t.accent_text = 0x3A210BFF;
        t.hairline = 0x241B1218;
        t.running_dot = 0xB86524F0;
        t.window_canvas_bg = 0xFFFDF8FA;
        t.widget_bg = 0xFFFDF7AA;
        t.tooltip_bg = 0xFFFDF8F0;
        t.topbar_glass.tint_rgba = 0xFBF3E582;
        t.topbar_glass.rim_rgba = 0xFFFDF8E0;
        t.deck_glass.tint_rgba = 0xFFFDF75C;
        t.deck_glass.rim_rgba = 0xFFFDF8EB;
        t.drawer_glass.tint_rgba = 0xFEFBF4A2;
        t.sidebar_frost.tint_rgba = 0xFAF5EB96;
        t
    }

    /// Theme 4: Blossom Mist — pearlescent milk-white + delicate sakura blush.
    pub fn blossom_mist() -> Self {
        let mut t = Self::daylight_porcelain();
        t.theme = DesktopTheme::BlossomMist;
        t.text_primary = 0x22161EFF;
        t.text_secondary = 0x543E4EFF;
        t.text_muted = 0x7C6676FF;
        t.accent_fill = 0xF4BBD7E2;
        t.accent_text = 0x42122EFF;
        t.hairline = 0x28142218;
        t.running_dot = 0xC44988F0;
        t.window_canvas_bg = 0xFFFCFEFA;
        t.widget_bg = 0xFFF9FCAA;
        t.tooltip_bg = 0xFFFBFDF0;
        t.topbar_glass.tint_rgba = 0xFBEFF582;
        t.deck_glass.tint_rgba = 0xFFF9FC5A;
        t.drawer_glass.tint_rgba = 0xFEF8FBA0;
        t.sidebar_frost.tint_rgba = 0xFBF1F694;
        t
    }

    /// Theme 5: Celadon Jade — Song white-jade porcelain + misty mint celadon.
    pub fn celadon_jade() -> Self {
        let mut t = Self::daylight_porcelain();
        t.theme = DesktopTheme::CeladonJade;
        t.text_primary = 0x13201CFF;
        t.text_secondary = 0x39524AFF;
        t.text_muted = 0x5E7870FF;
        t.accent_fill = 0x8CE0C6E2;
        t.accent_text = 0x0B3228FF;
        t.hairline = 0x12261F18;
        t.running_dot = 0x158668F0;
        t.window_canvas_bg = 0xFAFFFDFA;
        t.widget_bg = 0xF5FFFBAA;
        t.tooltip_bg = 0xF8FFFCF0;
        t.topbar_glass.tint_rgba = 0xE8F7F082;
        t.deck_glass.tint_rgba = 0xF5FFFB5A;
        t.drawer_glass.tint_rgba = 0xF4FCF8A0;
        t.sidebar_frost.tint_rgba = 0xECF7F394;
        t
    }

    /// Theme 6: Obsidian Prism — high-specular smoked crystal dark theme with
    /// crisp bright specular rims and elevated vibrancy so dark glass feels
    /// sculpted and luminous rather than flat black.
    pub fn obsidian_prism() -> Self {
        Self {
            theme: DesktopTheme::ObsidianPrism,
            dark: true,
            window_radius: 16.0,
            sidebar_radius: 12.0,
            card_radius: 16.0,
            deck_radius: 22.0,
            deck_height: 54.0,
            topbar_height: 34.0,

            text_primary: 0xF5F8FFFF,
            text_secondary: 0xC2CCE0FF,
            text_muted: 0x8C98B2FF,
            accent_fill: 0x8CB4FFE0,
            accent_text: 0x0B152CFF,
            pill_inactive_bg: 0xFFFFFF1C,
            pill_hover_bg: 0xFFFFFF30,
            hairline: 0xFFFFFF24,
            running_dot: 0x8CC4FFF8,
            status_ok: 0x4FE0A4FF,
            window_canvas_bg: 0x111726EE,
            widget_bg: 0x141D3298,
            tooltip_bg: 0x141D32EC,

            topbar_glass: GlassOpticalSpec {
                blur_sigma: 14.0,
                refraction: 0.46,
                saturation: 1.98,
                chromatic: true,
                border_strength: 0.88,
                specular: 0.96,
                tint_rgba: 0x16223C7E,
                rim_rgba: 0xFFFFFF68,
            },
            deck_glass: GlassOpticalSpec {
                blur_sigma: 10.0,
                refraction: 0.84,
                saturation: 2.02,
                chromatic: true,
                border_strength: 0.90,
                specular: 0.98,
                tint_rgba: 0x131D3466,
                rim_rgba: 0xFFFFFF74,
            },
            drawer_glass: GlassOpticalSpec {
                blur_sigma: 14.0,
                refraction: 0.62,
                saturation: 1.94,
                chromatic: true,
                border_strength: 0.86,
                specular: 0.94,
                tint_rgba: 0x111A2E8C,
                rim_rgba: 0xFFFFFF5E,
            },
            card_glass: GlassOpticalSpec {
                blur_sigma: 7.0,
                refraction: 0.34,
                saturation: 1.70,
                chromatic: false,
                border_strength: 0.68,
                specular: 0.80,
                tint_rgba: 0xFFFFFF18,
                rim_rgba: 0xFFFFFF3E,
            },
            sidebar_frost: GlassOpticalSpec {
                blur_sigma: 16.0,
                refraction: 0.0,
                saturation: 1.80,
                chromatic: false,
                border_strength: 0.74,
                specular: 0.76,
                tint_rgba: 0x131C30B6,
                rim_rgba: 0xFFFFFF4C,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_is_daylight_porcelain_and_cycles_all_six() {
        assert_eq!(DesktopTheme::default(), DesktopTheme::DaylightPorcelain);
        assert!(!DesktopTheme::default().is_dark());
        let mut cur = DesktopTheme::DaylightPorcelain;
        for _ in 0..DesktopTheme::ALL.len() {
            cur = cur.next();
        }
        assert_eq!(cur, DesktopTheme::DaylightPorcelain);
    }

    #[test]
    fn default_window_controls_are_right_minimal_and_toggleable() {
        let style = WindowControlsStyle::default();
        assert_eq!(style, WindowControlsStyle::RightMinimal);
        assert_eq!(style.toggle(), WindowControlsStyle::LeftClassic);
        assert_eq!(style.toggle().toggle(), WindowControlsStyle::RightMinimal);
    }

    #[test]
    fn concentric_radii_hold_for_all_themes() {
        for &theme in DesktopTheme::ALL {
            let tokens = theme.tokens();
            assert_eq!(tokens.theme, theme);
            assert!(tokens.window_radius > tokens.sidebar_radius);
            assert!(tokens.deck_glass.saturation >= 1.80);
            assert!(tokens.deck_glass.chromatic);
        }
    }
}
