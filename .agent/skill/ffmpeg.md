# ffmpeg converter

Source: `src/convert.rs`. Spawns the system `ffmpeg`/`ffprobe`; progress comes from `-progress pipe:1 -nostats` and the duration from `ffprobe` (`-show_entries format=duration`).

## Modes (values of `Convert.mode`, also the strings the UI sets)

| Mode | Output suffix/ext | Notes |
| --- | --- | --- |
| To MP4 | `_converted.mp4` | libx264 `-preset fast -crf 23 +faststart`, aac 128k; NVENC: `h264_nvenc -preset p6 -tune hq -b:v 5M` |
| To MKV | `_converted.mkv` | libx264 or h264_nvenc, aac |
| To WebM | `_converted.webm` | libvpx-vp9 `-crf 30 -b:v 0` + libopus; NVENC path writes matroska |
| To DaVinci | `_davinci.mov` | `prores_ks -profile:v 3 -vendor apl0 yuv422p10le` + `pcm_s16le`; with CUDA `dnxhd dnxhr_sq yuv422p` |
| Mute Video | `_muted.mp4` | `-c:v copy -an` |
| To MP3 | `_audio.mp3` | `-vn -c:a libmp3lame -q:a 2` |
| Extract Audio | `_extracted.m4a` | `-vn -c:a copy` (fails if the source audio codec does not fit m4a) |
| To JPG | `_frame.jpg` | frame at 00:03 (`-ss 00:00:03 -frames:v 1 -q:v 2`) |
| To WebP | `_animated.webp` | libwebp lossy q75, loop 0, no audio |
| To GIF | `_animated.gif` | 15 fps, 480px wide, palettegen/paletteuse |

Output is written next to the input file. `-y` overwrites.

## Encoder choices (buttons in the convert dialog)

"By CPU", "By CUDA" (`-hwaccel cuda` for decoding), "By NVENC" (`-hwaccel cuda -hwaccel_output_format cuda` plus an nvenc encoder). Image, audio and mute modes ignore the encoder. The Start button uses "By CPU".

## Progress and cancel

Parse `out_time_us=` lines, divide by the probed duration, clamp 0 to 1, update `Convert.progress` and `Convert.status` (includes speed). On cancel the child is killed through `Canceller` and partial output should be removed or kept as the user decides (the Python version asked; ask before changing behaviour).

## Adding a mode

1. Add the label to the Converter menu in `main.slint` (value must equal the string in `convert.rs`).
2. Add the suffix/extension arm in `output_path`.
3. Add the argument arm in `build_command`.
4. Keep NVENC/CUDA branches optional; always have a CPU path.
