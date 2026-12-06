# 19 — Threading and events

## Thread map

| # | Thread | Created by | Lifetime | Talks via |
|---|---|---|---|---|
| 1 | main / UI | process start | whole run | owns `Core`, Slint event loop |
| 2 | `mpv-render` | `mpv::spawn_renderer` in `Core::new` | until `Core::shutdown` | `RenderHandle` (atomics+mutex) in; `slint::invoke_from_event_loop` out (frames) |
| 3 | `mpris` | `mpris::start` in `Core::new` | until stop flag | `mpsc<Command>` in; `Arc<Mutex<Snapshot>>` out |
| 4 | engine-caps probe | `Core::new` | one-shot | static cache (`ENGINE_CAPS` mutex) |
| 5 | search / playlist / first-video / subtitles / subtitle-file | ad-hoc `thread::spawn` in `Core` methods | one-shot each | `mpsc<AsyncEvent>` |
| 6 | probe | `probe_download_url` | one-shot | `mpsc<AsyncEvent>` (`ProbeDone`) |
| 7 | setup check / update / managed install | `run_setup_check` etc. | one-shot | `mpsc<AsyncEvent>` (`SetupDone`/`UpdateDone`) |
| 8 | conversion | `start_convert` | one job | progress callback → `mpsc<AsyncEvent>`; cancel via `Arc<AtomicBool>` + child slot |
| 9 | download job ×N (≤3 active) | `yt_manager::pump` | one job each | progress cb → `mpsc<QueueEvent>`; control `Arc<AtomicU8>` + child slot in |
| 10 | stderr reader ×N | `youtube::run_download` | one download attempt | joins with the job thread |
| 11 | graceful-stop helper | `yt_manager::pause/cancel` | ≤3s | operates on the job’s child slot |

Child processes (yt-dlp/ffmpeg/zenity/…) are separate processes, not
threads; their stdin/stdout/stderr are piped or nulled per call site.

## The three channels

### `AsyncEvent` — general worker results (`app.rs`)
`Search(Vec<YtVideo>)`, `Playlist(Vec<YtVideo>)`,
`FirstVideo{url, playlist}`, `Subtitles(Vec<SubtitleTrack>)`,
`SubtitleFile(PathBuf, String)`, `ProbeDone(Result<ProbeInfo,String>)`,
`SetupDone(SetupReport)`, `UpdateDone(Result<String,String>)`,
`ConvertProgress(f64,String)`, `ConvertDone(Result<PathBuf,String>)`,
`Toast(String)`.
Drained by `Core::drain_async()` → `handle_async()` at the top of every
tick. Workers clone the `Sender` (cheap) and send exactly one terminal
event (except convert-progress, which sends many progress events then
one done).

### `QueueEvent` — download jobs (`yt_manager.rs`)
`Progress{id, progress, status_line, is_postprocess}` (many per job) and
`Finished{id, outcome}` (terminal). Drained by `Core::drain_queue()`,
which forwards **every** event to `DownloadManager::handle_event` —
note that the manager itself consumes the channel semantics: it updates
job rows, may start new jobs via `pump()` (which needs the same
`Sender`), and returns an optional `(id, Result)` for toasts/history sync.

### `mpris::Command` — desktop events
`Toggle, Play, Pause, Stop, Next, Previous, Seek(rel),
SetPosition{track_id, abs}, SetLoop, SetShuffle, SetRate, SetVolume,
OpenUri, Raise, Quit` — see chapter 16. Drained by
`Core::drain_mpris()`. The MPRIS thread also runs a 250 ms snapshot-diff
watcher that emits `PropertiesChanged` signals (chapter 16).

All three are unbounded `std::sync::mpsc` channels drained with
`try_recv()` in the 200 ms tick, so workers never block on the UI and
the UI never blocks on workers. Ordering guarantee used by the code:
within one channel, messages arrive FIFO (progress before finished for
the same job, since one thread sends them sequentially).

## Shared mutable state (the whole list)

| State | Type | Writers → Readers |
|---|---|---|
| `App.frame` | Slint image property | render thread (via event-loop invocation) → UI |
| `RenderHandle.quit/force/pending` | `AtomicBool` | UI ↔ render thread |
| `RenderHandle.size` | `Mutex<(u32,u32)>` | UI (`video-size-changed`) → render thread |
| `Snapshot` (MPRIS) | `Arc<Mutex<…>>` | tick (UI) → D-Bus handlers |
| `mpris_stop` | `Arc<AtomicBool>` | shutdown → mpris thread |
| per-job `control` | `Arc<AtomicU8>` | UI (pause/cancel) → job thread |
| per-job / convert `child` | `Arc<Mutex<Option<Child>>>` | job thread stores → stop helpers / wait |
| converter `cancel` | `Arc<AtomicBool>` | UI → convert thread |
| `ENGINE_CAPS` | static `Mutex<Option<(PathBuf, EngineCaps)>>` | any thread → cached probe |
| `Core` itself | `Rc<RefCell>` | **UI thread only** (callbacks use `Weak` upgrade + `borrow_mut`; tick uses `try_borrow_mut`) |

## Why polling + try_recv instead of an async runtime?

The workload is: one GUI event loop, a handful of blocking subprocess
waits, and mpv property reads. A 200 ms `try_recv` drain is simpler than
wiring every channel into the Slint/cocoa event loop, keeps ordering
deterministic (async → queue → mpris → mpv events → property sync), and
bounds added latency at 200 ms — invisible for progress/seek updates.
The only hard-real-time path (video frames) bypasses the tick entirely
via `invoke_from_event_loop`. `try_borrow_mut` in the tick means a
re-entrant callback can’t panic the timer; the tick simply skips that
cycle.
