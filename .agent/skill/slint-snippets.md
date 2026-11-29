# Ready-to-paste Slint snippets (all taken from the working UI)

Contents: dialog branch · flyout menu · auto-hide · title and fullscreen · idle cursor · seek bar rules · new icon · new Logic callback

## 1. Add a dialog kind

Rust: `self.set_dialog("mykind", "My Title", "Message");` and a `dialog-confirm` arm if the UI confirms something.

Slint, inside the `DialogShell` in `MainWindow` (also add the kind to the `panel-height` ternary):

```slint
if App.dialog == "quality": VerticalLayout {
    spacing: 6px;
    Text { text: App.dialog-message; color: Palette.subtext; font-size: 13px; height: 22px; }
    for q in App.quality-options: MenuRow {
        label: q.label;
        value: q.value;
        checked: q.checked;
        activated(v) => { Logic.dialog-confirm("quality", v); }
    }
}
```

## 2. Cascading menu (top-level + flyout)

```slint
// MainWindow state
in-out property <string> menu: "";
in-out property <string> menu-sub: "";
changed menu => { root.menu-sub = ""; }

// top bar must use two-way binding
TopBar { menu <=> root.menu; }

// level 1
if root.menu == "youtube": Dropdown {
    x: Metrics.yt-x;  y: 58px;
    MenuRow { label: "Download YouTube Video"; value: "download";
              activated(v) => { root.menu = ""; Logic.open-dialog("download"); }
              entered => { root.menu-sub = ""; } }
    FlyoutRow { label: "Download Location"; active: root.menu-sub == "location";
                entered => { root.menu-sub = "location"; } }
}
// level 2, aligned with row index 1 (6px padding + 36px per row)
if root.menu == "youtube" && root.menu-sub == "location": Dropdown {
    x: Metrics.yt-x + 274px;  y: 58px + 6px + 36px;
    MenuRow { label: "Set Download Folder"; value: "dir"; activated(v) => { root.menu = ""; Logic.set-download-dir(); } }
}
```

## 3. Auto-hide cursor and controls

```slint
in-out property <int> idle-ticks: 0;
in-out property <length> last-y: 0px;
out property <bool> hide-ui: App.has-media && App.playing && !App.paused
    && root.idle-ticks >= 3 && root.menu == "" && !root.subtitle-menu-open && App.dialog == "";
property <float> bar-opacity: root.hide-ui ? 0 : 1;
animate bar-opacity { duration: 220ms; easing: ease-out; }

Timer {
    interval: 1s;
    running: App.has-media;
    triggered => {
        if (root.last-y > content.height - 140px) { root.idle-ticks = 0; }
        else if (root.idle-ticks < 10) { root.idle-ticks += 1; }
    }
}

// on the video TouchArea
mouse-cursor: root.hide-ui ? MouseCursor.none : MouseCursor.default;
pointer-event(ev) => {
    if (ev.kind == PointerEventKind.move || ev.kind == PointerEventKind.down) {
        root.idle-ticks = 0;
        root.last-y = self.mouse-y;
    }
}
// on BottomBar
opacity: root.bar-opacity;
visible: root.bar-opacity > 0.01;
// first line of key-pressed
root.idle-ticks = 0;
```

## 4. Window title and fullscreen

```slint
title: App.has-media && App.title != "" ? "\{App.title} — HardPlayer" : "HardPlayer";
// no custom `full-screen` property: Window already has it
double-clicked => { root.full-screen = !root.full-screen; }
if !root.full-screen: TopBar { ... }
```

## 5. Seek bar contract (ui/seekbar.slint)

Props: `value`, `maximum`, `enabled`; callbacks `seek-requested(float)`, `format-time(float) -> string` (wired to `Logic.format-time`). Played rectangle `x: 0px; width: root.width * ratio`. Handle `x: fill-width - handle-d / 2`. Seek on `PointerEventKind.down` and on `move` while `pressed`. Tooltip only while hovering.

## 6. Add an icon

```slint
if root.name == "my-icon": Path {
    width: 100%; height: 100%;
    viewbox-width: 24; viewbox-height: 24;
    fill: transparent; stroke: root.ink; stroke-width: 1.8px;
    commands: "M4 12 L20 12 M12 4 L12 20";
}
```

Use `fill: root.ink; stroke: transparent` for solid glyphs.

## 7. Add a Logic callback end to end

1. `main.slint`: `callback my-action(string);` in `global Logic`.
2. `app.rs` inside `install()`: `ui.global::<Logic>().on_my_action(move |arg| { if let Some(core) = weak.upgrade() { core.borrow_mut().my_action(arg.as_str()); } });` (the file uses a `simple!` macro for zero-argument callbacks).
3. Implement `fn my_action(&mut self, arg: &str)` on `Core`.
4. Call `Logic.my-action("x")` from the UI.
