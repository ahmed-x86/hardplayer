---
name: hardplayer-dev
description: Expert knowledge for developing HardPlayer, a Linux media player written in Rust + Slint with libmpv, yt-dlp, ffmpeg, zbus (MPRIS2) and zenity. Use this skill whenever the task touches the HardPlayer repository, any .slint file or Slint UI/compile error, libmpv or the software render API, yt-dlp (search, playlists, subtitles, downloads, quality formats), the ffmpeg converter, MPRIS/D-Bus, Cargo/Rust build problems, README/packages docs, or migrating the repo from Python to Rust. Trigger even if the user only says "the player", "the UI", "the seek bar", "the menus", "YouTube quality dialog" or pastes a slint/cargo error, and even when they write Arabic or mixed Arabic/English.
---

# HardPlayer developer skill

HardPlayer is a lightweight Linux media player: **Rust (edition 2024) + Slint 1.18 UI + libmpv playback + yt-dlp + ffmpeg + zbus MPRIS2 + zenity pickers**. It was rewritten from Python/PyQt6 (last Python release v28.0.0). The Rust rewrite is **unreleased**.

Read this file first, then open only the reference files the task needs.

## Reference map (load on demand)

| Task | Read |
| --- | --- |
| Any edit to `ui/*.slint`, any Slint compile error | `references/slint.md` (language rules + the error catalog) |
| Visual design, new components, menus, icons, theme | `references/slint-design-system.md` |
| Ready-to-paste Slint code (dialogs, cascading menus, auto-hide, icons, new callbacks) | `references/slint-snippets.md` |
| Files, globals API, dialogs, data flow between Rust and UI | `references/architecture.md` |
| Rust code, threading, build errors, edition 2024 | `references/rust.md` |
| Playback, seeking, hwdec, subtitles, render loop | `references/libmpv.md` |
| YouTube: search, playlists, formats, downloads, subtitles | `references/yt-dlp.md` |
| Converter modes and encoders | `references/ffmpeg.md` |
| Media keys, Waybar, KDE Connect | `references/mpris-zbus.md` |
| Git migration, README, packages.md, packaging, release status | `references/workflow.md` |

## Golden rules

1. **The Rust ↔ Slint contract is fixed.** `src/app.rs` binds to the globals `App`, `Download`, `Convert`, `Logic` by exact property/callback names (`set_*`, `get_*`, `on_*`). Never rename, remove or retype them. Every `Logic` callback must stay declared even if the UI does not call it, otherwise `on_xxx` fails to compile. `MainWindow`'s own properties are free to change because Rust never touches them. Details in `references/architecture.md`.
2. **Never trust that a dialog kind or callback is dead because a grep found nothing.** `set_dialog(` is often split over several lines (`"quality"` was missed once and the YouTube flow hung on an empty dialog). Search with `grep -n -A2 'set_dialog('` and read the match.
3. **You usually cannot compile in the sandbox** (apt only ships rustc 1.75, the project needs 1.85+ and Slint 1.18 pulls edition-2024 crates). Do not burn turns trying to install a toolchain. Instead review Slint code against `references/slint.md` before shipping, balance braces (`python3 -c "s=open(f).read();print(s.count('{'),s.count('}'))"`), and ask the user to paste the compiler output. The user compiles locally and the first build of any large UI edit normally returns errors. Fix every listed error in one pass.
4. **Keep the design language.** Near-black surfaces, one red accent (`#e50914`), vector icons drawn with `Path`/`Rectangle`, no emoji, no Catppuccin. See the design-system reference.
5. **Respect the user's explicit wording.** They often say "just send the files" or "only that". Do the requested change, run the cheap checks, package, deliver. Do not widen scope.
6. **Deliver as a zip** of the whole project folder (`hardplayer_redesigned.zip`) via `present_files`, copied to `/mnt/user-data/outputs/`. Single doc changes (README.md, packages.md) can be delivered as the file.

## Communication

- The user writes Arabic (Gulf/Egyptian dialect, informal) mixed with English terms. Reply in the language they wrote; short, direct, no lecturing.
- Be honest when a change is unverified because it was not compiled. One sentence is enough.
- Explain the root cause of a bug in one or two sentences, then the fix.

## Quick checklist before delivering UI changes

- [ ] No `x:`/`y:` set as percentages (`x: 20%` is an error; use `parent.width * 0.2`)
- [ ] No `rotation-angle` on `Rectangle`
- [ ] No custom property named like a built-in `Window` property (`full-screen`, `title`, ...)
- [ ] No string concatenation with `+`; use `"\{expr}"`
- [ ] Child components that mutate a value passed from the parent use `<=>`
- [ ] No explicit `x`/`y` on direct children of Horizontal/Vertical/GridLayout
- [ ] Braces balanced; no leftover `.new` files
- [ ] All `Logic` callbacks and global properties still declared
- [ ] Zip rebuilt and presented
