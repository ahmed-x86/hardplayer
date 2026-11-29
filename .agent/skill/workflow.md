# Workflow, environment and project docs

Contents: user environment · build and test loop · delivering files · git migration Python -> Rust · README and packages.md rules · release status · packaging notes

## User environment

Developer: Ahmed (GitHub `ahmed-x86`), Arch Linux, Wayland/Hyprland-style setup, builds with `cargo build --release` in the project folder, pastes compiler output and screenshots back. Repo: `github.com/ahmed-x86/hardplayer`, branch `main`. Docs are written in English; chat is Arabic.

## Build and test loop

1. Edit `ui/*.slint` or `src/*.rs`.
2. Cheap local checks in the sandbox: brace balance, grep for the forbidden Slint patterns (see `slint.md` section 5), `grep` that every dialog kind has a UI branch.
3. Ship the zip. The user runs `cargo build --release`, runs the app, and answers with errors or screenshots.
4. Read screenshots carefully. The user circles problems in yellow boxes; match each box to a component and state (hover, idle, fullscreen).
5. Fix all reported errors in one pass, re-check, re-ship.

Runtime checks to suggest: `cargo run --release -- /path/video.mp4`, `RUST_BACKTRACE=1`, `playerctl -l` for MPRIS, `yt-dlp -U` when YouTube fails.

## Delivering

```bash
cd /home/claude/hardplayer
rm -f hardplayer_redesigned.zip /mnt/user-data/outputs/hardplayer_redesigned.zip
zip -r hardplayer_redesigned.zip hardplayer -x "*.DS_Store"
cp hardplayer_redesigned.zip /mnt/user-data/outputs/
```

Then `present_files`. Remove temporary files (`main.slint.new`, scratch crates) before zipping. Reply briefly: what was wrong, what changed, whether it was compiled.

## Git migration: Python -> Rust at the repo root

The old Python files sat at the root (`*.py`, `convert/`, `icon.png`, `icon_in_app.png`, `__pycache__`) with the Rust project in `rust/` (not yet `git add`ed). Commands given to the user:

```bash
git rm -r *.py convert icon.png icon_in_app.png
rm -rf __pycache__
mv rust/Cargo.toml rust/Cargo.lock rust/build.rs rust/src rust/ui rust/assets .
mv rust/target . 2>/dev/null
cat rust/.gitignore >> .gitignore && sort -u .gitignore -o .gitignore
rm -rf rust
git add -A && git status
git commit -m "Replace Python implementation with Rust + Slint"
```

Keep `README.md`, `LICENSE`, `packages.md`. Make sure `.gitignore` contains `/target`. The Python implementation remains in git history.

## README.md rules

- Title "HardPlayer", badges: GPLv3, Linux, Rust-Slint, Status Unreleased.
- Prominent "Unreleased (Rust rewrite)" section: no DEB/RPM/Pacman packages yet; last release v28.0.0 was Python; build from source.
- Sections in order: status/what's new, features, keyboard shortcuts, build and run, CLI docs with the five examples, previous releases (condensed), footer "Developed with coffee and Arch Linux by ahmed-x86" and the KISS quote.
- Do not mention Catppuccin as the current theme. Do not invent a version number for the first Rust release; ask the user.

## packages.md rules

Runtime: `mpv` (libmpv), `ffmpeg`, `yt-dlp`, `zenity`, optional `aria2`. Build: `rust` (1.85+), `pkgconf`, `base-devel`; fallback libs `fontconfig freetype2 libxkbcommon mesa`. No PyQt/dbus-python/PyGObject/Nuitka. Wayland and X11 are both native; the old "force XCB" advice is obsolete. Distro tables for Debian/Ubuntu/Fedora are best-effort; tell the user to verify names.

## Release status and packaging

- Rust version is unreleased. Cargo.toml still says `28.0.0`; do not bump without being asked.
- A future release should ship Arch (PKGBUILD or `.pkg.tar.zst`), possibly DEB/RPM. The old project used Nuitka + GitHub Actions for the Python builds; none of that applies to Rust. A Rust release workflow would run `cargo build --release` and package `target/release/hardplayer` plus `assets/icon.png` and a `.desktop` file.
- The `.desktop` file should declare `MimeType=video/*;audio/*;` and `Exec=hardplayer %f`.

## Things the user asked for historically (do not regress)

1. Whole UI redesigned in a premium dark style (done).
2. Seek bar: continuous red line from zero, always-visible handle (done).
3. Video title in the window title, not inside the app (done).
4. Top bar hidden in fullscreen (done).
5. Cascading top menus as in the old Python UI (done, without emoji).
6. YouTube quality dialog must work (done).
7. Cursor and bottom bar auto-hide after idle in windowed and fullscreen (done).
8. README and packages.md updated for the unreleased Rust rewrite (done).
