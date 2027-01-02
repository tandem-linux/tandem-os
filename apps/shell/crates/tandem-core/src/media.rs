//! MPRIS metadata and explicit transport actions over the user's session D-Bus.
//! Extracted from WacOS `media.rs`.

use gio::{
    glib::{self, Variant, variant::ToVariant},
    prelude::*,
};
use std::{
    collections::HashMap,
    env,
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const APPLICATION: &str = "org.mpris.MediaPlayer2";
const CALL_TIMEOUT: i32 = 600;
const BUDGET: Duration = Duration::from_millis(2500);
const MAX_PLAYERS: usize = 16;
type Properties = HashMap<String, Variant>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, Default)]
pub struct MediaPlayer {
    pub bus_name: String,
    pub identity: String,
    pub desktop_entry: Option<String>,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub playback: Option<PlaybackState>,
    pub artwork_uri: Option<String>,
    pub cover_path: Option<PathBuf>,
    pub can_control: Option<bool>,
    pub can_play: Option<bool>,
    pub can_pause: Option<bool>,
    pub can_next: Option<bool>,
    pub can_previous: Option<bool>,
}

impl MediaPlayer {
    pub fn display_summary(&self) -> String {
        let artist = self.artists.join(", ");
        match (self.title.is_empty(), artist.is_empty()) {
            (false, false) => format!("{} — {}", self.title, artist),
            (false, true) => self.title.clone(),
            (true, false) => artist,
            (true, true) => self.identity.clone(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MediaStatus {
    pub available: bool,
    pub player: Option<MediaPlayer>,
    pub players: Vec<MediaPlayer>,
    pub partial: bool,
    pub unavailable: Vec<String>,
}

impl MediaStatus {
    pub fn read() -> Self {
        Self::read_preferred(None)
    }

    pub fn read_preferred(preferred: Option<&str>) -> Self {
        let mut status = Self::default();
        let result = with_session(|connection, cancel| {
            let names = call(
                connection,
                cancel,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "ListNames",
                None,
            )?;
            let (names,) = names
                .get::<(Vec<String>,)>()
                .ok_or("D-Bus ListNames returned invalid type")?;
            status.available = true;
            let mut names: Vec<_> = names
                .into_iter()
                .filter(|name| valid_player_name(name))
                .collect();
            names.sort();
            names.truncate(MAX_PLAYERS);
            for name in names {
                if cancel.is_cancelled() {
                    status.partial = true;
                    break;
                }
                if let Ok(props) = properties(connection, cancel, &name, PLAYER) {
                    let mut player = parse_player(&name, &props);
                    if let Ok(id_props) = properties(connection, cancel, &name, APPLICATION) {
                        player.identity =
                            string(&id_props, "Identity").unwrap_or_else(|| name.clone());
                        player.desktop_entry = string(&id_props, "DesktopEntry");
                    }
                    status.players.push(player);
                }
            }
            Ok(())
        });
        if let Err(error) = result {
            status.unavailable.push(error);
        }
        status.player = choose_player(&status.players, preferred).cloned();
        status
    }

    pub fn request() -> Receiver<Self> {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(Self::read());
        });
        receiver
    }
}

fn with_session<T>(
    work: impl FnOnce(&gio::DBusConnection, &gio::Cancellable) -> Result<T, String>,
) -> Result<T, String> {
    let address = env::var("DBUS_SESSION_BUS_ADDRESS")
        .ok()
        .filter(|a| !a.trim().is_empty())
        .ok_or("No session D-Bus address is available")?;
    let cancel = gio::Cancellable::new();
    let timer_cancel = cancel.clone();
    let (finished, timer) = mpsc::channel::<()>();
    thread::spawn(move || {
        if timer.recv_timeout(BUDGET).is_err() {
            timer_cancel.cancel();
        }
    });
    let result = gio::DBusConnection::for_address_sync(
        &address,
        gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
            | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None::<&gio::DBusAuthObserver>,
        Some(&cancel),
    )
    .map_err(|error| format!("Session D-Bus: {error}"))
    .and_then(|connection| {
        connection.set_exit_on_close(false);
        let result = work(&connection, &cancel);
        let _ = connection.close_sync(Some(&cancel));
        result
    });
    let _ = finished.send(());
    result
}

fn call(
    connection: &gio::DBusConnection,
    cancel: &gio::Cancellable,
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    parameters: Option<&Variant>,
) -> Result<Variant, String> {
    let reply = connection
        .call_sync(
            Some(destination),
            path,
            interface,
            method,
            parameters,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            CALL_TIMEOUT,
            Some(cancel),
        )
        .map_err(|error| error.to_string())?;
    if reply.size() > 64 * 1024 {
        return Err("D-Bus reply exceeds 64 KiB limit".into());
    }
    Ok(reply)
}

fn properties(
    connection: &gio::DBusConnection,
    cancel: &gio::Cancellable,
    player: &str,
    interface: &str,
) -> Result<Properties, String> {
    let reply = call(
        connection,
        cancel,
        player,
        PATH,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        Some(&(interface,).to_variant()),
    )?;
    let (props,) = reply
        .get::<(Properties,)>()
        .ok_or("MPRIS properties decode failed")?;
    Ok(props)
}

fn string(properties: &Properties, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(|value| value.get::<String>())
        .filter(|value| !value.is_empty())
}

fn parse_player(bus_name: &str, properties: &Properties) -> MediaPlayer {
    let metadata = properties
        .get("Metadata")
        .and_then(|value| value.get::<Properties>())
        .unwrap_or_default();
    let artwork_uri = string(&metadata, "mpris:artUrl");
    let cover_path = artwork_uri.as_deref().and_then(local_cover);
    let bool_value = |name| properties.get(name).and_then(|value| value.get::<bool>());
    MediaPlayer {
        bus_name: bus_name.into(),
        identity: bus_name.into(),
        title: string(&metadata, "xesam:title").unwrap_or_default(),
        artists: metadata
            .get("xesam:artist")
            .and_then(|value| value.get::<Vec<String>>())
            .unwrap_or_default(),
        album: string(&metadata, "xesam:album"),
        artwork_uri,
        cover_path,
        playback: match string(properties, "PlaybackStatus").as_deref() {
            Some("Playing") => Some(PlaybackState::Playing),
            Some("Paused") => Some(PlaybackState::Paused),
            Some("Stopped") => Some(PlaybackState::Stopped),
            _ => None,
        },
        can_control: bool_value("CanControl"),
        can_play: bool_value("CanPlay"),
        can_pause: bool_value("CanPause"),
        can_next: bool_value("CanGoNext"),
        can_previous: bool_value("CanGoPrevious"),
        ..MediaPlayer::default()
    }
}

fn local_cover(uri: &str) -> Option<PathBuf> {
    let (path, host) = glib::filename_from_uri(uri).ok()?;
    if host
        .as_deref()
        .is_some_and(|h| !h.is_empty() && !h.eq_ignore_ascii_case("localhost"))
    {
        return None;
    }
    path.is_absolute().then_some(path)
}

fn choose_player<'a>(
    players: &'a [MediaPlayer],
    preferred: Option<&str>,
) -> Option<&'a MediaPlayer> {
    preferred
        .and_then(|name| players.iter().find(|player| player.bus_name == name))
        .or_else(|| {
            players.iter().min_by_key(|player| match player.playback {
                Some(PlaybackState::Playing) => 0,
                Some(PlaybackState::Paused) => 1,
                Some(PlaybackState::Stopped) => 2,
                None => 3,
            })
        })
}

fn valid_player_name(name: &str) -> bool {
    name.starts_with("org.mpris.MediaPlayer2.")
        && name.len() <= 255
        && name.split('.').all(|part| {
            !part.is_empty()
                && !part.as_bytes()[0].is_ascii_digit()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

#[derive(Clone, Copy, Debug)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

impl MediaAction {
    fn method(self) -> &'static str {
        match self {
            Self::PlayPause => "PlayPause",
            Self::Next => "Next",
            Self::Previous => "Previous",
        }
    }
}

pub fn perform(bus_name: &str, action: MediaAction) -> Result<(), String> {
    if !valid_player_name(bus_name) {
        return Err("Invalid MPRIS player name".into());
    }
    with_session(|connection, cancel| {
        call(
            connection,
            cancel,
            bus_name,
            PATH,
            PLAYER,
            action.method(),
            None,
        )
        .map(|_| ())
    })
}

pub fn request_action(bus_name: String, action: MediaAction) -> Receiver<Result<(), String>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(perform(&bus_name, action));
    });
    receiver
}
