# Architecture and the Rust <-> Slint contract

Contents: layout · globals · callbacks · dialogs · data flow · persistence · threads

## Repository layout (after the Python -> Rust migration the Rust project is at the repo root)

```
Cargo.toml  Cargo.lock  build.rs  README.md  packages.md  LICENSE  .gitignore
assets/icon.png
src/main.rs     CLI parsing, window creation, event loop
src/app.rs      Core state machine (about 1600 lines): playback, playlist, dialogs, tasks, UI sync
src/mpv.rs      raw libmpv FFI + software render thread
src/youtube.rs  yt-dlp wrappers
src/convert.rs  ffmpeg command builder + runner
src/config.rs   settings, resume store, hardware options, zenity pickers
src/mpris.rs    D-Bus MPRIS2 service (zbus)
ui/main.slint   whole UI (about 1850 lines)
ui/seekbar.slint
```

## Globals that Rust binds to (never rename)

`App`: has-media, playing, paused, position, duration, time-label, title, detail, status-line, loop-mode ("None" | "Playlist" | "Track"), hwdec, extension, quality, playlist-open, subtitles-on, show-remaining, current-track, frame (image), tracks [Track], hw-options [MenuEntry], quality-options [MenuEntry], subtitle-tracks [MenuEntry], subtitles-status, dialog, dialog-title, dialog-message, dialog-value, info-text, resume-time, progress, progress-text, busy, can-cancel, toast, search-results [SearchEntry], volume (0 to 100).

`Download`: url, quality, subs, thumb, chapters, metadata, status, progress. `Convert`: mode, input, status, progress.

`Logic` callbacks: toggle-play, stop, next, previous, seek(float), volume(float), format-time(float)->string (pure), toggle-repeat, toggle-subtitles, toggle-playlist, toggle-time-display, open-file, open-url(string), search(string), track-selected(int), subtitle-selected(string), set-hwdec(string), reset-hwdec, set-extension(string), set-download-dir, reset-download-dir, open-dialog(string), close-dialog, dialog-confirm(string,string), start-download, cancel-task, choose-convert-input, start-convert(string), key-action(string,bool,bool), open-info, open-subtitle-menu, video-size-changed(length,length), startup-submit(string), copy-to-clipboard(string), search-result-selected(int).

Structs: `Track{index,title,detail,url,is-url}`, `MenuEntry{label,value,checked}`, `SearchEntry{title,detail,url}`.

Rust never reads `MainWindow`'s own properties (`menu`, `menu-sub`, `landing-input`, `subtitle-menu-open`, `idle-ticks`...). They are UI-local and free to change.

## Dialog kinds set by Rust (`set_dialog(kind, title, message)`)

| kind | Trigger | UI must provide |
| --- | --- | --- |
| url | `open_dialog("url")` | text input bound to `App.dialog-value`, confirm -> `Logic.dialog-confirm("url", value)` |
| download | `open_dialog("download")` | URL, quality chips from `App.quality-options`, 4 checkboxes, progress, Download/Cancel |
| convert | `open_dialog("convert")` | target `Convert.mode`, input file picker, encoder buttons, progress |
| info | `open_dialog("info")` | monospace `App.info-text` |
| search | YouTube search | list of `App.search-results`, click -> `Logic.search-result-selected(idx)` |
| resume | saved position | message, `App.resume-time`, Start over / Continue -> `dialog-confirm("resume", "restart"|"continue")` |
| quality | after pasting a YouTube URL (unless `--quality` given) | list of `App.quality-options` -> `dialog-confirm("quality", value)`. Missing branch hangs playback |
| hwdec | before playing when hw choice pending, or settings button | list of `App.hw-options` -> `dialog-confirm("hwdec", value)` |
| subtitle | `open_dialog("subtitle")` (UI does not call it; the floating `SubtitleMenu` is used instead) | optional |

`dialog-confirm` actions handled in Rust: "hwdec", "quality", "resume", "url".

## Data flow

1. UI event -> `Logic.*` callback -> `Core` method (`Rc<RefCell<Core>>`, single UI thread).
2. Long work (yt-dlp, ffmpeg, search, playlist fetch) runs in worker threads and sends `AsyncEvent`s back through a channel that a Slint `Timer` drains (`install_timer`, `tick`, `drain_async`, `handle_async`).
3. `tick()` polls mpv (position, duration, pause, eof) and updates `App.*`; `update_mpris_snapshot` mirrors state to D-Bus.
4. The render thread (`mpv.rs`) pushes RGBA frames with `slint::invoke_from_event_loop` into `App.frame`. `Logic.video-size-changed` resizes the render target (clamped 2..1920 x 2..1080).

## Persistence (`config.rs`)

`~/.cache/hardplayer/*.txt` for hwdec, extension, download dir (mirrors the Python version). `~/.config/hardplayer/resume_data.json` maps source -> position. Resume is saved on stop/seek/exit and offered via the resume dialog.

## CLI

`hardplayer [--device cpu|intel|amd|nvidia|old_nvidia] [--quality best|1080p|720p|480p|audio] [-search] [PATH]`. Single-dash forms are accepted. Unknown flags are ignored on purpose.
