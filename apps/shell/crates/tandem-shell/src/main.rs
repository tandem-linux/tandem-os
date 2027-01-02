//! TandemOS Native Rust Wayland Desktop Shell (`tandem-shell`).
//!
//! Runs a single-process multi-`zwlr_layer_shell_v1` GPUI desktop environment
//! paired with `tandem-compositor` (`TANDEM_COMP_SOCKET` + `tandem_glass_v1`):
//! - `Layer::Background`: V4 Daylight/Obsidian wallpaper + optional glass widgets
//! - `Layer::Top`: 34px translucent Top Bar (`exclusive_zone = 34px`)
//! - `Layer::Top`: floating bottom Tandem Deck with native app icons + `///` button
//! - `Layer::Overlay`: Right Control & Notification Center, `///` Global Launcher,
//!   and real-time `org.freedesktop.Notifications` toast popups
//! - Native built-in apps: `Files` (with GIO Trash & Undo) and `Settings`.

mod apps;
mod background;
mod chrome;
mod deck;
mod deck_menu;
mod drawer;
mod files_app;
mod glass_util;
mod icons;
mod launcher;
mod settings_app;
mod state;
mod system_menu;
mod toasts;
mod tooltip;
mod topbar;

use anyhow::Result;
use deck::TandemDeck;
use drawer::RightDrawer;
use gpui::{
    App, Bounds, Context, Entity, SharedString, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions, div, prelude::*,
    px, rgba, size,
};
use state::{
    ShellStore, open_files_window, open_settings_window, toggle_launcher_overlay,
    toggle_right_drawer,
};
use std::path::Path;
use topbar::TopBar;

struct PreviewDesktop {
    store: Entity<ShellStore>,
    topbar: Entity<TopBar>,
    deck: Entity<TandemDeck>,
    drawer: Entity<RightDrawer>,
}

impl PreviewDesktop {
    fn new(store: Entity<ShellStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let topbar = cx.new(|cx| TopBar::new(store.clone(), false, cx));
        let deck = cx.new(|cx| TandemDeck::new(store.clone(), false, cx));
        let drawer = cx.new(|cx| RightDrawer::new(store.clone(), false, cx));
        Self {
            store,
            topbar,
            deck,
            drawer,
        }
    }
}

