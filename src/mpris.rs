//! MPRIS2 (D-Bus) integration, compatible with KDE Connect and media keys.
//!
//! Rewritten around three rules:
//! 1. **Single source of truth** — `Snapshot` (written by the UI tick, read by
//!    D-Bus handlers). Getters never call back into mpv or the UI.
//! 2. **Honest capabilities** — `Can*` reflects whether there is media / a
//!    playlist, `Volume`/`Rate`/`Shuffle` are real values with real setters
//!    (forwarded to `Core` as commands), `OpenUri` opens media, `Raise`
//!    raises the window.
//! 3. **Clients hear about changes** — a watcher thread on this module diffs
//!    the snapshot every 250ms and emits
//!    `org.freedesktop.DBus.Properties.PropertiesChanged` when anything
//!    volatile changes (`Position` excluded, per spec — clients extrapolate
//!    it from `PlaybackStatus` + elapsed time).
//!
//! Failure model: no D-Bus session, name already owned by another player,
//! or interface registration failure all disable MPRIS quietly (one stderr
//! line) — playback is never affected.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};
use zbus::zvariant::{Dict, ObjectPath, OwnedObjectPath, OwnedValue, Value};

/// Object path used as `mpris:trackid` when nothing is loaded.
pub const NO_TRACK_ID: &str = "/org/mpris/MediaPlayer2/Track/NoTrack";
/// Bounds advertised for `Rate` (and used to clamp setter input).
pub const MIN_RATE: f64 = 0.1;
pub const MAX_RATE: f64 = 8.0;

const BUS_NAME: &str = "org.mpris.MediaPlayer2.hardplayer";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

/// Point-in-time copy of everything the D-Bus side may expose.
///
/// Written by `Core` (UI thread, every tick) behind a mutex; read by the
/// D-Bus handlers and the signal watcher. `position_us`/`duration_us` are
/// microseconds (MPRIS wire unit) precomputed by the writer so getters are
/// pure reads. `rate`/`volume` are normalized (rate > 0, volume 0.0–1.0);
/// getters still defend against stale/zero values.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub has_media: bool,
    pub playing: bool,
    pub paused: bool,
    pub title: String,
    /// `/org/mpris/MediaPlayer2/Track/<n>`, counter bumped per loaded source.
    pub track_id: String,
    pub duration_us: i64,
    pub position_us: i64,
    /// `"None" | "Track" | "Playlist"`.
    pub loop_status: String,
    pub shuffle: bool,
    pub rate: f64,
    pub volume: f64,
    pub can_next: bool,
    pub can_prev: bool,
}

/// Everything the desktop can ask the player to do. Executed by
/// `Core::drain_mpris` on the UI thread; sending never blocks/fails the
/// D-Bus handler (bounded by an unbounded channel).
#[derive(Debug)]
pub enum Command {
    Toggle,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    /// Relative seek, seconds (may be negative).
    Seek(f64),
    /// Absolute seek, seconds — only honored when `track_id` matches the
    /// currently loaded track (per spec; stale clients must not jump us).
    SetPosition { track_id: String, position: f64 },
    SetLoop(String),
    SetShuffle(bool),
    /// Playback rate multiplier, clamped by `Core` to MIN_RATE..=MAX_RATE.
    SetRate(f64),
    /// Volume 0.0–1.0, clamped by `Core`.
    SetVolume(f64),
    OpenUri(String),
    Raise,
    Quit,
}

// ---------------------------------------------------------------------------
// Snapshot helpers (pure)
// ---------------------------------------------------------------------------

