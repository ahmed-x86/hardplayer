# 17 — `main.rs`, `build.rs`, `Cargo.toml`

## `src/main.rs` (≈110 lines)

### Program flow

```rust
fn main() {
    let cli = parse_cli();                       // may exit(0) for -h/-V
    let ui = MainWindow::new();                  // Slint window (types from include_modules!)
    let core = Core::new(ui.clone_strong(), cli);// libmpv init inside; Err → exit(1)
    app::install(&core);                         // Logic callbacks + tick timer
    ui.show();
    core.borrow_mut().start_cli();               // CLI path/device/quality/search
    let result = ui.run();                       // event loop
    core.borrow_mut().shutdown();                // resume save, renderer/MPRIS/mpv stop
    drop(ui); drop(core);
    if let Err(e) = result { exit(1) }
}
```

Failure messages go to stderr prefixed `[hardplayer] ...` and exit 1:
window creation, libmpv initialization (`Core::new` returns `Err` only
from `Mpv::new`), window show (non-fatal print), event loop.

`slint::include_modules!()` at the top generates the Rust bindings from
`ui/main.slint`’s exports (see chapter 06): `MainWindow`, globals
(`App`, `Download`, `YtEngine`, `Convert`, `Logic`, `Palette`), and the
six structs. The generated code is what `app.rs` uses as
`crate::{App, Download, …}`.

### `parse_cli()`

Manual argv scan (no clap): `--help/-h`, `--version/-V` print and exit 0
mid-scan; `-search/--search` sets a bool; `-device/--device` and
`-quality/--quality` consume the next token **only if whitelisted**
(devices: `cpu,intel,amd,nvidia,old_nvidia`; qualities:
`best,2160p,1440p,1080p,720p,480p,360p,audio`); unknown `-…` flags are
ignored; anything else overwrites `cli.path`. Whitelists are the full
semantics — invalid values are silently dropped (chapter 04).

## `build.rs`

```rust
fn main() {
    watch_slint_dir(Path::new("ui"));        // recursive: rerun-if-changed per .slint file
    println!("cargo:rustc-link-lib=mpv");    // link libmpv directly
    slint_build::compile("ui/main.slint")    // entry point; imports resolved transitively
        .expect("failed to compile the Slint UI");
}
```

History note: previously it watched only `ui/main.slint`. With the
one-element-per-file split, `watch_slint_dir` walks `ui/` recursively so
editing any sub-file (a dialog, a tab, a global) rebuilds the UI.
`slint_build::compile` additionally tracks the files it reads.

## `Cargo.toml`

```toml
[package] name = "hardplayer", version = "28.0.0", edition = "2024"
description = "HardPlayer — a light, fast modular media player (Rust + Slint + libmpv)"
license = "GPL-3.0-only"

[[bin]] name = "hardplayer", path = "src/main.rs"

[dependencies]
slint = { version = "1.18.1", default-features = false, features = [
    "std", "backend-winit", "backend-winit-x11", "backend-winit-wayland",
    "renderer-femtovg", "renderer-software", "raw-window-handle-06", "compat-1-2" ] }
serde_json = "1"
zbus = { version = "5", default-features = false, features = ["async-io", "blocking-api"] }

[build-dependencies] slint-build = "1.18.1"

[profile.release]
opt-level = 3, lto = "thin", strip = true, panic = "abort", codegen-units = 1
```

Notable choices:
- **Slint without default features**, explicitly selecting the winit
  backends (X11+Wayland) and both renderers (femtovg primary, software
  fallback). `compat-1-2` keeps the 1.2-era API surface the code targets.
- **`serde_json` is the only data crate** — all persistence is
  hand-rolled JSON via `serde_json::Value` (no derive structs), which
  keeps upgrades forgiving (missing fields → defaults).
- **`zbus` blocking API only** — MPRIS needs no async runtime.
- **No libmpv crate**: `mpv.rs` is hand-written FFI (chapter 11).
- Release: thin LTO + strip + abort-on-panic for a small, fast binary.

## Tests

Unit tests live at the bottom of `src/youtube.rs`
(`cargo test`): URL validation/classification, format selectors,
template guard, batch parsing inputs, machine-line parsing, error
classification, secret redaction, quality extraction, SRT dedup.
There are no UI snapshot tests; UI changes are verified by
`cargo check` (Slint compile) plus manual runs.