impl Render for PreviewDesktop {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx);
        let tokens = state.tokens();
        let controls_style = state.window_controls_style();
        let drawer_open = state.drawer_open;
        let bg = if tokens.dark {
            rgba(0x0D1324FF)
        } else {
            rgba(0x3F83C8FF)
        };
        let canvas_bg = if tokens.dark {
            rgba(0x111216F5)
        } else {
            rgba(0xFCFCFBF8)
        };
        let store_files = self.store.clone();
        let store_settings = self.store.clone();

        div()
            .relative()
            .size_full()
            .bg(bg)
            .flex()
            .flex_col()
            .justify_between()
            .child(self.topbar.clone())
            .child(
                div()
                    .flex_1()
                    .p(px(28.0))
                    .flex()
                    .items_start()
                    .justify_between()
                    .child(
                        div()
                            .w(px(760.0))
                            .h(px(520.0))
                            .rounded(px(tokens.window_radius))
                            .bg(canvas_bg)
                            .border_1()
                            .border_color(rgba(tokens.drawer_glass.rim_rgba))
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(chrome::window_header(
                                "demo-win",
                                "TandemOS · Native Wayland Desktop",
                                controls_style,
                                &tokens,
                                |_, window, _| window.remove_window(),
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .child(
                                        div()
                                            .w(px(190.0))
                                            .h_full()
                                            .p(px(12.0))
                                            .bg(rgba(tokens.sidebar_frost.tint_rgba))
                                            .border_r_1()
                                            .border_color(rgba(tokens.hairline))
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .text_size(px(12.5))
                                            .text_color(rgba(tokens.text_secondary))
                                            .child(
                                                div()
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(10.0))
                                                    .bg(rgba(tokens.accent_fill))
                                                    .text_color(rgba(tokens.accent_text))
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .child("桌面总览"),
                                            )
                                            .child(
                                                div()
                                                    .id("prev-open-files")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(10.0))
                                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                                    .cursor_pointer()
                                                    .on_click(move |_, _, cx| {
                                                        open_files_window(&store_files, cx);
                                                    })
                                                    .child("文件管理 Files"),
                                            )
                                            .child(
                                                div()
                                                    .id("prev-open-settings")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(10.0))
                                                    .hover(|s| s.bg(rgba(tokens.pill_hover_bg)))
                                                    .cursor_pointer()
                                                    .on_click(move |_, _, cx| {
                                                        open_settings_window(&store_settings, cx);
                                                    })
                                                    .child("系统设置 Settings"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .p(px(24.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .text_color(rgba(tokens.text_primary))
                                            .child(
                                                div()
                                                    .text_size(px(20.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .child("TandemOS V4 原生 Wayland 桌面"),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .text_size(px(13.0))
                                                    .text_color(rgba(tokens.text_secondary))
                                                    .child("tandem-compositor (cosmic-comp + niri IPC/blur + WacOS Snell GLSL) + tandem-shell (GPUI LayerShell)"),
                                            )
                                            .child(
                                                div()
                                                    .mt(px(8.0))
                                                    .w_full()
                                                    .text_size(px(12.0))
                                                    .text_color(rgba(tokens.text_muted))
                                                    .child(format!(
                                                        "当前窗控样式：{}（可在系统设置中随时切换）",
                                                        controls_style.label()
                                                    )),
                                            ),
                                    ),
                            ),
                    )
                    .children(drawer_open.then(|| self.drawer.clone())),
            )
            .child(
                div()
                    .w_full()
                    .pb(px(14.0))
                    .h(px(72.0))
                    .child(self.deck.clone()),
            )
    }
}

fn open_preview_window(store: Entity<ShellStore>, cx: &mut App) {
    store.update(cx, |s, _| s.drawer_open = true);
    let bounds = Bounds::centered(None, size(px(1360.0), px(820.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from("TandemOS Shell Preview")),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("tandem-shell-preview".into()),
        ..Default::default()
    };
    cx.open_window(options, move |_window, cx| {
        cx.new(|cx| PreviewDesktop::new(store, cx))
    })
    .detach_and_log_err(cx);
}

/// On hybrid Intel + NVIDIA laptops, avoid `wgpu`/Vulkan loader stalls probing
/// sleeping dGPU (`nouveau_icd.json`) when the user has not explicitly pinned
/// `VK_ICD_FILENAMES`.
fn prefer_igpu_vulkan_icd() {
    if std::env::var_os("VK_ICD_FILENAMES").is_some()
        || std::env::var_os("VK_DRIVER_FILES").is_some()
    {
        return;
    }
    let intel_icd = Path::new("/usr/share/vulkan/icd.d/intel_icd.json");
    let nouveau_icd = Path::new("/usr/share/vulkan/icd.d/nouveau_icd.json");
    if intel_icd.is_file() && nouveau_icd.is_file() {
        // SAFETY: called at startup on the single main thread before any worker
        // threads or Vulkan/GPUI initialization begins.
        unsafe {
            std::env::set_var("VK_ICD_FILENAMES", intel_icd);
        }
    }
}

fn configure_global_renderer() -> String {
    // Explicit environment variables always take precedence over shell.json.
    let env_overridden =
        std::env::var_os("GPUI_RENDERER").is_some() || std::env::var_os("WACOS_RENDERER").is_some();

    if !env_overridden {
        let pref = tandem_core::settings::config_path()
            .as_deref()
            .and_then(|p| tandem_core::settings::ShellSettings::load(p).ok())
            .map(|s| s.renderer)
            .unwrap_or_default();

        let target = match pref {
            tandem_core::settings::RendererPreference::Wgpu => gpui_platform::Renderer::Wgpu,
            #[cfg(feature = "skia")]
            tandem_core::settings::RendererPreference::SkiaAuto => {
                gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Auto)
            }
            #[cfg(feature = "skia")]
            tandem_core::settings::RendererPreference::SkiaVulkan => {
                gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Vulkan)
            }
            #[cfg(feature = "skia")]
            tandem_core::settings::RendererPreference::SkiaGl => {
                gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Gl)
            }
            #[cfg(feature = "skia")]
            tandem_core::settings::RendererPreference::SkiaCpu => {
                gpui_platform::Renderer::Skia(gpui_platform::SkiaBackend::Cpu)
            }
            #[cfg(not(feature = "skia"))]
            _ => gpui_platform::Renderer::Wgpu,
        };
        let _ = gpui_platform::set_renderer(target);
    }

    match gpui_platform::selected_renderer() {
        Ok(gpui_platform::Renderer::Wgpu) => "wgpu (Vulkan)".into(),
        #[cfg(feature = "skia")]
        Ok(gpui_platform::Renderer::Skia(backend)) => format!("Skia ({backend:?})"),
        Err(err) => format!("wgpu (fallback: {err})"),
    }
}

