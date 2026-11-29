# libmpv in HardPlayer

Contents: why the software renderer · init options · property cheat sheet · commands · render loop · subtitles · hwdec · pitfalls

## Why the software render API

`vo=libmpv` + `mpv_render_context_create` with `API_TYPE = "sw"`. mpv renders into an RGBA buffer which is converted to a `slint::Image`. This avoids native child windows, so the same code works on X11 and Wayland and Slint can draw controls above the video. Cost: CPU copies (frames are capped to 1920x1080, `framedrop=vo`, frames are dropped if the UI has not consumed the previous one).

## Options set before `mpv_initialize` (`configure_before_init`)

`vo=libmpv, idle=yes, keep-open=yes, osc=no, input-default-bindings=no, input-vo-keyboard=no, input-terminal=no, terminal=no, config=no, force-window=yes, hwdec=<choice>, cache=yes, demuxer-max-bytes=150M, demuxer-readahead-secs=20, framedrop=vo, video-sync=audio`, subtitle styling (`sub-color`, `sub-back-color`, `sub-border-style=opaque-box`, `sub-ass-override=strip`, `sub-align-y=bottom`, `sub-margin-y=40`, ...), `ytdl=yes`, `ytdl-raw-options=write-sub=,write-auto-sub=,sub-langs=all`, `slang=ar,en`. After init the player starts with `pause=yes`.

`hwdec` is re-applied on every `begin_play` and when the user picks a backend; reload the current file for it to take effect.

## Properties and commands HardPlayer actually uses

Read: `time-pos` (double), `duration` (double), `pause` (flag), `eof-reached` (flag), `media-title` (string).
Write (`set_property`): `pause` yes/no, `volume` (clamped 0 to 100), `time-pos` (absolute seek, `{:.3}` seconds), `start` (set before `loadfile` to resume), `hwdec`, `ytdl` yes/no, `ytdl-format`, `vid` auto/no (audio-only), `sub-visibility`, `sid` (`no` to clear), `loop-file`/`loop-playlist` via `apply_loop_mode`.
Commands (`command(&[..])`): `loadfile <src>`, `stop`, `sub-add <path>`.

Other standard mpv properties exist (`mute`, `sid` numeric, `track-list/N/...`, `video-params/w`), but verify them against the mpv manual before using them; they are not used in the code today. The mpv manual is the authority for property names and formats.

`begin_play` order matters: reset subtitle state, set `ytdl`/`ytdl-format`/`vid` for the kind of source, set `start`, set `sub-visibility no`, set `hwdec`, then `loadfile`, then update `App.*` (has-media, playing, title hint, time label).

## Render loop essentials

1. `mpv_render_context_update(ctx)` returns flags; render only when `MPV_RENDER_UPDATE_FRAME` is set, the size changed, or a redraw was forced.
2. Params: `SW_SIZE [w,h]`, `SW_FORMAT "rgb0"`, `SW_STRIDE = w*4`, `SW_POINTER buffer`. `rgb0` leaves alpha undefined, so set every 4th byte to 255 before handing it to Slint.
3. Send the frame to the UI through `slint::invoke_from_event_loop`; guard with an `AtomicBool pending` to avoid queuing frames.
4. Sleep about 6 ms when idle to avoid spinning.
5. Free with `mpv_render_context_free` on the render thread at shutdown (`RenderHandle::stop`).

## Subtitles

- Toggle with `sub-visibility`; clear with `sid=no`.
- YouTube: `youtube::fetch_subtitles(url)` lists tracks (manual and auto), `download_subtitle(url, code)` writes an `.srt`, then `sub-add <file>` and `sub-visibility yes`.
- Defaults prefer Arabic then English (`slang=ar,en`).

## Hardware decoding choices (`config::hardware_options`, `device_to_hwdec`)

| UI value | mpv hwdec |
| --- | --- |
| cpu (no) | `no` |
| intel (vaapi), amd (vaapi) | `vaapi` |
| nvidia (nvdec) | `nvdec` |
| old_nvidia (cuda-copy) | `cuda-copy` |

Options shown depend on detected hardware (`nvidia-smi` compute capability is queried for NVIDIA). Hardware backend is chosen before playback; the hwdec dialog appears when no saved choice exists.

## Pitfalls

- Never call mpv functions after `mpv_terminate_destroy`; `shutdown()` stops the render thread first.
- `mpv_command` takes a NULL-terminated array of C strings; the wrapper pushes the terminating null.
- `keep-open=yes` means end of file does not unload; detect EOF via `eof-reached` and handle repeat/next yourself (`handle_eof`).
- Audio-only mode (`--quality audio`) disables video, so no frames arrive; show a placeholder.
