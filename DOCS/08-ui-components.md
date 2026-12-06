# 08 — UI component catalog (`ui/components/`)

Every reusable widget lives in its own file. “Reads” = Slint globals the
component reads directly; anything else arrives via properties/callbacks.

## Primitives

### `icon.slint` — `Icon`
Stroke/fill vector glyphs drawn with `Path`/`Rectangle` (no emoji, no font
icons). Properties: `name`, `ink` (default `Palette.text`), `size`
(default 18px). Names: `play`, `pause`, `next`, `previous`, `volume`,
`volume-mute`, `fullscreen`, `fullscreen-exit`, `close`, `check`,
`chevron-down`, `chevron-right`, `repeat`, `search`, `settings`
(three sliders), `subtitles` (CC box), `playlist`, `info`, `folder`,
`link`, `download`, `shuffle`. Unknown names render nothing.

### `icon-btn.slint` — `IconBtn`
Round (36px default) hoverable button: `icon`, `active` (accent ink),
`enabled` (opacity + click gate), `dim`, `icon-size`, callback `clicked`.
Used by the transport bar, dialogs, search results.

### `nav-pill.slint` — `NavPill`
Top-bar pill: `label`, `selected`, `clicked`. Height 32px, radius 16.

### `primary-button.slint` / `ghost-button.slint`
`label`, `pad`, `clicked`. Primary = red accent fill (hover `accent-hover`,
pressed `#c20812`); Ghost = `surface0` + `line` border. Width is
text-derived (`text.preferred-width + 2·pad`).

### `chip-btn.slint` — `ChipBtn`
The workhorse toggle/select chip of the download center: `label`,
`active`, `accent`, `enabled`, `pad`, `btn-height`, `clicked`.
Active+accent → solid red; active plain → `accent-dim`; inactive →
`surface0`, hover `surface1`.

### `check-row.slint` — `CheckRow`
Checkbox + label row: `label`, `checked`, `toggled`. 16px box, accent
fill + white check when on.

### `progress-bar.slint` — `ProgressBar`
`value` 0–1, 8px track (`surface0` + border), accent fill with a subtle
top highlight, width animated 160ms. Used by queue jobs, download tab,
converter.

### `seek-bar.slint` — `SeekBar` (moved from the old `seekbar.slint`)
Properties `value`, `maximum`, `enabled`; callbacks `seek-requested(float)`
and pure `format-time(float)`. One continuous red line anchored at x=0
(no preview segments), always-visible handle (10px, 14px on hover/drag),
track grows 3→5px when active, hover chip (44×22, clamped to edges) shows
`format-time(hover-ratio × maximum)`. Pointer down/move-while-pressed
emits `seek-requested(target)` live (scrubbing is continuous, not
on-release).

## Menu/table rows

### `menu-row.slint` — `MenuRow`
Dropdown item: `label`, `value`, `checked` (bold text + accent check),
`activated(string)`, `entered()` (hover — drives flyouts).

### `flyout-row.slint` — `FlyoutRow`
Like a menu row but hover-only: `label`, `active`, `entered`, chevron-right
glyph. Opens a submenu in the parent menu component.

### `menu-separator.slint` / `menu-label.slint`
1px `Palette.line` divider; 10.5px letter-spaced uppercase heading
(`inherits Text`).

### `dropdown.slint` — `Dropdown`
Floating panel frame (272px wide, `mantle`, radius 10, shadow):
a 6px-padded `VerticalLayout` with `@children`. All menus and the subtitle
picker are built from it (or replicate it).

### `dialog-shell.slint` — `DialogShell`
Modal frame: `heading`, `panel-width` (560), `panel-height` (380),
`auto-height` (height = clamp of content preferred height, animated),
`closable` (enables the close `IconBtn`), `close()` callback. Body =
`@children` under a divider, inside a 22px-padded layout; radius 14,
shadow. `ModalDialog` (chapter 09) sizes it per dialog kind.

## Playback-area components

### `top-bar.slint` — `TopBar`
50px bar: `HARDPLAYER` wordmark at `Metrics.logo-x`, three `NavPill`s
(Hardware/YouTube/Converter) bound two-way to `menu`, and the Playlist
toggle pill at the right edge (reads `App.playlist-open`, calls
`toggle-playlist`). In fullscreen it becomes a transparent gradient
(though `MainWindow` hides it entirely then).

### `bottom-bar.slint` — `BottomBar`
86px gradient scrim. Top: `SeekBar` (bound to `App.position/duration`,
`enabled: App.has-media`, `format-time` → `Logic.format-time`,
`seek-requested` → callback `seek`). Left cluster: previous, play/pause
(icon flips on `App.playing && !App.paused`), next, `VolumeControl`, and
the clickable time label (`Logic.toggle-time-display`). Right cluster:
subtitles (active = `App.subtitles-on`; calls `Logic.open-subtitle-menu`
+ `open-subtitles`), repeat (active ≠ `None`, tiny “1” badge on Track),
playlist, settings (→ callback `open-settings`, wired to the hwdec
dialog), fullscreen. Callbacks: `toggle-play`, `seek`, `volume`,
`open-settings`, `toggle-fullscreen`, `open-subtitles`.

### `volume-control.slint` — `VolumeControl`
128×32: mute button (toggles `App.volume` 0↔100 through `changed(float)`)
+ slim track/fill/knob that thicken on hover/drag (`active` = hover or
pressed); pointer position maps linearly to 0–100. Reads `App.volume`
directly.

### `video-surface.slint` — `VideoSurface`
Full-area `Image` (`image-fit: fill`, source = `frame`) + invisible
`TouchArea` reporting motion (`pointer-active(y)` on move/down),
double-click (fullscreen), and size changes (`resized(w,h)` → render
size). Cursor hides when `hide-ui` (auto-hide, chapter 20).

### `landing.slint` — `Landing`
Pre-playback start screen over a dark-red gradient: `HARDPLAYER` title,
tagline, URL/search field (search icon, accent focus border, Enter or the
red **Play** button → `submit(string)`), **Browse Local Video** button
(→ `browse`), and the shortcut hint line. `input` is `in-out` and bound
to `MainWindow.landing-input`.

### `playlist-panel.slint` — `PlaylistPanel`
320px right sidebar (`#121214f5`): “Playlist” + count header, divider,
`ListView` of 56px rows (title/detail, accent left bar + bold when
current, hover surface) → click calls `Logic.track-selected(index)`.
Reads `App.tracks`/`App.current-track`.

### `subtitle-menu.slint` — `SubtitleMenu`
272px floating picker (a `Dropdown`-style panel): `SUBTITLES` label,
“Off” row (label shows `App.subtitles-status` when a track is loaded),
one `MenuRow` per `App.subtitle-tracks`, empty-state text. `select(string)`
callback.

### `toast.slint` — `Toast`
42px pill (`#1c1c1ff2`, shadow) with centered elided label. `text` in,
`label-width` out (= label preferred width) so the caller can size it
exactly like the original inline version.

## Styling notes

- Hover/pressed transitions are uniformly ~90–160ms `animate background`
  (110ms height/width for seek/volume growth, 220ms for bar fade-out).
- Everything is keyboard-focusable only through the window-level
  `FocusScope` (chapter 20); widgets use `TouchArea`s, not `Button`s, so
  the design stays fully custom.
- Text sizes: 15px wordmark, 12–13px controls, 10.5–11px hints/labels,
  monospace only for the time label and log text.
