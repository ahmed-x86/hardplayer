# 10 — Module `app` (`src/app.rs`) — the `Core` controller

`app.rs` (≈2 430 lines) is the only stateful application module. It owns
the window, the mpv instance, all settings, the download manager, the
resume store, the pending-dialog state, and every relationship between
the UI and the engines.

## Types

| Type | Kind | Purpose |
|---|---|---|
| `Cli` | pub struct | parsed command line (`path`, `device`, `quality`, `search`) — filled by `main::parse_cli` |
| `PlayKind` | enum | `Local` \| `Youtube` — how `begin_play` configures mpv |
| `LoopMode` | enum | `None` \| `Playlist` \| `Track` (+ `as_str()` for UI/MPRIS) |
| `TrackData` | struct | internal playlist row (title/detail/url/is_url) → synced as `Track` |
| `PendingPlay` | struct | a play request parked behind the resume dialog (source + kind) |
| `Task` | enum | running cancellable job handle; currently only `Convert(ConvertCanceller)` |
| `AsyncEvent` | enum | worker→UI messages (below) |
| `Core` | pub struct | the controller itself |

## `Core` fields (grouped)

- **Handles:** `ui: MainWindow`, `mpv: Mpv`, `render: RenderHandle`,
  `timer: Option<slint::Timer>`.
- **Persistent state:** `settings: Settings`, `yt_settings: YtSettings`,
  `dl_manager: DownloadManager`, `resume: ResumeStore`.
- **Playback:** `playlist: Vec<TrackData>`, `current: usize`,
  `loop_mode`, `source: String`, `eof_handled: bool`, `ytdl_errors`
  (last ≤16 ytdl-hook log lines, used to explain stream failures),
  `title_hint`.
- **Subtitles:** `subtitles_on`, `subtitle_tracks: Vec<SubtitleTrack>`,
  `subtitle_status`.
- **YouTube session:** `quality`, `chosen_format` (current mpv
  `ytdl-format` selector).
- **Pending dialogs:** `pending_hw_local`, `pending_hw_url`,
  `pending_quality_url`, `pending_playlist`, `pending_resume`,
  `pending_resume_time`.
- **Search/probe scratch:** `search_results`, `probed_title`,
  `probed_approx_bytes` (for the low-disk warning), `convert_input`.
- **Channels:** `tx/rx: mpsc<AsyncEvent>`, `queue_tx/rx: mpsc<QueueEvent>`,
  `mpris_tx/rx: mpsc<mpris::Command>`, `mpris_snapshot: Arc<Mutex<Snapshot>>`,
  `mpris_stop: Arc<AtomicBool>`, `toast_until: Option<Instant>`.

## Construction (`Core::new`)

1. Load `Settings`, `YtSettings`, `DownloadManager` (history), `ResumeStore`.
2. Pick initial hwdec: CLI `--device` → persisted setting → `"no"`.
3. `Mpv::new(hwdec)` (chapter 11); spawn yt-dlp capability pre-probe thread.
4. `spawn_renderer()` (render thread), create the three channels, start
   MPRIS on its thread with an initial `Snapshot { loop_status: "None" }`.
5. `chosen_format = youtube::format_for(cli.quality or "best")`.
6. `apply_initial_state()` — push hwdec/extension/quality/loop/status into
   `App`, and sync every menu/model (`sync_hw_menu`, `sync_quality_menu`,
   `sync_playlist`, `sync_yt_engine_ui`, `sync_queue_ui`, `sync_history_ui`).

`hwdec()` recomputes the effective backend on demand (CLI > persisted >
`"no"`), so the dialogs/menus always agree with what mpv will use.

## The 200 ms tick (`install_timer` + `tick`)

`install_timer()` (called at the end of `install()`) starts a repeated
Slint timer that `try_borrow_mut`s the `Core` and calls `tick()`:

1. `drain_async()` — apply every pending `AsyncEvent` (chapter 19).
2. `drain_queue()` — feed `QueueEvent`s to the download manager; toast on
   completion/failure; re-sync queue/history UI if anything changed.
3. `drain_mpris()` — execute media-key/desktop commands.
4. `drain_mpv_events()` — log lines (ytdl_hook captured), `EndFile{failed}`
   → `playback_failed()`.
5. If `App.has-media`: read `time-pos`, `duration`, `pause` from mpv into
   `App` (+ `update_time_label`), adopt `media-title` changes (also fixes
   the playlist row’s title when it was a placeholder), handle EOF once
   (`eof_handled` latch).
6. Expire the toast when its deadline passes; refresh the MPRIS snapshot.

