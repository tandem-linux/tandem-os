//! Shared reactive state across all TandemOS LayerShell surfaces and built-in
//! windows (`Background`, `TopBar`, `TandemDeck`, `RightDrawer`, `Launcher`,
//! `ToastOverlay`, `Files`, `Settings`) in a single GPUI process.

use crate::{
    deck_menu::{DeckContextMenu, DeckMenuTarget},
    icons::IconCache,
    tooltip::{ShellTooltip, TooltipEdge, TooltipOverlay},
};
use gpui::{AnyWindowHandle, App, Context, Entity, WindowHandle};
use std::{
    collections::HashMap,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};
use tandem_core::{
    brightness::{self, BrightnessStatus},
    catalog::{self, Application},
    clipboard::ClipboardHistory,
    compositor::{self, CompositorAction, CompositorSnapshot, ManagedWindow},
    connectivity::{self, ConnectivityAction, ConnectivityStatus},
    media::{self, MediaAction, MediaStatus},
    notifications::NotificationStore,
    settings::{self, AppearanceMode, RendererPreference, ShellSettings},
    system_status::{self, SystemStatus},
    theme::{DesktopTheme, ThemeTokens, WindowControlsStyle},
    tray::{self, TrayItem, TrayStore},
};

pub struct ShellStore {
    pub settings: ShellSettings,
    pub settings_path: Option<PathBuf>,
    pub active_renderer_label: String,
    pub theme: DesktopTheme,
    pub dark: bool,
    pub system: SystemStatus,
    pub connectivity: ConnectivityStatus,
    pub connectivity_loading: bool,
    pub brightness: BrightnessStatus,
    pub media: MediaStatus,
    pub compositor: CompositorSnapshot,
    /// Last focused normal window, kept sticky in the TopBar while shell overlays
    /// (System Menu, Launcher, Control Center) temporarily borrow keyboard focus.
    pub last_focused_window: Option<ManagedWindow>,
    pub last_overlay_at: Option<Instant>,
    pub compositor_active_hint: bool,
    pub notifications: NotificationStore,
    pub tray: TrayStore,
    pub clipboard: ClipboardHistory,
    pub apps: Vec<Application>,
    pub deck_apps: Vec<Application>,
    pub icons: IconCache,
    pub topbar_clock_label: String,
    pub date_tooltip_label: String,
    pub drawer_open: bool,
    pub drawer_handle: Option<WindowHandle<crate::drawer::RightDrawer>>,
    pub launcher_open: bool,
    pub launcher_handle: Option<WindowHandle<crate::launcher::LauncherOverlay>>,
    pub system_menu_open: bool,
    pub system_menu_handle: Option<WindowHandle<crate::system_menu::SystemMenuOverlay>>,
    pub files_handle: Option<WindowHandle<crate::files_app::FilesApp>>,
    pub files_initial_dir: Option<PathBuf>,
    pub settings_handle: Option<WindowHandle<crate::settings_app::SettingsApp>>,
    pub settings_initial_about: bool,
    pub builtin_windows: HashMap<String, AnyWindowHandle>,
    pub toast_handle: Option<WindowHandle<crate::toasts::ToastOverlay>>,
    pub deck_menu_target: Option<DeckMenuTarget>,
    pub deck_menu_handle: Option<WindowHandle<DeckContextMenu>>,
    pub active_tooltip: Option<ShellTooltip>,
    pub tooltip_top_handle: Option<WindowHandle<TooltipOverlay>>,
    pub tooltip_deck_handle: Option<WindowHandle<TooltipOverlay>>,
    pub tooltip_top_opening: bool,
    pub tooltip_deck_opening: bool,
    pub tooltip_generation: u64,
    pub last_notice: Option<String>,
}

impl ShellStore {
    pub fn new(
        initial_dark_override: Option<bool>,
        active_renderer_label: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings_path = settings::config_path();
        let mut settings = settings_path
            .as_deref()
            .and_then(|p| ShellSettings::load(p).ok())
            .unwrap_or_default();
        if let Some(dark) = initial_dark_override {
            settings.auto_night_dark = false;
            settings.appearance = if dark {
                AppearanceMode::Dark
            } else {
                AppearanceMode::Light
            };
            settings.theme = if dark {
                DesktopTheme::ObsidianPrism
            } else {
                DesktopTheme::DaylightPorcelain
            };
        }
        let hour = current_local_hour();
        let theme = settings.effective_theme(hour);
        let dark = theme.is_dark();
        let mut discovered = catalog::discover();
        for builtin in Application::all_builtins() {
            if !discovered.iter().any(|a| a.id.eq_ignore_ascii_case(&builtin.id)) {
                discovered.push(builtin);
            }
        }

        let pin_ids = settings
            .pinned_apps
            .clone()
            .unwrap_or_else(|| catalog::initial_pins(&discovered));
        let deck_apps = resolve_deck_apps(&pin_ids, &discovered);

        let notifications = NotificationStore::new();
        notifications.spawn_dbus_daemon();

        let tray = TrayStore::new();
        tray.spawn_dbus_watcher();

        let clipboard = ClipboardHistory::new();
        clipboard.spawn_wayland_watcher();

        let store = Self {
            settings,
            settings_path,
            active_renderer_label,
            theme,
            dark,
            system: SystemStatus::default(),
            connectivity: ConnectivityStatus::default(),
            connectivity_loading: false,
            brightness: BrightnessStatus::default(),
            media: MediaStatus::default(),
            compositor: CompositorSnapshot::default(),
            last_focused_window: None,
            last_overlay_at: None,
            compositor_active_hint: read_cosmic_active_hint(),
            notifications,
            tray,
            clipboard,
            apps: discovered,
            deck_apps,
            icons: IconCache::new(),
            topbar_clock_label: format_topbar_clock(),
            date_tooltip_label: format_date_tooltip(),
            drawer_open: false,
            drawer_handle: None,
            launcher_open: false,
            launcher_handle: None,
            system_menu_open: false,
            system_menu_handle: None,
            files_handle: None,
            files_initial_dir: None,
            settings_handle: None,
            settings_initial_about: false,
            builtin_windows: HashMap::new(),
            toast_handle: None,
            deck_menu_target: None,
            deck_menu_handle: None,
            active_tooltip: None,
            tooltip_top_handle: None,
            tooltip_deck_handle: None,
            tooltip_top_opening: false,
            tooltip_deck_opening: false,
            tooltip_generation: 0,
            last_notice: None,
        };
        sync_cosmic_theme_mode(store.dark);
        sync_foot_theme(store.theme);
        sync_lock_theme(store.theme);
        store.schedule_refresh_loop(cx);
        store.schedule_compositor_event_stream(cx);
        store
    }

