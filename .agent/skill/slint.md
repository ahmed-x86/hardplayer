# Slint reference (1.18) and the error catalog

Contents: 1 Project setup · 2 Language essentials · 3 Layout rules · 4 Elements used here · 5 Error catalog (real compiler output) · 6 Patterns that work · 7 Patterns to avoid

## 1. Project setup

- `build.rs` compiles `ui/main.slint` with `slint_build::compile`, links `mpv`, and emits `rerun-if-changed=ui/main.slint`. `ui/seekbar.slint` is imported from main (`import { SeekBar } from "seekbar.slint";`) so editing only seekbar may need `cargo clean -p hardplayer` or a touch of main.slint if cargo does not rebuild.
- `slint::include_modules!()` in `main.rs` generates `MainWindow` and every `export`ed struct/global (`App`, `Download`, `Convert`, `Logic`, `Track`, `MenuEntry`, `SearchEntry`, `Palette`).
- Features enabled: winit backend with x11 + wayland, femtovg + software renderers, `compat-1-2`. Slint version `1.18.1`.

## 2. Language essentials

```slint
import { ListView } from "std-widgets.slint";
export struct Track { index: int, title: string }
export global App { in-out property <bool> playing: false; callback x(); }
component Foo inherits Rectangle {
    in property <string> label;          // set by parent
    out property <bool> hot: ta.has-hover;
    in-out property <float> value;
    callback clicked(string);
    pure callback format(float) -> string;
    ta := TouchArea { clicked => { root.clicked("a"); } }
}
```

- Properties: `in`, `out`, `in-out`, private (no keyword). Names use kebab-case; Rust sees `set_has_media` / `get_has_media`.
- Bindings are reactive expressions. Assigning inside a callback (`root.menu = "x"`) **breaks a one-way binding** from the parent. Use `<=>` for two-way: `TopBar { menu <=> root.menu; }`.
- Conditionals/loops: `if cond : Element { }` and `for item[i] in model : Element { }`. Arrays literals work as models: `for enc in ["By CPU", "By CUDA"] : Rectangle { }`.
- String interpolation only: `"Target: \{Convert.mode}"`. `"a" + b` is NOT supported. Ints in `text:` should be interpolated too: `"\{App.tracks.length}"`.
- Ternary: `cond ? a : b`. Functions: `clamp`, `min`, `max`, `round`, `abs`. Math works on lengths: `parent.width * 0.26`, `a - b`.
- Callback handler with arguments: `activated(v) => { ... }`. Return values: `return accept;` / `reject` in `key-pressed`.
- Local variables inside handlers: `let v = clamp(App.volume + 5, 0, 100);` works.
- `changed prop => { }` runs when a property changes; works at component root (`changed menu => { root.menu-sub = ""; }`) and on elements (`changed width => { }`).
- `animate prop { duration: 110ms; easing: ease-out; }` also works on custom `property <float>`.
- `Timer { interval: 1s; running: cond; triggered => { } }` is a built-in element; no import. To "restart" a timer on activity, keep an integer tick counter and reset it from events instead of toggling `running`.
- Cursor: `mouse-cursor: pointer | default | MouseCursor.none`. Enum values are namespaced (`MouseCursor.none`, `PointerEventKind.move`, `PointerEventKind.down`).
- Gradients: `@linear-gradient(180deg, rgba(0,0,0,0.75), rgba(0,0,0,0))` or with `color 0%` stops. Colors: `#rrggbbaa`, `rgba(r,g,b,a)`, `transparent`, `white`.
- Images: `Image { source: App.frame; image-fit: fill; }`. `slint::Image::from_rgba8` feeds frames from Rust.
- Window: `export component MainWindow inherits Window { title: ...; preferred-width: ...; min-width: ...; background: ...; }`. `forward-focus: keys;` plus a `FocusScope` named `keys` receives keyboard. Call `keys.focus()` in `init =>`.
- `@children` forwards instance children into a composed component: `Dropdown { MenuRow {} }` places rows where `@children` sits in Dropdown.
- `Path { commands: "M7 4 L7 20 L19 12 Z"; viewbox-width: 24; viewbox-height: 24; width: 100%; height: 100%; fill: ...; stroke: ...; stroke-width: 2px; }`. Straight-line commands (`M L Z`) are proven to work. A Path has one fill and one stroke for all subpaths, so mix filled and stroked shapes in separate Path elements.

## 3. Layout rules