## Playback control

- `request_play(source, kind, force_start)` — consults `ResumeStore`;
  if a position > 5s exists and no forced start was given, parks a
  `PendingPlay` and opens the **resume** dialog; otherwise `begin_play`.
- `begin_play()` — resets per-item state (subtitles cleared), then:
  - YouTube: `ytdl=yes`, `ytdl-format=chosen_format`,
    `apply_ytdl_options()` (engine raw options + explicit yt-dlp path via
    `script-opts`, with checked-property fallbacks), `vid=no` for audio;
  - Local: `ytdl=no`, `vid=auto`;
  - both: `start`, `sub-visibility=no`, `hwdec`, `loadfile`; sets
    `has-media/playing/title/time-label` optimistically; for YouTube also
    spawns subtitle-track fetching.
- `playback_failed(mpv_message)` — builds the user-facing reason from the
  captured ytdl-hook lines (`ERROR` lines preferred, run through
  `youtube::classify_error`), special-cases “yt-dlp not found”, then
  `stop()` + status + 10s toast. This is why a dead stream returns to the
  landing screen instead of hanging on “Loading…”.
- `toggle_play`, `stop` (saves resume first, clears all playback UI
  state), `save_resume`, `set_volume`, `seek` (also optimistic UI update).
- Playlist: `next`/`previous` wrap around and save resume position
  first; `play_index` recomputes the format + kicks playlist fetching for
  YouTube tracks, then `begin_play(…, 0.0)` (**bypasses** the resume
  offer — resume is only offered on fresh opens).
- EOF/`handle_eof`: Track loop is handled by mpv itself (`loop-file=inf`
  in `apply_loop_mode`), so EOF with Track loop does nothing; Playlist
  loops via `next()`; None advances or stops at the last track.
  `toggle_repeat` cycles None → Playlist → Track → None.

## Opening media

- `open_file()` → `zenity` picker → `queue_local()`.
- `queue_local(path)` — if hwdec is already decided (CLI or persisted),
  `load_local()` directly; otherwise parks `pending_hw_local` and shows
  the hwdec dialog. `load_local()` builds the folder playlist via
  `config::scan_folder()`, positions `current` on the opened file, and
  plays it from the start via `begin_play(…, 0.0)`.
- Resume offers: `request_play()` is the resume-offering entry point and
  is currently used by the YouTube paths (`prepare_youtube`,
  `confirm_hwdec` for URLs). Local folder playback goes straight to
  `begin_play(…, 0.0)` — positions of local files are still *saved*
  (on stop/next/previous/shutdown) and `PendingPlay` supports the `Local`
  kind, but folder opens don’t prompt today. Playlist item switches
  (`play_index`) also always start at 0.
- `open_url(raw)` — trim; non-URL → `start_search`; else
  `normalize_and_validate_url` (toast on error); Playlist/Channel →
  background `fetch_first_video` → `AsyncEvent::FirstVideo`; otherwise
  clean the URL (YouTube) or keep as-is (other sites), remember playlist
  context for `watch?v=&list=`, and `handle_youtube_url()`.
- `handle_youtube_url()` — parks `pending_quality_url`; with
  `--quality` goes straight to `prepare_youtube`, else opens the quality
  dialog. `prepare_youtube()` seeds a one-item playlist, spawns playlist
  fetching if needed, then either `request_play` (hwdec known) or parks
  `pending_hw_url` + hwdec dialog.
- `spawn_playlist_if_needed()` — one-shot: consumes `pending_playlist`,
  fetches entries on a thread; `AsyncEvent::Playlist` replaces the
  playlist and re-points `current` at the playing video (URL-cleaned
  comparison).
- Search: `start_search_with_options()` clears results, opens the search
  dialog in “Searching…” state, spawns `youtube::search_with`
  (count clamped 1–25 by the engine), results arrive as
  `AsyncEvent::Search` → dialog re-populated. Result actions:
  play (`prepare_youtube` after storing the result list), download
  (open download dialog with the URL), copy (`copy_to_clipboard`).
- Subtitles: `spawn_subtitles()` fetches the track list (manual + auto);
  `subtitle_selected(code)` — `"off"` hides subs; otherwise downloads the
  .srt to temp on a thread → `AsyncEvent::SubtitleFile` → mpv `sub-add` +
  visibility on. `toggle_subtitles()` just flips `sub-visibility`.

## Dialogs and settings