fn lock_snapshot(snapshot: &Arc<Mutex<Snapshot>>) -> Snapshot {
    snapshot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn status_of(snap: &Snapshot) -> String {
    if !snap.has_media {
        "Stopped".to_owned()
    } else if snap.paused {
        "Paused".to_owned()
    } else {
        "Playing".to_owned()
    }
}

fn track_id_of(snap: &Snapshot) -> String {
    if snap.track_id.is_empty() {
        NO_TRACK_ID.to_owned()
    } else {
        snap.track_id.clone()
    }
}

fn rate_of(snap: &Snapshot) -> f64 {
    if snap.rate.is_finite() && snap.rate > 0.0 {
        snap.rate
    } else {
        1.0
    }
}

fn volume_of(snap: &Snapshot) -> f64 {
    if snap.volume.is_finite() {
        snap.volume.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Insert one property value; conversion failures are skipped, never panicked.
fn put(map: &mut HashMap<String, OwnedValue>, key: &str, value: Value<'_>) {
    if let Ok(v) = OwnedValue::try_from(value) {
        map.insert(key.to_owned(), v);
    }
}

/// The `Metadata` dict: track id, title, and length (µs). Shared by the
/// property getter and the change-signal builder so they can never drift.
fn metadata_of(snap: &Snapshot) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    if let Ok(track) = ObjectPath::try_from(track_id_of(snap).as_str()) {
        put(&mut map, "mpris:trackid", Value::from(track));
    }
    put(&mut map, "xesam:title", Value::from(snap.title.clone()));
    put(&mut map, "mpris:length", Value::from(snap.duration_us));
    map
}

/// Everything volatile on the Player interface, as `a{sv}` for
/// `PropertiesChanged`. `Position` is deliberately absent (spec: clients
/// extrapolate it; emitting it continuously is noise).
fn player_changed_props(snap: &Snapshot) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    put(&mut map, "PlaybackStatus", Value::from(status_of(snap)));
    put(&mut map, "LoopStatus", Value::from(snap.loop_status.clone()));
    put(&mut map, "Shuffle", Value::from(snap.shuffle));
    put(&mut map, "Rate", Value::from(rate_of(snap)));
    put(&mut map, "Volume", Value::from(volume_of(snap)));
    put(&mut map, "CanPlay", Value::from(snap.has_media));
    put(&mut map, "CanPause", Value::from(snap.has_media));
    put(&mut map, "CanGoNext", Value::from(snap.can_next));
    put(&mut map, "CanGoPrevious", Value::from(snap.can_prev));
    put(&mut map, "CanSeek", Value::from(snap.has_media));
    put(&mut map, "CanControl", Value::from(true));
    if let Ok(v) = OwnedValue::try_from(Value::Dict(Dict::from(metadata_of(snap)))) {
        map.insert("Metadata".to_owned(), v);
    }
    map
}

/// True when any signal-worthy field changed between two snapshots.
/// `position_us` is excluded on purpose (see `player_changed_props`).
fn volatile_changed(a: &Snapshot, b: &Snapshot) -> bool {
    a.has_media != b.has_media
        || a.playing != b.playing
        || a.paused != b.paused
        || a.title != b.title
        || a.track_id != b.track_id
        || a.duration_us != b.duration_us
        || a.loop_status != b.loop_status
        || a.shuffle != b.shuffle
        || rate_of(a) != rate_of(b)
        || volume_of(a) != volume_of(b)
        || a.can_next != b.can_next
        || a.can_prev != b.can_prev
}

// ---------------------------------------------------------------------------
// D-Bus interfaces
// ---------------------------------------------------------------------------

struct RootIface {
    tx: mpsc::Sender<Command>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl RootIface {
    #[zbus(property)]
    fn identity(&self) -> String {
        "HardPlayer".to_owned()
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "hardplayer".to_owned()
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["file".into(), "http".into(), "https".into()]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec!["video/mp4".into(), "video/webm".into(), "audio/mpeg".into()]
    }

    fn raise(&self) {
        let _ = self.tx.send(Command::Raise);
    }
    fn quit(&self) {
        let _ = self.tx.send(Command::Quit);
    }
}

struct PlayerIface {
    snapshot: Arc<Mutex<Snapshot>>,
    tx: mpsc::Sender<Command>,
}

impl PlayerIface {
    fn snap(&self) -> Snapshot {
        lock_snapshot(&self.snapshot)
    }
    fn send(&self, command: Command) {
        let _ = self.tx.send(command);
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerIface {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        status_of(&self.snap())
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        self.snap().loop_status
    }
    #[zbus(property)]
    fn set_loop_status(&self, value: String) {
        if matches!(value.as_str(), "None" | "Track" | "Playlist") {
            self.send(Command::SetLoop(value));
        }
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        rate_of(&self.snap())
    }
    #[zbus(property)]
    fn set_rate(&self, value: f64) {
        if value.is_finite() && value > 0.0 {
            self.send(Command::SetRate(value));
        }
    }

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.snap().shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, value: bool) {
        self.send(Command::SetShuffle(value));
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata_of(&self.snap())
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        volume_of(&self.snap())
    }
    #[zbus(property)]
    fn set_volume(&self, value: f64) {
        if value.is_finite() {
            self.send(Command::SetVolume(value));
        }
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.snap().position_us.max(0)
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        MIN_RATE
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        MAX_RATE
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.snap().can_next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.snap().can_prev
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.snap().has_media
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.snap().has_media
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.snap().has_media
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }

    fn play(&self) {
        self.send(Command::Play);
    }
    fn pause(&self) {
        self.send(Command::Pause);
    }
    fn play_pause(&self) {
        self.send(Command::Toggle);
    }
    fn stop(&self) {
        self.send(Command::Stop);
    }
    fn next(&self) {
        self.send(Command::Next);
    }
    fn previous(&self) {
        self.send(Command::Previous);
    }
    fn seek(&self, offset_us: i64) {
        self.send(Command::Seek(offset_us as f64 / 1_000_000.0));
    }
    fn set_position(&self, track: OwnedObjectPath, position_us: i64) {
        self.send(Command::SetPosition {
            track_id: track.to_string(),
            position: position_us as f64 / 1_000_000.0,
        });
    }
    fn open_uri(&self, uri: String) {
        self.send(Command::OpenUri(uri));
    }
}

// ---------------------------------------------------------------------------
// Service thread
// ---------------------------------------------------------------------------

/// Start the MPRIS service on a background thread. Failure is non-fatal: the
/// player simply runs without desktop media integration.
pub fn start(
    snapshot: Arc<Mutex<Snapshot>>,
    tx: mpsc::Sender<Command>,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("mpris".to_owned())
        .spawn(move || {
            let connection = match Connection::session() {
                Ok(connection) => connection,
                Err(error) => {
                    eprintln!("[hardplayer] MPRIS disabled: {error}");
                    return;
                }
            };

            // Claim the well-known name, and only serve if we actually own
            // it. (The plain `request_name` hides this: a second instance
            // would register objects nobody can reach.)
            // DoNotQueue: own the name only if free, fail immediately if
            // another instance has it (instead of silently queuing).
            match connection.request_name_with_flags(BUS_NAME, RequestNameFlags::DoNotQueue.into()) {
                Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
                Ok(reply) => {
                    eprintln!(
                        "[hardplayer] MPRIS disabled: {BUS_NAME} is {reply:?} \
                         (another player instance owns it)"
                    );
                    return;
                }
                Err(error) => {
                    eprintln!("[hardplayer] MPRIS disabled: {error}");
                    return;
                }
            }

            let root = RootIface { tx: tx.clone() };
            if let Err(error) = connection.object_server().at(OBJECT_PATH, root) {
                eprintln!("[hardplayer] MPRIS root interface failed: {error}");
                return;
            }
            let player = PlayerIface {
                snapshot: snapshot.clone(),
                tx,
            };
            if let Err(error) = connection.object_server().at(OBJECT_PATH, player) {
                eprintln!("[hardplayer] MPRIS player interface failed: {error}");
                return;
            }

            // Change watcher: forward snapshot diffs as PropertiesChanged so
            // signal-driven clients (Waybar, playerctl watch, shell widgets,
            // KDE Connect) stay live without polling.
            let mut last = lock_snapshot(&snapshot);
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(250));
                let current = lock_snapshot(&snapshot);
                if volatile_changed(&last, &current) {
                    let changed = player_changed_props(&current);
                    let _ = connection.emit_signal(
                        None::<()>,
                        OBJECT_PATH,
                        "org.freedesktop.DBus.Properties",
                        "PropertiesChanged",
                        &(
                            PLAYER_IFACE,
                            changed,
                            Vec::<String>::new(),
                        ),
                    );
                }
                last = current;
            }
        })
        .ok();
}
