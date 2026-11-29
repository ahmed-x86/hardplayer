# 📦 HardPlayer — Requirements

This document lists everything needed to **build and run HardPlayer** (Rust + Slint + libmpv) on Arch Linux.

> HardPlayer is currently **unreleased**: build it from source. There are no pre-built packages yet.

## 1. Runtime packages (Arch Linux)

```bash
sudo pacman -S mpv ffmpeg yt-dlp zenity
sudo pacman -S aria2   # optional, recommended for fast downloads
```

| Package | Why it is needed |
| --- | --- |
| `mpv` | Provides `libmpv`, the playback engine |
| `ffmpeg` | Media converter (video / audio / image) |
| `yt-dlp` | YouTube playback, search and downloads |
| `zenity` | File and folder pickers |
| `aria2` | Multi-connection downloads (optional) |

MPRIS2 (media keys, Waybar, KDE Connect) is built in and only needs a running D-Bus session, which every desktop already has. No extra D-Bus or GObject packages are required.

## 2. Build dependencies

```bash
sudo pacman -S rust pkgconf base-devel
```

* **Rust 1.85 or newer** (the project uses edition 2024). If your distro's Rust is older, install it with `rustup`:
  ```bash
  rustup update stable
  ```
* `libmpv` comes with the `mpv` package, and `pkgconf` lets the build find it.
* If the build complains about missing graphics or font libraries, install:
  ```bash
  sudo pacman -S fontconfig freetype2 libxkbcommon mesa
  ```

## 3. Build and run

```bash
git clone https://github.com/ahmed-x86/hardplayer.git
cd hardplayer
cargo build --release
./target/release/hardplayer /path/to/video.mp4
```

## 4. Wayland / X11

HardPlayer runs **natively on both Wayland and X11**, so no XWayland or XCB workaround is needed anymore (Hyprland, Sway, KDE and GNOME all work). The software renderer is also enabled as a fallback if OpenGL is unavailable.

## 5. Other distributions

| Distro | Packages |
| --- | --- |
| Debian / Ubuntu | `libmpv-dev ffmpeg yt-dlp zenity aria2 pkg-config build-essential` + Rust via `rustup` |
| Fedora | `mpv-libs-devel ffmpeg yt-dlp zenity aria2 pkgconf-pkg-config` + Rust via `rustup` |

Package names can differ slightly between releases, so check your distro if one is not found.

---
**Maintained by:** [ahmed-x86](https://github.com/ahmed-x86)