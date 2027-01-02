//! Native `org.freedesktop.Notifications` D-Bus notification daemon and store.
//!
//! Runs a real Freedesktop Notification server on the user session D-Bus using
//! `gio` (`GLib` MainLoop on a background thread) so `notify-send`, Chromium,
//! Antigravity, and system services deliver live toasts and grouped history
//! directly into `tandem-shell` without external daemons (`mako`/`dunst`).

use gio::{
    BusNameOwnerFlags, BusType, Cancellable, DBusNodeInfo,
    glib::{self, variant::ToVariant},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const NOTIFICATIONS_XML: &str = r#"
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="GetCapabilities">
      <arg name="capabilities" type="as" direction="out"/>
    </method>
    <method name="Notify">
      <arg name="app_name" type="s" direction="in"/>
      <arg name="replaces_id" type="u" direction="in"/>
      <arg name="app_icon" type="s" direction="in"/>
      <arg name="summary" type="s" direction="in"/>
      <arg name="body" type="s" direction="in"/>
      <arg name="actions" type="as" direction="in"/>
      <arg name="hints" type="a{sv}" direction="in"/>
      <arg name="expire_timeout" type="i" direction="in"/>
      <arg name="id" type="u" direction="out"/>
    </method>
    <method name="CloseNotification">
      <arg name="id" type="u" direction="in"/>
    </method>
    <method name="GetServerInformation">
      <arg name="name" type="s" direction="out"/>
      <arg name="vendor" type="s" direction="out"/>
      <arg name="version" type="s" direction="out"/>
      <arg name="spec_version" type="s" direction="out"/>
    </method>
    <signal name="NotificationClosed">
      <arg name="id" type="u"/>
      <arg name="reason" type="u"/>
    </signal>
    <signal name="ActionInvoked">
      <arg name="id" type="u"/>
      <arg name="action_key" type="s"/>
    </signal>
  </interface>
</node>
"#;

const MAX_HISTORY: usize = 64;
const DEFAULT_TOAST_MS: u64 = 5_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopNotification {
    pub id: u32,
    pub app_name: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub urgency: u8,
    pub timestamp_secs: u64,
    pub toast_until: Option<Instant>,
    pub dismissed: bool,
}

#[derive(Clone, Debug)]
pub struct NotificationGroup {
    pub app_name: String,
    pub items: Vec<DesktopNotification>,
}

#[derive(Clone, Default)]
pub struct NotificationStore {
    inner: Arc<Mutex<StoreInner>>,
}

struct StoreInner {
    next_id: u32,
    items: Vec<DesktopNotification>,
    do_not_disturb: bool,
    revision: u64,
}

impl Default for StoreInner {
    fn default() -> Self {
        Self {
            next_id: 1,
            items: Vec::new(),
            do_not_disturb: false,
            revision: 0,
        }
    }
}

impl NotificationStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn revision(&self) -> u64 {
        self.inner.lock().map(|g| g.revision).unwrap_or(0)
    }

    pub fn do_not_disturb(&self) -> bool {
        self.inner.lock().map(|g| g.do_not_disturb).unwrap_or(false)
    }

    pub fn set_do_not_disturb(&self, enabled: bool) {
        if let Ok(mut g) = self.inner.lock() {
            g.do_not_disturb = enabled;
            g.revision += 1;
        }
    }

    /// Convenience helper for local shell notifications (e.g. screenshot saved).
    pub fn push_local(&self, app_name: &str, summary: &str, body: &str) -> u32 {
        self.push_notification(
            app_name.to_string(),
            0,
            String::new(),
            summary.to_string(),
            body.to_string(),
            1,
            4_500,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_notification(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        urgency: u8,
        expire_timeout_ms: i32,
    ) -> u32 {
        let Ok(mut g) = self.inner.lock() else {
            return 1;
        };
        let id = if replaces_id > 0 {
            replaces_id
        } else {
            let assigned = g.next_id;
            g.next_id = g.next_id.wrapping_add(1).max(1);
            assigned
        };
        let app = if app_name.trim().is_empty() {
            "System".to_string()
        } else {
            app_name
        };
        let duration_ms = if expire_timeout_ms == 0 {
            None
        } else if expire_timeout_ms > 0 {
            Some((expire_timeout_ms as u64).clamp(1_500, 30_000))
        } else {
            Some(DEFAULT_TOAST_MS)
        };
        let toast_until = if g.do_not_disturb && urgency < 2 {
            None
        } else {
            duration_ms.map(|ms| Instant::now() + Duration::from_millis(ms))
        };
        let timestamp_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());

        g.items.retain(|n| n.id != id);
        g.items.insert(
            0,
            DesktopNotification {
                id,
                app_name: app,
                app_icon,
                summary,
                body,
                urgency,
                timestamp_secs,
                toast_until,
                dismissed: false,
            },
        );
        if g.items.len() > MAX_HISTORY {
            g.items.truncate(MAX_HISTORY);
        }
        g.revision += 1;
        id
    }

    pub fn close(&self, id: u32) {
        if let Ok(mut g) = self.inner.lock() {
            let before = g.items.len();
            g.items.retain(|n| n.id != id);
            if g.items.len() != before {
                g.revision += 1;
            }
        }
    }

    pub fn dismiss_toast(&self, id: u32) {
        if let Ok(mut g) = self.inner.lock()
            && let Some(item) = g.items.iter_mut().find(|n| n.id == id)
        {
            item.toast_until = None;
            g.revision += 1;
        }
    }

    pub fn clear_all(&self) {
        if let Ok(mut g) = self.inner.lock()
            && !g.items.is_empty()
        {
            g.items.clear();
            g.revision += 1;
        }
    }

    pub fn active_toasts(&self) -> Vec<DesktopNotification> {
        let now = Instant::now();
        self.inner
            .lock()
            .map(|g| {
                g.items
                    .iter()
                    .filter(|n| n.toast_until.is_some_and(|until| until > now))
                    .take(4)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn grouped_history(&self) -> Vec<NotificationGroup> {
        let Ok(g) = self.inner.lock() else {
            return Vec::new();
        };
        let mut by_app: BTreeMap<String, Vec<DesktopNotification>> = BTreeMap::new();
        for item in &g.items {
            by_app
                .entry(item.app_name.clone())
                .or_default()
                .push(item.clone());
        }
        let mut groups: Vec<NotificationGroup> = by_app
            .into_iter()
            .map(|(app_name, items)| NotificationGroup { app_name, items })
            .collect();
        groups.sort_by(|a, b| {
            let ta = a.items.first().map_or(0, |n| n.timestamp_secs);
            let tb = b.items.first().map_or(0, |n| n.timestamp_secs);
            tb.cmp(&ta)
        });
        groups
    }

    pub fn total_count(&self) -> usize {
        self.inner.lock().map(|g| g.items.len()).unwrap_or(0)
    }

    /// Start the `org.freedesktop.Notifications` D-Bus service on a dedicated
    /// GLib MainLoop thread. Silently degrades if no session bus is available.
    pub fn spawn_dbus_daemon(&self) {
        let store = self.clone();
        let _ = thread::Builder::new()
            .name("tandem-notify-dbus".into())
            .spawn(move || {
                let ctx = glib::MainContext::new();
                let _ = ctx.with_thread_default(|| {
                    let Ok(conn) = gio::bus_get_sync(BusType::Session, Cancellable::NONE) else {
                        return;
                    };
                    let Ok(node_info) = DBusNodeInfo::for_xml(NOTIFICATIONS_XML) else {
                        return;
                    };
                    let Some(iface_info) =
                        node_info.lookup_interface("org.freedesktop.Notifications")
                    else {
                        return;
                    };
                    let store_for_calls = store.clone();
                    let _reg = conn
                        .register_object("/org/freedesktop/Notifications", &iface_info)
                        .method_call(move |conn, _sender, _path, _iface, method, params, inv| {
                            match method {
                                "GetCapabilities" => {
                                    let caps: &[&str] =
                                        &["body", "actions", "persistence", "icon-static"];
                                    let reply = (caps,).to_variant();
                                    inv.return_value(Some(&reply));
                                }
                                "GetServerInformation" => {
                                    let reply =
                                        ("TandemOS Notifications", "TandemOS", "0.1.0", "1.2")
                                            .to_variant();
                                    inv.return_value(Some(&reply));
                                }
                                "Notify" => {
                                    let app_name = params
                                        .child_value(0)
                                        .str()
                                        .unwrap_or_default()
                                        .to_string();
                                    let replaces_id =
                                        params.child_value(1).get::<u32>().unwrap_or(0);
                                    let app_icon = params
                                        .child_value(2)
                                        .str()
                                        .unwrap_or_default()
                                        .to_string();
                                    let summary = params
                                        .child_value(3)
                                        .str()
                                        .unwrap_or_default()
                                        .to_string();
                                    let body = params
                                        .child_value(4)
                                        .str()
                                        .unwrap_or_default()
                                        .to_string();
                                    let hints = params.child_value(6);
                                    let urgency = extract_urgency(&hints);
                                    let timeout = params.child_value(7).get::<i32>().unwrap_or(-1);
                                    let id = store_for_calls.push_notification(
                                        app_name,
                                        replaces_id,
                                        app_icon,
                                        summary,
                                        body,
                                        urgency,
                                        timeout,
                                    );
                                    inv.return_value(Some(&(id,).to_variant()));
                                }
                                "CloseNotification" => {
                                    let id = params.child_value(0).get::<u32>().unwrap_or(0);
                                    store_for_calls.close(id);
                                    let _ = conn.emit_signal(
                                        None,
                                        "/org/freedesktop/Notifications",
                                        "org.freedesktop.Notifications",
                                        "NotificationClosed",
                                        Some(&(id, 3u32).to_variant()),
                                    );
                                    inv.return_value(None);
                                }
                                _ => {
                                    inv.return_error(
                                        gio::DBusError::UnknownMethod,
                                        "Unknown method",
                                    );
                                }
                            }
                        })
                        .build();

                    let _owner = gio::bus_own_name_on_connection(
                        &conn,
                        "org.freedesktop.Notifications",
                        BusNameOwnerFlags::ALLOW_REPLACEMENT,
                        |_, _| {},
                        |_, _| {},
                    );

                    let main_loop = glib::MainLoop::new(Some(&ctx), false);
                    main_loop.run();
                });
            });
    }
}

fn extract_urgency(hints: &glib::Variant) -> u8 {
    for i in 0..hints.n_children() {
        let entry = hints.child_value(i);
        if entry.n_children() >= 2
            && entry.child_value(0).str() == Some("urgency")
        {
            let val = entry.child_value(1);
            let inner = val.as_variant().unwrap_or(val);
            if let Some(byte) = inner.get::<u8>() {
                return byte;
            }
            if let Some(int) = inner.get::<i32>() {
                return int.clamp(0, 2) as u8;
            }
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_replaces_and_respects_do_not_disturb() {
        let store = NotificationStore::new();
        let id1 = store.push_notification(
            "Chrome".into(),
            0,
            "google-chrome".into(),
            "Download Complete".into(),
            "tandem.iso".into(),
            1,
            5000,
        );
        let id2 = store.push_notification(
            "System".into(),
            0,
            String::new(),
            "Battery Full".into(),
            "100%".into(),
            1,
            5000,
        );
        assert_ne!(id1, id2);
        assert_eq!(store.active_toasts().len(), 2);
        assert_eq!(store.grouped_history().len(), 2);

        // Replace existing notification
        let replaced = store.push_notification(
            "Chrome".into(),
            id1,
            "google-chrome".into(),
            "Download Verified".into(),
            "SHA256 OK".into(),
            1,
            5000,
        );
        assert_eq!(replaced, id1);
        assert_eq!(store.total_count(), 2);

        // Do not disturb suppresses normal toasts but keeps critical & history
        store.set_do_not_disturb(true);
        store.push_notification(
            "Mail".into(),
            0,
            String::new(),
            "Quiet".into(),
            "Body".into(),
            1,
            5000,
        );
        assert_eq!(store.total_count(), 3);
        assert_eq!(store.active_toasts().len(), 2);

        store.close(id2);
        assert_eq!(store.total_count(), 2);
        store.clear_all();
        assert_eq!(store.total_count(), 0);
    }
}