- `open_dialog(kind)` switch: `url` (clears value), `download`
  (re-syncs all download models; pre-fills the URL from the currently
  playing stream), `convert` (fills input), `info`
  (`config::ffmpeg_version()`), `subtitle` (syncs menu; no modal body —
  see chapter 09), others ignored.
- `dialog-confirm(action, value)` dispatch (in `install`): `hwdec` →
  `confirm_hwdec` (apply session hwdec *without* persisting, close, then
  continue the parked play/load), `quality` → `confirm_quality`,
  `resume` → `confirm_resume` (continue at saved time, or clear + start
  over), `url` → close + `open_url`.
- `set_hwdec`/`reset_hwdec` (menu paths) **persist** via `Settings`;
  `confirm_hwdec` (dialog path) deliberately does not — answering the
  first-run question doesn’t silently write preferences… except the
  YouTube/local pending flows rely on it for that session only.
  (Persist via the Hardware menu when wanted.)
- `set_extension`, `set_download_dir`, `reset_download_dir` — persist +
  toast + UI sync.

## Download center wiring

- `probe_download_url()` — validate/normalize (error → probe-error card),
  set `probing`, spawn `youtube::probe_url` (playlist probing allowed
  when the URL classifies as playlist/channel or the advanced toggle is
  on) → `AsyncEvent::ProbeDone` fills probe card + quality chips (or the
  error text).
- `build_request_from_ui(url)` — snapshots every `Download` field into a
  `youtube::DownloadRequest` (`wait-for-live` → `wait_for_video:
  Some(30)` seconds), output dir from settings, temp dir from
  `YtSettings::temp_dir()`.
- `enqueue_urls()` — low-disk warning (probed estimate vs
  `available_disk_bytes`), preset label (`"audio-format"` or
  `"quality · container"`), enqueues each URL (probed title for single),
  `pump()`s the manager, syncs UI. `start_download_impl` handles
  multi-line URL text (`parse_batch_urls`), duplicate-in-history/queue
  notice, and Jumps to the Queue tab for `start-download`.
- Job actions (`job_pause/resume/cancel/retry_client/open…`,
  `clear_finished_jobs`, history actions, `open_last_downloaded`) are
  thin `DownloadManager` delegations + `sync_queue_ui()`.
- `save_yt_settings()` — validates the filename template first (refuses
  to save on error), copies `YtEngine`+`Download` fields into
  `yt_settings` with clamps (fragments 1–16, jobs 1–3, retries 1–100),
  saves JSON.
- Setup/update: `run_setup_check(smoke)` / `update_ytdlp()` /
  `install_managed_ytdlp()` spawn threads → `AsyncEvent::SetupDone` /
  `UpdateDone` (which re-runs a plain check after a successful update);
  `remove_managed_ytdlp()` is synchronous (file delete).

## Converter wiring

`start_convert(encoder)` reads `Convert.mode`, takes the chosen input
(picker if none), creates cancel plumbing (`Arc<AtomicBool>` +
child slot), stores `Task::Convert`, sets `App.busy`, spawns a thread
running `convert::run` → `AsyncEvent::ConvertProgress/ConvertDone`
(busy cleared, task dropped, toast). `cancel_task()` cancels via the
`Task` handle. Note the dialog’s encoder chips call `start-convert`
directly, so conversions can be started from a chip as well as the
footer’s Start button (which defaults to "By CPU").

## MPRIS bridge

`drain_mpris()` maps `mpris::Command` → the same methods the UI uses
(Toggle/Play/Pause/Stop/Next/Previous/relative Seek/absolute
SetPosition/SetLoop/Quit→save resume + `slint::quit_event_loop()`).
`update_mpris_snapshot()` copies `App` state + loop mode into the shared
snapshot the D-Bus thread reads.

## `install()` — callback registration

`install(core)` registers every `Logic` callback. Two styles:

- `simple!(on_x, method)` macro for no-arg methods
  (toggle-play/stop/next/…, download-center and setup actions);
- explicit blocks with `Rc::downgrade(core)` → `weak.upgrade()` →
  `borrow_mut()` for argument-carrying callbacks.

Notable registrations: `on_format_time` (pure, `config::format_time`),
`on_toggle_playlist` (flips `App.playlist-open` directly),
`on_key_action` (±5s, ±60s with Shift, seek-back/forward),
`on_video_size_changed` (multiplies by the window scale factor →
`RenderHandle::set_size`), `on_startup_submit` (URL vs search),
`on_open_subtitle_menu` (lazy-fetches tracks if empty),
`on_dialog_confirm` (dispatch described above), and finally
`Core::install_timer(core)`. Weak references let the UI and controller
drop cleanly at shutdown.
