# 07 — Theme, globals and data structs

## Theme (`ui/theme/`)

### `palette.slint` — global `Palette`
The single-accent cinema theme. All colors are `out` (read-only) constants:

| Token | Value | Used for |
|---|---|---|
| `void` | `#000000` | window/video background |
| `crust` | `#0a0a0c` | top bar |
| `mantle` | `#121214` | dialog panels, menus |
| `base` | `#18181b` | input fields, list wells |
| `surface0/1/2` | `#212124` / `#2b2b2f` / `#3a3a40` | raised surfaces, hover/pressed steps |
| `line` | `#2e2e33` | borders, dividers |
| `text` / `subtext` / `faint` | `#f2f2f4` / `#a6a6ad` / `#6e6e76` | primary / secondary / disabled text |
| `accent` | `#e50914` | the one red accent (progress, selection, primary buttons) |
| `accent-hover` | `#ff1f2d` | accent hover |
| `accent-dim` | `#4a0d11` | accent-tinted resting fill (active chips) |

Rust never reads `Palette`; it is Slint-internal (but re-exported from
`main.slint` for parity with the pre-split file).

### `metrics.slint` — global `Metrics`
Top-bar geometry, computed from a few constants so the three pills and
their dropdowns share one source of truth:

```
logo-x: 20px   logo-w: 128px   gap: 6px
pill-h-w: 118px (Hardware)  pill-y-w: 106px (YouTube)  pill-c-w: 122px (Converter)
hw-x = logo-x + logo-w + 12px
yt-x = hw-x + pill-h-w + gap
cv-x = yt-x + pill-y-w + gap
```

`TopBar` positions the pills with these; the menus in `ui/menus/` anchor
their dropdowns at the same `hw-x`/`yt-x`/`cv-x` (+274 px for flyouts —
dropdown width 272 + 2 px overlap).

## Globals (`ui/globals/`)

Globals are Slint singletons shared between the `.slint` files and Rust
(`ui.global::<App>()`). All properties below are `in-out` unless noted.

### `app.slint` — global `App` (player + dialog state)
Always kept in sync by `Core` (`src/app.rs`):

| Property | Type | Meaning |
|---|---|---|
| `has-media`, `playing`, `paused` | bool | playback state (mirrors mpv) |
| `position`, `duration` | float (s) | seek-bar values |
| `time-label` | string | `"mm:ss / mm:ss"` or `"-mm:ss / …"` when `show-remaining` |
| `title` | string | window title = `"{title} — HardPlayer"` when set |
| `detail`, `status-line` | string | secondary/status text under the video area |
| `loop-mode` | string | `"None" \| "Playlist" \| "Track"` |
| `hwdec` | string | current backend (`no`, `vaapi`, `nvdec`, …) |
| `extension` | string | default download extension (`mp4` default) |
| `quality` | string | current YouTube quality id |
| `playlist-open`, `current-track` | bool / int (−1 = none) | sidebar state |
| `subtitles-on`, `show-remaining` | bool | toggles |
| `frame` | image | current video frame from the render thread |
| `tracks` | `[Track]` | playlist model |
| `hw-options`, `quality-options`, `subtitle-tracks` | `[MenuEntry]` | menu models |
| `subtitles-status` | string | e.g. `"3 subtitle track(s)"`, shown as the “Off” row label |
| `dialog`, `dialog-title`, `dialog-message`, `dialog-value` | string | modal state; `dialog` ∈ `"",hwdec,quality,resume,url,search,download,convert,info` |
| `info-text`, `resume-time` | string | info dialog body / formatted saved position |
| `progress`, `progress-text`, `busy`, `can-cancel` | float/string/bool | generic task progress (converter uses its own globals too) |
| `toast` | string | bottom-center transient message ("" = hidden) |
| `search-results`, `search-query`, `search-count`, `search-newest` | `[SearchEntry]`/string/int/bool | search dialog state |
| `volume` | float 0–100 | volume (UI mirrors mpv; `M`/arrows mutate both) |

### `download.slint` — global `Download` (download center)
Request-building fields are read by `Core::build_request_from_ui()`:

