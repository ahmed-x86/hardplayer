# 05 — Project structure

```
hardplayer/
├── Cargo.toml              # package manifest (deps, release profile)
├── Cargo.lock
├── build.rs                # compiles ui/main.slint; links libmpv; watches ui/
├── README.md               # user-facing overview
├── packages.md             # distro package lists (build/runtime deps)
├── LICENSE                 # GPL-3.0
├── assets/
│   └── icon.png            # application icon (packaging/desktop use)
├── DOCS/                   # this documentation (24 chapters)
├── src/
│   ├── main.rs             # entry point, CLI parsing, app lifecycle
│   ├── app.rs              # Core controller — wires UI ↔ engines (largest logic file)
│   ├── mpv.rs              # libmpv FFI + software render thread
│   ├── youtube.rs          # yt-dlp engine (largest file; incl. unit tests)
│   ├── yt_manager.rs       # download queue + persistent history
│   ├── config.rs           # settings, resume store, platform helpers
│   ├── convert.rs          # ffmpeg converter
│   └── mpris.rs            # MPRIS2 D-Bus service
├── ui/                     # Slint UI — one element per file (55 files)
│   ├── main.slint          # entry point: re-exports only (47 lines)
│   ├── theme/
│   │   ├── palette.slint       # global Palette (colors)
│   │   └── metrics.slint       # global Metrics (top-bar geometry)
│   ├── models/
│   │   ├── track.slint         # struct Track
│   │   ├── menu-entry.slint    # struct MenuEntry
│   │   ├── search-entry.slint  # struct SearchEntry
│   │   ├── probe-quality.slint # struct ProbeQuality
│   │   ├── queue-entry.slint   # struct QueueEntry
│   │   └── history-item.slint  # struct HistoryItem
│   ├── globals/
│   │   ├── app.slint           # global App (player + dialog state)
│   │   ├── download.slint      # global Download (download-center state)
│   │   ├── yt-engine.slint     # global YtEngine (engine settings state)
│   │   ├── convert.slint       # global Convert (converter state)
│   │   └── logic.slint         # global Logic (all Rust callbacks)
│   ├── components/
│   │   ├── icon.slint            # Icon (vector icon set)
│   │   ├── icon-btn.slint        # IconBtn
│   │   ├── nav-pill.slint        # NavPill
│   │   ├── primary-button.slint  # PrimaryButton
│   │   ├── ghost-button.slint    # GhostButton
│   │   ├── menu-row.slint        # MenuRow
│   │   ├── flyout-row.slint      # FlyoutRow
│   │   ├── menu-separator.slint  # MenuSeparator
│   │   ├── menu-label.slint      # MenuLabel
│   │   ├── progress-bar.slint    # ProgressBar
│   │   ├── check-row.slint       # CheckRow
│   │   ├── chip-btn.slint        # ChipBtn
│   │   ├── dialog-shell.slint    # DialogShell
│   │   ├── dropdown.slint        # Dropdown
│   │   ├── seek-bar.slint        # SeekBar
│   │   ├── volume-control.slint  # VolumeControl
│   │   ├── top-bar.slint         # TopBar
│   │   ├── bottom-bar.slint      # BottomBar
│   │   ├── landing.slint         # Landing (start screen)
│   │   ├── subtitle-menu.slint   # SubtitleMenu
│   │   ├── playlist-panel.slint  # PlaylistPanel
│   │   ├── toast.slint           # Toast
│   │   └── video-surface.slint   # VideoSurface (frame image + pointer)
│   ├── menus/
│   │   ├── hardware-menu.slint   # HardwareMenu (+ backend flyout)
│   │   ├── youtube-menu.slint    # YoutubeMenu (+ location/extension flyouts)
│   │   └── convert-menu.slint    # ConvertMenu (+ video/audio/image flyouts)
│   ├── dialogs/
│   │   ├── modal-dialog.slint          # ModalDialog (scrim + shell sizing)
│   │   ├── hwdec-dialog.slint          # HwdecDialog
│   │   ├── quality-dialog.slint        # QualityDialog
│   │   ├── resume-dialog.slint         # ResumeDialog
│   │   ├── url-dialog.slint            # UrlDialog
│   │   ├── search-dialog.slint         # SearchDialog
│   │   ├── download-dialog.slint       # DownloadDialog (shell + tab bar + footer)
│   │   ├── download-new-tab.slint      # DownloadNewTab
│   │   ├── download-queue-tab.slint    # DownloadQueueTab
│   │   ├── download-history-tab.slint  # DownloadHistoryTab
│   │   ├── download-settings-tab.slint # DownloadSettingsTab
│   │   ├── download-setup-tab.slint    # DownloadSetupTab
│   │   ├── convert-dialog.slint        # ConvertDialog
│   │   └── info-dialog.slint           # InfoDialog
│   └── window/
│       └── main-window.slint           # MainWindow (composition root)
└── target/                   # cargo build output (not in git)
```

## Rust modules at a glance

| File | Lines≈ | Responsibility | Chapter |
|---|---|---|---|
| `src/main.rs` | 111 | lifecycle + `parse_cli()` | 17 |
| `src/app.rs` | 2 433 | `Core` controller, `install()` callback wiring, 200 ms tick | 10 |
| `src/mpv.rs` | 533 | FFI to libmpv, options, events, render thread | 11 |
| `src/youtube.rs` | 2 694 | yt-dlp engine: URLs, settings, probe/search, downloads, errors, tests | 12 |
| `src/yt_manager.rs` | 434 | job queue policy + history persistence | 13 |
| `src/config.rs` | 476 | small persisted settings, resume JSON, pickers/clipboard | 14 |
| `src/convert.rs` | 250 | ffmpeg conversion modes + progress | 15 |
| `src/mpris.rs` | 254 | MPRIS2 interfaces on a background thread | 16 |

## Dependency direction

```
main ──► app ──► mpv, youtube, yt_manager, convert, mpris, config
                    youtube ──► config        (dirs, run(), formatting)
                    yt_manager ─► youtube, config
                    convert ────► config      (format_time)
                    mpv ────────► (slint only, for frame posting)
                    mpris ──────► (zbus only)
                    config ─────► youtube     (only in ffmpeg_version())
```

`config` is almost a leaf; its one upward reference is `ffmpeg_version()`
calling `youtube::ytdlp_bin()` / `detect_js_runtime()` for the info dialog.
No module depends on `app` except `main` — engines never call back into
the controller; they report through channels/callbacks supplied by `app`.

## Where the UI/Rust boundary is

- **Rust → UI:** `ui.global::<App>()` etc. setters from `Core` (sync_*,
  tick), plus the `frame` image from the render thread.
- **UI → Rust:** the `Logic` global’s callbacks, registered once in
  `app::install()`. Slint widget events inside `.slint` files either call
  `Logic.*` directly or mutate globals (e.g. `Download.tab = "queue"`),
  which `Core` reads when handling related callbacks.
- **Types crossing the boundary:** the six structs in `ui/models/` are
  generated as Rust structs by `slint::include_modules!()` and fill the
  `VecModel`s (`tracks`, `hw-options`, `search-results`, `queue-items`,
  `history-items`, `probe-qualities`, `subtitle-tracks`).
