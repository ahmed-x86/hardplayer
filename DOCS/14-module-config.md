# 14 — Module `config` (`src/config.rs`) — settings & platform helpers

A leaf module of small, dependency-light helpers used by every other
module: XDG directory resolution, two tiny persistence stores, hardware
detection, and wrappers around `zenity`, the clipboard, `xdg-open`, and
common formatting. (≈480 lines.)

## Directories

| Function | Returns |
|---|---|
| `home()` | `$HOME` or `"."` |
| `cache_dir()` | `~/.cache/hardplayer` |
| `config_dir()` | `~/.config/hardplayer` |
| `data_dir()` | `$XDG_DATA_HOME/hardplayer` if set/non-empty, else `~/.local/share/hardplayer` |

## `Settings` — three text files in the cache dir
Plain one-value files (kept compatible with the original Python app’s
`~/.cache/hardplayer/*.txt`):

| Field | File | API |
|---|---|---|
| `hwdec: Option<String>` | `hw.txt` | `save_hwdec` / `reset_hwdec` (reset deletes the file) |
| `yt_extension: Option<String>` | `youtube_video_ext.txt` | `save_extension`; `extension()` defaults `"mp4"` |
| `download_dir: Option<PathBuf>` | `download_path.txt` | `save_download_dir` / `reset_download_dir`; `download_dir()` returns the stored dir only if it still exists, else the current dir |

`load()` reads all three (trimmed; empty = absent). Writes create parent
directories. `reset_extension()` exists for symmetry but the UI’s
extension choice is set-only.

## `ResumeStore` — `~/.config/hardplayer/resume_data.json`
A `HashMap<source, seconds>` (`f64`) persisted as pretty JSON.

- `load()` — tolerant parse; corrupt/missing → empty.
- `get(source)` — 0.0 when unknown.
- `save(source, position, duration)` — guards: empty source or negative
  position ignored; position < 5s ignored (don’t offer resume for
  just-started videos); if `duration − position < 5s` the entry is
  **cleared** (video finished — don’t offer resume at the end). Otherwise
  insert + flush.
- `clear(source)` — remove + flush (only writes when something changed).

Callers: `Core::save_resume()` on stop/next/previous/shutdown;
`Core::request_play()` reads; resume dialog’s “Start over” clears.

## Formatting & misc helpers

- `format_time(seconds, force_hours)` — `mm:ss` or `hh:mm:ss`;
  non-finite/negative → `"00:00"`. Locale-independent; used by the UI
  label, seek tooltip (via the pure `Logic.format-time`), dialogs.
- `format_bytes(n)` — `B/KB/MB/GB` (1024-based, trimmed precision);
  `format_speed(bps)` → `"<bytes>/s"` or `"—"`.
- `unix_timestamp()` — seconds since epoch (history entries).
- `run(program, args)` — run + capture stdout on success (used all over
  the codebase for `lspci`, `ffmpeg -version`, JS-runtime probes…).
- `available_disk_bytes(dir)` — `df -B1 --output=avail` against the dir
  or its nearest existing parent (low-disk warning before downloads).

## Hardware detection — `hardware_options() -> Vec<(label, value)>`

Always starts with `("CPU (Software Decoding)", "no")`, then inspects the
machine (same heuristics as the original Python app):
- `lspci` (lower-cased) contains `intel` → `Intel GPU (vaapi)`;
- contains `amd`/`ati` → `AMD GPU (vaapi)`;
- contains `nvidia` → consult `nvidia-smi --query-gpu=compute_cap`:
  compute capability < 6 → `nvdec-copy` (“Maxwell/Older”), else `nvdec`;
  no working `nvidia-smi` → `nvdec-copy`;
- `lsmod` contains `nouveau` → `Nvidia Open Source (vaapi)`.

Note: the *CLI* mapping (`app::device_to_hwdec`) maps `old_nvidia` →
`cuda-copy`, while detection may produce `nvdec-copy` — both are passed
through to mpv verbatim; mpv accepts either spelling for the copy-decode
modes it supports.

## Desktop helpers

- Pickers via `zenity` (`--file-selection`): `pick_file(title,
  video_only)` (video filter when requested, always an “All files”
  fallback), `pick_folder(title)`, `pick_filtered_file(title, filter)`
  (extra filter + All files). Cancel/empty → `None`.
- `open_in_os(path)` — `xdg-open`, errors if the path doesn’t exist;
  `open_folder_of(path)` opens the parent (or the path itself if a dir).
- Clipboard: `copy_to_clipboard(text)` tries, in order depending on
  `$WAYLAND_DISPLAY`, `wl-copy`, `xclip -selection clipboard`,
  `xsel --clipboard --input` (feeding stdin); `paste_from_clipboard()`
  mirrors with `wl-paste --no-newline`, `xclip -o`, `xsel --output`.
  Clipboard tool failures are reported, never fatal.
- `scan_folder(file)` — every file in the same directory whose extension
  is in `VIDEO_EXTENSIONS` (`mp4,mkv,webm,avi,ts,m4v,mov`), sorted;
  guarantees `file` itself is present (appended + re-sorted if missing,
  e.g. an exotic extension). This builds local playlists.
- `ffmpeg_version()` — the info-dialog text: first two lines of
  `ffmpeg -version` (or a not-found note), first line of `mpv --version`,
  yt-dlp resolved path + version, detected JS runtime. (One of only two
  places `config` depends on `youtube`.)

## Error philosophy

Config IO is best-effort by design: every loader degrades to defaults on
missing/corrupt data, and savers return `io::Result` only where the UI
wants to toast the failure (hwdec/extension/download-dir saves).
