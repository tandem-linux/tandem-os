//! V4 Desktop Background Layer (`zwlr_layer_shell_v1` `Layer::Background`).
//!
//! Renders embedded high-craft studio wallpapers for all 6 curated themes
//! (defaulting to white `DaylightPorcelain`) or a user-selected wallpaper image.
//! Time and date live cleanly in the TopBar so the desktop canvas stays calm
//! and uninterrupted.

use crate::state::{ShellStore, close_transient_overlays};
use gpui::{
    App, Context, Entity, Image, ImageFormat, MouseButton, Window, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowKind, WindowOptions, div, img,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    prelude::*,
    px, rgba, size,
};
use std::{path::PathBuf, sync::Arc};
use tandem_core::theme::DesktopTheme;

static WP_DAYLIGHT_PORCELAIN: &[u8] =
    include_bytes!("../../../assets/wallpapers/daylight_porcelain.jpg");
static WP_FROST_SILVER: &[u8] = include_bytes!("../../../assets/wallpapers/frost_silver.jpg");
static WP_WARM_ALABASTER: &[u8] = include_bytes!("../../../assets/wallpapers/warm_alabaster.jpg");
static WP_BLOSSOM_MIST: &[u8] = include_bytes!("../../../assets/wallpapers/blossom_mist.jpg");
static WP_CELADON_JADE: &[u8] = include_bytes!("../../../assets/wallpapers/celadon_jade.jpg");
static WP_OBSIDIAN_PRISM: &[u8] = include_bytes!("../../../assets/wallpapers/obsidian_prism.jpg");

#[derive(Clone, PartialEq, Eq)]
struct BgRenderKey {
    theme: DesktopTheme,
    dark: bool,
    wallpaper_path: Option<String>,
}

impl BgRenderKey {
    fn from_store(s: &ShellStore) -> Self {
        Self {
            theme: s.theme,
            dark: s.dark,
            wallpaper_path: s.settings.wallpaper_path.clone(),
        }
    }
}

pub struct DesktopBackground {
    store: Entity<ShellStore>,
    last_key: BgRenderKey,
    wp_daylight: Arc<Image>,
    wp_silver: Arc<Image>,
    wp_alabaster: Arc<Image>,
    wp_blossom: Arc<Image>,
    wp_celadon: Arc<Image>,
    wp_obsidian: Arc<Image>,
}

impl DesktopBackground {
    pub fn new(store: Entity<ShellStore>, cx: &mut Context<Self>) -> Self {
        let last_key = BgRenderKey::from_store(store.read(cx));
        cx.observe(&store, |this, store, cx| {
            let next = BgRenderKey::from_store(store.read(cx));
            if next != this.last_key {
                this.last_key = next;
                cx.notify();
            }
        })
        .detach();
        Self {
            store,
            last_key,
            wp_daylight: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                WP_DAYLIGHT_PORCELAIN.to_vec(),
            )),
            wp_silver: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                WP_FROST_SILVER.to_vec(),
            )),
            wp_alabaster: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                WP_WARM_ALABASTER.to_vec(),
            )),
            wp_blossom: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                WP_BLOSSOM_MIST.to_vec(),
            )),
            wp_celadon: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                WP_CELADON_JADE.to_vec(),
            )),
            wp_obsidian: Arc::new(Image::from_bytes(
                ImageFormat::Jpeg,
                WP_OBSIDIAN_PRISM.to_vec(),
            )),
        }
    }

    fn wallpaper_for(&self, theme: DesktopTheme) -> Arc<Image> {
        match theme {
            DesktopTheme::DaylightPorcelain => self.wp_daylight.clone(),
            DesktopTheme::FrostSilver => self.wp_silver.clone(),
            DesktopTheme::WarmAlabaster => self.wp_alabaster.clone(),
            DesktopTheme::BlossomMist => self.wp_blossom.clone(),
            DesktopTheme::CeladonJade => self.wp_celadon.clone(),
            DesktopTheme::ObsidianPrism => self.wp_obsidian.clone(),
        }
    }
}

pub fn open_background_layer(
    store: Entity<ShellStore>,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<gpui::WindowHandle<DesktopBackground>>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
            gpui::point(px(0.0), px(0.0)),
            size(px(0.0), px(0.0)),
        ))),
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "tandem-background".into(),
            layer: Layer::Background,
            anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            exclusive_zone: Some(px(-1.0)),
            exclusive_edge: None,
            margin: None,
            keyboard_interactivity: KeyboardInteractivity::None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Opaque,
        focus: false,
        app_id: Some("tandem-shell-background".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| DesktopBackground::new(store, cx))
    })
}

impl Render for DesktopBackground {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let theme = state.theme;
        let custom_wallpaper = state
            .settings
            .wallpaper_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_file());

        let builtin_img = self.wallpaper_for(theme);
        let fallback_bg = theme.swatches()[0];
        let store_dismiss = self.store.clone();

        div()
            .id("desktop-background-root")
            .relative()
            .size_full()
            .bg(rgba(fallback_bg))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                close_transient_overlays(&store_dismiss, cx);
            })
            // Built-in studio optical silk/glass wallpaper for active theme
            .child(
                img(builtin_img)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover),
            )
            // Custom wallpaper image override if configured
            .children(custom_wallpaper.map(|path| {
                img(path)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
            }))
    }
}
