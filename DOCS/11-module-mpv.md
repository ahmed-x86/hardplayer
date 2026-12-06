# 11 — Module `mpv` (`src/mpv.rs`) — libmpv FFI + software renderer

A minimal, dependency-free binding: the ~25 libmpv C functions HardPlayer
needs are declared in one `unsafe extern "C"` block and wrapped by a small
safe-ish API. No `libmpv` crate is used; `build.rs` links `-lmpv`.

## FFI surface

Opaque handle types (`MpvHandle`, `MpvRenderContext` — zero-sized,
`#[repr(C)]`), `MpvRenderParam { kind, data }`, and event structs mirroring
`client.h`:

| Struct | Mirrors | Fields used |
|---|---|---|
| `MpvEventRaw` | `mpv_event` | `event_id`, `error`, `reply_userdata`, `data` |
| `MpvEventEndFile` | `mpv_event_end_file` | `reason` (4 = `MPV_END_FILE_REASON_ERROR`), `error` |
| `MpvEventLogMessage` | `mpv_event_log_message` | `prefix`, `level`, `text`, `log_level` |

Constants: property formats (`FLAG=3`, `INT64=4`, `DOUBLE=5`), render
params (`API_TYPE=1`, `SW_SIZE=17`, `SW_FORMAT=18`, `SW_STRIDE=19`,
`SW_POINTER=20`), `MPV_RENDER_UPDATE_FRAME=1`, event ids
(`NONE/SHUTDOWN/LOG_MESSAGE/START_FILE/END_FILE/FILE_LOADED`).

Functions bound: `mpv_create`, `mpv_initialize`, `mpv_terminate_destroy`,
`mpv_set_option_string`, `mpv_set_property_string`,
`mpv_get_property_string`, `mpv_get_property`, `mpv_command`,
`mpv_wait_event`, `mpv_request_log_messages`, `mpv_error_string`,
`mpv_free`, `mpv_render_context_create/render/update/free`.

## `Mpv` wrapper

`Mpv { handle: *mut MpvHandle }`, `unsafe impl Send+Sync` (libmpv’s client
API is thread-safe; render-context ownership is respected by confining it
to the render thread). `Drop` calls `mpv_terminate_destroy`.

- `Mpv::new(hwdec)` — create → `configure_before_init(hwdec)` →
  `initialize()` → `pause=yes` → `mpv_request_log_messages("warn")`
  (without this, yt-dlp failures inside the ytdl hook would be silent —
  the app uses those lines to explain load failures).
- `configure_before_init()` — options that must precede initialization:

  | Option | Value | Why |
  |---|---|---|
  | `vo` | `libmpv` | software render API |
  | `idle`, `keep-open` | `yes` | stay alive between files |
  | `osc`, `input-default-bindings`, `input-vo-keyboard`, `input-terminal`, `terminal` | `no` | HardPlayer owns input/display |
  | `config` | `no` | ignore user mpv.conf (deterministic behavior) |
  | `force-window` | `yes` | |
  | `hwdec` | caller-supplied | decoding backend |
  | `cache`, `demuxer-max-bytes=150M`, `demuxer-readahead-secs=20`, `framedrop=vo`, `video-sync=audio` | | streaming-friendly defaults |
  | `sub-*` | color `#c4a6f1`, back `#B31d1d2c`, opaque-box, size 3, shadow 0, margin-y 40, ass-override strip, fix-timing no, force/use margins yes, align-y bottom, `sub-auto=fuzzy`, `slang=ar,en` | subtitle look |
  | `ytdl` | `yes` | enable the ytdl hook for URL playback |
  | `ytdl-raw-options` | `ignore-config=,write-subs=,write-auto-subs=,sub-langs=%7%en.*,ar` | minimal defaults; `%7%` escapes the comma in `en,ar` via mpv’s `%len%value` syntax (see `youtube::mpv_kv`) — a bare comma makes mpv reject the whole option |

- Accessors: `set_option`, `set_property`, `set_property_checked`
  (returns mpv’s error string — used for `ytdl-raw-options`/`script-opts`
  so rejections are logged + fallen back instead of silent),
  `get_string` (frees with `mpv_free`), `get_double`, `get_flag`,
  `get_i64`, `command(args)` (null-terminated argv), convenience
  `load(source)` (`loadfile`), `stop()`, `raw()`.
- `poll_events()` — **UI thread only**: drains up to 128 queued events
  with a zero timeout and maps them to the owned `MpvEvent` enum:
  `Log { prefix, text }`, `StartFile`, `FileLoaded`,
  `EndFile { failed, message }` (message = `mpv_error_string` when the
  end reason is ERROR), `Shutdown`. Unknown ids are skipped.

## Software renderer (`spawn_renderer` + `render_loop`)

`spawn_renderer(&mpv, ui_weak) -> RenderHandle` starts thread
`mpv-render`. `RenderHandle` is the UI↔renderer control block:
`quit`, `force` (re-render even without a new frame), `size:
Mutex<(u32,u32)>` (initial 1280×720), `pending` (a rendered frame is
waiting for the UI thread).

`RenderHandle::set_size(w, h)` clamps to min 2, max 1920×1080, and sets
`force` when the size actually changes (the UI passes window size × scale
factor via `Logic.video-size-changed`).

`render_loop`:
1. Create the render context with `API_TYPE = "sw"`.
2. Loop: poll `mpv_render_context_update`; skip (sleep 6ms) unless
   `UPDATE_FRAME`, forced, or resized.
3. Render into a reused `Vec<u8>` (`rgb0` format, stride = width·4),
   then force every alpha byte to 255 (`rgb0` leaves alpha untouched).
4. **Backpressure:** if `pending` was already set, drop the frame —
   the UI is behind; newest-frame-wins happens on the next cycle.
5. Clone the buffer and `slint::invoke_from_event_loop`: build a
   `SharedPixelBuffer<Rgba8Pixel>`, copy pixels, set `App.frame` on the
   upgraded window; clear `pending`. If the event loop is gone, exit.
6. On quit, `mpv_render_context_free`.

Frame drops are a deliberate quality/latency trade: under load the video
shows fewer frames rather than accumulating latency.

## Ownership/threading contract

- `poll_events()` and normal property/command calls: main/UI thread.
- Render context create/render/update/free: render thread only.
- The raw handle crosses to the render thread as `usize`
  (`mpv.raw() as usize` → cast back), sound because libmpv allows
  concurrent client calls and the context is documented MT-safe for this
  usage pattern.
- `Mpv` itself must outlive the render thread: `Core::shutdown()` stops
  the renderer (`RenderHandle::stop`) before `mpv.stop()`, and `Core`
  (which owns both) drops after `ui.run()` returns.
