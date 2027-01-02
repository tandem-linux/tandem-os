//! Native SNI System Tray host (`org.kde.StatusNotifierWatcher` D-Bus service).
//!
//! Converges resident tray apps (WeChat, FlClash, Docker, fcitx5, etc.) into
//! the TandemOS Top Bar tray popover and supports click activation without
//! XEmbed or external tray utilities.

use gio::{
    BusNameOwnerFlags, BusType, Cancellable, DBusCallFlags, DBusConnection, DBusNodeInfo,
    glib::{self, variant::ToVariant},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
};

const WATCHER_XML: &str = r#"
<node>
  <interface name="org.kde.StatusNotifierWatcher">
    <method name="RegisterStatusNotifierItem">
      <arg name="service" type="s" direction="in"/>
    </method>
    <method name="RegisterStatusNotifierHost">
      <arg name="service" type="s" direction="in"/>
    </method>
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <property name="ProtocolVersion" type="i" access="read"/>
    <signal name="StatusNotifierItemRegistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierItemUnregistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierHostRegistered"/>
  </interface>
</node>
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayItem {
    /// Canonical `bus_name/object_path` key (e.g. `:1.58/StatusNotifierItem`).
    pub key: String,
    pub bus_name: String,
    pub object_path: String,
    pub id: String,
    pub title: String,
    pub icon_name: String,
    pub status: String,
}

impl TrayItem {
    /// Resolve this SNI item's icon to a local file path (direct file path,
    /// hicolor/Adwaita symbolic icon, or freedesktop icon theme lookup).
    pub fn icon_path(&self) -> Option<PathBuf> {
        let name = self.icon_name.trim();
        if !name.is_empty() {
            let direct = Path::new(name);
            if direct.is_file() {
                return Some(direct.to_path_buf());
            }
            for candidate in [
                format!("/usr/share/icons/hicolor/symbolic/apps/{name}.svg"),
                format!("/usr/share/icons/Adwaita/symbolic/apps/{name}.svg"),
                format!("/usr/share/icons/Adwaita/symbolic/status/{name}.svg"),
                format!("/usr/share/icons/hicolor/scalable/apps/{name}.svg"),
                format!("/usr/share/icons/hicolor/256x256/apps/{name}.png"),
                format!("/usr/share/icons/hicolor/512x512/apps/{name}.png"),
            ] {
                let p = Path::new(&candidate);
                if p.is_file() {
                    return Some(p.to_path_buf());
                }
            }
            if let Some(found) = freedesktop_icons::lookup(name)
                .with_size(32)
                .with_theme("Adwaita")
                .with_cache()
                .find()
                .or_else(|| freedesktop_icons::lookup(name).with_size(32).with_cache().find())
            {
                return Some(found);
            }
        }
        let fallback = self.title.trim().to_ascii_lowercase();
        if !fallback.is_empty() {
            for candidate in [
                format!("/usr/share/icons/hicolor/scalable/apps/{fallback}.svg"),
                format!("/usr/share/icons/hicolor/256x256/apps/{fallback}.png"),
            ] {
                let p = Path::new(&candidate);
                if p.is_file() {
                    return Some(p.to_path_buf());
                }
            }
        }
        None
    }
}

#[derive(Clone, Default)]
pub struct TrayStore {
    inner: Arc<Mutex<TrayInner>>,
}

#[derive(Default)]
struct TrayInner {
    items: Vec<TrayItem>,
    revision: u64,
}

