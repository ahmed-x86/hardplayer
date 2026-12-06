# 16 — Module `mpris` (`src/mpris.rs`) — MPRIS2 desktop integration

≈450 lines, rewritten around three rules: **single source of truth**
(the snapshot), **honest capabilities** (real volume/rate/shuffle, real
`Can*`), and **clients hear about changes** (`PropertiesChanged` signals).
The service exposes HardPlayer as `org.mpris.MediaPlayer2.hardplayer` so
media keys, Waybar/SwayNC modules, KDE Connect, and desktop widgets work.

## Data crossing the boundary

```rust
pub struct Snapshot {                 // written by Core (UI tick), read everywhere else
    has_media: bool, playing: bool, paused: bool,
    title: String,
    track_id: String,                 // "/org/mpris/MediaPlayer2/Track/<n>" or NO_TRACK_ID
    duration_us: i64, position_us: i64,
    loop_status: String,              // "None" | "Track" | "Playlist"
    shuffle: bool,
    rate: f64,                        // > 0 (defensively normalized to 1.0)
    volume: f64,                      // 0.0..=1.0
    can_next: bool, can_prev: bool,   // playlist non-empty
}

pub enum Command {                    // sent by D-Bus handlers, executed by Core::drain_mpris
    Toggle, Play, Pause, Stop, Next, Previous,
    Seek(f64),                                        // relative seconds
    SetPosition { track_id: String, position: f64 },// absolute; track-validated
    SetLoop(String), SetShuffle(bool),
    SetRate(f64), SetVolume(f64),
    OpenUri(String), Raise, Quit,
}
```

Constants: `NO_TRACK_ID = "/org/mpris/MediaPlayer2/Track/NoTrack"`
(spec-mandated track id when nothing is loaded), `MIN_RATE = 0.1`,
`MAX_RATE = 8.0` (advertised and used to clamp).

The writer is `Core::update_mpris_snapshot()` (every 200 ms tick): media
state/title from the `App` global, `track_id` from `Core`’s counter
(bumped in `begin_play`, reset to `NO_TRACK_ID` in `stop()`),
duration/position converted f32-seconds → µs-int, loop from `loop_mode`,
shuffle from `Core.shuffle`, rate from mpv’s `speed` property, volume
from `App.volume`, `can_next/can_prev` from playlist non-emptiness.

## Service thread (`start`)

1. Connect to the session bus. Failure → one stderr line, thread exits
   (the player runs fine without MPRIS).
2. Claim `org.mpris.MediaPlayer2.hardplayer` with
   `RequestNameFlags::DoNotQueue`: we serve **only if we actually own the
   name**. `PrimaryOwner` proceeds; anything else (already owned by a
   second instance) logs and exits instead of registering unreachable
   objects.
3. Register root + player interfaces at `/org/mpris/MediaPlayer2`.
   Registration failure logs and exits (dropping the connection releases
   the name).
4. **Change watcher loop** (250 ms): clone the snapshot, diff volatile
   fields against the last emitted snapshot, and on any change emit

   ```
   org.freedesktop.DBus.Properties.PropertiesChanged(
       "org.mpris.MediaPlayer2.Player", changed_props, [])
   ```

   `changed_props` is the full volatile set (`PlaybackStatus`,
   `LoopStatus`, `Shuffle`, `Rate`, `Volume`, `Metadata`, `Can*`).
   `Position` is excluded per spec (clients extrapolate it from
   `PlaybackStatus` + elapsed time; zbus additionally auto-emits its own
   `PropertiesChanged` when a property is *set* over D-Bus).
   Emission uses the blocking connection’s `emit_signal(None::<()>, …)`
   (broadcast). The `Metadata` value is built by the same
   `metadata_of()` helper the getter uses, wrapped as a `Dict`, so
   signals and reads can never disagree.

## Interfaces

### `org.mpris.MediaPlayer2` (root)
| Member | Behavior |
|---|---|
| `Identity` / `DesktopEntry` | `"HardPlayer"` / `"hardplayer"` |
| `CanQuit` / `CanRaise` | both `true` — and both implemented |
| `HasTrackList` | `false` |
| `SupportedUriSchemes` | `file, http, https` |
| `SupportedMimeTypes` | `video/mp4, video/webm, audio/mpeg` |
| `Raise()` | → `Command::Raise` → `Core` re-shows the window |
| `Quit()` | → `Command::Quit` → Core saves resume + quits the event loop |

### `org.mpris.MediaPlayer2.Player`
| Member | Behavior |
|---|---|
| `PlaybackStatus` | derived: no media → `Stopped`, paused → `Paused`, else `Playing` |
| `LoopStatus` ⇄ | snapshot value; setter accepts `None/Track/Playlist` only |
| `Rate` ⇄ (`MinimumRate`/`MaximumRate` = 0.1/8.0) | real playback rate (mpv `speed`); setter forwards `SetRate`, `Core` clamps |
| `Shuffle` ⇄ | real toggle; setter forwards `SetShuffle` (`Core::next`/EOF advance pick randomly when on; `previous` stays sequential) |
| `Metadata` | `mpris:trackid` (current counter path or `…/NoTrack`), `xesam:title`, `mpris:length` (µs) |
| `Volume` ⇄ | snapshot 0.0–1.0; setter forwards `SetVolume` → `Core::set_volume` (mpv + `App.volume` sync, so the UI slider follows) |
| `Position` | snapshot µs |
| `CanPlay` / `CanPause` / `CanSeek` | `has_media` |
| `CanGoNext` / `CanGoPrevious` | playlist non-empty |
| `CanControl` | `true` |
| `Play` / `Pause` | media-guarded unpause/pause |
| `PlayPause`, `Stop`, `Next`, `Previous` | forwarded |
| `Seek(offset µs)` | relative, applied to mpv’s current position, clamped ≥ 0 |
| `SetPosition(track, µs)` | **validated**: ignored unless `track` equals the current track id |
| `OpenUri(uri)` | `file://` → local open flow (percent-decoded, `localhost` handled); `http(s)://` → URL flow |

## Core-side handling (`app.rs`)

- `drain_mpris()` executes commands in tick order; setters that need UI
  sync (`SetVolume`) go through the shared `Core::set_volume` (now the
  single write point for mpv volume **and** `App.volume`).
- `set_rate()` clamps to `MIN_RATE..=MAX_RATE` and writes mpv `speed`.
- `next()` uses `random_index()` (xorshift64*, no rand dependency) when
  shuffle is on; `handle_eof` treats “last track” as meaningless under
  shuffle (endless random advance, like Spotify).
- `open_mpris_uri()` decodes `file://` URIs (percent-decoding) → `queue_local`;
  web URIs → `open_url`.
- Track identity: `begin_play` bumps `track_seq` → `/Track/<n>` (first
  track after launch is `/Track/1`, as before); `stop()` resets to
  `NO_TRACK_ID`.

## Failure model & limits

- No session bus / name taken / registration failure → MPRIS silently
  disabled; playback unaffected. All channel sends are fire-and-forget
  (`let _ =`), getters never panic (poison-tolerant lock, clamped values).
- No track-list interface; no `PropertiesChanged` for `Position` (by
  design, see above); `Rate` changes made inside mpv (none today) would
  still be picked up by the watcher’s next diff.
- Verified end-to-end over D-Bus (`busctl`/`gdbus monitor`): status
  transitions with signals, volume/rate/shuffle/loop setters, seek,
  track-validated `SetPosition` (stale ids ignored), `Next` track-id
  rotation, `OpenUri`, and `Quit` (clean exit + resume saved).
