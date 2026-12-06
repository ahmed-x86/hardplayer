# HardPlayer — Documentation

HardPlayer is a lightweight, fast media player for Linux, built in **Rust**
with a **Slint** user interface, **libmpv** for playback, **yt-dlp** for
YouTube/multi-site streaming and downloads, and **ffmpeg** for conversion.

This folder is the project's complete technical documentation: how every
module works, how the pieces talk to each other, where state is stored, and
how to extend the code. If you are new to the project, read in order:
[01-overview](01-overview.md) → [02-architecture](02-architecture.md) →
[05-project-structure](05-project-structure.md) → the module chapter you need.

---

## Index

| # | Document | What it covers |
|---|----------|----------------|
| — | [README.md](README.md) | This index |
| 01 | [01-overview.md](01-overview.md) | What HardPlayer is, feature list, design philosophy |
| 02 | [02-architecture.md](02-architecture.md) | Layers, data flow, threading model, key design decisions |
| 03 | [03-building-and-running.md](03-building-and-running.md) | System requirements, build commands, first run |
| 04 | [04-cli-reference.md](04-cli-reference.md) | Every command-line flag and argument, with examples |
| 05 | [05-project-structure.md](05-project-structure.md) | Annotated tree of every source file |
| 06 | [06-ui-slint.md](06-ui-slint.md) | The Slint UI layout: one element per file, how files import each other, how Rust sees the UI |
| 07 | [07-ui-theme-globals-models.md](07-ui-theme-globals-models.md) | Palette, Metrics, the five globals (App, Download, YtEngine, Convert, Logic) and the six data structs |
| 08 | [08-ui-components.md](08-ui-components.md) | Catalog of reusable UI components (icons, buttons, bars, panels) |
| 09 | [09-ui-menus-and-dialogs.md](09-ui-menus-and-dialogs.md) | Top-bar menus and every modal dialog, including the five download-center tabs |
| 10 | [10-module-app.md](10-module-app.md) | `src/app.rs` — the `Core` controller that wires everything together |
| 11 | [11-module-mpv.md](11-module-mpv.md) | `src/mpv.rs` — the hand-written libmpv FFI binding and software renderer |
| 12 | [12-module-youtube.md](12-module-youtube.md) | `src/youtube.rs` — the yt-dlp engine: URLs, search, probing, downloads, errors |
| 13 | [13-module-yt-manager.md](13-module-yt-manager.md) | `src/yt_manager.rs` — download queue, pause/resume, history |
| 14 | [14-module-config.md](14-module-config.md) | `src/config.rs` — settings files, resume store, platform helpers |
| 15 | [15-module-convert.md](15-module-convert.md) | `src/convert.rs` — the ffmpeg converter |
| 16 | [16-module-mpris.md](16-module-mpris.md) | `src/mpris.rs` — MPRIS2/D-Bus desktop integration |
| 17 | [17-module-main-and-build.md](17-module-main-and-build.md) | `src/main.rs`, `build.rs`, `Cargo.toml` |
| 18 | [18-data-state-and-files.md](18-data-state-and-files.md) | Every file HardPlayer reads/writes on disk, paths and formats |
| 19 | [19-threading-and-events.md](19-threading-and-events.md) | Thread map and the three channels (AsyncEvent, QueueEvent, MprisCommand) |
| 20 | [20-keyboard-controls-autohide.md](20-keyboard-controls-autohide.md) | Shortcuts, transport bar behavior, auto-hide/fullscreen rules |
| 21 | [21-standalone-tools-and-setup.md](21-standalone-tools-and-setup.md) | yt-dlp resolution (managed vs system), JS runtimes, setup check, smoke test, updates |
| 22 | [22-security-and-privacy.md](22-security-and-privacy.md) | Secret redaction, URL validation, filename-template guard, cookies advice |
| 23 | [23-troubleshooting.md](23-troubleshooting.md) | Diagnosing common failures, in the order the app surfaces them |
| 24 | [24-extending-the-project.md](24-extending-the-project.md) | Recipes: add a component, a dialog, a callback, a setting, a module |

---

## The one-paragraph version

`src/main.rs` creates the Slint window and a `Core` controller (`src/app.rs`).
`Core` owns a libmpv instance (rendered frame-by-frame into a Slint `image`
property by a dedicated thread in `src/mpv.rs`), the persistent settings
(`src/config.rs`), the yt-dlp engine (`src/youtube.rs`) behind a multi-job
download queue (`src/yt_manager.rs`), the ffmpeg converter
(`src/convert.rs`), and an MPRIS2 service (`src/mpris.rs`). A 200 ms Slint
timer in `Core` polls mpv state and drains three `mpsc` channels, which is
how all background work (search, probing, downloads, conversion, media keys)
reports back to the UI thread without ever blocking it.

The user interface is written in Slint under `ui/`, **one element per file**
(55 files): `ui/main.slint` is only a 47-line re-export entry point; the
actual elements live in `theme/`, `models/`, `globals/`, `components/`,
`menus/`, `dialogs/` and `window/`. See [06-ui-slint.md](06-ui-slint.md).

## Conventions used in these docs

- `App.foo`, `Download.bar` … refer to properties of the Slint globals.
- Rust identifiers are shown exactly as written in the source; file paths are
  relative to the repository root.
- “UI thread” means the thread running the Slint event loop (the main
  thread). All widget/global mutation happens there.
