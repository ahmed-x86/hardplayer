# Rust notes for this project

Contents: toolchain · crates · ownership/threading patterns · FFI · error handling · common build failures · style

## Toolchain

- `edition = "2024"` needs Rust 1.85 or newer. Arch's `rust` or `rustup update stable`. The sandbox only has 1.75 (cannot build; see SKILL.md rule 3).
- Release profile: `opt-level 3`, `lto = "thin"`, `strip`, `panic = "abort"`, `codegen-units = 1`.
- In edition 2024, `extern "C"` blocks must be written `unsafe extern "C" { ... }` (already done in mpv.rs). `unsafe_op_in_unsafe_fn` is a warning by default. `gen` is a reserved keyword.
- Dependencies: `slint 1.18.1` (features: std, backend-winit, backend-winit-x11, backend-winit-wayland, renderer-femtovg, renderer-software, raw-window-handle-06, compat-1-2), `serde_json 1`, `zbus 5` (async-io + blocking-api). No clap: CLI parsing is manual in `main.rs`.

## Patterns used

- **Single-threaded UI core**: `Core` lives in `Rc<RefCell<Core>>`. Slint callbacks capture `Rc::downgrade(core)` and `upgrade()` inside the closure; `borrow_mut()` once per callback. Never call back into the UI while holding a borrow that another callback might need (avoid re-entrancy panics).
- **Workers -> UI**: `std::thread::spawn` for yt-dlp/ffmpeg, results through `mpsc` as `AsyncEvent`, drained by a Slint `Timer`. From non-UI threads use `slint::invoke_from_event_loop(move || { weak.upgrade()... })` and capture `slint::Weak<MainWindow>`, never the strong handle.
- **Cancellation**: `Arc<AtomicBool>` plus `Arc<Mutex<Option<Child>>>`; `cancel()` sets the flag and `child.kill()`.
- **Process spawning**: `std::process::Command` with `.args([...])`, never a shell string. Capture stdout for JSON, stream stdout line by line (`BufReader`) for progress (`--newline` for yt-dlp, `-progress pipe:1` style parsing for ffmpeg).
- **JSON**: `serde_json::Value` with `.get("x").and_then(Value::as_str)`; no derive structs.
- **Slint models from Rust**: `ModelRc::new(VecModel::from(vec))` assigned with `set_tracks`, `set_hw_options`, etc.

## FFI (`mpv.rs`)

Hand-written bindings, no `libmpv-sys`/`bindgen`. Opaque types are `#[repr(C)] struct X { _private: [u8; 0] }`. Strings go through `CString` with NUL bytes stripped. `mpv_free` frees strings returned by `mpv_get_property_string`. The handle is `Send + Sync` by libmpv's contract; the render context must be created, used and freed on the same (render) thread. Pass the handle to the thread as `usize` and cast back.

## Error handling

Functions that can fail return `Result<_, String>`; user-visible failures go to `toast`/`status-line`. `main.rs` prints `[hardplayer] ...` to stderr and exits 1 if the window or mpv cannot be created. Do not `unwrap()` on I/O or external process results.

## Common build failures

| Symptom | Cause / fix |
| --- | --- |
| `feature edition2024 is required` | Cargo older than 1.85 |
| `cannot find -lmpv` | missing libmpv dev files (`pacman -S mpv`, Debian `libmpv-dev`), also needs `pkgconf` |
| Slint compile error at build.rs | Read the Slint error catalog in `slint.md` and fix all listed errors at once |
| `failed to run custom build command for hardplayer` | almost always a `.slint` error; the real message is under `--- stderr` |
| Link errors about fontconfig/freetype/xkbcommon | install those dev packages |

## Style

Match the existing code: small private methods on `Core`, early returns, `snake_case`, doc comments `//!` at file top, no needless abstractions. Keep new modules registered in `main.rs` (`mod x;`).
