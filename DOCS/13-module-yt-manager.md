# 13 — Module `yt_manager` (`src/yt_manager.rs`) — download queue

`yt_manager.rs` (≈430 lines) owns *policy* for downloads: which jobs run
when, pause/resume/cancel/retry semantics, client-fallback memory, and
the persistent history. The wire protocol lives in `youtube.rs`.

## Types

| Type | Purpose |
|---|---|
| `JobStatus` | `Queued, Downloading, PostProcessing, Paused, Completed, Failed, Canceled` (+ `as_str()` for the UI, `is_active()` = downloading/postprocessing) |
| `DownloadJob` | one queue row: `id`, `url`, `title`, `preset_label`, the full `DownloadRequest`, `status`, `progress`, `status_line`, `output_path`, `error_friendly`, `error_raw`, `can_retry_client`, `client_idx: Option<usize>` (position in the fallback-client list), `control: Arc<AtomicU8>`, `child: Arc<Mutex<Option<Child>>>` |
| `HistoryEntry` | `url, title, path, preset, size_bytes, timestamp` (persisted) |
| `QueueEvent` | worker→manager messages: `Progress{id, progress, status_line, is_postprocess}`, `Finished{id, outcome}` |
| `DownloadManager` | `jobs: Vec<DownloadJob>` (newest first), `history`, `next_id` |

`FALLBACK_CLIENTS = ["mweb", "tv", "web_safari", "android_vr"]` — the
manual “Next Client” rotation (distinct from, and composing with, the
engine’s automatic per-attempt fallbacks).

## Lifecycle

- `new()` — loads history from `data_dir()/yt_history.json` (missing or
  corrupt → empty).
- `enqueue(title, preset_label, request) -> id` — inserts at the front
  (so the UI shows newest first), status `Queued`, fresh control/child
  slots. Empty title falls back to the URL.
- `active_count()` — downloading + postprocessing jobs.
- `is_in_history_or_queue(url)` — duplicate detection using
  `youtube::clean_youtube_url` normalization (canceled jobs ignored).

### `pump(settings, tx)` — starting work
Called after enqueue, resume, retry, and every finish. Starts oldest
queued jobs first (they sit at the back of the vec) until
`max_active = settings.concurrent_jobs.clamp(1,3)` is reached. Each job
spawns a thread that calls `youtube::run_download` with its own cloned
request/control/child slots and an optional forced client
(`client_idx` → `FALLBACK_CLIENTS[client_idx]`); progress callbacks are
translated into `QueueEvent::Progress` (with `is_postprocess` guessed
from keywords — *Merging/Converting/Embedding/Moving/SponsorBlock/
Post-processing* — so the UI can show the postprocessing state), and the
final result becomes `QueueEvent::Finished`.

### `handle_event(event, settings, tx) -> Option<(id, Result<path, friendly>)>`
Applied on the UI thread (`Core::drain_queue`):
- `Progress` — updates the job’s progress/status (only while active).
- `Finished`:
  - `Ok(outcome)` → Completed, progress 1.0, `output_path` set, size from
    filesystem metadata, history entry prepended + truncated to 200 +
    saved; returns `Ok(path)` for a toast.
  - `Paused` → Paused (“partial file kept for resume”).
  - `Canceled` → Canceled.
  - `Error{..}` → Failed with friendly + raw error stored (raw feeds the
    expandable log in the UI; `client_dependent` → `can_retry_client`);
    returns `Err(friendly)` for a toast.
  - Always `pump()`s afterwards to fill the freed slot.

### User actions
- `pause(id)` — sets `CONTROL_PAUSE` and stops the child gracefully on a
  spare thread (SIGTERM → 3s → SIGKILL, in `youtube.rs`); the worker then
  unwinds into a `Paused` outcome. yt-dlp keeps `.part` files, so resume
  continues where it stopped.
- `resume(id, settings, tx)` — Paused/Failed/Canceled → Queued (control
  reset, errors cleared), then `pump()`.
- `retry_next_client(id, settings, tx)` — advances `client_idx`
  (mod `FALLBACK_CLIENTS.len()`), queues with that forced client.
- `cancel(id, delete_parts)` — control = `CONTROL_CANCEL_DELETE` or
  `CONTROL_CANCEL_KEEP`; active jobs get the graceful-stop treatment,
  inactive jobs go straight to Canceled. Delete-parts additionally
  removes `.part`/`.ytdl`/`part-Frag*` files (in the engine).
- `clear_finished()` — drops Completed+Canceled rows (history untouched).
- `clear_history()` — clears + persists empty history.
- `find(id)` — lookup for the UI’s open-file/folder actions.

## Persistence

`history_path()` = `config::data_dir()/yt_history.json`; a JSON array of
`{url,title,path,preset,size_bytes,timestamp}` objects, pretty-printed.
Load is tolerant: a malformed file or missing fields degrade to defaults
(preset `"best"`, sizes 0). Save is best-effort (errors ignored — history
is a convenience, not critical state).

## Threading notes

Threads spawned per running job outlive the manager call that created
them; all communication returns through the `QueueEvent` channel owned
by `Core`. The `control`/`child` `Arc`s are the only shared mutable state
per job, which is what makes pause/cancel from the UI thread safe.
