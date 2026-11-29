//! MPRIS2 (D-Bus) integration, compatible with KDE Connect and media keys.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use zbus::blocking::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub playing: bool,
    pub paused: bool,
    pub title: String,
    pub duration: f64,
    pub position: f64,
    pub loop_status: String,
    pub has_media: bool,
}

#[derive(Debug)]
pub enum Command {
    Toggle,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek(f64),
    SetPosition(f64),
    SetLoop(String),
    Quit,
}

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

    fn raise(&self) {}
    fn quit(&self) {
        let _ = self.tx.send(Command::Quit);
    }
}

struct PlayerIface {
    snapshot: Arc<Mutex<Snapshot>>,
    tx: mpsc::Sender<Command>,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerIface {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        let snap = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if !snap.has_media {
            "Stopped".to_owned()
        } else if snap.paused {
            "Paused".to_owned()
        } else {
            "Playing".to_owned()
        }
    }

    #[zbus(property)]
    fn loop_status(&self) -> String {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).loop_status.clone()
    }

    #[zbus(property)]
    fn set_loop_status(&self, value: String) {
        if matches!(value.as_str(), "None" | "Track" | "Playlist") {
            let _ = self.tx.send(Command::SetLoop(value));
        }
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn set_rate(&self, _value: f64) {}

    #[zbus(property)]
    fn shuffle(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn set_shuffle(&self, _value: bool) {}

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let snap = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        let mut map = HashMap::new();
        let track = ObjectPath::try_from("/org/mpris/MediaPlayer2/Track/1").expect("valid track path");
        if let Ok(value) = OwnedValue::try_from(Value::from(track)) {
            map.insert("mpris:trackid".to_owned(), value);
        }
        if let Ok(value) = OwnedValue::try_from(Value::from(snap.title.clone())) {
            map.insert("xesam:title".to_owned(), value);
        }
        if let Ok(value) = OwnedValue::try_from(Value::from((snap.duration * 1_000_000.0) as i64)) {
            map.insert("mpris:length".to_owned(), value);
        }
        map
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn set_volume(&self, _value: f64) {}

    #[zbus(property)]
    fn position(&self) -> i64 {
        (self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).position * 1_000_000.0) as i64
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }

    fn play(&self) {
        let _ = self.tx.send(Command::Play);
    }
    fn pause(&self) {
        let _ = self.tx.send(Command::Pause);
    }
    fn play_pause(&self) {
        let _ = self.tx.send(Command::Toggle);
    }
    fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
    fn next(&self) {
        let _ = self.tx.send(Command::Next);
    }
    fn previous(&self) {
        let _ = self.tx.send(Command::Previous);
    }
    fn seek(&self, offset: i64) {
        let _ = self.tx.send(Command::Seek(offset as f64 / 1_000_000.0));
    }
    fn set_position(&self, _track: OwnedObjectPath, position: i64) {
        let _ = self.tx.send(Command::SetPosition(position as f64 / 1_000_000.0));
    }
    fn open_uri(&self, _uri: String) {}
}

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
            let _ = connection.request_name("org.mpris.MediaPlayer2.hardplayer");

            let root = RootIface { tx: tx.clone() };
            let player = PlayerIface {
                snapshot,
                tx: tx.clone(),
            };
            if let Err(error) = connection
                .object_server()
                .at("/org/mpris/MediaPlayer2", root)
            {
                eprintln!("[hardplayer] MPRIS root interface failed: {error}");
            }
            if let Err(error) = connection
                .object_server()
                .at("/org/mpris/MediaPlayer2", player)
            {
                eprintln!("[hardplayer] MPRIS player interface failed: {error}");
            }

            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(500));
            }
        })
        .ok();
}
