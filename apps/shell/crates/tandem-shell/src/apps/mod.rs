//! First-party built-in TandemOS GPUI applications registry & window lifecycle.

pub mod archive;
pub mod assistant;
pub mod audit;
pub mod capture;
pub mod clock;
pub mod common;
pub mod disks;
pub mod editor;
pub mod keyring;
pub mod models;
pub mod monitor;
pub mod preview;
pub mod software;
pub mod tasks;
pub mod videos;

use crate::state::{ShellStore, open_files_window, open_settings_window};
use gpui::{AnyWindowHandle, App, Entity, WindowHandle};
use tandem_core::catalog;

/// Resolve a short CLI alias (e.g. `"software"`, `"monitor"`, `"ai"`) or desktop ID
/// to a canonical built-in desktop ID.
pub fn resolve_builtin_alias(input: &str) -> Option<&'static str> {
    match input.trim().to_ascii_lowercase().as_str() {
        "files" | "tandem-files.desktop" => Some(catalog::FILES_ID),
        "settings" | "tandem-settings.desktop" => Some(catalog::SETTINGS_ID),
        "software" | "store" | "tandem-software.desktop" => Some(catalog::SOFTWARE_ID),
        "monitor" | "system-monitor" | "tandem-monitor.desktop" => Some(catalog::MONITOR_ID),
        "capture" | "screenshot" | "tandem-capture.desktop" => Some(catalog::CAPTURE_ID),
        "disks" | "storage" | "tandem-disks.desktop" => Some(catalog::DISKS_ID),
        "archive" | "zip" | "tandem-archive.desktop" => Some(catalog::ARCHIVE_ID),
        "keyring" | "passwords" | "keys" | "tandem-keyring.desktop" => Some(catalog::KEYRING_ID),
        "preview" | "pdf" | "tandem-preview.desktop" => Some(catalog::PREVIEW_ID),
        "videos" | "video" | "tandem-videos.desktop" => Some(catalog::VIDEOS_ID),
        "editor" | "text" | "tandem-editor.desktop" => Some(catalog::EDITOR_ID),
        "tasks" | "todo" | "reminders" | "tandem-tasks.desktop" => Some(catalog::TASKS_ID),
        "clock" | "timer" | "focus" | "tandem-clock.desktop" => Some(catalog::CLOCK_ID),
        "assistant" | "ai" | "tandem-assistant.desktop" => Some(catalog::ASSISTANT_ID),
        "audit" | "permissions" | "privacy" | "tandem-audit.desktop" => Some(catalog::AUDIT_ID),
        "models" | "model" | "llm" | "tandem-models.desktop" => Some(catalog::MODELS_ID),
        _ => None,
    }
}

type OpenAppFn<V> = fn(Entity<ShellStore>, &mut App) -> gpui::Task<anyhow::Result<WindowHandle<V>>>;

fn spawn_or_activate<V: gpui::Render + 'static>(
    desktop_id: &'static str,
    store: &Entity<ShellStore>,
    open_fn: OpenAppFn<V>,
    cx: &mut App,
) {
    if let Some(existing) = store.read(cx).builtin_windows.get(desktop_id).copied() {
        if existing.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
        store.update(cx, |s, _| {
            s.builtin_windows.remove(desktop_id);
        });
    }
    let task = open_fn(store.clone(), cx);
    let store_handle = store.clone();
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            let any_handle: AnyWindowHandle = handle.into();
            store_handle.update(cx, |s, cx| {
                s.builtin_windows.insert(desktop_id.to_string(), any_handle);
                cx.notify();
            });
        }
    })
    .detach();
}

/// Open or focus a built-in TandemOS application by desktop ID.
/// Returns `true` if handled as a built-in app, `false` otherwise.
pub fn open_builtin_app(app_id: &str, store: &Entity<ShellStore>, cx: &mut App) -> bool {
    match app_id {
        catalog::FILES_ID => {
            open_files_window(store, cx);
            true
        }
        catalog::SETTINGS_ID => {
            open_settings_window(store, cx);
            true
        }
        catalog::SOFTWARE_ID => {
            spawn_or_activate(catalog::SOFTWARE_ID, store, software::open_software_app, cx);
            true
        }
        catalog::MONITOR_ID => {
            spawn_or_activate(catalog::MONITOR_ID, store, monitor::open_monitor_app, cx);
            true
        }
        catalog::CAPTURE_ID => {
            spawn_or_activate(catalog::CAPTURE_ID, store, capture::open_capture_app, cx);
            true
        }
        catalog::DISKS_ID => {
            spawn_or_activate(catalog::DISKS_ID, store, disks::open_disks_app, cx);
            true
        }
        catalog::ARCHIVE_ID => {
            spawn_or_activate(catalog::ARCHIVE_ID, store, archive::open_archive_app, cx);
            true
        }
        catalog::KEYRING_ID => {
            spawn_or_activate(catalog::KEYRING_ID, store, keyring::open_keyring_app, cx);
            true
        }
        catalog::PREVIEW_ID => {
            spawn_or_activate(catalog::PREVIEW_ID, store, preview::open_preview_app, cx);
            true
        }
        catalog::VIDEOS_ID => {
            spawn_or_activate(catalog::VIDEOS_ID, store, videos::open_videos_app, cx);
            true
        }
        catalog::EDITOR_ID => {
            spawn_or_activate(catalog::EDITOR_ID, store, editor::open_editor_app, cx);
            true
        }
        catalog::TASKS_ID => {
            spawn_or_activate(catalog::TASKS_ID, store, tasks::open_tasks_app, cx);
            true
        }
        catalog::CLOCK_ID => {
            spawn_or_activate(catalog::CLOCK_ID, store, clock::open_clock_app, cx);
            true
        }
        catalog::ASSISTANT_ID => {
            spawn_or_activate(catalog::ASSISTANT_ID, store, assistant::open_assistant_app, cx);
            true
        }
        catalog::AUDIT_ID => {
            spawn_or_activate(catalog::AUDIT_ID, store, audit::open_audit_app, cx);
            true
        }
        catalog::MODELS_ID => {
            spawn_or_activate(catalog::MODELS_ID, store, models::open_models_app, cx);
            true
        }
        _ => false,
    }
}

/// Close a running built-in application window if open.
pub fn close_builtin_app(app_id: &str, store: &Entity<ShellStore>, cx: &mut App) -> bool {
    if app_id == catalog::FILES_ID {
        let handle = store.update(cx, |s, cx| {
            cx.notify();
            s.files_handle.take()
        });
        if let Some(h) = handle {
            let _ = h.update(cx, |_, window, _| window.remove_window());
        }
        return true;
    }
    if app_id == catalog::SETTINGS_ID {
        let handle = store.update(cx, |s, cx| {
            cx.notify();
            s.settings_handle.take()
        });
        if let Some(h) = handle {
            let _ = h.update(cx, |_, window, _| window.remove_window());
        }
        return true;
    }
    if let Some(handle) = store.update(cx, |s, cx| {
        cx.notify();
        s.builtin_windows.remove(app_id)
    }) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
        return true;
    }
    false
}
