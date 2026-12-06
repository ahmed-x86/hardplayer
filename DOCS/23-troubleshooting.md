# 23 — Troubleshooting

Work top-down: build problems first, then “window opens but…”, then
playback, downloads, and setup. The app surfaces most yt-dlp failures as
toasts/status lines with the classified reason — read them first;
stderr (`[mpv:…]`, `[hardplayer] …`) has the raw detail.

## Build fails
| Symptom | Fix |
|---|---|
| `failed to link libmpv` / `-lmpv not found` | install the mpv dev package (`pacman -S mpv`; Debian `libmpv-dev`; Fedora `mpv-libs-devel`) and `pkgconf` |
| Rust edition error / old compiler | Rust ≥1.85 required (edition 2024): `rustup update stable` |
| Slint compile error after editing UI | run `cargo check`; the error names the `.slint` file/line. Remember: one element per file — check the file’s imports (chapter 06) |
| Font/GPU library errors on some distros | `fontconfig freetype2 libxkbcommon mesa` (Arch names) |

## App won’t start
- `[hardplayer] could not create the window` — check your Slint backend
  environment (Wayland/X11 session present?); try explicitly on X11 via
  Xwayland or vice versa.
- `[hardplayer] could not initialise libmpv` — libmpv runtime missing,
  or an invalid persisted hwdec in `~/.cache/hardplayer/hw.txt`
  (delete it or set `no`). Hardware errors usually *don’t* fail init —
  mpv falls back — but a garbage string can.
- Immediate exit 1 with an event-loop error — see stderr.

## Window opens, video is black / no frame
- The render thread logs `could not create the mpv software render
  context` if libmpv’s sw API is unavailable (very old libmpv). Update mpv.
- `No render context set / Error opening/initializing the VO window`
  from mpv at startup is a known benign race in this setup (the render
  context is created by the render thread just after init); playback
  proceeds once frames flow. If it persists *and* the screen stays black
  for local files, check the mpv log lines for the real codec/VO error.
- Hardware decoding chosen but unsupported for this GPU/codec: switch to
  CPU in the Hardware menu (persists) — mpv logs hwdec failures per-file;
  software decode is the universal fallback.
- Window never resizes the render target: size changes flow through
  `Logic.video-size-changed`; extreme aspect oddities are clamped to
  1920×1080 render size by design.

## Local file won’t play
- The failure toast shows mpv’s message (`playback_failed`). Common
  causes: corrupt/truncated file, unsupported codec (install
  `ffmpeg` codecs/mpv builds with them), or the path doesn’t exist.
- Folder playlist wrong/missing items: only
  `mp4,mkv,webm,avi,ts,m4v,mov` (case-insensitive extension match,
  sorted) in the *same* folder are included (`config::scan_folder`).

## YouTube playback fails / hangs on “Loading YouTube stream”
The toast contains the classified reason (chapter 12 lists the mapping).
Usual fixes, in order:
1. **Run Setup & Update → Check Setup + Live Smoke Test.** Fix
   `[MISSING]`s first (yt-dlp/ffmpeg/ffprobe).
2. Update yt-dlp (button, or `yt-dlp -U` if your distro build allows);
   if pacman-managed and stale, install the **managed binary**.
3. “n challenge solving failed” / “only images are available” →
   install a JS runtime (Deno ≥2.3 preferred, or Node ≥22), then
   re-check. Enable *Remote EJS* if `yt-dlp-ejs` is `[WARN]`.
4. Bot/age/private/members errors → player-client rotation
   (Settings: try `tv`, `web_safari`, `android_vr`), then browser
   cookies/`cookies.txt` as a last resort (chapter 22 warnings).
5. Geo-block → proxy in Engine Settings.
6. 403/429 → switch client; lower concurrent fragments; add a rate
   limit and wait.
Stuck *before* any error with a black screen usually means the ytdl hook
is waiting on network/DNS — check the `[mpv:ytdl_hook]` stderr lines.

## Downloads fail or stall
- Open the job’s **Details** in the Queue tab — the raw (redacted) log
  plus **Copy Log** are there.
- 403/format-unavailable/PO-token → **Next Client** button rotates
  `mweb→tv→web_safari→android_vr`.
- “Requested format is not available” → raise quality to Best or enable
  *Works on all devices (H.264)*.
- ffmpeg merge failures → ensure `ffmpeg`/`ffprobe` are installed; the
  classifier says so explicitly.
- Low-disk warning on enqueue → free space; the estimate comes from the
  probe’s approx sizes.
- Paused job won’t resume → its `.part` files must still exist in the
  temp/output dirs; if you deleted parts or chose *Delete .part*, it
  restarts from zero (by design).
- Duplicate notice “already in queue or history” is informational —
  enqueueing again is allowed.
- Very slow → fewer fragments (`1`), or enable aria2c (needs `aria2c`
  installed; probed automatically).

## Converter does nothing / fails instantly
- “Select an input file first” → use **Browse…** (or pick an encoder chip).
- `ffmpeg failed with status …` → open a terminal and run the same
  command shape (chapter 15 lists per-mode args) to see ffmpeg’s own
  message — HardPlayer discards stderr for progress streaming.
- CUDA/NVENC modes fail on non-NVIDIA GPUs → use **By CPU**.
- Output already exists → it is overwritten (`-y`).

## Clipboard / pickers don’t work
- Pickers need `zenity` (`pacman -S zenity`); without it they silently
  do nothing.
- Clipboard needs `wl-copy/wl-paste` (Wayland) or `xclip`/`xsel` (X11);
  the error toast names them.

## MPRIS / media keys not working
- Needs a D-Bus session bus (`$DBUS_SESSION_BUS_ADDRESS`). Check with
  `busctl --user list | grep hardplayer` while the app runs.
- Another MPRIS player instance holding the well-known name shadows
  HardPlayer. `Can*` properties are optimistic (all true); volume/rate/
  shuffle are fixed values (chapter 16).

## Everything is fine but settings “forgotten”
Check the files actually persisted (chapter 18):
hwdec/extension/download-dir are per-value text files in
`~/.cache/hardplayer/`; engine settings are
`~/.config/hardplayer/yt_settings.json` (only written when you click
**Save Settings** in the settings tab — closing the tab doesn’t save);
resume positions in `resume_data.json` (entries near start/end are
intentionally not stored). A changed `$HOME`/`XDG_DATA_HOME` changes
where files live.
