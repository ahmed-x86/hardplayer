# 16 — Module `mpris` (`src/mpris.rs`) — MPRIS2 desktop integration

≈250 lines. Exposes HardPlayer on the session bus as
`org.mpris.MediaPlayer2.hardplayer` so media keys, Waybar/SwayNC player
modules, KDE Connect, and desktop widgets can control it. The service
runs on its own thread and only *forwards commands* — all state lives in
`app.rs`.

## Data crossing the boundary

```rust
pub struct Snapshot {           // written by Core (UI thread), read by D-Bus threads
    playing: bool, paused: bool, title: String,
    duration: f64, position: f64, loop_status: String, has_media: bool,
}
pub enum Command {              // sent by D-Bus handlers, executed by Core::drain_mpris
    Toggle, Play, Pause, Stop, Next, Previous,
    Seek(f64 /*relative secs*/), SetPosition(f64 /*absolute secs*/),
    SetLoop(String), Quit,
}
```

`start(snapshot: Arc<Mutex<Snapshot>>, tx: Sender<Command>, stop:
Arc<AtomicBool>)` spawns thread `mpris`: connect to the session bus,
`request_name("org.mpris.MediaPlayer2.hardplayer")`, register both
interfaces at `/org/mpris/MediaPlayer2`, then sleep-poll the stop flag
every 500ms (the zbus connection keeps the thread’s handlers alive;
exiting the thread drops the name). Any failure is logged to stderr and
the player continues without desktop integration.

## Interfaces (zbus `#[zbus::interface]`)

### `org.mpris.MediaPlayer2` (root)
| Member | Value / behavior |
|---|---|
| `Identity` | `"HardPlayer"` |
| `DesktopEntry` | `"hardplayer"` |
| `CanQuit` / `CanRaise` | `true` / `true` (Raise is a no-op — zbus handler doesn’t manage the window) |
| `HasTrackList` | `false` |
| `SupportedUriSchemes` | `file, http, https` |
| `SupportedMimeTypes` | `video/mp4, video/webm, audio/mpeg` |
| `Quit()` | sends `Command::Quit` (Core saves resume + quits the event loop) |

### `org.mpris.MediaPlayer2.Player`
| Member | Behavior |
|---|---|
| `PlaybackStatus` | from snapshot: no media → `Stopped`, paused → `Paused`, else `Playing` |
| `LoopStatus` ⇄ | reads snapshot; setter accepts `None/Track/Playlist` → `Command::SetLoop` |
| `Rate` / `MinimumRate` / `MaximumRate` | `1.0` (fixed; setter ignored) |
| `Shuffle` | `false` (setter ignored) |
| `Metadata` | `mpris:trackid` (fixed path `/org/mpris/MediaPlayer2/Track/1`), `xesam:title`, `mpris:length` (µs, i64) |
| `Volume` | `1.0` (setter ignored — volume is UI-owned) |
| `Position` | snapshot position in µs |
| `CanGoNext/Previous, CanPlay, CanPause, CanSeek, CanControl` | all `true` |
| `Play/Pause/PlayPause/Stop/Next/Previous` | forward the matching `Command` |
| `Seek(offset µs)` | → `Command::Seek(offset/1e6)` (relative; Core applies to current position, clamped ≥0) |
| `SetPosition(track, pos µs)` | → `Command::SetPosition(pos/1e6)` (track id ignored) |
| `OpenUri(uri)` | no-op (accepted, not acted on) |

## Snapshot lifecycle

`Core::update_mpris_snapshot()` runs every tick: copies `has_media`,
`playing`, `paused`, `title`, `duration`, `position` from the `App`
global and `loop_status` from `Core.loop_mode` into the mutex-protected
snapshot. Property getters lock the snapshot (poison-tolerant via
`unwrap_or_else(|e| e.into_inner())`), so D-Bus reads never block the
UI thread meaningfully.

## Deliberate limitations

No track-list interface, no volume/rate/shuffle control, no seeked/
properties-changed signal emission (clients poll the cached snapshot —
the 200ms tick keeps it fresh; notification-based clients still work
because zbus serves property reads and the values change). This keeps
the integration small and robust: unknown or half-supported features
degrade to constant answers instead of errors.
