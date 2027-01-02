//! Atomic JSON persistence for TandemOS shell settings.

use crate::theme::{DesktopTheme, WindowControlsStyle};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    #[default]
    Light,
    Dark,
    Auto,
}

/// Process-wide GPUI rendering backend preference persisted in `shell.json`.
/// Environment variables (`GPUI_RENDERER` / `GPUI_SKIA_BACKEND`) still override
/// this preference when explicitly provided.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RendererPreference {
    /// GPUI native `wgpu` (Vulkan) hardware renderer.
    #[default]
    Wgpu,
    /// Skia renderer with automatic GPU/CPU backend selection.
    SkiaAuto,
    /// Skia renderer forced to Vulkan.
    SkiaVulkan,
    /// Skia renderer forced to OpenGL / EGL.
    SkiaGl,
    /// Skia CPU raster fallback (zero GPU / VM safe).
    SkiaCpu,
}

impl RendererPreference {
    pub const ALL: &'static [RendererPreference] = &[
        Self::Wgpu,
        Self::SkiaAuto,
        Self::SkiaVulkan,
        Self::SkiaGl,
        Self::SkiaCpu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Wgpu => "wgpu (Vulkan)",
            Self::SkiaAuto => "Skia · 自动",
            Self::SkiaVulkan => "Skia · Vulkan",
            Self::SkiaGl => "Skia · OpenGL",
            Self::SkiaCpu => "Skia · CPU 光栅",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellSettings {
    /// Selected curated desktop theme (defaults to white `DaylightPorcelain`).
    pub theme: DesktopTheme,
    /// Legacy/auto appearance preference kept in sync with `theme`.
    pub appearance: AppearanceMode,
    /// Optional daytime-light / nighttime-dark automatic switch.
    pub auto_night_dark: bool,
    /// Global GPUI renderer backend (`wgpu` vs `Skia` sub-backends).
    pub renderer: RendererPreference,
    pub window_controls: WindowControlsStyle,
    pub glass_blur_sigma: f32,
    pub glass_refraction: f32,
    pub glass_chromatic: bool,
    /// Enable WacOS cosine hover magnification on the bottom Tandem Deck.
    pub deck_magnify: bool,
    /// Base logical icon tile size in the bottom Tandem Deck (`36.0..=56.0`).
    pub deck_icon_size: f32,
    pub reduce_motion: bool,
    pub show_desktop_widgets: bool,
    pub show_hidden_files: bool,
    pub wallpaper_path: Option<String>,
    /// Ordered XDG desktop IDs pinned to the Tandem Deck. `None` triggers
    /// automatic initial discovery of installed daily-driver apps.
    pub pinned_apps: Option<Vec<String>>,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            theme: DesktopTheme::DaylightPorcelain,
            appearance: AppearanceMode::Light,
            auto_night_dark: false,
            renderer: RendererPreference::Wgpu,
            window_controls: WindowControlsStyle::RightMinimal,
            glass_blur_sigma: 9.0,
            glass_refraction: 0.72,
            glass_chromatic: true,
            deck_magnify: true,
            deck_icon_size: 44.0,
            reduce_motion: false,
            show_desktop_widgets: false,
            show_hidden_files: false,
            wallpaper_path: None,
            pinned_apps: None,
        }
    }
}

pub fn config_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|dir| dir.join("tandem/shell.json"))
}

impl ShellSettings {
    pub fn effective_theme(&self, local_hour: u8) -> DesktopTheme {
        if self.auto_night_dark || self.appearance == AppearanceMode::Auto {
            if (7..19).contains(&local_hour) {
                if self.theme.is_dark() {
                    DesktopTheme::DaylightPorcelain
                } else {
                    self.theme
                }
            } else {
                DesktopTheme::ObsidianPrism
            }
        } else {
            self.theme
        }
    }

    pub fn effective_dark(&self, local_hour: u8) -> bool {
        self.effective_theme(local_hour).is_dark()
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut loaded: Self = serde_json::from_slice(&bytes)
                    .map_err(|err| format!("Failed to parse {}: {err}", path.display()))?;
                // Migrate legacy files that had no explicit `theme` key yet.
                if let Ok(raw) = serde_json::from_slice::<serde_json::Value>(&bytes)
                    && raw.get("theme").is_none()
                {
                    loaded.theme = match loaded.appearance {
                        AppearanceMode::Dark => DesktopTheme::ObsidianPrism,
                        AppearanceMode::Light | AppearanceMode::Auto => {
                            DesktopTheme::DaylightPorcelain
                        }
                    };
                }
                Ok(loaded)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(format!("Failed to read {}: {err}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .ok_or_else(|| format!("Invalid settings path: {}", path.display()))?;
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create {}: {err}", parent.display()))?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|err| format!("Failed to create temp settings file: {err}"))?;
        let payload = serde_json::to_vec_pretty(self)
            .map_err(|err| format!("Failed to serialize settings: {err}"))?;
        tmp.write_all(&payload)
            .and_then(|_| tmp.write_all(b"\n"))
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|err| format!("Failed to write temp settings file: {err}"))?;
        tmp.persist(path)
            .map_err(|err| format!("Failed to persist {}: {}", path.display(), err.error))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_default_to_daylight_porcelain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tandem/shell.json");
        let mut settings = ShellSettings::default();
        assert_eq!(settings.theme, DesktopTheme::DaylightPorcelain);
        assert_eq!(settings.appearance, AppearanceMode::Light);
        assert_eq!(settings.renderer, RendererPreference::Wgpu);
        assert_eq!(settings.window_controls, WindowControlsStyle::RightMinimal);
        assert!(settings.deck_magnify);
        assert!(!settings.effective_dark(23));
        assert!(settings.glass_chromatic);

        settings.window_controls = WindowControlsStyle::LeftClassic;
        settings.theme = DesktopTheme::CeladonJade;
        settings.renderer = RendererPreference::SkiaVulkan;
        settings.deck_magnify = false;
        settings.glass_blur_sigma = 11.5;
        settings.save(&path).unwrap();

        let loaded = ShellSettings::load(&path).unwrap();
        assert_eq!(loaded.window_controls, WindowControlsStyle::LeftClassic);
        assert_eq!(loaded.theme, DesktopTheme::CeladonJade);
        assert_eq!(loaded.renderer, RendererPreference::SkiaVulkan);
        assert!(!loaded.deck_magnify);
        assert!((loaded.glass_blur_sigma - 11.5).abs() < 1e-4);
        assert!(!loaded.effective_dark(14));
    }
}