impl TrayStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> Vec<TrayItem> {
        self.inner
            .lock()
            .map(|g| g.items.clone())
            .unwrap_or_default()
    }

    pub fn revision(&self) -> u64 {
        self.inner.lock().map(|g| g.revision).unwrap_or(0)
    }

    pub fn upsert(&self, item: TrayItem) {
        if let Ok(mut g) = self.inner.lock() {
            if let Some(slot) = g.items.iter_mut().find(|x| x.key == item.key) {
                *slot = item;
            } else {
                g.items.push(item);
            }
            g.revision += 1;
        }
    }

    pub fn remove_by_bus(&self, bus_name: &str) {
        if let Ok(mut g) = self.inner.lock() {
            let before = g.items.len();
            g.items.retain(|x| x.bus_name != bus_name);
            if g.items.len() != before {
                g.revision += 1;
            }
        }
    }

    pub fn registered_keys(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|g| g.items.iter().map(|i| i.key.clone()).collect())
            .unwrap_or_default()
    }

    /// Start the `org.kde.StatusNotifierWatcher` D-Bus daemon on a background thread.
    pub fn spawn_dbus_watcher(&self) {
        let store = self.clone();
        let _ = thread::Builder::new()
            .name("tandem-sni-watcher".into())
            .spawn(move || {
                let ctx = glib::MainContext::new();
                let _ = ctx.with_thread_default(|| {
                    let Ok(conn) = gio::bus_get_sync(BusType::Session, Cancellable::NONE) else {
                        return;
                    };
                    let Ok(node_info) = DBusNodeInfo::for_xml(WATCHER_XML) else {
                        return;
                    };
                    let Some(iface_info) =
                        node_info.lookup_interface("org.kde.StatusNotifierWatcher")
                    else {
                        return;
                    };

                    let store_calls = store.clone();
                    let store_props = store.clone();
                    let _reg = conn
                        .register_object("/StatusNotifierWatcher", &iface_info)
                        .method_call(move |conn, sender, _path, _iface, method, params, inv| {
                            match method {
                                "RegisterStatusNotifierItem" => {
                                    let raw = params
                                        .child_value(0)
                                        .str()
                                        .unwrap_or_default()
                                        .to_string();
                                    let (bus_name, object_path) =
                                        normalize_sni_target(sender.unwrap_or_default(), &raw);
                                    if !bus_name.is_empty() {
                                        let key = format!("{bus_name}{object_path}");
                                        let item = fetch_item_props(&conn, &bus_name, &object_path)
                                            .unwrap_or_else(|| TrayItem {
                                                key: key.clone(),
                                                bus_name: bus_name.clone(),
                                                object_path: object_path.clone(),
                                                id: bus_name.clone(),
                                                title: bus_name.clone(),
                                                icon_name: String::new(),
                                                status: "Active".into(),
                                            });
                                        store_calls.upsert(item);
                                        let _ = conn.emit_signal(
                                            None,
                                            "/StatusNotifierWatcher",
                                            "org.kde.StatusNotifierWatcher",
                                            "StatusNotifierItemRegistered",
                                            Some(&(key,).to_variant()),
                                        );
                                    }
                                    inv.return_value(None);
                                }
                                "RegisterStatusNotifierHost" => {
                                    let _ = conn.emit_signal(
                                        None,
                                        "/StatusNotifierWatcher",
                                        "org.kde.StatusNotifierWatcher",
                                        "StatusNotifierHostRegistered",
                                        None,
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
                        .property(move |_conn, _sender, _path, _iface, prop| match prop {
                            "RegisteredStatusNotifierItems" => {
                                let keys = store_props.registered_keys();
                                keys.to_variant()
                            }
                            "IsStatusNotifierHostRegistered" => true.to_variant(),
                            "ProtocolVersion" => 0i32.to_variant(),
                            _ => "".to_variant(),
                        })
                        .build();

                    // Clean up vanished tray apps via NameOwnerChanged
                    let store_vanish = store.clone();
                    let conn_signal = conn.clone();
                    let _sub = conn.subscribe_to_signal(
                        Some("org.freedesktop.DBus"),
                        Some("org.freedesktop.DBus"),
                        Some("NameOwnerChanged"),
                        Some("/org/freedesktop/DBus"),
                        None,
                        gio::DBusSignalFlags::NONE,
                        move |signal| {
                            let name = signal
                                .parameters
                                .child_value(0)
                                .str()
                                .unwrap_or_default()
                                .to_string();
                            let new_owner_val = signal.parameters.child_value(2);
                            let new_owner = new_owner_val.str().unwrap_or_default();
                            if new_owner.is_empty() && !name.is_empty() {
                                let before = store_vanish.registered_keys();
                                store_vanish.remove_by_bus(&name);
                                let after = store_vanish.registered_keys();
                                for removed in before.into_iter().filter(|k| !after.contains(k)) {
                                    let _ = conn_signal.emit_signal(
                                        None,
                                        "/StatusNotifierWatcher",
                                        "org.kde.StatusNotifierWatcher",
                                        "StatusNotifierItemUnregistered",
                                        Some(&(removed,).to_variant()),
                                    );
                                }
                            }
                        },
                    );

                    let _owner = gio::bus_own_name_on_connection(
                        &conn,
                        "org.kde.StatusNotifierWatcher",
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

pub fn activate_tray_item(item: &TrayItem, x: i32, y: i32) -> Result<(), String> {
    let conn = gio::bus_get_sync(BusType::Session, Cancellable::NONE)
        .map_err(|e| format!("无法连接会话总线: {e}"))?;
    conn.call_sync(
        Some(item.bus_name.as_str()),
        &item.object_path,
        "org.kde.StatusNotifierItem",
        "Activate",
        Some(&(x, y).to_variant()),
        None,
        DBusCallFlags::NONE,
        600,
        Cancellable::NONE,
    )
    .map(|_| ())
    .map_err(|e| format!("激活托盘项失败: {e}"))
}

pub fn normalize_sni_target(sender: &str, service: &str) -> (String, String) {
    let trimmed = service.trim();
    if trimmed.starts_with('/') {
        (sender.to_string(), trimmed.to_string())
    } else if let Some(slash) = trimmed.find('/') {
        (
            trimmed[..slash].to_string(),
            trimmed[slash..].to_string(),
        )
    } else if trimmed.is_empty() {
        (sender.to_string(), "/StatusNotifierItem".to_string())
    } else {
        (trimmed.to_string(), "/StatusNotifierItem".to_string())
    }
}

fn fetch_item_props(conn: &DBusConnection, bus_name: &str, object_path: &str) -> Option<TrayItem> {
    let get_str = |prop: &str| -> String {
        conn.call_sync(
            Some(bus_name),
            object_path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.kde.StatusNotifierItem", prop).to_variant()),
            None,
            DBusCallFlags::NONE,
            400,
            Cancellable::NONE,
        )
        .ok()
        .and_then(|v| {
            let inner = v.child_value(0);
            let unboxed = inner.as_variant().unwrap_or(inner);
            unboxed.str().map(str::to_string)
        })
        .unwrap_or_default()
    };

    let id = get_str("Id");
    let title = get_str("Title");
    let icon_name = get_str("IconName");
    let status = get_str("Status");
    let fallback_name = if !title.is_empty() {
        title.clone()
    } else if !id.is_empty() {
        id.clone()
    } else {
        bus_name.to_string()
    };

    Some(TrayItem {
        key: format!("{bus_name}{object_path}"),
        bus_name: bus_name.to_string(),
        object_path: object_path.to_string(),
        id: if id.is_empty() {
            fallback_name.clone()
        } else {
            id
        },
        title: fallback_name,
        icon_name,
        status: if status.is_empty() {
            "Active".into()
        } else {
            status
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_sni_service_and_object_paths() {
        assert_eq!(
            normalize_sni_target(":1.42", "/org/ayatana/NotificationItem/fcitx"),
            (
                ":1.42".to_string(),
                "/org/ayatana/NotificationItem/fcitx".to_string()
            )
        );
        assert_eq!(
            normalize_sni_target(":1.42", "org.kde.StatusNotifierItem-123-1"),
            (
                "org.kde.StatusNotifierItem-123-1".to_string(),
                "/StatusNotifierItem".to_string()
            )
        );
        assert_eq!(
            normalize_sni_target(":1.42", ":1.99/StatusNotifierItem"),
            (":1.99".to_string(), "/StatusNotifierItem".to_string())
        );
    }
}
