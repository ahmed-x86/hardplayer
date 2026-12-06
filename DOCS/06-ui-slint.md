# 06 — The Slint UI: one element per file

The entire interface lives under `ui/` as **55 `.slint` files — one per
element** (component, global, struct, dialog, tab, menu). Before this
split the UI was two files (`main.slint`, 2 772 lines, plus `seekbar.slint`);
the split is purely organizational: no visual or behavioral change was
intended, every element body moved verbatim into its own file (two small
exceptions noted below).

## Entry point: `ui/main.slint`

`build.rs` compiles only `ui/main.slint`. That file now contains **no
elements of its own** — it re-exports the public surface so that
`slint::include_modules!()` in `src/main.rs` generates exactly the same
Rust types as before (`MainWindow`, the globals, the structs):

```slint
export { MainWindow } from "window/main-window.slint";
export { Palette } from "theme/palette.slint";
export { App } from "globals/app.slint";
export { Download } from "globals/download.slint";
export { YtEngine } from "globals/yt-engine.slint";
export { Convert } from "globals/convert.slint";
export { Logic } from "globals/logic.slint";
export { Track } from "models/track.slint";
/* … MenuEntry, SearchEntry, ProbeQuality, QueueEntry, HistoryItem … */
```

Rust code therefore keeps using `crate::MainWindow`, `crate::App`,
`crate::Track`, … unchanged.

## Folders and import rules

| Folder | Contents | Imports from |
|---|---|---|
| `ui/theme/` | `Palette`, `Metrics` globals | nothing |
| `ui/models/` | the six data structs | nothing |
| `ui/globals/` | `App`, `Download`, `YtEngine`, `Convert`, `Logic` globals | `models/` (struct types used in properties) |
| `ui/components/` | reusable widgets, bars, landing, toast, video surface | `theme/`, `globals/`, sibling components, `std-widgets` |
| `ui/menus/` | the three top-bar dropdown systems | `theme/`, `globals/`, `components/` |
| `ui/dialogs/` | `ModalDialog` + one file per dialog body + the download-center shell and its five tabs | `theme/`, `globals/`, `components/`, sibling dialogs |
| `ui/window/` | `MainWindow` composition root | everything it composes |

Design rules that keep the graph acyclic and files independent:

1. **Leaves import nothing.** Theme and model files are dependency-free.
2. **Globals don’t import components.** `App` etc. only reference struct
   types from `models/`.
3. **Components import globals, never the window.** A component reads
   `App.*` directly (global singleton) instead of receiving properties —
   this is what lets `TopBar`, `BottomBar`, `VolumeControl`… be moved
   verbatim. Cross-component communication uses callbacks/properties
   (`TopBar.menu <=> root.menu`, `BottomBar`’s `toggle-play`, …).
4. **Dialogs are bodies, not windows.** Each `*-dialog.slint` is a
   `VerticalLayout`-rooted (or `ScrollView`-rooted) component with no
   frame of its own; `ModalDialog` provides the scrim + `DialogShell`
   (title, close button, sizing) and switches bodies by `App.dialog`.
5. **Menus receive `menu`/`menu-sub` as two-way properties** from
   `MainWindow`, keeping the original `root.menu = ""` close-on-select
   logic working unchanged inside each menu file.
6. **Relative imports only**, e.g. `../theme/palette.slint`,
   `./icon-btn.slint`. Every file starts with a two-line header comment
   naming its element and pointing here.

## What `MainWindow` still contains (`ui/window/main-window.slint`, 202 lines)

The composition root keeps only what is genuinely window-level:

- window properties (title binding, preferred/min size, background),
- menu/idle state (`menu`, `menu-sub`, `idle-ticks`, `last-y`,
  `hide-ui`, `bar-opacity`) and the 1 s idle `Timer`,
- the keyboard `FocusScope` (`keys`, with `forward-focus` and
  `init => keys.focus()`) — shortcuts table in chapter 20,
- composition: `VideoSurface`, conditional `TopBar` / `Landing` /
  `PlaylistPanel` / `BottomBar`, click-away `TouchArea`, the three menu
  overlays, conditional `SubtitleMenu`, conditional `ModalDialog`,
  conditional `Toast`.

## Two elements that were inline rectangles before

- **`components/video-surface.slint`** — previously the `Image` +
  pointer `TouchArea` + size-change handlers written inline in
  `MainWindow`. Now a `VideoSurface` component with `frame`/`has-media`/
  `hide-ui` inputs and `double-clicked` / `pointer-active(length)` /
  `resized(length, length)` callbacks; `MainWindow` wires them to
  fullscreen toggling, idle tracking, and `Logic.video-size-changed`.
- **`components/toast.slint`** — previously an inline rectangle.
  `Toast` exposes `text` in and `label-width` out (its label’s preferred
  width) so `MainWindow` can compute the original
  `min(parent.width - 80px, label-width + 44px)` width and centering.

## Download center decomposition

`dialogs/download-dialog.slint` is the shell (tab bar + shared footer)
and embeds one component per tab:

```
download-dialog.slint        DownloadDialog  (tab bar, footer)
├── download-new-tab.slint       URL/probe/quality/advanced options
├── download-queue-tab.slint     job list + actions
├── download-history-tab.slint   history list
├── download-settings-tab.slint  engine settings form
└── download-setup-tab.slint     diagnostics + update controls
```

The two scrollable tabs root-configure themselves exactly as the original
inline `ScrollView`s did (`vertical-stretch`, `preferred-height`,
`viewport-width/-height` bound to their inner column’s preferred height).

## Conventions for editing the UI

- **One element per file** — adding a widget means adding a file and an
  import; don’t grow `main-window.slint` back into a monolith.
- Keep the header comment (`// HardPlayer UI — <Element> — <purpose>`).
- Prefer palette/metric globals over literals; the only tolerated
  literals are the ones that were already there (scrims, toast surface).
- New dialogs: create `dialogs/<name>-dialog.slint`, register the body in
  `ModalDialog`, give it a `panel-width/-height` case there, and open it
  via `Logic.open-dialog("<kind>")` (recipe in chapter 24).
- `cargo check` recompiles the UI when any `ui/**/*.slint` changes
  (`build.rs` emits a `rerun-if-changed` per file).