- Children of `HorizontalLayout`, `VerticalLayout`, `GridLayout` are positioned by the layout. **Do not set `x:` or `y:` on direct children.** Setting `width`/`height` is fine. To place something precisely, put it inside a plain `Rectangle` and position it there.
- Plain containers (`Rectangle`, `FocusScope`, `TouchArea`) do not auto-size children that have no geometry. Give overlay children explicit `width: 100%; height: 100%` when in doubt. A `VerticalLayout` holding a single geometry-less `Rectangle` can collapse it to zero height; prefer a direct child with explicit size.
- A layout placed alone inside a `Rectangle` fills it (used throughout for dialog bodies).
- Read a child's size from the parent via an id: `width: inner.preferred-height + 12px;` (works, used by `Dropdown`).
- Percentages are only valid for `width`, `height`, `preferred-width`, `preferred-height`.
- Overlays (dropdowns, dialogs, toast) are siblings declared after the main content inside the root `FocusScope`, so they draw on top. Declaration order is z-order.

## 4. Elements and properties known to work in this project

`Rectangle` (background, border-radius, border-width, border-color, clip, opacity, visible, drop-shadow-blur/color/offset-y), `Text` (font-size, font-weight, font-family, letter-spacing, color, horizontal/vertical-alignment, overflow: elide, wrap: word-wrap), `TextInput` (`text <=> App.dialog-value`, `accepted`, `edited`, `has-focus`), `TouchArea` (has-hover, pressed, mouse-x, mouse-y, clicked, double-clicked, pointer-event, mouse-cursor, enabled), `FocusScope`, `Image`, `Path`, `ListView`, `Timer`.

## 5. Error catalog (verbatim compiler messages from this project)

| Error | Cause | Fix |
| --- | --- | --- |
| `Unknown property rotation-angle in Rectangle` | Rotation is not a Rectangle property in this setup | Do not rotate. Draw diagonals with `Path`, or draw the icon in a separate rotated-free way. (A `Rotate` wrapper exists in some versions; unverified here.) |
| `Cannot override property 'full-screen'` | `MainWindow inherits Window` and `Window` already has `full-screen` | Delete your declaration and use the built-in `root.full-screen` (read and assign). Also avoid redeclaring `title`, `width`, `height`, `background`, `icon`, `no-frame`, `always-on-top`. |
| `Automatic conversion from percentage to length is only possible for the following properties: width, height, preferred-width, preferred-height` | `x: 26%` or `y: 18%` | `x: parent.width * 0.26`, `y: parent.height * 0.18` |
| Menu pill highlights but menu never opens | Child mutated `menu` that parent bound one-way (`menu: root.menu`) | `menu <=> root.menu` |
| Empty dialog with only a title | A `App.dialog` kind set from Rust has no `if App.dialog == "kind"` branch | Add the branch. Kinds: hwdec, quality, resume, url, search, download, convert, info, subtitle |
| `+` between strings fails | No string concat operator | `"x \{y}"` |

## 6. Patterns that work

- Flyout (cascading) menus: top-level `Dropdown` with `FlyoutRow`s; `MainWindow` holds `menu` and `menu-sub`; hovering a row sets `menu-sub`; flyout `Dropdown`s are separate siblings placed at `x = parent-x + 274px`, `y = 58px + 6px + index * 36px`; `changed menu => { root.menu-sub = ""; }` resets state. Rows are 36px tall, container padding 6px.
- Click-away: a full-size `TouchArea` declared before the dropdowns, enabled while a menu is open.
- Auto-hide controls: `idle-ticks` integer + 1s `Timer`; mouse `pointer-event(move/down)` and `key-pressed` reset it; hide when `App.playing && !App.paused && ticks >= 3 && no menu/dialog`; fade with `animate` on a float property and gate with `visible: opacity > 0.01`; track the last mouse y and refuse to hide when the pointer is within about 140px of the bottom (hovering the bar produces no events on the video TouchArea); cursor via `MouseCursor.none`.
- Window title from state: `title: App.has-media && App.title != "" ? "\{App.title} — HardPlayer" : "HardPlayer";`
- Hide a bar in fullscreen: `if !root.full-screen : TopBar { ... }`.
- Icon-only button centered: place `Icon` with `x: (parent.width - self.width) / 2; y: (parent.height - self.height) / 2;` inside a Rectangle (not inside a layout).

## 7. Patterns to avoid

- Percent positions, `rotation-angle` on Rectangle, `+` on strings, redeclaring Window built-ins, `x/y` on layout children, one-way bindings that children mutate, relying on default-fill for single children of layouts, emoji icons.
- Do not reintroduce a "scrub preview" overlay on the seek bar: the user disliked it. The played line is one rectangle from x=0 to the position, the handle is always visible.
