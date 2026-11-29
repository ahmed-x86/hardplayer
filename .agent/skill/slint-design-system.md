# HardPlayer design system (Slint)

The UI follows a "Netflix-like" cinema look chosen with the user: near-black, one accent, calm typography, vector icons.

## Palette (`export global Palette` in main.slint)

| Token | Value | Use |
| --- | --- | --- |
| void | #000000 | video background |
| crust | #0a0a0c | top bar |
| mantle | #121214 | dialogs, dropdowns, playlist |
| base | #18181b | input fields |
| surface0 | #212124 | buttons, rows (rest) |
| surface1 | #2b2b2f | hover |
| surface2 | #3a3a40 | pressed, slider tracks |
| line | #2e2e33 | 1px borders and separators |
| text | #f2f2f4 | primary text |
| subtext | #a6a6ad | secondary |
| faint | #6e6e76 | hints |
| accent | #e50914 | primary buttons, progress, selection checks |
| accent-hover | #ff1f2d | hover on accent |

Never add a second accent color. Selection = accent check mark or accent text.

## Metrics (`global Metrics`)

Top bar pill geometry used to position dropdowns: `logo-x 20`, `logo-w 128`, pills 118 / 106 / 122 wide, gap 6; `hw-x`, `yt-x`, `cv-x` are computed. Dropdown width 272px, y = 58px under a 50px top bar. Change the pills and dropdown positions together.

## Components (all in `ui/main.slint`)

- `Icon { name; ink; size }` vector set: play, pause, next, previous, volume, volume-mute, fullscreen, fullscreen-exit, close, check, chevron-down, chevron-right, repeat, search, settings (slider glyph), subtitles (CC badge), playlist, info, folder, link, download, shuffle. Add an icon by adding an `if root.name == "x": Path { ... }` branch with a 24x24 viewbox and `M/L/Z` commands, one Path per fill/stroke style.
- `IconBtn { icon, active, enabled, dim, icon-size, clicked }` circular hover button; `active` tints the icon red.
- `NavPill`, `PrimaryButton` (red), `GhostButton` (surface0 + border), `MenuRow` (label, value, checked, `activated(string)`, `entered()`), `FlyoutRow` (chevron-right, hover opens flyout), `MenuSeparator`, `MenuLabel`, `ProgressBar`, `CheckRow`, `DialogShell { heading, panel-height, closable, close }`, `Dropdown` (card with `@children`), `SubtitleMenu`, `PlaylistPanel`, `Landing`, `TopBar`, `BottomBar`, `VolumeControl`.
- `SeekBar` lives in `ui/seekbar.slint`: 3px track growing to 5px on hover, red played rectangle from x=0, handle 10px (14px on hover) always visible, hover time chip above the cursor.

## Layout of the window

- Top bar 50px: wordmark HARDPLAYER, pills Hardware / YouTube / Converter, Playlist toggle on the right. Hidden in fullscreen. The video title is NOT drawn in the UI; it goes in the window title.
- Bottom bar 86px with gradient scrim: seek bar on top, then left cluster (previous, play/pause 40px, next, volume + slider, time label that toggles remaining time on click) and right cluster (subtitles, repeat with "1" badge for track loop, playlist, settings -> hwdec dialog, fullscreen). Fades out when idle.
- Landing screen when `!App.has-media`: gradient backdrop, wordmark, search/URL field with Play button, "Browse Local Video", shortcut hint line.

## Menus (match the user's reference screenshots)

- Hardware: one row "Default Backend" -> flyout with hw options + "Reset Default".
- YouTube: "Download YouTube Video" (opens download dialog), "Download Location" -> {Set Download Folder, Reset to Default}, "Default Extension" -> {.mp4 .mkv .webm}.
- Converter: Video -> {To MP4, To MKV, To WebM, To DaVinci (ProRes), Mute Video}; Audio -> {To MP3, Extract Audio}; Image -> {To JPG, To WebP, To GIF}. Clicking an item sets `Convert.mode` and calls `Logic.open-dialog("convert")`.
- The user's old UI used small emoji next to menu items; the new design deliberately omits them. Only add decorative icons if the user asks.

## Keyboard (handled in `FocusScope key-pressed`)

Space play/pause, Left/Right seek (Shift = larger step via `Logic.key-action`), Up/Down volume +-5, M mute, N next, P stop, C subtitles, I info, F playlist, F11 fullscreen. Ignore events with Ctrl/Meta (`return reject`).

## Typography

Sizes 10.5 to 14 for UI, 19 for dialog titles, 40 for the landing wordmark, weights 600/700/800 for emphasis, `letter-spacing` 1 to 3px on uppercase labels, `monospace` for the time label and info text.
