# 🎬 HardPlayer

HardPlayer is a lightweight, high-performance media player for Linux, built with **Rust**, **Slint** and the **libmpv** engine. It pairs a quiet, cinema-style dark interface with a pro-grade YouTube engine (yt-dlp) and a full media converter (ffmpeg).

Developed by **Ahmed (ahmed-x86)**, following the "KISS" philosophy and optimized for the Linux ecosystem.

![License](https://img.shields.io/badge/License-GPLv3-blue.svg)
![Platform](https://img.shields.io/badge/Platform-Linux-lightgrey)
![Language](https://img.shields.io/badge/Rust-Slint-orange)
![Status](https://img.shields.io/badge/Status-Unreleased-red)

---

## 🚧 Status: Unreleased (Rust rewrite)

HardPlayer has been **rewritten from Python/PyQt6 to Rust + Slint**. This rewrite is **not released yet**: there are no pre-built packages (DEB / RPM / Pacman) for it, and the last published release (**v28.0.0**) is the Python version. Until the first Rust release, build from source (see below).

### What's new in the Rust rewrite (unreleased)

* **Rust + Slint core**: no Python or Qt runtime. Smaller footprint, faster startup, native X11 and Wayland.
* **New cinema-style UI**: near-black surfaces with a single red accent, a custom vector icon set (no emoji), redesigned top bar, transport bar, playlist panel, dialogs and toasts.
* **Cascading top menus**: Hardware, YouTube and Converter open drop-down menus with hover sub-menus, like a native app.
* **Auto-hide controls**: the cursor and the bottom bar (seek bar and controls) fade out after 3 seconds without mouse movement while playing, in both windowed and fullscreen modes. Moving the mouse or pressing a key brings them back.
* **Fullscreen** hides the top menu bar entirely.
* **Window title** shows the current video name.
* **Seek bar**: one continuous progress line from the start to the current position, an always-visible handle, and a time tooltip on hover.
* **Transport controls**: previous / next track, repeat mode (off / playlist / track), volume slider with mute, and a click-to-toggle elapsed / remaining time label.
* **Subtitle picker** opened from the bottom bar.
* Everything from v28.0.0 is kept: YouTube playback, search and downloads (including playlists), the converter suite, hardware decoding selection, auto resume and MPRIS2.

---

## ✨ Features

* **Local playback** through libmpv's software renderer (works on X11 and Wayland).
* **YouTube**: playback, search, quality selection and downloads through `yt-dlp`, with playlist support.
* **Playlist sidebar**, repeat modes and subtitle track selection.
* **Hardware decoding**: CPU, Intel / AMD (VA-API), NVIDIA (NVDEC) and legacy NVIDIA (cuda-copy), selectable from the Hardware menu.
* **Auto resume**: reopening a video offers to continue from where you stopped.
* **Media converter** driven by `ffmpeg`:
  * Video: MP4, MKV, WebM, DaVinci (ProRes), mute video
  * Audio: MP3, extract audio
  * Image: JPG, WebP, GIF
* **MPRIS2** integration (media keys, Waybar, SwayNC, KDE Connect).
* `zenity` file and folder pickers.

---

## ⌨️ Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `←` / `→` | Seek backward / forward (hold `Shift` for larger steps) |
| `↑` / `↓` | Volume up / down |
| `M` | Mute / unmute |
| `N` | Next track |
| `P` | Stop |
| `C` | Toggle subtitles |
| `F` | Toggle playlist |
| `I` | System / media info |
| `F11` | Toggle fullscreen (double-click on the video also works) |

---

## 🛠️ Build & Run

### Requirements

* Rust toolchain (edition 2024, Rust 1.85 or newer)
* `libmpv` (development package)
* Runtime tools: `yt-dlp`, `ffmpeg`, `zenity`
* `aria2` is recommended for fast downloads

### Clone and run

```bash
git clone https://github.com/ahmed-x86/hardplayer.git
cd hardplayer
cargo run --release
cargo run --release -- /path/to/video.mp4
```

### Build a release binary

```bash
cargo build --release
# binary: target/release/hardplayer
```

---

## 💻 CLI Documentation

```
Usage: hardplayer [OPTIONS] [PATH]

Arguments:
  PATH                 Local media file, YouTube URL or search text

Options:
  --device <DEVICE>    cpu, intel, amd, nvidia, old_nvidia
  --quality <QUALITY>  best, 1080p, 720p, 480p, audio
  -search, --search    Treat PATH as a YouTube search query
  -h, --help           Show this help
  -V, --version        Show the version
```

Flags also work with a single dash (`-device`, `-quality`).

### Examples

**1. Local file with hardware decoding**
```bash
hardplayer /path/to/video.mp4 -device old_nvidia
```

**2. YouTube with quality and decoding (skips all dialogs)**
```bash
hardplayer "https://www.youtube.com/watch?v=test" -quality 1080p -device old_nvidia
```

**3. Direct YouTube search**
```bash
hardplayer -search "test"
```

**4. Audio-only mode (podcasts)**
```bash
hardplayer "https://www.youtube.com/watch?v=test" -quality audio
```

**5. Search and fast launch**
```bash
hardplayer -search "test" -quality 720p -device cpu
```

---

## 📜 Previous Releases (Python / PyQt6)

The Python edition (up to **v28.0.0**) is preserved in the git history. Highlights of its release line:

* **v28.0.0**: YouTube playlist downloader and a modular YouTube engine.
* **v27.0.0**: crash-proof auto resume, "Download" and "Copy Link" buttons on search results.
* **v26.0.0**: auto resume dialog and MPRIS fixes on built binaries.
* **v23.0.0 – v25.0.0**: resumable downloads, smart URL cleaning, granular progress and asset fixes.
* **v22.0.0**: Pro Media Converter suite with CUDA-assisted pipeline.
* **v20.0.0 – v21.0.0**: universal subtitles, advanced YouTube downloader and cascading menus.
* **v15.0 – v18.0**: modular refactor, dynamic quality flow, aria2 acceleration and faster playlists.

---

**Developed with ☕ and Arch Linux by:** [ahmed-x86](https://github.com/ahmed-x86)

*"Keep it simple, keep it elegant, keep it fast."*