    pub fn tokens(&self) -> ThemeTokens {
        ThemeTokens::for_theme(self.theme)
    }

    pub fn persist_settings(&mut self) {
        if let Some(path) = &self.settings_path
            && let Err(err) = self.settings.save(path)
        {
            self.last_notice = Some(err);
        }
    }

    pub fn set_theme(&mut self, theme: DesktopTheme, cx: &mut Context<Self>) {
        self.settings.theme = theme;
        self.settings.auto_night_dark = false;
        self.settings.appearance = if theme.is_dark() {
            AppearanceMode::Dark
        } else {
            AppearanceMode::Light
        };
        self.theme = theme;
        self.dark = theme.is_dark();
        sync_cosmic_theme_mode(self.dark);
        sync_foot_theme(self.theme);
        sync_lock_theme(self.theme);
        self.persist_settings();
        cx.notify();
    }

    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let next = self.theme.next();
        self.set_theme(next, cx);
    }

    pub fn set_auto_night_dark(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.auto_night_dark = enabled;
        self.settings.appearance = if enabled {
            AppearanceMode::Auto
        } else if self.settings.theme.is_dark() {
            AppearanceMode::Dark
        } else {
            AppearanceMode::Light
        };
        self.theme = self.settings.effective_theme(current_local_hour());
        self.dark = self.theme.is_dark();
        sync_cosmic_theme_mode(self.dark);
        sync_foot_theme(self.theme);
        sync_lock_theme(self.theme);
        self.persist_settings();
        cx.notify();
    }

    pub fn touch_overlay(&mut self) {
        self.last_overlay_at = Some(Instant::now());
    }

    pub fn overlay_active_or_recent(&self) -> bool {
        self.system_menu_open
            || self.launcher_open
            || self.drawer_open
            || self
                .last_overlay_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(350))
    }

    pub fn apply_compositor_snapshot(&mut self, snap: CompositorSnapshot) {
        if let Some(focused) = snap.focused_window.clone() {
            self.last_focused_window = Some(focused);
        } else if let Some(prev) = &self.last_focused_window {
            let still_visible = snap
                .windows
                .iter()
                .any(|w| w.id == prev.id && !w.minimized);
            if !still_visible || !self.overlay_active_or_recent() {
                self.last_focused_window = None;
            }
        }
        self.compositor = snap;
    }

    pub fn topbar_focused_window(&self) -> Option<&ManagedWindow> {
        self.compositor.focused_window.as_ref().or_else(|| {
            if !self.overlay_active_or_recent() {
                return None;
            }
            self.last_focused_window.as_ref().filter(|prev| {
                self.compositor
                    .windows
                    .iter()
                    .any(|w| w.id == prev.id && !w.minimized)
            })
        })
    }

    pub fn window_controls_style(&self) -> WindowControlsStyle {
        self.settings.window_controls
    }

    pub fn set_window_controls(&mut self, style: WindowControlsStyle, cx: &mut Context<Self>) {
        if self.settings.window_controls != style {
            self.settings.window_controls = style;
            self.persist_settings();
            cx.notify();
        }
    }

    pub fn set_glass_blur(&mut self, sigma: f32, cx: &mut Context<Self>) {
        self.settings.glass_blur_sigma = sigma.clamp(0.0, 32.0);
        self.persist_settings();
        cx.notify();
    }

    pub fn set_glass_refraction(&mut self, refraction: f32, cx: &mut Context<Self>) {
        self.settings.glass_refraction = refraction.clamp(0.0, 1.0);
        self.persist_settings();
        cx.notify();
    }

    pub fn toggle_glass_chromatic(&mut self, cx: &mut Context<Self>) {
        self.settings.glass_chromatic = !self.settings.glass_chromatic;
        self.persist_settings();
        cx.notify();
    }

    pub fn set_renderer_preference(
        &mut self,
        pref: RendererPreference,
        cx: &mut Context<Self>,
    ) {
        self.settings.renderer = pref;
        self.persist_settings();
        self.last_notice = Some(format!(
            "已保存渲染引擎配置：{}（重启桌面壳生效）",
            pref.label()
        ));
        cx.notify();
    }

    pub fn toggle_deck_magnify(&mut self, cx: &mut Context<Self>) {
        self.settings.deck_magnify = !self.settings.deck_magnify;
        self.persist_settings();
        cx.notify();
    }

    pub fn set_deck_icon_size(&mut self, size: f32, cx: &mut Context<Self>) {
        self.settings.deck_icon_size = size.clamp(36.0, 54.0);
        self.persist_settings();
        cx.notify();
    }

    pub fn toggle_reduce_motion(&mut self, cx: &mut Context<Self>) {
        self.settings.reduce_motion = !self.settings.reduce_motion;
        self.persist_settings();
        cx.notify();
    }

    pub fn restore_default_deck(&mut self, cx: &mut Context<Self>) {
        let pin_ids = catalog::initial_pins(&self.apps);
        self.deck_apps = resolve_deck_apps(&pin_ids, &self.apps);
        self.settings.pinned_apps = None;
        self.persist_settings();
        self.last_notice = Some("已恢复底栏默认固定应用".into());
        cx.notify();
    }

    pub fn compositor_active_hint_enabled(&self) -> bool {
        self.compositor_active_hint
    }

    pub fn set_compositor_active_hint(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.compositor_active_hint = enabled;
        let path = cosmic_active_hint_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, if enabled { "true\n" } else { "false\n" });
        cx.notify();
    }

    pub fn refresh_connectivity(&mut self, cx: &mut Context<Self>) {
        if self.connectivity_loading {
            return;
        }
        self.connectivity_loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { ConnectivityStatus::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.connectivity = status;
                store.connectivity_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn run_connectivity_action(
        &mut self,
        action: ConnectivityAction,
        label: String,
        cx: &mut Context<Self>,
    ) {
        self.last_notice = Some(format!("正在{label}…"));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { connectivity::perform(action) })
                .await;
            let (sys, conn) = cx
                .background_executor()
                .spawn(async move { (SystemStatus::read(), ConnectivityStatus::read()) })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.system = sys;
                store.connectivity = conn;
                store.last_notice = Some(match result {
                    Ok(connectivity::ActionOutcome::Confirmed) => format!("已完成：{label}"),
                    Ok(connectivity::ActionOutcome::Requested) => format!("已请求：{label}"),
                    Err(err) => format!("{label}失败：{err}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    pub fn capture_screenshot(&mut self, cx: &mut Context<Self>) {
        self.last_notice = Some("正在截取桌面…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move { take_desktop_screenshot() })
                .await;
            let _ = this.update(cx, |store, cx| {
                match saved {
                    Ok(path) => {
                        let text = path.display().to_string();
                        let _ = tandem_core::clipboard::write_wayland_clipboard(&text);
                        store.notifications.push_local(
                            "TandemOS 截屏",
                            "桌面截屏已保存",
                            &text,
                        );
                        store.last_notice = Some(format!("截屏已保存：{text}"));
                    }
                    Err(err) => {
                        store.last_notice = Some(format!("截屏失败：{err}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Running compositor apps that are not currently pinned to `deck_apps`,
    /// excluding resident TopBar tray apps (`Deskflow`, `RustDesk`, `Fcitx`,
    /// `FlClash`, portals, etc.) which belong in the TopBar status area.
    pub fn unpinned_running_apps(&self) -> Vec<(Application, bool)> {
        let tray_items = self.tray.snapshot();
        let mut out = Vec::new();
        let mut seen_ids: Vec<String> = self
            .deck_apps
            .iter()
            .map(|a| a.id.to_ascii_lowercase())
            .collect();

        for win in &self.compositor.windows {
            let raw = win.app_id.trim();
            if raw.is_empty() || raw.starts_with("tandem-shell-") {
                continue;
            }
            let lower = raw.to_ascii_lowercase();
            let title_lower = win.title.trim().to_ascii_lowercase();
            if is_tray_resident_app(&lower, &title_lower, &tray_items) {
                continue;
            }
            // Skip if already represented by a pinned Deck item.
            if self.deck_apps.iter().any(|p| {
                let stem = p.id.trim_end_matches(".desktop").to_ascii_lowercase();
                stem == lower
                    || p.id.eq_ignore_ascii_case(raw)
                    || p.startup_wm_class()
                        .is_some_and(|wm| wm.eq_ignore_ascii_case(raw))
            }) {
                continue;
            }
            // Match against full installed catalog or synthesize an entry.
            let matched = self
                .apps
                .iter()
                .find(|a| {
                    let stem = a.id.trim_end_matches(".desktop").to_ascii_lowercase();
                    stem == lower
                        || a.id.eq_ignore_ascii_case(raw)
                        || a.startup_wm_class()
                            .is_some_and(|wm| wm.eq_ignore_ascii_case(raw))
                })
                .cloned()
                .unwrap_or_else(|| Application::synthetic(raw, &win.title));
            let key = matched.id.to_ascii_lowercase();
            if seen_ids.contains(&key) {
                continue;
            }
            seen_ids.push(key);
            let wins = self.compositor.windows_for_app(&matched.id);
            let all_min = !wins.is_empty() && wins.iter().all(|w| w.minimized);
            out.push((matched, all_min));
        }
        // Also surface open built-in TandemOS windows that are not currently pinned to the Deck.
        for desktop_id in self.builtin_windows.keys() {
            let key = desktop_id.to_ascii_lowercase();
            if seen_ids.contains(&key) {
                continue;
            }
            if let Some(app) = self.apps.iter().find(|a| a.id.eq_ignore_ascii_case(desktop_id)) {
                seen_ids.push(key);
                out.push((app.clone(), false));
            }
        }
        out
    }

    pub fn is_builtin_running(&self, app_id: &str) -> bool {
        (app_id == catalog::FILES_ID && self.files_handle.is_some())
            || (app_id == catalog::SETTINGS_ID && self.settings_handle.is_some())
            || self.builtin_windows.contains_key(app_id)
    }

    pub fn toggle_minimize_app(&mut self, app_id: &str, cx: &mut Context<Self>) {
        if let Some(win) = self.compositor.windows_for_app(app_id).into_iter().next() {
            let win_id = win.id;
            cx.spawn(async move |this, cx| {
                let _ = cx
                    .background_executor()
                    .spawn(async move {
                        compositor::perform_action(CompositorAction::ToggleMinimizeWindow(win_id))
                    })
                    .await;
                let refreshed = cx
                    .background_executor()
                    .spawn(async move { CompositorSnapshot::read() })
                    .await;
                let _ = this.update(cx, |store, cx| {
                    store.apply_compositor_snapshot(refreshed);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn close_app_windows(&mut self, app_id: &str, cx: &mut Context<Self>) {
        let win_ids: Vec<u64> = self
            .compositor
            .windows_for_app(app_id)
            .into_iter()
            .map(|w| w.id)
            .collect();
        if win_ids.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move {
                    for id in win_ids {
                        let _ = compositor::perform_action(CompositorAction::CloseWindow(id));
                    }
                })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { CompositorSnapshot::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.apply_compositor_snapshot(refreshed);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_hidden_files(&mut self, cx: &mut Context<Self>) {
        self.settings.show_hidden_files = !self.settings.show_hidden_files;
        self.persist_settings();
        cx.notify();
    }

    pub fn toggle_deck_pin(&mut self, app_id: &str, cx: &mut Context<Self>) {
        let mut pins: Vec<String> = self.deck_apps.iter().map(|a| a.id.clone()).collect();
        if let Some(pos) = pins.iter().position(|id| id.eq_ignore_ascii_case(app_id)) {
            if pins.len() > 1 {
                pins.remove(pos);
            }
        } else {
            pins.push(app_id.to_string());
        }
        self.deck_apps = resolve_deck_apps(&pins, &self.apps);
        self.settings.pinned_apps = Some(pins);
        self.persist_settings();
        cx.notify();
    }

    pub fn toggle_wifi(&mut self, cx: &mut Context<Self>) {
        let target = !self.system.wifi.unwrap_or(false);
        self.system.wifi = Some(target);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { system_status::set_wifi(target) })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { SystemStatus::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.system = refreshed;
                if let Err(err) = result {
                    store.last_notice = Some(err.to_string());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_bluetooth(&mut self, cx: &mut Context<Self>) {
        let target = !self.system.bluetooth.unwrap_or(false);
        self.system.bluetooth = Some(target);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { system_status::set_bluetooth_power(target) })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { SystemStatus::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.system = refreshed;
                if let Err(err) = result {
                    store.last_notice = Some(err.to_string());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_ime(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { system_status::toggle_ime() })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { SystemStatus::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.system = refreshed;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn set_volume(&mut self, value: f32, cx: &mut Context<Self>) {
        let clamped = value.clamp(0.0, 1.0);
        self.system.volume = Some(clamped);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { system_status::set_volume(clamped) })
                .await;
            if let Err(err) = result {
                let _ = this.update(cx, |store, cx| {
                    store.last_notice = Some(err.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn set_brightness(&mut self, value: f32, cx: &mut Context<Self>) {
        let Some(device) = self.brightness.device.clone() else {
            return;
        };
        let clamped = value.clamp(0.05, 1.0);
        self.brightness.value = Some(clamped);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { brightness::set_brightness(&device, clamped) })
                .await;
            if let Err(err) = result {
                let _ = this.update(cx, |store, cx| {
                    store.last_notice = Some(err);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn media_action(&mut self, action: MediaAction, cx: &mut Context<Self>) {
        let Some(bus) = self.media.player.as_ref().map(|p| p.bus_name.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { media::perform(&bus, action) })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { MediaStatus::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.media = refreshed;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn toggle_tiling(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_executor()
                .spawn(async move { compositor::perform_action(CompositorAction::ToggleTiling) })
                .await;
            let refreshed = cx
                .background_executor()
                .spawn(async move { CompositorSnapshot::read() })
                .await;
            let _ = this.update(cx, |store, cx| {
                store.apply_compositor_snapshot(refreshed);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn activate_tray(&mut self, item: TrayItem, cx: &mut Context<Self>) {
        // Also remember any matching window ID in case the SNI app does not
        // implement `Activate` and needs a compositor focus/unminimize fallback.
        let needle = if !item.title.trim().is_empty() {
            item.title.trim().to_ascii_lowercase()
        } else {
            item.id.trim().to_ascii_lowercase()
        };
        let fallback_win = self
            .compositor
            .windows
            .iter()
            .find(|w| {
                w.app_id.to_ascii_lowercase().contains(&needle)
                    || w.title.to_ascii_lowercase().contains(&needle)
            })
            .map(|w| w.id);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { tray::activate_tray_item(&item, 0, 0) })
                .await;
            if res.is_err()
                && let Some(win_id) = fallback_win
            {
                let _ = cx
                    .background_executor()
                    .spawn(async move {
                        compositor::perform_action(CompositorAction::FocusWindow(win_id))
                    })
                    .await;
                return;
            }
            if let Err(err) = res {
                let _ = this.update(cx, |store, cx| {
                    store.last_notice = Some(err);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn lock_screen(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    for bin in [
                        "/usr/local/libexec/tandem-next-lock",
                        "/usr/local/bin/tandem-next-lock",
                        "swaylock",
                    ] {
                        if Command::new(bin).spawn().is_ok() {
                            return Ok(());
                        }
                    }
                    Command::new("loginctl")
                        .arg("lock-session")
                        .spawn()
                        .map(|_| ())
                        .map_err(|e| format!("锁屏失败: {e}"))
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |store, cx| {
                    store.last_notice = Some(err);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Hot-reloads `tandem-shell` in-place via Unix `exec` (preserving the exact PID so
    /// `tandem-compositor`, open user apps, and RustDesk remain completely uninterrupted
    /// while reloading `shell.json` & GPUI renderer settings).
    pub fn restart_shell_in_place(&mut self) {
        self.persist_settings();
        let target = std::env::current_exe()
            .ok()
            .map(|p| {
                let s = p.to_string_lossy();
                if let Some(stripped) = s.strip_suffix(" (deleted)") {
                    PathBuf::from(stripped)
                } else {
                    p
                }
            })
            .filter(|p| p.is_file())
            .or_else(|| {
                let fallback = PathBuf::from("/usr/local/bin/tandem-shell");
                fallback.is_file().then_some(fallback)
            });
        if let Some(exe) = target {
            use std::os::unix::process::CommandExt;
            let _ = Command::new(exe).exec();
        }
    }

    pub fn logout_session(&mut self, cx: &mut Context<Self>) {
        self.persist_settings();
        cx.spawn(async move |this, cx| {
            let res: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    // Gracefully ask tandem-compositor to stop so it releases DRM/KMS
                    // and exits with status 0, allowing sddm-helper to cleanly return
                    // VT 1 to the SDDM login greeter (whereas `loginctl terminate-session`
                    // kills sddm-helper with exit code 1 and drops VT 1 onto a bare console).
                    if compositor::perform_action(CompositorAction::Quit).is_ok() {
                        return Ok(());
                    }
                    // Fallback: exiting tandem-shell cleanly exits tandem-compositor
                    // with status 0 because tandem-next-bootstrap exec'd tandem-shell.
                    std::process::exit(0);
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |store, cx| {
                    store.last_notice = Some(err);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn suspend_system(&mut self, cx: &mut Context<Self>) {
        self.run_power_action("suspend", "睡眠失败", cx);
    }

    pub fn reboot_system(&mut self, cx: &mut Context<Self>) {
        self.run_power_action("reboot", "重启失败", cx);
    }

    pub fn poweroff_system(&mut self, cx: &mut Context<Self>) {
        self.run_power_action("poweroff", "关机失败", cx);
    }

    fn run_power_action(&mut self, subcmd: &'static str, err_prefix: &'static str, cx: &mut Context<Self>) {
        self.persist_settings();
        cx.spawn(async move |this, cx| {
            let res: Result<(), String> = cx
                .background_executor()
                .spawn(async move {
                    Command::new("systemctl")
                        .arg(subcmd)
                        .spawn()
                        .map(|_| ())
                        .map_err(|e| format!("{err_prefix}: {e}"))
                })
                .await;
            if let Err(err) = res {
                let _ = this.update(cx, |store, cx| {
                    store.last_notice = Some(err);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Deck click handler: focuses or toggles minimize/restore on running
    /// compositor windows, opens built-in apps (`Files`, `Settings`), or
    /// launches third-party XDG applications.
    pub fn activate_or_launch_app(&mut self, app_id: &str, cx: &mut Context<Self>) {
        if let Some(win) = self.compositor.windows_for_app(app_id).into_iter().next() {
            let win_id = win.id;
            cx.spawn(async move |this, cx| {
                let _ = cx
                    .background_executor()
                    .spawn(async move {
                        compositor::perform_action(CompositorAction::ToggleMinimizeWindow(win_id))
                    })
                    .await;
                let refreshed = cx
                    .background_executor()
                    .spawn(async move { CompositorSnapshot::read() })
                    .await;
                let _ = this.update(cx, |store, cx| {
                    store.apply_compositor_snapshot(refreshed);
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        if let Some(app) = self.apps.iter().find(|a| a.id == app_id).cloned()
            && !app.is_builtin()
            && let Err(err) = app.launch()
        {
            self.last_notice = Some(err);
            cx.notify();
        }
    }

    fn schedule_compositor_event_stream(&self, cx: &mut Context<Self>) {
        let Some(rx) = compositor::spawn_event_stream() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                let next = cx
                    .background_executor()
                    .spawn({
                        // Poll non-blocking every 120ms to stay responsive while cooperating with GPUI executor
                        async move { Duration::from_millis(120) }
                    })
                    .await;
                cx.background_executor().timer(next).await;
                let mut latest = None;
                while let Ok(snap) = rx.try_recv() {
                    latest = Some(snap);
                }
                if let Some(snap) = latest {
                    let alive = this
                        .update(cx, |store, cx| {
                            store.apply_compositor_snapshot(snap);
                            cx.notify();
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn schedule_refresh_loop(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let (sys, bright, med, comp) = cx
                    .background_executor()
                    .spawn(async move {
                        (
                            SystemStatus::read(),
                            BrightnessStatus::read(),
                            MediaStatus::read(),
                            CompositorSnapshot::read(),
                        )
                    })
                    .await;
                let topbar_label = format_topbar_clock();
                let date_tip = format_date_tooltip();
                let hour = current_local_hour();
                let alive = this
                    .update(cx, |store, cx| {
                        store.system = sys;
                        store.brightness = bright;
                        store.media = med;
                        store.apply_compositor_snapshot(comp);
                        store.topbar_clock_label = topbar_label;
                        store.date_tooltip_label = date_tip;
                        if store.settings.auto_night_dark
                            || store.settings.appearance == AppearanceMode::Auto
                        {
                            let next_theme = store.settings.effective_theme(hour);
                            if next_theme != store.theme {
                                store.theme = next_theme;
                                store.dark = store.theme.is_dark();
                                sync_cosmic_theme_mode(store.dark);
                                sync_foot_theme(store.theme);
                                sync_lock_theme(store.theme);
                            }
                        }
                        cx.notify();
                    })
                    .is_ok();
                if !alive {
                    break;
                }
                cx.update(|cx| {
                    if let Some(entity) = this.upgrade() {
                        sync_toast_overlay(&entity, cx);
                    }
                });
                cx.background_executor()
                    .timer(Duration::from_secs(2))
                    .await;
            }
        })
        .detach();
    }
}

pub fn toggle_right_drawer(store: &Entity<ShellStore>, layer_shell_mode: bool, cx: &mut App) {
    clear_tooltip(store, cx);
    let existing = store.read(cx).drawer_handle;
    if let Some(handle) = existing {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        store.update(cx, |s, cx| {
            s.drawer_handle = None;
            s.drawer_open = false;
            s.touch_overlay();
            cx.notify();
        });
        return;
    }

    store.update(cx, |s, _| s.touch_overlay());
    if !layer_shell_mode {
        store.update(cx, |s, cx| {
            s.drawer_open = !s.drawer_open;
            cx.notify();
        });
        return;
    }

    let task = crate::drawer::open_drawer_layer(store.clone(), cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            store_handle.update(cx, |s, cx| {
                s.drawer_handle = Some(handle);
                s.drawer_open = true;
                s.touch_overlay();
                cx.notify();
            });
        }
        Err(err) => {
            store_handle.update(cx, |s, cx| {
                s.last_notice = Some(format!("Drawer open failed: {err}"));
                cx.notify();
            });
        }
    })
    .detach();
}

pub fn toggle_launcher_overlay(store: &Entity<ShellStore>, layer_shell_mode: bool, cx: &mut App) {
    clear_tooltip(store, cx);
    let existing = store.read(cx).launcher_handle;
    if let Some(handle) = existing {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        store.update(cx, |s, cx| {
            s.launcher_handle = None;
            s.launcher_open = false;
            s.touch_overlay();
            cx.notify();
        });
        return;
    }

    store.update(cx, |s, _| s.touch_overlay());
    if !layer_shell_mode {
        store.update(cx, |s, cx| {
            s.launcher_open = !s.launcher_open;
            cx.notify();
        });
        return;
    }

    let task = crate::launcher::open_launcher_layer(store.clone(), cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            store_handle.update(cx, |s, cx| {
                s.launcher_handle = Some(handle);
                s.launcher_open = true;
                s.touch_overlay();
                cx.notify();
            });
        }
        Err(err) => {
            store_handle.update(cx, |s, cx| {
                s.last_notice = Some(format!("Launcher open failed: {err}"));
                cx.notify();
            });
        }
    })
    .detach();
}

pub fn open_files_window(store: &Entity<ShellStore>, cx: &mut App) {
    if let Some(handle) = store.read(cx).files_handle {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let task = crate::files_app::open_files_app(store.clone(), cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            store_handle.update(cx, |s, cx| {
                s.files_handle = Some(handle);
                cx.notify();
            });
        }
    })
    .detach();
}

pub fn toggle_system_menu(store: &Entity<ShellStore>, layer_shell_mode: bool, cx: &mut App) {
    clear_tooltip(store, cx);
    let was_open = store.read(cx).system_menu_open;
    if was_open {
        let handle = store.update(cx, |s, cx| {
            s.system_menu_open = false;
            s.touch_overlay();
            cx.notify();
            s.system_menu_handle.take()
        });
        if let Some(h) = handle {
            let _ = h.update(cx, |_, window, _| window.remove_window());
        }
        return;
    }

    store.update(cx, |s, cx| {
        s.system_menu_open = true;
        s.touch_overlay();
        cx.notify();
    });
    if !layer_shell_mode {
        return;
    }
    let task = crate::system_menu::open_system_menu_layer(store.clone(), cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            let keep = store_handle.update(cx, |s, cx| {
                if s.system_menu_open {
                    s.system_menu_handle = Some(handle);
                    cx.notify();
                    true
                } else {
                    false
                }
            });
            if !keep {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        }
    })
    .detach();
}

pub fn open_settings_about(store: &Entity<ShellStore>, cx: &mut App) {
    store.update(cx, |s, cx| {
        s.settings_initial_about = true;
        cx.notify();
    });
    open_settings_window(store, cx);
}

pub fn open_settings_window(store: &Entity<ShellStore>, cx: &mut App) {
    if let Some(handle) = store.read(cx).settings_handle {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let task = crate::settings_app::open_settings_app(store.clone(), cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            store_handle.update(cx, |s, cx| {
                s.settings_handle = Some(handle);
                cx.notify();
            });
        }
    })
    .detach();
}

/// Lazily opens the top-right notification toast overlay when active toasts
/// exist and closes it when none remain (saving a GPU swapchain while idle).
pub fn sync_toast_overlay(store: &Entity<ShellStore>, cx: &mut App) {
    let has_toasts = !store.read(cx).notifications.active_toasts().is_empty();
    let existing = store.read(cx).toast_handle;
    if has_toasts && existing.is_none() {
        let task = crate::toasts::open_toast_layer(store.clone(), cx);
        let store_handle = store.clone();
        cx.spawn(async move |cx| {
            if let Ok(handle) = task.await {
                store_handle.update(cx, |s, _| {
                    s.toast_handle = Some(handle);
                });
            }
        })
        .detach();
    } else if !has_toasts
        && let Some(handle) = existing
    {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        store.update(cx, |s, _| {
            s.toast_handle = None;
        });
    }
}

fn resolve_deck_apps(pin_ids: &[String], all: &[Application]) -> Vec<Application> {
    let mut list = Vec::new();
    for id in pin_ids {
        if let Some(app) = all.iter().find(|a| a.id.eq_ignore_ascii_case(id)) {
            list.push(app.clone());
        }
    }
    if list.is_empty() {
        list.push(Application::files());
        list.push(Application::notes());
        list.push(Application::settings());
    }
    list
}

fn current_local_hour() -> u8 {
    gio::glib::DateTime::now_local()
        .map(|dt| dt.hour().clamp(0, 23) as u8)
        .unwrap_or(14)
}

/// Show or update the floating cross-surface LayerShell tooltip pill.
///
/// Updates ONLY the tooltip overlay handle without notifying `ShellStore` so
/// hovering icons never forces a full redraw of the 1080p wallpaper or open apps.
pub fn show_tooltip(
    store: &Entity<ShellStore>,
    tooltip: ShellTooltip,
    layer_shell_mode: bool,
    cx: &mut App,
) {
    let edge = tooltip.edge;
    let owner_width = tooltip.owner_width;
    let (unchanged, existing_handle, other_handle, need_open) = store.update(cx, |s, _| {
        // Never draw a TopBar tooltip over an already-open SystemMenu, Control Center, or Launcher.
        if edge == TooltipEdge::TopBar
            && (s.system_menu_open || s.drawer_open || s.launcher_open)
        {
            return (true, None, None, false);
        }
        s.tooltip_generation = s.tooltip_generation.wrapping_add(1);
        let unchanged = s.active_tooltip.as_ref() == Some(&tooltip);
        s.active_tooltip = Some(tooltip);
        if !layer_shell_mode {
            return (unchanged, None, None, false);
        }
        let other = match edge {
            TooltipEdge::TopBar => s.tooltip_deck_handle.take(),
            TooltipEdge::BottomDeck => s.tooltip_top_handle.take(),
        };
        let (existing, need_open) = match edge {
            TooltipEdge::TopBar => {
                if let Some(h) = s.tooltip_top_handle {
                    (Some(h), false)
                } else if !s.tooltip_top_opening {
                    s.tooltip_top_opening = true;
                    (None, true)
                } else {
                    (None, false)
                }
            }
            TooltipEdge::BottomDeck => {
                if let Some(h) = s.tooltip_deck_handle {
                    (Some(h), false)
                } else if !s.tooltip_deck_opening {
                    s.tooltip_deck_opening = true;
                    (None, true)
                } else {
                    (None, false)
                }
            }
        };
        (unchanged, existing, other, need_open)
    });

    if let Some(handle) = other_handle {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    if let Some(handle) = existing_handle {
        if !unchanged {
            let _ = handle.update(cx, |_, _, cx| cx.notify());
        }
        return;
    }
    if !need_open {
        return;
    }

    let task = crate::tooltip::open_tooltip_layer(store.clone(), edge, owner_width, cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| {
        match task.await {
            Ok(handle) => {
                let keep = store_handle.update(cx, |s, _| {
                    match edge {
                        TooltipEdge::TopBar => s.tooltip_top_opening = false,
                        TooltipEdge::BottomDeck => s.tooltip_deck_opening = false,
                    }
                    let still_needed = s
                        .active_tooltip
                        .as_ref()
                        .is_some_and(|t| t.edge == edge);
                    if still_needed {
                        match edge {
                            TooltipEdge::TopBar => s.tooltip_top_handle = Some(handle),
                            TooltipEdge::BottomDeck => s.tooltip_deck_handle = Some(handle),
                        }
                    }
                    still_needed
                });
                if !keep {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            }
            Err(_) => {
                store_handle.update(cx, |s, _| match edge {
                    TooltipEdge::TopBar => s.tooltip_top_opening = false,
                    TooltipEdge::BottomDeck => s.tooltip_deck_opening = false,
                });
            }
        }
    })
    .detach();
}

/// Hide the floating tooltip after a short debounce so sliding smoothly across
/// adjacent TopBar or Dock icons reuses the open Vulkan tooltip window instead
/// of destroying and recreating a GPU device on every 5px gap.
pub fn hide_tooltip(store: &Entity<ShellStore>, id: &str, cx: &mut App) {
    let generation = store.update(cx, |s, _| {
        if s.active_tooltip.as_ref().is_some_and(|t| t.id == id) {
            s.tooltip_generation = s.tooltip_generation.wrapping_add(1);
            Some(s.tooltip_generation)
        } else {
            None
        }
    });
    let Some(expected_gen) = generation else {
        return;
    };
    let store_handle = store.clone();
    let expected_id = id.to_string();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        cx.update(|cx| {
            let still_matches = {
                let s = store_handle.read(cx);
                s.tooltip_generation == expected_gen
                    && s.active_tooltip
                        .as_ref()
                        .is_some_and(|t| t.id == expected_id)
            };
            if still_matches {
                clear_tooltip(&store_handle, cx);
            }
        });
    })
    .detach();
}

/// Immediately dismiss any floating tooltip overlay so it can never block pointer clicks.
pub fn clear_tooltip(store: &Entity<ShellStore>, cx: &mut App) {
    let (top, deck) = store.update(cx, |s, _| {
        s.tooltip_generation = s.tooltip_generation.wrapping_add(1);
        s.active_tooltip = None;
        (s.tooltip_top_handle.take(), s.tooltip_deck_handle.take())
    });
    if let Some(handle) = top {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    if let Some(handle) = deck {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

pub fn open_deck_context_menu(
    store: &Entity<ShellStore>,
    target: DeckMenuTarget,
    layer_shell_mode: bool,
    cx: &mut App,
) {
    clear_tooltip(store, cx);
    close_deck_context_menu(store, cx);
    let owner_width = target.owner_width;
    store.update(cx, |s, cx| {
        s.deck_menu_target = Some(target);
        cx.notify();
    });
    if !layer_shell_mode {
        return;
    }
    let task = crate::deck_menu::open_deck_menu_layer(store.clone(), owner_width, cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            let keep = store_handle.update(cx, |s, _| {
                if s.deck_menu_target.is_some() {
                    s.deck_menu_handle = Some(handle);
                    true
                } else {
                    false
                }
            });
            if !keep {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        }
    })
    .detach();
}

pub fn close_transient_overlays(store: &Entity<ShellStore>, cx: &mut App) {
    clear_tooltip(store, cx);
    let (sys_handle, drawer_handle) = store.update(cx, |s, cx| {
        let mut changed = false;
        let sys = if s.system_menu_open || s.system_menu_handle.is_some() {
            s.system_menu_open = false;
            changed = true;
            s.system_menu_handle.take()
        } else {
            None
        };
        let drawer = if s.drawer_open || s.drawer_handle.is_some() {
            s.drawer_open = false;
            changed = true;
            s.drawer_handle.take()
        } else {
            None
        };
        if changed {
            s.touch_overlay();
            cx.notify();
        }
        (sys, drawer)
    });
    if let Some(h) = sys_handle {
        let _ = h.update(cx, |_, window, _| window.remove_window());
    }
    if let Some(h) = drawer_handle {
        let _ = h.update(cx, |_, window, _| window.remove_window());
    }
    close_deck_context_menu(store, cx);
}

pub fn close_deck_context_menu(store: &Entity<ShellStore>, cx: &mut App) {
    let handle = store.update(cx, |s, cx| {
        let had = s.deck_menu_target.take().is_some();
        let h = s.deck_menu_handle.take();
        if had || h.is_some() {
            cx.notify();
        }
        h
    });
    if let Some(h) = handle {
        let _ = h.update(cx, |_, window, _| window.remove_window());
    }
}

fn take_desktop_screenshot() -> Result<PathBuf, String> {
    use gio::prelude::*;
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .map_err(|e| format!("D-Bus 连接失败: {e}"))?;
    let proxy = gio::DBusProxy::new_sync(
        &bus,
        gio::DBusProxyFlags::NONE,
        None,
        Some("org.freedesktop.impl.portal.desktop.cosmic"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.impl.portal.Screenshot",
        gio::Cancellable::NONE,
    )
    .map_err(|e| format!("Portal 不可用: {e}"))?;

    let mut opts = std::collections::HashMap::<String, gio::glib::Variant>::new();
    opts.insert("interactive".into(), false.to_variant());
    let params = (
        "/org/freedesktop/portal/desktop/request/tandem/screenshot",
        "tandem-shell",
        "",
        opts,
    )
        .to_variant();
    let reply = proxy
        .call_sync(
            "Screenshot",
            Some(&params),
            gio::DBusCallFlags::NONE,
            10_000,
            gio::Cancellable::NONE,
        )
        .map_err(|e| format!("截屏调用失败: {e}"))?;

    let (code, map): (u32, std::collections::HashMap<String, gio::glib::Variant>) =
        gio::glib::Variant::get(&reply).ok_or_else(|| "截屏返回格式异常".to_string())?;
    if code != 0 {
        return Err("截屏已取消或失败".into());
    }
    let uri = map
        .get("uri")
        .and_then(|v| v.str())
        .ok_or_else(|| "未返回截屏文件路径".to_string())?;
    let src_path = uri.strip_prefix("file://").unwrap_or(uri);
    let src_path = src_path.trim_start_matches("//");
    let src_full = if src_path.starts_with('/') {
        PathBuf::from(src_path)
    } else {
        PathBuf::from(format!("/{src_path}"))
    };

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let dir = home.join("Pictures/Screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建截屏目录失败: {e}"))?;
    let stamp = gio::glib::DateTime::now_local()
        .and_then(|dt| dt.format("%Y%m%d-%H%M%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "shot".into());
    let dst = dir.join(format!("tandem-{stamp}.png"));
    std::fs::copy(&src_full, &dst).map_err(|e| format!("保存截屏失败: {e}"))?;
    let _ = std::fs::remove_file(&src_full);
    Ok(dst)
}

fn is_tray_resident_app(app_id_lower: &str, title_lower: &str, tray_items: &[TrayItem]) -> bool {
    const RESIDENT_PATTERNS: &[&str] = &[
        "deskflow",
        "rustdesk",
        "fcitx",
        "flclash",
        "clash",
        "xdg-desktop-portal",
        "polkit",
        "nm-applet",
        "blueman",
    ];
    if RESIDENT_PATTERNS
        .iter()
        .any(|p| app_id_lower.contains(p) || title_lower.contains(p))
    {
        return true;
    }
    tray_items.iter().any(|item| {
        let tid = item.id.trim().to_ascii_lowercase();
        let ttitle = item.title.trim().to_ascii_lowercase();
        (!tid.is_empty() && tid.len() >= 3 && (app_id_lower.contains(&tid) || title_lower.contains(&tid)))
            || (!ttitle.is_empty()
                && ttitle.len() >= 3
                && (app_id_lower.contains(&ttitle) || title_lower.contains(&ttitle)))
    })
}

fn cosmic_active_hint_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("cosmic/com.system76.CosmicComp/v1/active_hint")
}

fn read_cosmic_active_hint() -> bool {
    std::fs::read_to_string(cosmic_active_hint_path())
        .ok()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"))
}

/// Keeps `tandem-compositor` SSD titlebars in sync with TandemOS Light/Dark themes.
fn sync_cosmic_theme_mode(dark: bool) {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("cosmic/com.system76.CosmicTheme.Mode/v1");
    let _ = std::fs::create_dir_all(&base);
    let _ = std::fs::write(base.join("is_dark"), if dark { "true\n" } else { "false\n" });
}

/// Harmonizes `foot` terminal appearance (light porcelain / warm ivory / smoked
/// obsidian, JetBrains Mono font, generous padding, beam cursor) with the active
/// TandemOS theme so terminal windows feel native to the desktop.
fn sync_foot_theme(theme: DesktopTheme) {
    let foot_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("foot");
    let _ = std::fs::create_dir_all(&foot_dir);

    let (bg, fg, sel_bg, sel_fg, dark) = match theme {
        DesktopTheme::DaylightPorcelain => ("f8fafd", "141821", "3b82f6", "ffffff", false),
        DesktopTheme::FrostSilver => ("f8f9fb", "16181d", "475569", "ffffff", false),
        DesktopTheme::WarmAlabaster => ("fdfaf4", "221c16", "c26d27", "ffffff", false),
        DesktopTheme::BlossomMist => ("fdf8fb", "22161e", "c44988", "ffffff", false),
        DesktopTheme::CeladonJade => ("f5fcf9", "13201c", "158668", "ffffff", false),
        DesktopTheme::ObsidianPrism => ("0f1524", "e8eefc", "4f7dff", "ffffff", true),
    };

    let palette = if dark {
        "regular0=1e293b\n\
         regular1=fb7185\n\
         regular2=34d399\n\
         regular3=fbbf24\n\
         regular4=60a5fa\n\
         regular5=c084fc\n\
         regular6=22d3ee\n\
         regular7=cbd5e1\n\n\
         bright0=64748b\n\
         bright1=fda4af\n\
         bright2=6ee7b7\n\
         bright3=fde68a\n\
         bright4=93c5fd\n\
         bright5=d8b4fe\n\
         bright6=67e8f9\n\
         bright7=f8fafc\n"
    } else {
        "regular0=1e293b\n\
         regular1=be123c\n\
         regular2=047857\n\
         regular3=b45309\n\
         regular4=2563eb\n\
         regular5=6d28d9\n\
         regular6=0369a1\n\
         regular7=cbd5e1\n\n\
         bright0=64748b\n\
         bright1=e11d48\n\
         bright2=059669\n\
         bright3=d97706\n\
         bright4=3b82f6\n\
         bright5=7c3aed\n\
         bright6=0284c7\n\
         bright7=ffffff\n"
    };

    let content = format!(
        "# AUTO-SYNCED by TandemOS Shell ({})\n\
         [main]\n\
         font=JetBrains Mono:size=11,Noto Sans Mono CJK SC:size=11\n\
         pad=14x12 center\n\
         dpi-aware=yes\n\
         term=xterm-256color\n\n\
         [cursor]\n\
         style=beam\n\
         blink=yes\n\n\
         [colors]\n\
         alpha=0.92\n\
         background={bg}\n\
         foreground={fg}\n\
         selection-background={sel_bg}\n\
         selection-foreground={sel_fg}\n\n\
         {palette}",
        theme.name(),
    );
    let _ = std::fs::write(foot_dir.join("foot.ini"), content);
}

/// Keeps the SDDM Liquid Glass greeter (`tandem-glass`) synchronized with the
/// active desktop theme whenever `theme.conf.user` is writable by the session user.
fn sync_lock_theme(theme: DesktopTheme) {
    let path = std::path::Path::new("/usr/share/sddm/themes/tandem-glass/theme.conf.user");
    let content = format!("[General]\nTheme={}\n", theme.id());
    let _ = std::fs::write(path, content);
}

fn format_topbar_clock() -> String {
    let Some(dt) = gio::glib::DateTime::now_local().ok() else {
        return "12月31日 周四  12:00".into();
    };
    let wd = match dt.day_of_week() {
        1 => "周一",
        2 => "周二",
        3 => "周三",
        4 => "周四",
        5 => "周五",
        6 => "周六",
        _ => "周日",
    };
    let hm = dt
        .format("%H:%M")
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "12:00".into());
    format!("{}月{}日 {wd}  {hm}", dt.month(), dt.day_of_month())
}

fn format_date_tooltip() -> String {
    let weekday = gio::glib::DateTime::now_local()
        .map(|dt| match dt.day_of_week() {
            1 => "星期一",
            2 => "星期二",
            3 => "星期三",
            4 => "星期四",
            5 => "星期五",
            6 => "星期六",
            _ => "星期日",
        })
        .unwrap_or("星期一");
    gio::glib::DateTime::now_local()
        .and_then(|dt| dt.format(&format!("%Y 年 %m 月 %d 日 · {weekday}")))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "TandemOS".into())
}
