# MPRIS2 over D-Bus (zbus 5, blocking API)

Source: `src/mpris.rs`. HardPlayer exports `org.mpris.MediaPlayer2` and `org.mpris.MediaPlayer2.Player` on the session bus so media keys, Waybar, SwayNC, KDE Connect and `playerctl` work. No `dbus`/`glib` dependency is needed; zbus is pure Rust and only needs a running session bus.

## Structure

- `#[zbus::interface(name = "org.mpris.MediaPlayer2")]`: `Identity`, `DesktopEntry`, `CanQuit`, `CanRaise`, `HasTrackList`, `SupportedUriSchemes`, `SupportedMimeTypes`, methods `Raise`, `Quit`.
- `#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]`: properties `PlaybackStatus`, `LoopStatus` (settable), `Rate`, `Shuffle`, `Metadata`, `Volume`, `Position` (microseconds), `CanGoNext`, `CanGoPrevious`, `CanPlay`, `CanPause`, `CanSeek`, `CanControl`, methods `Play`, `Pause`, `PlayPause`, `Stop`, `Next`, `Previous`, `Seek(offset µs)`, `SetPosition(track, µs)`.
- Incoming commands are pushed to a channel as `MprisCommand` and handled on the UI thread by `drain_mpris` (never touch `Core` from the D-Bus thread).
- Outgoing state: `update_mpris_snapshot` copies playback status, title, position, duration, loop mode, volume into a shared snapshot that the property getters read.
- Metadata is a `HashMap<String, OwnedValue>` with `mpris:trackid` (an `ObjectPath`), `mpris:length` (microseconds, i64), `xesam:title`.

## Debugging

```bash
playerctl -l
playerctl -p hardplayer metadata
playerctl -p hardplayer play-pause
busctl --user tree org.mpris.MediaPlayer2.hardplayer   # bus name requested in mpris.rs
dbus-monitor "interface='org.freedesktop.DBus.Properties'"
```

## Rules

- Positions and lengths on D-Bus are microseconds.
- Emit `PropertiesChanged` when status/metadata change if clients seem stale; polling-only clients may lag.
- Do not block in interface methods. Send a command and return.
- The bus name is `org.mpris.MediaPlayer2.hardplayer`, requested once at startup. If the connection fails the code prints `[hardplayer] MPRIS disabled: ...` and keeps running; preserve that behaviour.