fn main() -> Result<()> {
    prefer_igpu_vulkan_icd();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let preview = args.iter().any(|a| a == "--preview");
    let open_files_flag = args.iter().any(|a| a == "--open-files");
    let open_settings_flag = args.iter().any(|a| a == "--open-settings");
    let open_launcher_flag = args.iter().any(|a| a == "--open-launcher");
    let open_drawer_flag = args.iter().any(|a| a == "--open-drawer");
    let open_app_arg = args
        .windows(2)
        .find(|w| w[0] == "--open-app")
        .map(|w| w[1].clone());
    let no_background_flag = args.iter().any(|a| a == "--no-background");
    let dark_override = if args.iter().any(|a| a == "--light") {
        Some(false)
    } else if args.iter().any(|a| a == "--dark") {
        Some(true)
    } else {
        None
    };

    let active_renderer = configure_global_renderer();

    gpui_platform::application().run(move |cx: &mut App| {
        let store = cx.new(|cx| ShellStore::new(dark_override, active_renderer.clone(), cx));
        if preview {
            open_preview_window(store, cx);
            return;
        }

        // Native Wayland multi-layer-shell desktop environment:
        // Top Bar + Tandem Deck + Background (wallpaper + widgets); Toasts open lazily on demand.
        let topbar_task = topbar::open_topbar_layer(store.clone(), cx);
        let deck_store = store.clone();
        cx.spawn(async move |cx| match topbar_task.await {
            Ok(_) => {
                // Spawn Deck first so core navigation is immediately visible,
                // then Background and any requested startup windows.
                let deck_task = cx.update(|cx| deck::open_deck_layer(deck_store.clone(), cx));
                if let Err(err) = deck_task.await {
                    eprintln!("tandem-shell deck layer failed: {err:#}");
                }
                if !no_background_flag {
                    let bg_task =
                        cx.update(|cx| background::open_background_layer(deck_store.clone(), cx));
                    if let Err(err) = bg_task.await {
                        eprintln!("tandem-shell background layer failed: {err:#}");
                    }
                }
                cx.update(|cx| {
                    if open_files_flag {
                        open_files_window(&deck_store, cx);
                    }
                    if open_settings_flag {
                        open_settings_window(&deck_store, cx);
                    }
                    if open_launcher_flag {
                        toggle_launcher_overlay(&deck_store, true, cx);
                    }
                    if open_drawer_flag {
                        toggle_right_drawer(&deck_store, true, cx);
                    }
                    if let Some(alias) = open_app_arg.as_deref()
                        && let Some(desktop_id) = apps::resolve_builtin_alias(alias)
                    {
                        apps::open_builtin_app(desktop_id, &deck_store, cx);
                    }
                });
            }
            Err(err) => {
                eprintln!(
                    "tandem-shell: zwlr_layer_shell_v1 unavailable ({err}), falling back to --preview window"
                );
                cx.update(|cx| open_preview_window(deck_store, cx));
            }
        })
        .detach();
    });
    Ok(())
}
