# 09 — Menus and dialogs

## Top-bar menus (`ui/menus/`)

All three menus are overlays owned by `MainWindow`: `menu` ∈
`"",hardware,youtube,convert` and `menu-sub` (the open flyout) are
two-way-bound from the window into each menu component. Clicking away
(anywhere else) or choosing an item clears `menu`; `changed menu` resets
`menu-sub`. Dropdowns anchor at y=58px under their pill
(`Metrics.hw-x/yt-x/cv-x`); flyouts sit at +274px x and are offset in y by
row height (36px) × row index + 6px padding — keep that formula in sync
if row order changes.

### `hardware-menu.slint` — `HardwareMenu`
One row, **Default Backend**, whose flyout lists `App.hw-options`
(`MenuEntry`s from `config::hardware_options()`, checked = current),
then a separator and **Reset Default**.
Activate → `Logic.set-hwdec(v)` / `Logic.reset-hwdec()`, menu closes.

### `youtube-menu.slint` — `YoutubeMenu`
Rows (hovering a plain row clears `menu-sub`):
- **Download Video / Playlist** → `Download.tab="new"`, `open-dialog("download")`
- **Queue & History** (label shows active count when >0) → tab `queue`
- Flyout **Download Location**: Set Download Folder (`Logic.set-download-dir`,
  `zenity` picker), Reset to Default
- Flyout **Default Extension**: `.mp4/.mkv/.webm` (checked = `App.extension`,
  `Logic.set-extension`)
- **Engine Settings** → tab `settings`; **Check Setup & Update** → tab
  `setup` + `Logic.run-setup-check(false)`

### `convert-menu.slint` — `ConvertMenu`
Three flyouts — **Video** (To MP4/MKV/WebM, To DaVinci (ProRes) → mode
`To DaVinci`, Mute Video), **Audio** (To MP3, Extract Audio), **Image**
(To JPG/WebP/GIF). Choosing sets `Convert.mode` and opens the converter
dialog. Mode strings are the contract with `convert.rs` (chapter 15).

## Modal dialogs (`ui/dialogs/`)

### `modal-dialog.slint` — `ModalDialog`
Dim scrim (`rgba(0,0,0,0.66)`) + centered `DialogShell`. It owns the
sizing table (previously inline in `MainWindow`):

| `App.dialog` | panel-width | panel-height | auto-height | closable |
|---|---|---|---|---|
| `download` | min(w−40, 760) | min(h−32, 640) | tabs `new`/`settings` | always |
| `search` | min(w−40, 640) | min(h−40, 560) | — | when !busy |
| `quality`, `hwdec` | 560 | 400 | — | when !busy |
| `convert` | 560 | 460 | — | when !busy |
| `info` | 560 | 440 | — | when !busy |
| others (`resume`, `url`, …) | 560 | 280 | — | when !busy |

`heading` = `App.dialog-title`; `close` → `Logic.close-dialog()`.
Bodies are switched by `App.dialog` and each is its own file below.

### `hwdec-dialog.slint` / `quality-dialog.slint`
Message line + a `MenuRow` per option (`App.hw-options` /
`App.quality-options`); activating sends
`Logic.dialog-confirm("hwdec"|"quality", value)`. (The Hardware *menu*
is the persistent path; this dialog is the first-run/session path and is
also opened by the bottom-bar settings button.)

### `resume-dialog.slint`
Message, accent line `Saved position {App.resume-time}`, buttons
**Start over** (`dialog-confirm("resume","restart")` → clears the stored
position) and **Continue at …** (`"continue"`).

### `url-dialog.slint`
Text field bound two-way to `App.dialog-value` + **Play / Search**;
Enter or button → `dialog-confirm("url", value)` (Rust closes the dialog
and calls `open_url`, which searches if the text isn’t a URL).

### `search-dialog.slint`
Toolbar: query field (`App.search-query`, Enter re-searches), **Newest/
Relevant** toggle chip, **8/15 items** chip, red **Search** — toggles
re-run `search-with-options` immediately when a query exists. Results
`ListView` (58px rows): title + `uploader · duration`, row click plays,
download-icon calls `search-download-result`, link-icon copies the URL.
Footer hint swaps between “Enter a query…” and the click guidance.

### `download-dialog.slint` — Download Center shell
Tab bar (**Download**, **Queue (a/b)**, **History (n)**, **Settings**,
**Setup & Update** — accent chips writing `Download.tab`; opening Setup
auto-runs a check if the report is empty), the active tab body, and a
shared footer: **Close**, and on the Download tab **Add to Queue**
(`enqueue-download`) + red **Download & View Queue** (`start-download`).

