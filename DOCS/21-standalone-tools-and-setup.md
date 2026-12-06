# 21 — External tools, JS runtimes, setup & updates

HardPlayer shells out to a small set of system tools. This chapter is the
operational reference: which binary wins, how capabilities are probed,
and what the Setup & Update tab does.

## yt-dlp resolution order

`youtube::ytdlp_bin()`:
1. **Managed binary** — `~/.local/share/hardplayer/bin/yt-dlp` if present
   and executable (`is_managed_ytdlp`).
2. First executable `yt-dlp` in `$PATH`.
3. `~/.local/bin`, `~/bin`, `/usr/local/bin`, `/usr/bin`, `/bin`.
4. The literal name `yt-dlp` (spawn will fail cleanly and be classified).

The resolved **absolute** path is also handed to mpv explicitly
(`script-opts ytdl_hook-ytdl_path`) — a fix for GUI launches whose `PATH`
lacks `~/.local/bin` (pipx/pip-user installs), which otherwise make mpv’s
hook report “youtube-dl failed: not found”.

## Capability probing (`engine_caps`, cached)

On first use (typically the background pre-probe in `Core::new`), the
binary is asked for `--version` and `--help`; the help text is grepped
for `--js-runtimes`, `--remote-components`, `--impersonate`. Results are
cached per binary path and invalidated after update/install/remove.

Why: passing a flag an older yt-dlp doesn’t know aborts the *whole*
command. Every setting-driven flag is therefore gated by capability —
the same `engine_flags()` list drives both CLI downloads/search/probe
and mpv’s `ytdl-raw-options`, so playback and downloads behave alike.

## JavaScript runtimes & EJS (YouTube challenges)

Modern YouTube requires solving JS challenges (`n` parameter). The chain:

- `detect_js_runtime()` probes, in order: `deno --version`,
  `node --version`, `qjs --help` (reported as `quickjs`), `bun --version`.
- Settings `js_runtime`: `auto` (default) → if the detected runtime isn’t
  Deno, pass `--js-runtimes <detected>` (yt-dlp only auto-enables Deno);
  `none` → `--no-js-runtimes`; explicit name → `--no-js-runtimes` +
  `--js-runtimes <name>`.
- `yt-dlp-ejs` (the external challenge solver): managed binaries bundle
  it (`is_ejs_available() == true`); system installs are probed via
  `python3 -c "import yt_dlp_ejs"`. If unavailable and the *Remote EJS*
  setting is on, `--remote-components ejs:github` is passed (only when
  the binary supports remote components).

Diagnosing “n challenge solving failed” / “only images are available”:
install Deno ≥ 2.3 (preferred) or Node ≥ 22, then re-run Check Setup.

## Setup diagnostics

`check_setup(smoke, settings)` collects, without any UI knowledge:
yt-dlp version + resolved path + managed flag, ffmpeg/ffprobe first
lines, JS runtime, EJS availability, aria2c presence, and — for the
*Live Smoke Test* — a real `-J --skip-download` metadata fetch of
`SMOKE_TEST_URL` using the current engine settings (its title is the
success proof). `SetupReport::format_summary()` renders one line per
check tagged `[OK]`, `[WARN]` (JS runtime / EJS missing), `[MISSING]`
(required binary absent), or `[INFO]` (optional aria2c absent) for the
monospace report pane.

## Updating yt-dlp

`update_ytdlp(channel)` runs `yt-dlp --ignore-config --update-to
stable|nightly`:
- Detects package-manager-managed installs (output contains
  “installed via” / “package manager” / “permission denied”) → returns
  guidance to use the managed binary or their package manager.
- Exit code 100 is tolerated (yt-dlp’s “already up to date” style code).
- On success: invalidates the caps cache, re-reads `--version`, runs the
  smoke test; failures after the version bump are reported as
  `Updated (before -> after) but smoke test failed: …`.

## Managed binary install (the supported escape hatch)

`install_managed_ytdlp(channel)`:
1. `curl -fsSL` the official `yt-dlp_linux` from
   `github.com/yt-dlp/yt-dlp/releases/latest/download/…` (nightly repo
   for the nightly channel) into `…/hardplayer/bin/` (staging name),
   plus `SHA2-256SUMS` — both are required; any download failure aborts
   and cleans the staging file.
2. `sha256sum -c --ignore-missing SHA2-256SUMS` in that dir; mismatch →
   reject, delete staging, keep the old binary.
3. chmod 0755, back up any existing managed binary to `yt-dlp.bak`,
   rename staging into place, invalidate caps.
4. Smoke-test the new binary; on failure **roll back** the backup (or
   delete the new binary if there was none). On success the backup is
   removed.

`remove_managed_ytdlp()` deletes the managed copy; resolution falls back
to the system yt-dlp (the Setup tab’s **Use System yt-dlp** button only
appears while a managed copy is active).

## Other external tools

| Tool | Where used | If missing |
|---|---|---|
| `ffmpeg`/`ffprobe` | converter; merging/probing inside yt-dlp; info dialog OS info | converter fails with a status error; downloads needing merge fail and are classified (“ffmpeg not found in PATH”) |
| `zenity` | file/folder/cookies/batch pickers | pickers return `None` (actions silently no-op) |
| `curl`, `sha256sum` | managed-binary install only | install returns an error naming the tool |
| `aria2c` | downloads when `use_aria2` is on (probed per run: `--version` must succeed) | setting is ignored, built-in downloader used |
| `lspci`, `nvidia-smi`, `lsmod` | hardware-option detection | their sections simply don’t appear |
| `df` | free-space estimate before enqueue | warning skipped |
| `wl-copy/wl-paste/xclip/xsel` | clipboard actions | toast explains which to install |
| `xdg-open` | open file/folder actions | toast with the path error |
| `kill` | graceful child stop (SIGTERM) | falls back to `Child::kill` after the wait loop |
| `python3` | EJS detection probe only | EJS reported unavailable → remote-EJS path |

## mpv-side yt-dlp (playback) vs CLI yt-dlp (downloads)

Playback goes through mpv’s bundled `ytdl_hook` script, configured by
`Core::apply_ytdl_options()`: engine raw options (proxy/cookies/client/
JS/EJS flags — capability-filtered) plus the explicit binary path. If mpv
rejects the raw options, the app logs it and retries with the minimal
`ignore-config=` set. Downloads/search/probe invoke the binary directly.
Both paths share `engine_flags()` so behavior matches; both always pass
`--ignore-config`.
