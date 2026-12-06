# 04 — CLI reference

Parsing lives in `parse_cli()` in `src/main.rs` and produces a
`Cli { path, device, quality, search }` struct (`src/app.rs`), consumed by
`Core::start_cli()` after the window is shown.

## Synopsis

```
hardplayer [OPTIONS] [PATH]
```

| Argument / flag | Values | Effect |
|---|---|---|
| `PATH` (positional) | file path, URL, or free text | Local file → folder playlist; URL → YouTube playback flow; plain text → search (only with `--search`, otherwise also treated as search via `open_url`’s fallback — see below) |
| `--device` / `-device` | `cpu`, `intel`, `amd`, `nvidia`, `old_nvidia` | Hardware decoding for this launch; skipped dialogs. Mapping (`device_to_hwdec`): `cpu→no`, `intel/amd→vaapi`, `nvidia→nvdec`, `old_nvidia→cuda-copy` |
| `--quality` / `-quality` | `best`, `2160p`, `1440p`, `1080p`, `720p`, `480p`, `360p`, `audio` | YouTube stream quality for this launch; skips the quality dialog |
| `-search`, `--search` | — | Treat `PATH` as a YouTube search query (opens the search dialog) |
| `-h`, `--help` | — | Print help (with version) and exit 0 |
| `-V`, `--version` | — | Print `HardPlayer <version>` and exit 0 |

Rules worth knowing:

- **Single-dash long flags work** (`-device`, `-quality`, `-search`)
  because desktop launchers sometimes mangle `--`.
- **Invalid values are silently ignored.** `--device potato` behaves as if
  the flag were absent (no error, no dialog skip). The same applies to an
  unlisted `--quality`.
- **Unknown flags are ignored**, not an error — GTK/Qt environment flags
  passed by launchers (e.g. `-platformtheme …` leftovers) must not break
  startup.
- If several positionals are given, the **last one wins** (`cli.path` is
  overwritten).
- `--device`/`--quality` take the next argv token as their value, even if
  it looks like a flag (except the value whitelist above applies).

## What `start_cli()` does with `PATH`

```
if --search:            start_search(path)              → search dialog
elif is_url(path):      open_url(path)                  → YouTube flow
else (local path):
    if --device given:  set_hwdec(); load_local(path)   → play now
    else:               queue_local(path)               → hwdec dialog first
                        (unless an hwdec was persisted in an earlier run)
```

In the YouTube flow, `--quality` skips the quality dialog and
`--device`/persisted hwdec skips the hardware dialog; otherwise the
dialogs appear in order (quality first, then hardware) before playback.

`open_url()` details (also used by the landing screen and the URL dialog):
non-URL text becomes a search; playlist/channel URLs resolve to the first
video in a background thread, then the playlist is fetched separately;
`watch?v=…&list=…` keeps its playlist context for the sidebar.

## Examples

```bash
# Local file, hardware decode, no questions asked
hardplayer /path/to/video.mp4 -device old_nvidia

# YouTube at 1080p on CPU decoding (dialog-free launch)
hardplayer "https://www.youtube.com/watch?v=test" -quality 1080p -device cpu

# Direct search
hardplayer -search "test"

# Audio-only (podcast) playback
hardplayer "https://www.youtube.com/watch?v=test" -quality audio

# Search preset at 720p
hardplayer -search "test" -quality 720p -device cpu
```

## Environment variables read by the app

| Variable | Used by |
|---|---|
| `HOME` | resolving `~/.cache`, `~/.config`, `~/.local/share` (config.rs) |
| `XDG_DATA_HOME` | data dir override (`yt_history.json`, managed yt-dlp, archive) |
| `WAYLAND_DISPLAY` | choosing clipboard tools (`wl-copy` first on Wayland) |
| `PATH` | locating `yt-dlp`, `ffmpeg`, `zenity`, … (plus `~/.local/bin`, `~/bin`, `/usr/local/bin`, `/usr/bin`, `/bin` fallbacks for yt-dlp) |
| `TMPDIR` (via `std::env::temp_dir`) | subtitle downloads and the download temp dir |

There are no other configuration files or environment toggles; all
persistent settings live in the files listed in chapter 18.
