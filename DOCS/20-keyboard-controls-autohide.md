# 20 — Keyboard, transport controls, auto-hide

## Keyboard shortcuts

Implemented in the `FocusScope` in `ui/window/main-window.slint`
(`keys`, also the window’s `forward-focus`). Every key press resets the
idle counter; Ctrl/Meta-modified keys are rejected to the OS/widget.

| Key | Action | Implementation |
|---|---|---|
| `Space` | play / pause | `Logic.toggle-play` (no-op without media) |
| `←` / `→` | seek −5s / +5s (hold `Shift` for ±60s) | `Logic.key-action("seek-back"/"seek-forward", shift, …)` → Core clamp |
| `↑` / `↓` | volume ±5 (clamped 0–100, optimistic UI update) | inline in Slint → `Logic.volume` |
| `M` | mute toggle (0 ↔ 100) | inline in Slint → `Logic.volume` |
| `N` | next track | `Logic.next` |
| `P` | stop (back to landing) | `Logic.stop` |
| `C` | toggle subtitle visibility | `Logic.toggle-subtitles` |
| `F` | toggle playlist sidebar | `Logic.toggle-playlist` |
| `I` | system/media info dialog | `Logic.open-info` |
| `F11` | fullscreen toggle | Slint-side (`root.full-screen`) |
| double-click video | fullscreen toggle | `VideoSurface.double-clicked` |

Notes: letter shortcuts are case-insensitive (`c`/`C` both work). While a
`TextInput` has focus, key handling still goes through this scope —
typing a URL containing “m” in the landing field is why the scope only
acts when the event text exactly matches single keys and the field
consumes its own editing keys first via Slint’s focus chain
(`forward-focus: keys` + focused input receives text events; bound keys
like arrows may also seek — expected behavior, matching the original).

## Transport bar (`BottomBar`, chapter 08)

- Left: previous · play/pause (40px, icon flips with state) · next ·
  volume (icon click = mute toggle) · time label — **clicking the time
  label toggles elapsed ↔ remaining** (`App.show-remaining`).
- Right: subtitles (opens `SubtitleMenu`; accent when on) · repeat
  (accent when not `None`; “1” badge for Track) · playlist · settings
  (opens the hwdec dialog) · fullscreen.
- Seek bar on top of the bar: drag scrubs live; the tooltip follows the
  hover/drag position.

## Auto-hide rules (exact)

`MainWindow.hide-ui` is true **iff all** of:
- `App.has-media && App.playing && !App.paused`
- `idle-ticks >= 3`
- no top menu open (`menu == ""`), subtitle menu closed, no modal dialog

Mechanics:
- A 1s `Timer` (running only while has-media) increments `idle-ticks`
  (cap 10) **unless** the last pointer Y is within the bottom 140px
  (`last-y > content.height - 140px` → reset): hovering near the
  transport bar keeps it alive.
- Pointer move/down on the video (`VideoSurface.pointer-active`) and any
  key press reset `idle-ticks = 0` and record `last-y`.
- While `hide-ui`: cursor becomes `MouseCursor.none` over the video and
  `bar-opacity` animates to 0 over 220ms (`BottomBar.visible` turns off
  below 1% opacity).
- Fullscreen additionally hides the `TopBar` entirely (the `if
  !root.full-screen` gate in MainWindow); in windowed mode the top bar
  stays (its gradient variant is only used if it ever shows fullscreen).

## Landing-screen mouse behavior

Before media loads there is no auto-hide (timer gated on `has-media`),
the `VideoSurface` touch area is disabled, and the TopBar + Landing +
menus are fully interactive. The landing field’s **Play** button and
Enter both route to `Logic.startup-submit` (URL → playback flow,
otherwise → search).

## Click-away layering (z-order, bottom → top)

`VideoSurface` → `TopBar`/`Landing`/`PlaylistPanel`/`BottomBar` →
click-away `TouchArea` (present only while a menu/subtitle popover is
open; any click closes them) → the three menu overlays → `SubtitleMenu`
→ `ModalDialog` → `Toast`. Later declarations render (and hit-test) on
top in Slint, which is why menus/dialogs sit outside the `FocusScope`
content rectangle as window-level children.
