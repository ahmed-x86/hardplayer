# 01 — Overview

## What is HardPlayer?

HardPlayer is a single-binary media player for Linux. It plays local files
and YouTube streams inside one quiet, cinema-style window, downloads from
YouTube (single videos, playlists, channels, multi-line batches), converts
media with ffmpeg, and integrates with the desktop through MPRIS2 (media
keys, Waybar, KDE Connect, …).

It is a from-scratch rewrite of an older Python/PyQt6 application (the last
Python release was v28.0.0; that code remains in git history). The current
codebase is Rust (edition 2024) + Slint 1.18 + libmpv, with **no Python and
no Qt at runtime**.

| Aspect | Value |
|---|---|
| Language | Rust (edition 2024) |
| UI toolkit | Slint 1.18 (`backend-winit`, `renderer-femtovg` + software fallback) |
| Playback engine | libmpv (`mpv` system library, linked directly — no wrapper crate) |
| Streaming / downloads | `yt-dlp` binary (system or a verified “managed” copy inside HardPlayer’s data dir) |
| Converter | system `ffmpeg` / `ffprobe` |
| Desktop integration | MPRIS2 over D-Bus (`zbus`), media keys, notifications-style toasts in-window |
| File/folder pickers | `zenity` |
| Clipboard | `wl-copy`/`wl-paste`, `xclip`, `xsel` (auto-selected) |
| License | GPL-3.0-only |
| Platforms | Linux on X11 and Wayland (native, both) |

## Features

### Playback
- Local files through libmpv’s **software render API**: frames are produced
  as RGBA buffers and handed to Slint as an `image`, so the Slint UI draws
  *on top of* the video. Because there is no native child window, the same
  code works on X11 and Wayland.
- Hardware decoding selectable per session and persisted: CPU (software),
  Intel/AMD VA-API, NVIDIA NVDEC, legacy NVIDIA `nvdec-copy`/`cuda-copy`.
  Detected automatically from `lspci`/`nvidia-smi`/`lsmod` output.
- Folder playlists: opening one file builds a playlist of every video in
  the same folder (sorted), with previous/next, repeat (off / playlist /
  track) and a clickable sidebar.
- Auto-resume: closing a video saves its position; reopening it offers
  “Continue at ⟨time⟩” or “Start over”.
- Subtitles: mpv auto-loads embedded/sidecar subs; for YouTube, the subtitle
  picker lists manual tracks and auto-captions, which are downloaded to a
  temp dir (auto-captions are de-duplicated), then attached with `sub-add`.
- Continuous seek bar (one red line from 0 to the current position, always-
  visible handle, hover time tooltip), click-to-toggle elapsed/remaining
  time label, volume slider with mute.
- Auto-hide: while playing, the cursor and bottom bar fade out after 3 s of
  mouse idleness (moving the mouse or pressing a key brings them back);
  fullscreen hides the top bar entirely; double-click toggles fullscreen.

### YouTube (streaming)
- Play any supported URL (YouTube incl. Shorts/Live/music, plus other
  yt-dlp sites): URLs are validated/normalized (tracking parameters
  stripped, credentials rejected), the quality is chosen in a dialog
  (or preset with `--quality`), hardware decoding can be chosen too, and
  playback goes through mpv’s own `ytdl_hook` so seeking/resume work.
- Search dialog with count (8/15) and relevance/newest ordering; click a
  result to play, or use its buttons to download or copy the URL.
- Playlists/channels resolve to their first video for instant playback
  while the full playlist loads in the background into the sidebar.
- Audio-only mode (`--quality audio`) for podcasts/music.

### Download Center
A tabbed modal (`YouTube ▸ Download Video / Playlist`):
- **Download** tab — URL field (single, playlist, channel, multi-site,
  multi-line batch, or `.txt` import), metadata probe (“Fetch Info” shows
  title/uploader/duration/LIVE/chapters/subtitle counts and per-quality
  chips with estimated sizes), quality preset or probed quality chips,
  H.264-compatibility mode (MP4/H.264+AAC), container (.mp4/.mkv/.webm),
  audio format/bitrate, subtitles/thumbnail/chapters/metadata/.info.json
  toggles, and an advanced section (whole-playlist, items range, split
  chapters, clip range + exact cuts, SponsorBlock off/mark/remove, live
  options).
- **Queue** tab — every job with live progress/`status-line`, pause,
  resume, cancel (keep or delete `.part`), retry-with-next-client for
  client-dependent failures, expandable raw error log with copy button,
  open file/folder when done.
- **History** tab — completed downloads (persisted, last 200): open,
  open folder, re-download.
- **Settings** tab — yt-dlp engine: player client, JS runtime, remote EJS,
  cookies (none/browser/file), proxy, rate limit, concurrent jobs &
  fragments, retries, filename template, download archive, ASCII-safe
  filenames, delete-part-on-cancel, aria2c, SponsorBlock categories.
- **Setup & Update** tab — diagnostics report (yt-dlp, ffmpeg, ffprobe,
  JS runtime, yt-dlp-ejs, aria2c, optional live smoke test), update
  channel (stable/nightly), “Update yt-dlp”, and install/remove the
  SHA-256-verified managed binary.

Downloads run through a queue manager with a configurable concurrency
(1–3 jobs), pause/resume, automatic player-client fallbacks
(`mweb → tv → web_safari → android_vr`) for client-dependent errors, and
machine-readable progress parsing (no fragile text scraping, no pipe
deadlocks). See [12-module-youtube.md](12-module-youtube.md) and
[13-module-yt-manager.md](13-module-yt-manager.md).

### Converter
`Converter` menu → Video (MP4, MKV, WebM, DaVinci ProRes, mute), Audio
(MP3, extract), Image (JPG frame, animated WebP, GIF). Video modes offer
CPU / CUDA / NVENC encoder choices. Progress comes from ffmpeg’s
`-progress pipe:1` output. See [15-module-convert.md](15-module-convert.md).

### Desktop integration
MPRIS2 player (`org.mpris.MediaPlayer2.hardplayer`): Play/Pause/Stop/
Next/Previous/Seek/SetPosition/LoopStatus/Quit, metadata (title, length),
position — so media keys, Waybar/SwayNC modules and KDE Connect work.
Failure to reach D-Bus is non-fatal.

## Design philosophy

- **KISS, one binary, few moving parts.** The playback core is ~500 lines
  of hand-written FFI (`src/mpv.rs`); there is no `libmpv` wrapper crate.
  External heavy lifting (extraction, conversion) is delegated to mature
  system binaries (`yt-dlp`, `ffmpeg`) driven with strict, version-probed
  flags.
- **The UI never blocks.** Everything slow (search, probe, downloads,
  conversion, subtitle fetch, setup checks) runs on worker threads and
  reports through channels; the UI thread only drains queues and polls mpv
  properties on a 200 ms timer.
- **Fail loudly, then helpfully.** Load failures surface yt-dlp’s real
  `ERROR:` lines, classified into plain-English hints with a concrete next
  action (see `classify_error` in `src/youtube.rs`).
- **Secrets never reach logs.** Cookies/proxy/tokens are redacted from
  every error string shown or stored.
- **One element per Slint file.** The UI is decomposed so each component,
  dialog, menu, global and struct lives in its own `.slint` file —
  see [06-ui-slint.md](06-ui-slint.md).

## Repository status

The Rust rewrite is **unreleased**: version in `Cargo.toml` is `28.0.0`
(carried over from the Python line), there are no pre-built packages yet,
and building from source (chapter 03) is the supported path.
