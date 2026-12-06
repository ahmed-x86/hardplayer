# 18 — Data, state and files on disk

Everything HardPlayer persists, in one place. Paths assume `$HOME=/home/you`;
`XDG_DATA_HOME` overrides only the data dir.

## Persistent files

| File | Written by | Format | Contents / notes |
|---|---|---|---|
| `~/.cache/hardplayer/hw.txt` | `Settings::save_hwdec` (`config.rs`), from the Hardware menu **or** the first-run hwdec dialog | plain text, trimmed | persisted hardware-decoding backend (`no`, `vaapi`, `nvdec`, `nvdec-copy`, `cuda-copy`, …). Deleted by reset. Absent = undecided — the hwdec dialog is asked once, then this file makes it skip forever after |
| `~/.cache/hardplayer/youtube_video_ext.txt` | `Settings::save_extension` | plain text | default download container (`mp4` default) |
| `~/.cache/hardplayer/download_path.txt` | `Settings::save_download_dir` | plain text path | download folder; ignored (falls back to CWD) if it no longer exists |
| `~/.config/hardplayer/resume_data.json` | `ResumeStore::flush` | JSON object `{source: seconds}` | resume positions keyed by exact source string (file path or URL). Entries <5s from start/end are never stored / are cleared |
| `~/.config/hardplayer/yt_settings.json` | `YtSettings::save` | JSON object (26 keys) | yt-dlp engine settings (chapter 12). Invalid template on load → default |
| `~/.local/share/hardplayer/yt_history.json` | `yt_manager::save_history` | JSON array (≤200) | completed downloads: `url,title,path,preset,size_bytes,timestamp` |
| `~/.local/share/hardplayer/archive.txt` | yt-dlp (`--download-archive`, when enabled) | yt-dlp archive format | “already downloaded” ids; managed by yt-dlp, path provided by `YtSettings::archive_path` |
| `~/.local/share/hardplayer/bin/yt-dlp` (+ `yt-dlp.bak` transiently) | managed-binary installer | ELF binary | verified standalone yt-dlp; takes precedence over the system one when present+executable |

The `*.txt` cache files are intentionally identical to the original
Python app’s, so settings survive the rewrite.

## Runtime (ephemeral) locations

| Location | Purpose |
|---|---|
| `$TMPDIR/hardplayer_yt_tmp/` (`YtSettings::temp_dir`) | yt-dlp `-P temp:` scratch (fragments/parts land here; deleted-part cleanup scans it) |
| `$TMPDIR/hardplayer_subs/sub_<pid>_<lang>.<ext>` | downloaded subtitle tracks (manual + auto-captions) attached via mpv `sub-add` |

Downloads themselves go to `Settings::download_dir()` (persisted folder,
else the current working directory) with the filename template
`%(title).150B [%(id)s].%(ext)s` (chapter 12).

## In-memory-only state (never persisted)

- The queue itself (jobs don’t survive a restart; their `.part` files in
  the download/temp dirs do, so re-adding the URL resumes).
- Playlist, current track, loop mode, quality choice for the session
  (except through CLI/settings above), search results, probe results,
  subtitle track lists, `engine_caps` cache (per binary, per process).
- Toasts, dialog state, `App.frame`.

## Reading order at startup

1. `Settings::load()` (3 txt files) — hwdec default, extension, dl dir.
2. `YtSettings::load()` — engine JSON (clamped/sanitized).
3. `DownloadManager::new()` — history JSON.
4. `ResumeStore::load()` — resume JSON.
All four tolerate missing/corrupt files by degrading to defaults; none
of them can crash startup.

## Privacy notes on stored data

- **No credentials are ever written**: cookies are referenced by browser
  name or by path to a user-managed `cookies.txt`; proxy strings are
  stored in `yt_settings.json` (they can contain credentials — treat that
  file as sensitive if you put them there, see chapter 22).
- `yt_history.json` contains every downloaded URL + local path.
- Resume keys are full URLs (including any query) for streams.
