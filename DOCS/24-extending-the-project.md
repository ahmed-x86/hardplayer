# 24 — Extending the project (recipes)

The codebase is organized so each common change touches a small,
predictable set of files. Follow the one-element-per-file UI rule
(chapter 06) throughout.

## Recipe 1 — Add a reusable UI component
1. Create `ui/components/my-widget.slint`:
   ```slint
   // HardPlayer UI — MyWidget — <one-line purpose>
   // One element per file; see DOCS/06-ui-slint.md.

   import { Palette } from "../theme/palette.slint";
   export component MyWidget inherits Rectangle { /* … */ }
   ```
2. Import and use it where needed
   (`import { MyWidget } from "../components/my-widget.slint";`).
3. `cargo check` — if Slint complains, the file/line in the error is
   authoritative. No registration elsewhere is needed for non-exported
   components.

## Recipe 2 — Add a dialog
1. Create `ui/dialogs/my-dialog.slint` exporting a layout-rooted
   component (`inherits VerticalLayout` usually), reading `App` globals
   and calling `Logic.*` — same shape as `info-dialog.slint`.
2. In `ui/dialogs/modal-dialog.slint`: import it, add
   `if App.dialog == "my": MyDialog { }`, and add a sizing case
   (panel-width/height) if the defaults (560×280) don’t fit.
3. In Rust: add the kind string handling — usually
   `Core::open_dialog("my")` sets title/message, and
   `dialog-confirm` in `install()` gets a `"my"` arm if the dialog
   returns a value.
4. Open it from a menu/button via `Logic.open-dialog("my")` or a
   dedicated callback (recipe 3).

## Recipe 3 — Add a UI → Rust callback
1. Declare it in `ui/globals/logic.slint`:
   `callback my-action(string);` (`pure callback` only if it’s a pure
   function of its arguments, like `format-time`).
2. Add a `Core` method doing the work.
3. Register in `app::install()`:
   - no-arg: add `simple!(on_my_action, my_action);`
   - with args: add a block cloning the `Weak`:
     ```rust
     { let weak = Rc::downgrade(core);
       ui.global::<Logic>().on_my_action(move |v| {
           if let Some(core) = weak.upgrade() { core.borrow_mut().my_action(v.as_str()); }
       }); }
     ```
4. Call `Logic.my-action(…)` from Slint.

## Recipe 4 — Add a persisted setting
- Simple one-value choice → `config::Settings` (add field + file in
  `load()` + save/reset; chapter 14).
- Engine option → `youtube::YtSettings` field with default, JSON
  load/save entries, then:
  - mirror it in `ui/globals/yt-engine.slint` (+ control in
    `download-settings-tab.slint`),
  - sync both ways in `Core::sync_yt_engine_ui()` /
    `Core::save_yt_settings()`,
  - use it in `build_download_args` and/or `mpv_ytdl_raw_options()`
    (capability-gate any new yt-dlp flag — chapter 21).

## Recipe 5 — Add a converter mode
1. Menu entry in `ui/menus/convert-menu.slint` with the exact mode
   string (e.g. `"To AV1"`).
2. `convert::output_path` suffix/ext mapping.
3. `convert::build_command` match arm.
4. The dialog and engine need no changes (mode is data).

## Recipe 6 — Add a hardware-decoding option
- Detection: extend `config::hardware_options()` (label + mpv hwdec
  string). The Hardware menu and hwdec dialog pick it up automatically
  via `sync_hw_menu()`.
- CLI alias: extend `device_to_hwdec()` in `app.rs` **and** the value
  whitelist in `main.rs::parse_cli` (both places pattern-match the same
  device names).

## Recipe 7 — Add a background operation
Follow the established pattern (chapter 19):
1. Add an `AsyncEvent` variant (or reuse `Toast` for fire-and-forget).
2. In the `Core` method, `thread::spawn` a closure that does the work
   and sends the event (clone `self.tx`, clone settings).
3. Handle it in `handle_async()` — update globals there, never from the
   worker.
For queue-like work, extend `yt_manager` instead (new `QueueEvent`
handling + `pump` conditions).

## Recipe 8 — Add a top-menu entry
Entries live in `ui/menus/*.slint`. Plain row → `MenuRow` with
`activated` setting `root.menu = ""` plus its action (global writes like
`Download.tab = …` and/or `Logic.*`). Flyout → `FlyoutRow` +
`root.menu-sub = "name"` and a second `Dropdown` gated on it, positioned
at `pill-x + 274px`, `58px + 6px + 36px × row-index`. Hovering a plain
row should clear `menu-sub` (`entered => { root.menu-sub = ""; }`).

## Recipe 9 — Add a Rust module
1. `src/<name>.rs` with a `//!` module doc comment (the docs in DOCS/
   quote these heavily — write it well).
2. `mod <name>;` in `src/main.rs`.
3. Wire it from `Core` (constructor + methods), keeping the rule:
   engines report via channels/callbacks, `Core` owns state.
4. Add a `DOCS/` chapter (`25-module-<name>.md`) and link it in
   `DOCS/README.md`’s index.

## Recipe 10 — Add a keyboard shortcut
In `ui/window/main-window.slint`’s `keys` FocusScope handler: match
`ev.text` (reset `root.idle-ticks` happens for every key), `return
accept` when handled, `reject` otherwise; keep Ctrl/Meta passthrough.
For seek-style actions prefer `Logic.key-action("<name>", shift, ctrl)`
+ a Rust arm, so MPRIS/desktop paths can reuse it (chapter 20).

## What NOT to do
- Don’t put widget mutation on worker threads (all Slint access is
  UI-thread; workers send channel events).
- Don’t pass unknown-to-old-yt-dlp flags without a capability check.
- Don’t add new files under `ui/` root except `main.slint` — pick the
  right subfolder (chapter 06 map).
- Don’t grow `main-window.slint` with new element definitions; extract
  a component file instead.
- Don’t store secrets (cookies/proxy credentials beyond the existing
  settings reference) in new persisted files; redact anything derived
  from yt-dlp output with `redact_secrets`.