Tab bodies (each its own file):

- **`download-new-tab.slint`** (`ScrollView`) — URL row (field bound to
  `Download.url`; **Paste** → `paste-download-url`, **Fetch Info** →
  `probe-download-url`, **Batch .txt** → `import-batch-file`), probe
  result card (title/meta/error), quality chips: probed qualities wrap
  4-per-row with estimated sizes when present, otherwise the static
  `App.quality-options`. Non-audio: H.264-compat `CheckRow` (forces
  container mp4) + container chips. Audio: format chips
  (mp3/m4a/opus/flac/wav/best) + bitrate chips (Best/320K/192K/128K) when
  lossy. Toggle row: Subtitles/Thumbnail/Chapters/Embed Tags/.info.json.
  Advanced toggle reveals the playlist/clip/SponsorBlock/live panel
  (items range, split chapters, clip range + exact cuts, `off/mark/
  remove`, live-from-start/wait/HLS-MPEGTS, subtitle langs + embed) and
  the `Save to: …` path. Bottom: `ProgressBar`, status line with
  Open File/Folder chips after a download, rights notice.
- **`download-queue-tab.slint`** — header (count, **Clear Finished**) +
  job rows (78px, 148px when its error log is expanded): title,
  `[preset] status` (green completed, red failed), progress bar,
  status-line, and per-status actions — Pause/Cancel while downloading,
  Cancel while queued, Resume/Delete .part when paused/canceled,
  Retry/Next Client/Details when failed, Open/Folder when completed;
  expanded log is monospace with **Copy Log**.
- **`download-history-tab.slint`** — rows with title + `preset · size`,
  **Open / Folder / Re-DL** (re-DL refills the Download tab and probes);
  **Clear History** in the header.
- **`download-settings-tab.slint`** (`ScrollView`) — player-client chips
  (auto/mweb/tv/web_safari/android_vr/web), JS-runtime chips
  (auto/deno/node/quickjs/none) + Remote EJS, cookies mode chips with
  browser chips or file picker, proxy + rate-limit fields, concurrent
  jobs (1–3) / fragments (1/4/8) + aria2c, filename-template field with
  Default/Channel-Date presets, archive/ASCII/delete-part checks,
  SponsorBlock categories, red **Save Settings** (`save-yt-settings`).
- **`download-setup-tab.slint`** — **Check Setup** / **Run Live Smoke
  Test** buttons (disabled while `YtEngine.checking`), update-channel
  chips, the monospace `setup-report` pane, `setup-status` line, and
  **Update yt-dlp** / **Install Managed Binary (SHA-256)** /
  **Use System yt-dlp** (latter only when `is-managed`).

### `convert-dialog.slint`
`Target: {Convert.mode}`, input row (path or “No file selected” +
**Browse…** → `choose-convert-input`), encoder row (**By CPU / By CUDA /
By NVENC** — clicking one starts immediately), note that image/audio/mute
ignore the encoder, `ProgressBar`, status text, footer **Close** (hidden
while busy) and **Start/Cancel** (`start-convert("By CPU")` /
`cancel-task`).

### `info-dialog.slint`
Monospace `App.info-text` (from `config::ffmpeg_version()`: ffmpeg, mpv,
yt-dlp version+path, JS runtime) + **Close**.

## Dialog state machine (Rust side)

`App.dialog` is the single source of truth, set via
`Core::set_dialog(kind,title,message)` and cleared with `close-dialog`
or `dialog-confirm` dispatch. Kinds set from Rust: `hwdec`, `quality`,
`resume`, `url`, `search`, `download`, `convert`, `info`, and `subtitle`
(handled in `open_dialog` though there is no dedicated body file — the
`SubtitleMenu` popover is the subtitle UI; `dialog-confirm` has no
`subtitle` arm). While a dialog is open, auto-hide is suppressed
(`hide-ui` requires `App.dialog == ""`).

The shell’s ✕ button is not a plain close for two kinds (handled in
`install()`’s `on_close_dialog`): on `hwdec` it confirms the currently
checked backend — which **saves it** to `~/.cache/hardplayer/hw.txt`, so
the hardware dialog is only ever asked the first time — and continues
the parked playback; on `resume` it means “start over”. The hwdec dialog
message says so explicitly: *“This choice is saved and won’t be asked
again.”*
