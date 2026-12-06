# 15 — Module `convert` (`src/convert.rs`) — the ffmpeg converter

≈250 lines. One job: given a mode string (from the Converter menu), an
encoder choice (`"By CPU"`, `"By CUDA"`, `"By NVENC"`), and an input file,
run `ffmpeg` and report progress. Started from `Core::start_convert`
(chapter 10); modes are the exact strings the menu produces.

## Output naming — `output_path(mode, input)`
Output sits next to the input, stem + suffix:

| Mode | Suffix | Ext | | Mode | Suffix | Ext |
|---|---|---|---|---|---|---|
| To MP4 / MKV / WebM | `_converted` | mp4/mkv/webm |
| To DaVinci | `_davinci` | mov |
| Mute Video | `_muted` | mp4 |
| To MP3 | `_audio` | mp3 |
| Extract Audio | `_extracted` | m4a |
| To JPG | `_frame` | jpg |
| To WebP / To GIF | `_animated` | webp/gif |

Unknown modes fall back to `_converted.mp4`. Existing outputs are
overwritten (`-y`).

## Command construction — `build_command(mode, encoder, input, output)`
Encoder flags are prepended before `-i`: CUDA → `-hwaccel cuda`; NVENC →
`-hwaccel cuda -hwaccel_output_format cuda`. Modes:

| Mode | Video | Audio/other |
|---|---|---|
| To MP4 | NVENC: `h264_nvenc -preset p6 -tune hq -b:v 5M`; else `libx264 -preset fast -crf 23 -movflags +faststart` | `aac 128k` |
| To MKV | NVENC `h264_nvenc p6`; else `libx264 fast crf23` | `aac` |
| To WebM | NVENC → h264 in matroska (quirk: still named .webm); else `libvpx-vp9 -crf 30 -b:v 0` | `libopus` |
| To DaVinci | CUDA: `dnxhd dnxhr_sq yuv422p`; else `prores_ks profile 3 vendor apl0 yuv422p10le` | `pcm_s16le` |
| Mute Video | `copy` | `-an` |
| To MP3 | — | `-vn libmp3lame -q:a 2` |
| Extract Audio | — | `-vn -c:a copy` (stream copy into .m4a) |
| To JPG | `-ss 00:00:03 -frames:v 1 -q:v 2` (frame at 3s) | — |
| To WebP | `libwebp -lossless 0 -qscale 75 -preset default -loop 0 -an` | — |
| To GIF | filtergraph `fps=15,scale=480:-1:flags=lanczos,split…palettegen/paletteuse`, `-loop 0` | — |

Image/audio/mute modes ignore the encoder choice (the dialog says so;
the args simply don’t use it — CUDA/NVENC hwaccel flags are still
prepended when those encoders are selected, harmlessly).

## Running — `run(mode, encoder, input, cancel, child_slot, progress)`
1. Missing input → `Err("Select an input file first")`.
2. Duration via `ffprobe -show_entries format=duration` (for percentages).
3. Spawn `ffmpeg -progress pipe:1 -nostats <build_command…>` with stdout
   piped, stderr discarded; store the child in `child_slot` (shared with
   the UI’s canceller).
4. Parse stdout lines: `out_time_us=<µs>` → progress =
   `seconds/duration` clamped, reported as
   `"<cur> / <total> (<pct>%)"` through the callback. Cancellation is
   polled per line.
5. Wait for the child (taken back out of the slot). Cancelled flag →
   `Err("Conversion cancelled")`; non-zero exit → `Err("ffmpeg failed
   with status …")`; success → final progress `(1.0, "Saved <path>")`
   and `Ok(output_path)`.

## Cancellation — `Canceller`
`{ cancel: Arc<AtomicBool>, child: Arc<Mutex<Option<Child>>> }` with
`cancel()` setting the flag and `kill()`ing the child. `Core` keeps it
inside `Task::Convert`; the dialog’s Cancel button (and footer Start
button while busy) routes through `Core::cancel_task()`.

## Known quirks (documented, not hidden)
- To WebM + NVENC writes an h264/Matroska stream into a `.webm` name.
- Progress for very short clips or missing ffprobe duration stays 0
  until completion.
- ffmpeg’s stderr is discarded, so exotic failures surface only as
  “ffmpeg failed with status …” (the exit code is included).
