# 03 — Building and running

## Requirements

### Build-time
| Requirement | Notes |
|---|---|
| Rust ≥ 1.85 (edition 2024) | Use `rustup` if your distro’s Rust is older: `rustup update stable` |
| `libmpv` development files | The binary links `-lmpv` directly (`cargo:rustc-link-lib=mpv` in `build.rs`). Arch: part of the `mpv` package. Debian/Ubuntu: `libmpv-dev`. Fedora: `mpv-libs-devel` |
| `pkgconf`/`pkg-config`, `base-devel`/`build-essential` | Toolchain basics |
| Font/GPU helper libs (if the build complains) | Arch: `fontconfig freetype2 libxkbcommon mesa` |

### Runtime
| Tool | Needed for |
|---|---|
| `mpv` (libmpv) | all playback |
| `yt-dlp` | YouTube playback, search, downloads (or install HardPlayer’s managed copy from Setup & Update — chapter 21) |
| `ffmpeg` (+ `ffprobe`) | converter, merging downloaded streams, thumbnails |
| `zenity` | file/folder pickers |
| `aria2` (`aria2c`) | optional: faster downloads when enabled in engine settings |
| `curl`, `sha256sum` | only for installing the managed yt-dlp |
| `deno` ≥ 2.3 or `node` ≥ 22 (or `qjs`/`bun`) | YouTube JS-challenge solving; without one, many YouTube formats fail (the app warns, chapter 21) |
| `wl-copy`/`wl-paste` or `xclip`/`xsel` | clipboard where the desktop doesn’t provide one |
| D-Bus session | MPRIS2 (any normal desktop session; absence is non-fatal) |

On Arch Linux:

```bash
sudo pacman -S mpv ffmpeg yt-dlp zenity rust pkgconf base-devel
sudo pacman -S aria2   # optional, recommended
```

See also the repo’s `packages.md` for other distros.

## Build and run

```bash
git clone https://github.com/ahmed-x86/hardplayer.git
cd hardplayer

cargo run --release                          # launch the player
cargo run --release -- /path/to/video.mp4    # open a file
cargo run --release -- -search "lofi beats"  # YouTube search on start
cargo build --release                        # binary at target/release/hardplayer
```

Notes:
- The first build compiles Slint and all dependencies (a few minutes);
  incremental rebuilds after editing a `.slint` file take seconds —
  `build.rs` watches every file under `ui/` (chapter 17).
- Release profile (`Cargo.toml`): `opt-level 3`, thin LTO, stripped,
  `panic = "abort"`, single codegen unit.
- There are **no pre-built packages** for the Rust rewrite yet; build from
  source.

## First-run checklist

1. Launch `hardplayer` with no arguments → landing screen.
2. Open `YouTube ▸ Check Setup & Update` (menu) — or from the Download
   Center’s *Setup & Update* tab — and run **Check Setup**; fix anything
   marked `MISSING` (yt-dlp/ffmpeg/ffprobe). If your yt-dlp is too old or
   managed by pacman, either update it or click **Install Managed Binary
   (SHA-256)**.
3. Run the **Live Smoke Test** once to prove the whole chain
   (binary → JS runtime → YouTube extraction) works.
4. Play a local file once so the hardware-decoding question (if asked)
   persists your choice under `~/.cache/hardplayer/hw.txt`
   (chapter 18).

## Running on Wayland vs X11

Both are native: Slint uses `backend-winit` with the Wayland and X11
backends compiled in, and video is rendered through libmpv’s software API
(no XWayland workaround, no child windows). If OpenGL is unavailable, the
software renderer feature (`renderer-software`) acts as fallback.

## Exit codes and stdout

- `0` — normal quit; `--help`/`--version` also exit 0.
- `1` — window creation failure, libmpv initialization failure, or Slint
  event-loop error (message on stderr, prefixed `[hardplayer]`).
- mpv’s own log lines are mirrored to stderr as `[mpv:<prefix>] <text>`
  (useful when filing bug reports; see chapter 23).