| Group | Fields |
|---|---|
| form | `url`, `quality`, `compat-h264`, `container`, `audio-format`, `audio-quality`, `subs`, `sub-langs`, `embed-subs`, `thumb`, `chapters`, `metadata`, `info-json`, `split-chapters`, `sponsorblock` (`off/mark/remove`), `clip-range`, `exact-cuts`, `is-playlist`, `playlist-items`, `live-from-start`, `wait-for-live`, `hls-mpegts` |
| probe | `probing`, `probe-title`, `probe-meta`, `probe-error`, `probe-qualities: [ProbeQuality]`, `show-advanced` |
| status | `status`, `progress`, `last-output-path` |
| queue/history | `queue-items: [QueueEntry]`, `active-count`, `history-items: [HistoryItem]`, `expanded-error-id` (−1 = collapsed) |
| navigation | `tab` ∈ `new,queue,history,settings,setup` |

### `yt-engine.slint` — global `YtEngine` (engine settings UI)
Mirror of `youtube::YtSettings` for the settings/setup tabs:
`sub-langs`, `embed-subs`, `sponsorblock-cats`, `rate-limit`,
`concurrent-fragments`, `concurrent-jobs`, `retries`, `proxy`,
`cookies-mode` (`none/browser/file`), `cookies-browser`, `cookies-file`,
`player-client`, `js-runtime`, `remote-ejs`, `restrict-filenames`,
`use-archive`, `delete-part-on-cancel`, `filename-template`,
`update-channel`, `use-aria2`, `download-dir-display` (read-only display
of the configured folder); plus setup state `checking`, `updating`,
`is-managed`, `setup-report`, `setup-status`.

`Core::sync_yt_engine_ui()` writes it from `YtSettings` on dialog open;
`Core::save_yt_settings()` reads it back (validating the template).

### `convert.slint` — global `Convert`
`mode` (`"To MP4"`, … — same strings the converter menu produces),
`input`, `status`, `progress`.

### `logic.slint` — global `Logic` (callbacks into Rust)
Declaration only; implementations are registered in `app::install()`:

- Transport: `toggle-play`, `stop`, `next`, `previous`, `seek(float)`,
  `volume(float)`, `toggle-repeat`, `toggle-subtitles`,
  `toggle-playlist`, `toggle-time-display`, `key-action(string,bool,bool)`,
  `video-size-changed(length,length)`.
- Opening media: `open-file`, `open-url(string)`, `startup-submit(string)`,
  `search(string)`, `search-with-options(string,int,bool)`,
  `track-selected(int)`, `subtitle-selected(string)`,
  `search-result-selected(int)`, `search-download-result(int)`,
  `search-copy-result(int)`, `copy-to-clipboard(string)`.
- Settings/menus: `set-hwdec(string)`, `reset-hwdec`,
  `set-extension(string)`, `set-download-dir`, `reset-download-dir`,
  `open-info`, `open-subtitle-menu`.
- Dialogs: `open-dialog(string)`, `close-dialog`,
  `dialog-confirm(string,string)`, `cancel-task`.
- Converter: `choose-convert-input`, `start-convert(string)` (encoder name).
- Download center: `paste-download-url`, `import-batch-file`,
  `probe-download-url`, `enqueue-download`, `start-download`,
  `job-pause/resume/cancel(int[,bool])`, `job-retry-client(int)`,
  `job-open-file/folder(int)`, `clear-finished-jobs`,
  `history-open-file/folder/redownload(int)`, `clear-history`,
  `save-yt-settings`, `pick-cookies-file`, `run-setup-check(bool)`,
  `update-ytdlp`, `install-managed-ytdlp`, `remove-managed-ytdlp`,
  `open-last-downloaded(bool)`.
- `format-time(float) -> string` is a **pure** callback implemented
  directly by `config::format_time` (used by the seek-bar tooltip).

See chapter 10 for what each handler does in Rust.

## Data structs (`ui/models/`)

| Struct | File | Fields | Filled from |
|---|---|---|---|
| `Track` | `track.slint` | `index:int, title, detail, url: string, is-url: bool` | local folder scan / YouTube playlist |
| `MenuEntry` | `menu-entry.slint` | `label, value: string, checked: bool` | hw options, quality options, subtitle tracks |
| `SearchEntry` | `search-entry.slint` | `title, detail, url: string` | `youtube::search_with` results |
| `ProbeQuality` | `probe-quality.slint` | `id, label, size-text: string, has-h264: bool` | `youtube::probe_url` → `QualityChoice` |
| `QueueEntry` | `queue-entry.slint` | `id:int, title, preset, status, status-line: string, progress: float, error-raw: string, can-retry-client, has-output: bool` | `yt_manager::DownloadJob` |
| `HistoryItem` | `history-item.slint` | `title, url, path, preset, size-text: string` | `yt_manager::HistoryEntry` |

These structs are generated into Rust by `include_modules!()` and are the
exact payloads of the corresponding `VecModel`s in `App`/`Download`.
