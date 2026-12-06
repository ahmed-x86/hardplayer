# 02 — Architecture

## Layers

```
┌──────────────────────────────────────────────────────────────────┐
│  UI (Slint, ui/)                                                 │
│  MainWindow → TopBar / BottomBar / Landing / PlaylistPanel /     │
│  menus / dialogs / Toast        state: App, Download, YtEngine,  │
│                                 Convert globals;  input: Logic   │
└───────────────▲───────────────────────────────┬──────────────────┘
        setters │ (sync_* + tick polling)       │ callbacks (install())
┌───────────────┴───────────────────────────────▼──────────────────┐
│  Controller (src/app.rs — struct Core)                           │
│  owns everything; 200 ms timer drains channels + polls mpv;      │
│  translates UI intent ↔ engine calls; owns pending dialogs       │
└───┬────────────┬───────────────┬───────────────┬────────────┬───┘
    │            │               │               │            │
┌───▼───┐  ┌─────▼──────┐  ┌─────▼─────┐  ┌──────▼─────┐  ┌───▼────┐
│ mpv   │  │ youtube.rs │  │yt_manager │  │ convert.rs │  │ mpris  │
│ FFI + │  │ yt-dlp     │  │ queue +   │  │ ffmpeg     │  │ D-Bus  │
│ render│  │ engine     │  │ history   │  │ converter  │  │ service│
└───┬───┘  └─────┬──────┘  └─────┬─────┘  └──────┬─────┘  └────────┘
    │            │               │               │
 libmpv      yt-dlp bin     yt-dlp bins        ffmpeg/ffprobe
 (in-process) (subprocess)  (subprocesses)     (subprocesses)

 config.rs — shared leaf module used by all of the above:
 settings files, resume store, zenity pickers, clipboard, formatting.
```

## The controller pattern

`Core` (`src/app.rs`) is the single owner of application state. It is held
in `Rc<RefCell<Core>>` on the main thread. Slint callbacks registered in
`install()` capture a `Weak` upgrade of that `Rc` and call `Core` methods;
worker threads never touch `Core` — they send events over `mpsc` channels
which `Core::tick()` drains every 200 ms.

The UI is a *projection* of `Core` state: `sync_playlist()`,
`sync_hw_menu()`, `sync_quality_menu()`, `sync_subtitle_menu()`,
`sync_yt_engine_ui()`, `sync_queue_ui()`, `sync_history_ui()` copy model
data into Slint globals whenever it changes, and `tick()` copies live mpv
properties (position, duration, paused, title, time label) into `App`.

## Playback data flow

1. Source selected (file, folder scan, URL, search result, playlist item).
2. Possibly interrupted by modal questions, in order: resume-offer →
   quality (YouTube) → hardware decoding, depending on what is already
   known from CLI flags or persisted settings. Unanswered questions are
   remembered in `pending_*` fields of `Core`.
3. `begin_play()` configures mpv (`ytdl` on/off, `ytdl-format`,
   `ytdl-raw-options`, `start`, `hwdec`, subtitle visibility) and issues
   `loadfile`.
4. A dedicated **render thread** (`mpv-render`) uses libmpv’s software
   render API: it renders `rgb0` frames into a reused buffer, marks alpha
   opaque, and posts them to the UI thread via
   `slint::invoke_from_event_loop`, setting `App.frame`.
5. The 200 ms tick polls `time-pos`, `duration`, `pause`, `media-title`,
   `eof-reached`; EOF triggers next-track/loop/stop logic; errors arrive
   as mpv events (incl. the ytdl hook’s log lines, captured since
   `mpv_request_log_messages("warn")`) and become a toast + status line,
   returning to the landing screen.

## Threading model (summary — full map in chapter 19)

| Thread | Role |
|---|---|
| main (UI) | Slint event loop, `Core`, all widget mutation |
| `mpv-render` | Software-render loop; posts frames to UI thread, drops frames if UI lags |
| `mpris` | D-Bus service loop; forwards commands to `Core` via channel |
| ad-hoc workers | search/probe/subtitles/playlist fetch, setup/update, conversion — spawn → channel → die |
| yt-dlp child threads | one per active download job (+ a stderr-reader helper per job inside `run_download`) |

## Key design decisions

### Why software rendering instead of a native mpv window?
Embedding a native child window works on X11 but breaks on Wayland (no
global coordinates, subsurface parenting restrictions). The software
render API (`vo=libmpv`, `MPV_RENDER_API_TYPE "sw"`) gives portable RGBA
frames; Slint draws controls over them. Cost: one frame copy per frame —
mitigated by dropping frames when the UI hasn’t consumed the previous one
(`pending` flag), and by rendering at window size (clamped 1920×1080,
scaled by the window’s scale factor).

### Why poll instead of mpv property observation?
libmpv observation needs a wakeup callback + event-loop integration.
Polling at 5 Hz from the existing Slint timer is simpler, is far below
perceptible latency for a seek bar/labels, and keeps all mpv calls on the
UI thread except property reads, which are thread-safe. The render
thread only calls the render-context API.

### Why subprocesses for yt-dlp/ffmpeg?
Both tools are large ecosystems (extractors, post-processors) that cannot
be sensibly reimplemented. HardPlayer drives them as binaries with:
- absolute-path binary resolution (desktop launchers often lack
  `~/.local/bin` in `PATH`),
- capability probing (`--help`/`--version` parsed once and cached) so
  flags unknown to an older yt-dlp are never passed — an unknown flag
  would abort the whole run,
- `--ignore-config` always, so user config files can’t change behavior,
- machine-readable progress templates instead of scraping human output.

### Why a queue manager separate from the engine?
Downloads need concurrency control, pause/resume semantics, client
fallbacks and persistent history — behavior that is application policy,
while `youtube.rs` is a stateless engine (one request → progress events →
outcome). `yt_manager.rs` owns the policy; `youtube.rs` owns the protocol.

### Secrets handling
Every string that can reach the UI/log from yt-dlp passes through
`redact_secrets()`. Cookies are referenced by browser name or file path,
never copied into settings files. See chapter 22.

## Lifecycle

```
main() → parse_cli() → MainWindow::new() → Core::new()
       → install() (callbacks) → ui.show() → Core::start_cli()
       → ui.run() (event loop; 200 ms timer inside)
       → Core::shutdown() (save resume, stop renderer, stop MPRIS, mpv stop)
```

`Core::new()` also spawns a background thread that pre-probes yt-dlp
capabilities so the first YouTube play doesn’t pay the probe cost, and
starts the MPRIS service (failure is non-fatal).
