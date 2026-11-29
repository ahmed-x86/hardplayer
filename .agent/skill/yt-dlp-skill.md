---
name: yt-dlp
description: Complete yt-dlp reference for AI agents and for developers building a YouTube/media downloader program. Covers installation, the YouTube JS runtime requirement, audio/video/playlist/subtitle/metadata downloads, format selection, output templates, post-processing, cookies and PO Tokens, the Python embedding API, progress/cancel/error handling, subprocess integration, packaging, security, UI design, and troubleshooting.
version: 2.0.0
license: Apache-2.0
---

# yt-dlp: Complete Skill

yt-dlp is the actively maintained fork of youtube-dl. It downloads and extracts media from YouTube and 1000+ other sites.

**How this file is organized**

- Part 1: CLI reference (install, audio, video, playlists, subtitles, metadata, templates, batch, config).
- Part 2: Format selection, filters, post-processing, SponsorBlock.
- Part 3: YouTube specifics (clients, cookies, PO Tokens, live, errors).
- Part 4: Building your own downloader program (architecture, Python API, subprocess, progress, cancel, errors, updating, packaging, security, UI, legal, testing).
- Part 5: Reference tables, recipes, glossary, troubleshooting.
- Last section: what was verified against official docs and what was written from general knowledge. Read it before relying on a flag in production.

Only download content the user has the right to save.

---

# PART 1: CLI REFERENCE

## 1.1 Installation

```bash
# pip (needs Python 3.10+). The [default] extra adds yt-dlp-ejs (YouTube JS helper), curl-cffi and other optional parts
pip install -U "yt-dlp[default]"

# or pipx / Homebrew / Arch
pipx install "yt-dlp[default]"
brew install yt-dlp
sudo pacman -S yt-dlp

# Update: pip/pipx/brew/pacman installs update through their package manager
pip install -U "yt-dlp[default]"
yt-dlp -U            # only for the standalone binary from GitHub releases

# Pick an update channel (stable, nightly, master) or a specific tag
yt-dlp --update-to nightly
yt-dlp --update-to stable@2026.08.19

# Verify (versions are dates, e.g. 2026.08.19)
yt-dlp --version
```

A standalone binary is on the GitHub releases page. Download `SHA2-256SUMS` from the same release and check it with `sha256sum -c --ignore-missing SHA2-256SUMS` before making the file executable.

### JavaScript runtime (required for YouTube)

Since yt-dlp 2025.11.12, YouTube extraction needs an external JavaScript runtime plus the `yt-dlp-ejs` component. Without them yt-dlp warns "No supported JavaScript runtime could be found" and some formats go missing. YouTube support without a runtime is deprecated.

| Runtime | Minimum version | How to enable | Notes |
|---|---|---|---|
| Deno | 2.3.0 | enabled by default | Recommended, runs with restricted permissions |
| Node.js | 22.0.0 | `--js-runtimes node` | Some permissions restricted |
| QuickJS | 2023-12-9 (QuickJS-NG: any) | `--js-runtimes quickjs` | executable must be named `qjs` unless a full path is given |
| Bun | 1.2.11 (max 1.3.14) | `--js-runtimes bun` | Deprecated, no sandbox |

- Priority when several are enabled: deno, node, quickjs, bun. To use a lower-priority runtime while deno is installed, pass `--no-js-runtimes` first: `--no-js-runtimes --js-runtimes node`.
- Custom path: `--js-runtimes "deno:/path/to/deno"` (path to the binary or its folder).
- `--js-runtimes` can be repeated to enable several runtimes.
- `yt-dlp-ejs` is already bundled in the official executables and in `yt-dlp[default]`. For other install methods run `pip install -U yt-dlp-ejs`.
- If you cannot install the package, let yt-dlp fetch the scripts at runtime: `--remote-components ejs:github` (any runtime) or `--remote-components ejs:npm` (Deno and Bun only). No remote components are allowed by default. Put the flag in the config file to make it permanent. `ejs:github` can fail if the network blocks GitHub release assets (for example with `--force-ipv6`).
- `--no-remote-components` disallows all remote components.
- Alternative JS challenge solver plugins exist (for example an experimental Apple WebKit provider). Only the base provider API is public; internals can break.

### ffmpeg (required for merging formats and audio conversion)

```bash
apt install -y ffmpeg    # Ubuntu/Debian
brew install ffmpeg      # macOS
sudo pacman -S ffmpeg    # Arch
```

`ffprobe` ships with ffmpeg and is also needed (thumbnail/metadata/duration work). If ffmpeg is not on PATH: `--ffmpeg-location /path/to/ffmpeg-or-folder`.

## 1.2 Audio extraction

```bash
# Download best audio, convert to MP3
yt-dlp -x --audio-format mp3 "https://youtube.com/watch?v=VIDEO_ID"

# Best audio as FLAC (lossless container; the source is still lossy)
yt-dlp -x --audio-format flac "URL"

# Best audio as WAV
yt-dlp -x --audio-format wav "URL"

# MP3 with specific quality (0=best, 9=worst) or a bitrate like 192K
yt-dlp -x --audio-format mp3 --audio-quality 0 "URL"
yt-dlp -x --audio-format mp3 --audio-quality 192K "URL"

# Keep original format (no conversion)
yt-dlp -x "URL"

# Download audio + embed thumbnail as album art
yt-dlp -x --audio-format mp3 --embed-thumbnail "URL"

# Download audio + embed metadata (title, artist, etc.)
yt-dlp -x --audio-format mp3 --embed-metadata --embed-thumbnail "URL"

# Custom output filename
yt-dlp -x --audio-format mp3 -o "%(title)s.%(ext)s" "URL"
yt-dlp -x --audio-format mp3 -o "%(uploader)s - %(title)s.%(ext)s" "URL"
```

Supported `--audio-format` values: `best` (default), `aac`, `alac`, `flac`, `m4a`, `mp3`, `opus`, `vorbis`, `wav`.

Quality notes: YouTube's best audio is typically Opus (~130 to 160 kbps, itag 251) or AAC/M4A (~128 kbps, itag 140). Converting to MP3 re-encodes, so `-x` with no `--audio-format` (keep original) gives the highest fidelity. Converting a lossy source to FLAC/WAV does not improve quality, it only enlarges the file.

For clean MP3 album art, convert the (usually WebP) thumbnail to JPG first:

```bash
yt-dlp -x --audio-format mp3 --embed-metadata --embed-thumbnail --convert-thumbnails jpg "URL"
```

## 1.3 Video download

```bash
# Best quality (video + audio merged)
yt-dlp "URL"

# List available formats
yt-dlp -F "URL"
# Output: ID  EXT  RESOLUTION  FPS  FILESIZE  CODEC  BITRATE

# Download specific format by ID
yt-dlp -f 137+140 "URL"    # 1080p video + best audio

# Best video up to 1080p
yt-dlp -f "bestvideo[height<=1080]+bestaudio/best[height<=1080]" "URL"

# Best video up to 720p, prefer MP4
yt-dlp -f "bestvideo[height<=720][ext=mp4]+bestaudio[ext=m4a]/best[height<=720]" "URL"

# Only 4K if available
yt-dlp -f "bestvideo[height>=2160]+bestaudio" "URL"

# Smallest file
yt-dlp -f "worstvideo+worstaudio/worst" "URL"

# MP4 output (re-mux if needed)
yt-dlp --merge-output-format mp4 "URL"

# Format sorting (alternative to -f): cap at 1080p, prefer mp4/m4a
yt-dlp -S "res:1080,ext:mp4:m4a" "URL"

# Single video from a URL that also contains a playlist id
yt-dlp --no-playlist "URL"
```

### Partial downloads, chapters, live

```bash
# Download only a time range (requires ffmpeg)
yt-dlp --download-sections "*10:15-12:30" "URL"

# Download a chapter by name (regex)
yt-dlp --download-sections "Introduction" "URL"

# Cut exactly at the requested times instead of the nearest keyframe (re-encodes the edges)
yt-dlp --download-sections "*10:15-12:30" --force-keyframes-at-cuts "URL"

# Split the video into one file per chapter
yt-dlp --split-chapters "URL"

# Embed chapter markers
yt-dlp --embed-chapters "URL"

# Record a live stream from its start
yt-dlp --live-from-start "URL"

# Wait for a scheduled premiere/live to start, polling every 60 seconds
yt-dlp --wait-for-video 60 "URL"
```

## 1.4 Playlists and channels

```bash
# Download entire playlist
PLAYLIST_URL="$1"   # the playlist address copied from the browser
yt-dlp "$PLAYLIST_URL"

# Playlist: audio only
yt-dlp -x --audio-format mp3 "PLAYLIST_URL"

# Download specific items from playlist
yt-dlp --playlist-items 5:10 "PLAYLIST_URL"                   # Items 5-10
yt-dlp --playlist-items 1,3,5,7-10 "PLAYLIST_URL"             # Specific items
yt-dlp --playlist-items ::-1 "PLAYLIST_URL"                   # Reverse order

# Download entire channel
yt-dlp "https://youtube.com/@ChannelName/videos"

# Channel tabs
yt-dlp "https://youtube.com/@ChannelName/shorts"
yt-dlp "https://youtube.com/@ChannelName/streams"
yt-dlp "https://youtube.com/@ChannelName/playlists"

# Download channel with organized folders
yt-dlp -o "%(uploader)s/%(playlist)s/%(title)s.%(ext)s" "CHANNEL_URL"

# Only videos from last 30 days
yt-dlp --dateafter today-30days "CHANNEL_URL"

# Skip already downloaded (archive file)
yt-dlp --download-archive archive.txt "PLAYLIST_URL"
# Subsequent runs skip already downloaded videos

# Stop after N downloads / stop at the first already-downloaded item
yt-dlp --max-downloads 20 "PLAYLIST_URL"
yt-dlp --break-on-existing --download-archive archive.txt "CHANNEL_URL"

# Skip the rest of a playlist after N failures
yt-dlp --skip-playlist-after-errors 5 "PLAYLIST_URL"

# List a playlist quickly without resolving each video (fast, partial metadata)
yt-dlp --flat-playlist --print "%(id)s %(title)s" "PLAYLIST_URL"
```

## 1.5 Subtitles

```bash
# Download video + subtitles
yt-dlp --write-subs --sub-langs en "URL"

# Download auto-generated subtitles
yt-dlp --write-auto-subs --sub-langs en "URL"

# All available subtitles
yt-dlp --write-subs --sub-langs all "URL"

# Subtitles only (no video)
yt-dlp --skip-download --write-subs --sub-langs en "URL"

# Convert subtitles to SRT
yt-dlp --write-subs --sub-langs en --convert-subs srt "URL"

# Embed subtitles into video file
yt-dlp --embed-subs --sub-langs en "URL"

# List available subtitle languages
yt-dlp --list-subs "URL"
```

Notes:

- `--sub-langs` accepts comma-separated codes and regex, e.g. `"en.*,ar"` or `"all,-live_chat"`. Exclude live chat: `-live_chat`.
- For manual plus auto tracks of the same language pass both `--write-subs --write-auto-subs`.
- Subtitle files are named `<title>.<lang>.<ext>`; control with `-o "subtitle:%(id)s.%(ext)s"`.
- `--sub-format "srt/best"` requests a preferred format. Common YouTube formats: `vtt`, `srv1`, `srv2`, `srv3`, `ttml`, `json3`.
- YouTube auto-captions in VTT contain rolling duplicated lines (each cue repeats the previous line). Converting to SRT keeps them. A program that wants clean text must de-duplicate consecutive repeated lines itself.
- Embedding subs works best in `mkv` and `mp4` (mov_text) and `webm` (vtt).

## 1.6 Metadata and information

```bash
# Print video info (no download)
yt-dlp --dump-json "URL" | python3 -m json.tool

# Single JSON for a whole playlist (one object, entries inside)
yt-dlp -J "PLAYLIST_URL"

# Extract specific fields
yt-dlp --print "%(title)s | %(duration)s | %(view_count)s" "URL"

# Get thumbnail URL
yt-dlp --print thumbnail "URL"

# Download thumbnail only
yt-dlp --skip-download --write-thumbnail "URL"

# Download description
yt-dlp --skip-download --write-description "URL"

# Download comments
yt-dlp --skip-download --write-comments "URL"

# Save all metadata to a .info.json file
yt-dlp --skip-download --write-info-json "URL"

# Get video info as JSON for a playlist
yt-dlp --dump-json --flat-playlist "PLAYLIST_URL"

# Show every available field and its value
yt-dlp -O "%()j" "URL"
```

## 1.7 Output templates

```bash
# Fields: title, uploader, upload_date, duration, view_count, ext, id, playlist_index, etc.
yt-dlp -o "%(uploader)s/%(upload_date)s - %(title)s.%(ext)s" "URL"
yt-dlp -x --audio-format mp3 -o "podcasts/%(playlist)s/%(playlist_index)03d - %(title)s.%(ext)s" "PLAYLIST_URL"
yt-dlp -o "%(title).100B.%(ext)s" "URL"    # Limit title to 100 bytes

# Filesystem-safe names (ASCII only, no spaces)
yt-dlp --restrict-filenames -o "%(title)s.%(ext)s" "URL"
```

The default template is `%(title)s [%(id)s].%(ext)s`.

### Template syntax cheat sheet

| Syntax | Meaning |
|---|---|
| `%(title)s` | field as string |
| `%(playlist_index)03d` | zero-padded integer (printf style) |
| `%(title).50s` | truncate to 50 characters |
| `%(title).50B` | truncate to 50 bytes (safe for filesystem limits) |
| `%(field\|default)s` | default when the field is missing |
| `%(field&text\|default)s` | `text` if the field exists, else default |
| `%(upload_date>%Y-%m-%d)s` | format a date or timestamp with strftime |
| `%(epoch>%Y%m%d)s` | download time |
| `%(duration>%H:%M:%S)s` | format a duration |
| `%(formats.0.format_id)s` | list index / nested key access |
| `%(a,b,c)s` | first non-empty of a, b, c |
| `%(field)j` | JSON |
| `%(field)l` | comma-separated list |
| `%(field)q` | shell-quoted |
| `%(field)S` | sanitized for filenames |
| `%(field)B` / `%(field)D` | bytes / decimal-suffix number |
| `%(field)U` | unicode normalization |
| `%%` | a literal percent sign |

### Per-file-type templates and paths

```bash
# Different template per output kind
yt-dlp -o "%(title)s.%(ext)s" -o "thumbnail:thumbs/%(id)s.%(ext)s" -o "subtitle:subs/%(id)s.%(ext)s" "URL"
# Kinds: default, subtitle, thumbnail, description, annotation, infojson, link, pl_thumbnail, pl_description, pl_infojson, chapter, pl_video

# Folders: home = final location, temp = where partial files live
yt-dlp -P "home:~/Videos" -P "temp:/tmp/ytdl" "URL"
```

With `-P temp:`, partial files and intermediate formats stay in the temp folder and are moved to home only when finished, so a half-finished file never appears in the user's library.

## 1.8 Batch operations

```bash
# Download from URL list, with archive tracking and rate limiting
yt-dlp -a urls.txt -x --audio-format mp3
yt-dlp -a urls.txt --download-archive done.txt -x --audio-format mp3
yt-dlp --limit-rate 5M --sleep-interval 5 --max-sleep-interval 15 -a urls.txt
yt-dlp -N 4 "PLAYLIST_URL"    # 4 concurrent FRAGMENTS of one video (DASH/HLS); videos still download one by one

# Keep going when some items fail
yt-dlp -i -a urls.txt         # --ignore-errors

# Run a command after each download
yt-dlp --exec "echo Done: %(filepath)q" "PLAYLIST_URL"
```

`urls.txt`: one URL per line, lines starting with `#` or `;` are comments.

## 1.9 Other platforms

yt-dlp supports 1000+ sites beyond YouTube. Use `yt-dlp --list-extractors` to see all:

```bash
yt-dlp "$X_POST_URL"                                       # X (Twitter); many posts need --cookies-from-browser
yt-dlp "https://www.tiktok.com/@nasa/video/7234567890123456789"  # TikTok
yt-dlp "https://www.twitch.tv/videos/2012345678"            # Twitch VODs
yt-dlp "https://soundcloud.com/odesza/line-of-sight"         # SoundCloud
yt-dlp "https://vimeo.com/76979871"                          # Vimeo
```

Sites that require a login (Instagram, age-gated or members-only videos) work only with the user's own session: `--cookies-from-browser firefox`. Support for individual sites breaks often. Check `yt-dlp --list-extractors` and the project's supported-sites list, and update first when a site fails.

## 1.10 Pipeline integration

```bash
# Download -> extract audio -> transcribe with Whisper
yt-dlp -x --audio-format wav -o "temp.%(ext)s" "URL"
whisper temp.wav --model small --output_format srt

# Download podcast -> normalize -> generate waveform
yt-dlp -x --audio-format wav -o "episode.%(ext)s" "URL"
sox episode.wav normalized.wav norm -1 highpass 80
audiowaveform -i normalized.wav -o waveform.json --pixels-per-second 20
```

## 1.11 Configuration file

Save defaults in `~/.config/yt-dlp/config` (Linux/macOS) or `%APPDATA%\yt-dlp\config` (Windows):

```
-f bestvideo[height<=1080][ext=mp4]+bestaudio[ext=m4a]/best[height<=1080]
-o %(uploader)s/%(title)s.%(ext)s
--embed-metadata
--embed-thumbnail
--download-archive ~/.local/share/yt-dlp/archive.txt
--limit-rate 10M
--sleep-interval 3
--write-auto-subs
--sub-langs en
--convert-subs srt
```

- Use `--ignore-config` to test a command without the config file. A program that calls yt-dlp should ALWAYS pass `--ignore-config` so the end user's personal config cannot change its behavior.
- `--config-locations PATH` points to a specific config file. `--alias` defines your own shortcut options.
- Config files accept comments (`#`) and one option per line.

## 1.12 Retries, rate limiting, network

```bash
yt-dlp -R 20 --fragment-retries 20 --retry-sleep exp=1:30 "URL"   # retries (default 10, or "infinite")
yt-dlp --socket-timeout 30 "URL"
yt-dlp --limit-rate 2M "URL"                    # cap bandwidth
yt-dlp --throttled-rate 100K "URL"              # re-extract when speed falls below this
yt-dlp --sleep-requests 1 --sleep-interval 5 --max-sleep-interval 15 "URL"
yt-dlp --proxy socks5://127.0.0.1:1080 "URL"
yt-dlp --source-address 0.0.0.0 "URL"           # force IPv4 (also: -4 / -6)
yt-dlp --no-part "URL"                          # write directly to the final file name
yt-dlp -c "URL"                                 # resume partial files (default behavior)
```

`--retry-sleep` takes `[TYPE:]EXPR` where TYPE is `http` (default), `fragment`, `file_access` or `extractor`, and EXPR is a number, `linear=START[:END[:STEP]]` or `exp=START[:END[:BASE]]`.

## 1.13 Authentication, cookies and impersonation

```bash
# Use cookies from a browser profile (firefox, chrome, chromium, edge, brave, opera, vivaldi, safari, whale)
yt-dlp --cookies-from-browser firefox "URL"
yt-dlp --cookies-from-browser "chrome:Profile 1" "URL"

# Use an exported Netscape-format cookies.txt
yt-dlp --cookies cookies.txt "URL"
# Also write refreshed cookies back to the file
yt-dlp --cookies cookies.txt --cookies-from-browser firefox "URL"

# Browser impersonation for sites that block plain clients (needs curl-cffi, included in yt-dlp[default])
yt-dlp --list-impersonate-targets
yt-dlp --impersonate chrome "URL"
```

Cookies are credentials. Never paste, log or commit them. Do not ask the user to share cookie files in chat. Forcing `--impersonate` for all requests can hurt download speed and stability.

---

# PART 2: FORMAT SELECTION, FILTERS, POST-PROCESSING

## 2.1 Format selector syntax

| Piece | Meaning |
|---|---|
| `a/b/c` | try a, else b, else c (fallback chain) |
| `a,b` | download both a and b (separate files) |
| `v+a` | merge video format v with audio format a (needs ffmpeg) |
| `(...)` | grouping |
| `[filter]` | filter after a selector |

Selectors:

| Selector | Meaning |
|---|---|
| `b` / `best` | best single file with both video and audio |
| `bv` / `bestvideo` | best video-only format |
| `ba` / `bestaudio` | best audio-only format |
| `bv*` | best format containing video (may include audio) |
| `ba*` | best format containing audio (may include video) |
| `w`, `wv`, `wa`, `wv*`, `wa*` | worst equivalents |
| `all` | every format (one file each) |
| `mergeall` | merge all formats into one file (needs `--audio-multistreams` / `--video-multistreams`) |
| `137`, `251` | specific `format_id` |

Common filters (`[field OP value]`; add `?` after the operator to also accept formats where the field is unknown, e.g. `[height<=?720]`):

| Operator | Meaning | Example |
|---|---|---|
| `=` `!=` | equals / not equals | `[ext=mp4]` |
| `<` `<=` `>` `>=` | numeric compare | `[height<=1080]`, `[filesize<500M]` |
| `^=` | starts with | `[vcodec^=avc1]` |
| `$=` | ends with | `[format_id$=-drc]` |
| `*=` | contains | `[format_note*=Original]` |
| `~=` | regex match | `[vcodec~='^(avc1\|vp09)']` |
| `!` before the operator | negate | `[protocol!*=m3u8]` |

Numeric fields: `filesize`, `filesize_approx`, `width`, `height`, `tbr`, `abr`, `vbr`, `asr`, `fps`, `audio_channels`. String fields: `ext`, `acodec`, `vcodec`, `container`, `protocol`, `language`, `dynamic_range`, `format_id`, `format`, `format_note`, `resolution`.

Examples:

```bash
# H.264 video + AAC audio in mp4, with sane fallbacks (best compatibility on Windows/macOS/phones)
yt-dlp -f "bv*[vcodec^=avc1]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b" --merge-output-format mp4 "URL"

# 720p or lower, whatever codec
yt-dlp -f "bv*[height<=720]+ba/b[height<=720]" "URL"

# Prefer formats under 200MB
yt-dlp -f "bv*[filesize<200M]+ba/b[filesize<200M]" "URL"

# Audio in a specific language when multiple audio tracks exist
yt-dlp -f "ba[language=ar]/ba" "URL"

# Avoid HLS (m3u8) formats
yt-dlp -f "bv*[protocol!*=m3u8]+ba[protocol!*=m3u8]/b" "URL"
```

## 2.2 Format sorting (`-S`)

`-S` reorders formats instead of filtering them. Fields (prefix `+` for ascending, optional `:value` to prefer or cap):

`res`, `fps`, `hdr`, `vcodec` (e.g. `vcodec:h264`), `acodec` (e.g. `acodec:m4a`), `ext`, `size`, `br`, `proto`, `codec`, `channels`, `+size`, `+br`, `filesize`, `quality`, `lang`, `source`.

```bash
yt-dlp -S "res:1080,fps,vcodec:h264,acodec:m4a" "URL"   # 1080p cap, prefer H.264/AAC
yt-dlp -S "+size,+br" "URL"                              # smallest file
yt-dlp -S "res:720" "URL"                                # best up to 720p
yt-dlp -S "ext" "URL"                                    # prefer mp4+m4a combination for easy merge
```

`-S` is usually simpler and more robust than long `-f` expressions when the goal is "best up to X".

## 2.3 YouTube codec facts (for choosing formats)

- H.264 (avc1) is the most compatible. YouTube generally offers it up to 1080p. Higher resolutions (1440p, 2160p) are VP9/AV1.
- VP9 and AV1 come in `webm`/`mp4` containers, give smaller files at the same quality, but may not play in older players, QuickTime or some TVs.
- Audio: Opus (`webm`, itag 251, best quality) and AAC (`m4a`, itag 140). Prefer `m4a` for MP4 output.
- Typical itags: 18 (360p mp4 muxed), 137 (1080p avc1 video-only), 140 (m4a audio), 251 (opus audio), 248 (1080p vp9), 399 (1080p av1). Treat itag numbers as hints, never hardcode them in a program: YouTube changes what it offers per video and per client. Select by properties (`height`, `vcodec`, `ext`) instead.
- Some videos or clients expose only SABR formats or DRM-flagged formats; see Part 3.

## 2.4 Download filters

```bash
yt-dlp --match-filters "duration>60 & !is_live" "URL"            # any output-template field can be used
yt-dlp --match-filters "view_count>1000000" "CHANNEL_URL"
yt-dlp --match-filters "title~='(?i)tutorial'" "PLAYLIST_URL"
yt-dlp --break-match-filters "upload_date<20240101" "CHANNEL_URL"  # stop the whole queue at first reject
yt-dlp --min-filesize 10M --max-filesize 2G "URL"
yt-dlp --date 20260101 "URL"; yt-dlp --datebefore 20260101 "URL"; yt-dlp --dateafter now-6months "URL"
yt-dlp --age-limit 17 "URL"
yt-dlp --no-playlist "URL"; yt-dlp --yes-playlist "URL"
yt-dlp --playlist-reverse "URL"; yt-dlp --playlist-random "URL"; yt-dlp --lazy-playlist "URL"
```

## 2.5 Post-processing

```bash
# Remux (container change, no re-encode) vs recode (re-encode)
yt-dlp --remux-video mp4 "URL"                 # fast, only works if codecs fit the container
yt-dlp --recode-video mp4 "URL"                # slow, re-encodes
yt-dlp --merge-output-format mkv "URL"         # most tolerant container for any codec mix

# Metadata
yt-dlp --embed-metadata --embed-chapters --embed-thumbnail --embed-info-json "URL"
yt-dlp --parse-metadata "title:%(artist)s - %(track)s" "URL"      # fill fields from the title
yt-dlp --parse-metadata "%(uploader)s:%(meta_artist)s" "URL"      # copy one field into another
yt-dlp --replace-in-metadata title " \[.*?\]" "" "URL"            # regex cleanup of a field

# Thumbnails
yt-dlp --write-thumbnail --convert-thumbnails jpg "URL"           # jpg, png or webp
yt-dlp --write-all-thumbnails "URL"

# Pass raw arguments to ffmpeg for a given post-processor
yt-dlp -x --audio-format mp3 --postprocessor-args "ExtractAudio:-ar 44100 -ac 2" "URL"
yt-dlp --postprocessor-args "ffmpeg:-threads 4" "URL"

# Keep the original file after extracting audio / converting
yt-dlp -x -k "URL"

# Concatenate all playlist videos into one file
yt-dlp --concat-playlist always "PLAYLIST_URL"

# Fix issues: warn / detect_or_warn / never / force / ignore
yt-dlp --fixup detect_or_warn "URL"

# Run a command at a stage: after_move (final), video, playlist, before_dl, post_process
yt-dlp --exec "after_move:echo FINAL=%(filepath)q" "URL"
```

Embedding thumbnails is supported for mp3, mkv/mka, mp4/m4a/m4v/mov, ogg/opus/flac. WebP thumbnails often must be converted first (`--convert-thumbnails jpg`).

## 2.6 SponsorBlock

```bash
# Mark sponsor segments as chapters (non-destructive)
yt-dlp --sponsorblock-mark sponsor,selfpromo "URL"

# Cut categories out of the file (re-muxes, needs ffmpeg)
yt-dlp --sponsorblock-remove sponsor,intro,outro,selfpromo "URL"
yt-dlp --sponsorblock-remove all "URL"

# Custom chapter title template, custom API
yt-dlp --sponsorblock-mark all --sponsorblock-chapter-title "[SB] %(category_names)l" "URL"
yt-dlp --sponsorblock-api https://sponsor.ajay.app "URL"
yt-dlp --no-sponsorblock "URL"
```

Categories: `sponsor`, `intro`, `outro`, `selfpromo`, `preview`, `filler`, `interaction`, `music_offtopic`, `poi_highlight`, `chapter`, `all`. Removing segments changes the duration, which can affect subtitles timing.

---

# PART 3: YOUTUBE SPECIFICS

## 3.1 URL types a program should accept

| Kind | Example | Notes |
|---|---|---|
| Watch | `https://www.youtube.com/watch?v=VIDEO_ID` | video id is 11 characters |
| Short link | `https://youtu.be/VIDEO_ID?t=30` | `t=` is ignored for download unless you use `--download-sections` |
| Shorts | `https://www.youtube.com/shorts/VIDEO_ID` | treated as a normal video |
| Live | `https://www.youtube.com/live/VIDEO_ID` | see 3.5 |
| Embed | `https://www.youtube.com/embed/VIDEO_ID` | |
| Playlist | `https://www.youtube.com/playlist?list=PL...` | |
| Watch inside playlist | `...watch?v=ID&list=PL...` | use `--no-playlist` / `--yes-playlist` (in the API: `noplaylist`) and ask the user which they want |
| Channel | `https://www.youtube.com/@handle/videos` | tabs: `/videos`, `/shorts`, `/streams`, `/playlists` |
| YouTube Music | `https://music.youtube.com/watch?v=VIDEO_ID` | exposes `artist`, `album`, `track` fields |
| Search | `ytsearch5:query text` | pseudo-URL: first 5 results. Also `ytsearchdate5:` for newest |

A program should: trim whitespace, accept URLs without a scheme (`youtu.be/...`), strip tracking parameters (`si=`, `feature=`), keep `list=` only when the user wants the playlist, and reject anything that is not http(s).

## 3.2 Player clients

YouTube serves different formats depending on which internal client yt-dlp pretends to be. Select with:

```bash
yt-dlp --extractor-args "youtube:player_client=mweb,tv,web_safari" "URL"
yt-dlp --extractor-args "youtube:player_client=default,mweb" "URL"   # add one on top of the defaults
```

Known client names: `web`, `web_safari`, `mweb`, `tv`, `tv_simply`, `web_embedded`, `web_music`, `web_creator`, `android`, `android_vr`, `ios`. The default client list changes between yt-dlp versions, so do not hardcode assumptions: when a download fails with a client-dependent error (missing formats, bot check, sign-in wall), retry with another client before reporting failure.

Practical fallback strategy for a program:

1. Try yt-dlp defaults.
2. On "format not available", "Sign in to confirm", 403 or "bot" errors: retry with `player_client=mweb`, then `tv`, then `web_safari`, then `android_vr`.
3. If still failing: update yt-dlp (nightly), then retry once.
4. Only then show the error to the user with a "retry with cookies" option.

## 3.3 PO Tokens

A PO Token ("proof of origin") is generated by an attestation provider on web, Android and iOS platforms to show that requests come from a genuine client. yt-dlp can use PO Tokens for video downloads (GVS = Google Video Server requests), for player requests, and for subtitles, depending on the client.

| Client | PO Token needed for | Notes |
|---|---|---|
| `web` | subs, GVS | only SABR formats available in some cases |
| `web_safari` | GVS | provides HLS (m3u8) formats that do not need a GVS token at this time |
| `mweb` | GVS | |
| `tv` | not required | all formats may be DRM'd without cookies (logged-in or active guest); only SABR formats in some cases |
| `tv_simply` | GVS | account cookies not supported |
| `web_embedded` | not required | only embeddable videos |
| `web_music` | GVS | |
| `web_creator` | GVS | requires account cookies |
| `android` | GVS or player | account cookies not supported |
| `android_vr` | not required | "made for kids" videos are not available |
| `ios` | GVS or player | account cookies not supported |

General facts:

- GVS PO Tokens are not required for YouTube Premium subscribers.
- HLS live streams do not need a PO Token (the `ios` client excepted).
- A token from one platform (web/Android/iOS) cannot be used on another.
- Tokens are "content bound": bound either to the session (visitor ID or account session ID) or to the video ID. Web player tokens are bound to the video ID, so each video needs a new token.

Recommended setup: install a PO Token provider plugin so tokens are fetched automatically (the wiki's TL;DR is to use a plugin with the `mweb` client for GVS requests).

| Plugin | Mechanism |
|---|---|
| `bgutil-ytdlp-pot-provider` | BgUtils based; maintained by a yt-dlp maintainer; HTTP server or script mode |
| `yt-dlp-getpot-wpc` | launches a real Chrome/Chromium via nodriver to mint tokens; useful as fallback; do not close the browser it opens |
| `yt-dlp-get-pot-rustypipe` | uses `rustypipe-botguard` to generate tokens for web-based clients |

```bash
pip install -U bgutil-ytdlp-pot-provider            # plugin (needs a running provider: server or script)
yt-dlp -v "URL"                                      # verify: look for "pot:bgutil" provider lines in the verbose output

# bgutil: point at a provider server or a script install
yt-dlp --extractor-args "youtubepot-bgutilhttp:base_url=http://127.0.0.1:8080" "URL"
yt-dlp --extractor-args "youtubepot-bgutilscript:server_home=/path/to/bgutil-ytdlp-pot-provider/server" "URL"

# getpot-wpc options
yt-dlp --extractor-args "youtube-wpc:browser_path=/usr/bin/chromium" "URL"
yt-dlp --extractor-args "youtube-wpc:cache_ttl=3600" "URL"
```

Manual token (advanced, per the official guide): pass `po_token` as an extractor argument; separate multiple tokens with commas:

```bash
yt-dlp --cookies cookies.txt --extractor-args "youtube:po_token=web.gvs+GVS_TOKEN" "URL"
yt-dlp --extractor-args "youtube:po_token=web.gvs+GVS_TOKEN,web.player+PLAYER_TOKEN" "URL"
```

Treat tokens and cookies as secrets. Do not write them into logs or crash reports. Tokens expire; do not persist them across days.

If the verbose output lists the provider but never shows a "Generating a ... PO Token" line, the token flow was never triggered (wrong client or the video does not need one).

## 3.4 Cookies, age-restricted and members-only videos

- Age-restricted, private-but-shared, members-only and "sign in to confirm" videos need the user's own session: `--cookies-from-browser BROWSER[+KEYRING][:PROFILE][::CONTAINER]` or `--cookies FILE`.
- Close or keep the browser in mind: reading a browser's cookie database while it is open can fail or give stale cookies; exporting to `cookies.txt` once is more predictable.
- Some Chromium versions on Windows use encryption that third-party tools cannot always read, so `--cookies-from-browser chrome` may fail there; Firefox profiles and exported `cookies.txt` are the reliable fallback. (General knowledge, not re-verified.)
- Heavy automated use with a personal account can get that account flagged. The program should warn users and never log in on their behalf.
- Provide cookies via a file path the user selects. Never upload cookies to your own server.

## 3.5 Live streams, premieres, upcoming videos

```bash
yt-dlp "URL"                                   # a live stream: records from now
yt-dlp --live-from-start "URL"                 # from the beginning (DVR window)
yt-dlp --wait-for-video 30 "URL"               # poll every 30 s until a scheduled stream starts
yt-dlp --wait-for-video 30-300 "URL"           # random wait between 30 and 300 s
yt-dlp --no-live-from-start "URL"
yt-dlp --match-filters "!is_live" "CHANNEL_URL"   # skip live items when archiving a channel
yt-dlp --hls-use-mpegts "URL"                  # writes a playable .ts while recording (survives crashes)
```

Info fields: `is_live`, `was_live`, `live_status` (`not_live`, `is_live`, `is_upcoming`, `was_live`, `post_live`), `release_timestamp`. "Premieres in X" and "Live event will begin in X" errors mean the video is `is_upcoming`: offer to wait.

## 3.6 Common YouTube error messages and what to do

| Message (substring) | Meaning | Program action |
|---|---|---|
| `Sign in to confirm you're not a bot` | bot/IP/token check | update yt-dlp, try other client, PO Token provider, cookies |
| `Sign in to confirm your age` | age-restricted | ask for cookies from a logged-in browser |
| `Private video` | private | tell the user; cookies only help if their account has access |
| `Video unavailable` / `This video is no longer available` | removed/terminated | no retry |
| `The uploader has not made this video available in your country` | geo block | offer proxy |
| `Premieres in` / `This live event will begin in` | upcoming | offer `--wait-for-video` |
| `Join this channel to get access` | members only | cookies of a member account |
| `HTTP Error 403: Forbidden` | blocked or expired URL | retry with other client; re-extract |
| `HTTP Error 429` | rate limited | back off, add sleeps, lower concurrency |
| `Requested format is not available` | selector too strict or SABR/DRM | list formats with `-F`, loosen filters, try other clients |
| `ffmpeg not found` / `ffprobe not found` | missing tool | install or set `--ffmpeg-location` |
| `No supported JavaScript runtime` | missing deno/node | install runtime or `--remote-components ejs:github` |
| `unable to download video data` / `fragment ... not found` | transient network or throttle | `-R`, `--fragment-retries`, lower `-N` |

Match errors on substrings, never on exact text; messages change between versions.

---

# PART 4: BUILDING YOUR OWN YOUTUBE DOWNLOADER PROGRAM

## 4.1 Architecture decision

| Approach | Pros | Cons |
|---|---|---|
| **Embed in Python** (`import yt_dlp`) | typed progress hooks, structured info dicts, exceptions, no process spawning, easy custom post-processors | Python only; must ship Python + deps; yt-dlp internals can change between releases; not thread-safe per instance |
| **Subprocess + CLI** (any language) | language agnostic, isolates crashes, trivial to update the binary independently, hard cancel by killing the process | parse stdout/stderr yourself; process-spawn overhead; must manage the binary and ffmpeg |
| **Local HTTP backend** (FastAPI/Flask + web UI) | easy cross-platform UI, remote access on LAN | security surface; must not be exposed publicly; see 4.14 |

Recommendation:

- Desktop/mobile app in Python (PyQt, Tkinter, Kivy, Flet): embed.
- Electron, Tauri, .NET, Flutter, Go, Rust, Java: ship the standalone `yt-dlp` binary + `ffmpeg` + `deno` as a "sidecar" and spawn it.
- Keep yt-dlp independently updatable (4.11). YouTube changes constantly; an app with a frozen yt-dlp stops working within weeks.

Always treat yt-dlp as an unstable dependency: pin a minimum version, test with nightly, wrap every call in an adapter layer so the rest of your app never touches raw yt-dlp dicts.

## 4.2 Python embedding basics

```python
import yt_dlp

URLS = ["https://www.youtube.com/watch?v=BaW_jenozKc"]   # yt-dlp's own documented test video

# Simplest download
with yt_dlp.YoutubeDL() as ydl:
    ydl.download(URLS)

# Extract info without downloading, make it JSON-safe
import json
with yt_dlp.YoutubeDL({"quiet": True, "skip_download": True}) as ydl:
    info = ydl.extract_info(URLS[0], download=False)
    print(json.dumps(ydl.sanitize_info(info)))     # extract_info's return value is NOT guaranteed to be JSON serializable

# Download from a saved info.json
with yt_dlp.YoutubeDL() as ydl:
    error_code = ydl.download_with_info_file("path/to/video.info.json")
```

Key methods of `YoutubeDL`:

| Method | Purpose |
|---|---|
| `extract_info(url, download=True, ie_key=None, extra_info=None, process=True, force_generic_extractor=False)` | fetch metadata (and download unless `download=False`) |
| `download(url_list)` | download URLs, returns 0 on success, non-zero on failures |
| `download_with_info_file(path)` | download using a saved `.info.json` |
| `sanitize_info(info)` | make an info dict JSON serializable |
| `prepare_filename(info, dir_type="", *, outtmpl=None)` | compute the output path for an info dict |
| `add_post_processor(pp, when="post_process")` | add a custom `PostProcessor` |
| `add_progress_hook(fn)` / `add_post_hooks(fn)` | register hooks after construction |
| `process_ie_result(...)`, `process_video_result(...)` | lower level, avoid unless needed |

Run `help(yt_dlp.YoutubeDL)` in your installed version for the authoritative option list.

CLI flags to Python options: the official repo ships `devscripts/cli_to_api.py` which prints the Python options dict equivalent to a given command line. `yt_dlp.parse_options(args)` also returns parsed options if you prefer to keep CLI-style configuration.

## 4.3 Option dictionary reference (CLI to API)

| CLI | Python `ydl_opts` key | Example value |
|---|---|---|
| `-f` | `format` | `"bv*+ba/b"` |
| `-S` | `format_sort` | `["res:1080", "vcodec:h264"]` |
| `--merge-output-format` | `merge_output_format` | `"mp4"` |
| `-o` | `outtmpl` | `"%(title)s.%(ext)s"` or `{"default": "...", "thumbnail": "..."}` |
| `-P` | `paths` | `{"home": "/dl", "temp": "/tmp/yt"}` |
| `--no-playlist` | `noplaylist` | `True` |
| `--playlist-items` | `playlist_items` | `"1-5,8"` |
| `--flat-playlist` | `extract_flat` | `"in_playlist"` (or `True`) |
| `-q` / `--no-warnings` | `quiet` / `no_warnings` | `True` |
| `--skip-download` | `skip_download` | `True` |
| `-s` / `--simulate` | `simulate` | `True` |
| `-i` | `ignoreerrors` | `True` or `"only_download"` |
| `-R` | `retries` | `10` |
| `--fragment-retries` | `fragment_retries` | `10` |
| `-N` | `concurrent_fragment_downloads` | `4` |
| `--limit-rate` | `ratelimit` | bytes/s, e.g. `2_000_000` |
| `--socket-timeout` | `socket_timeout` | `30` |
| `--proxy` | `proxy` | `"socks5://127.0.0.1:1080"` |
| `--cookies` | `cookiefile` | `"cookies.txt"` |
| `--cookies-from-browser` | `cookiesfrombrowser` | `("firefox",)` or `("chrome", "Profile 1")` |
| `--sleep-interval` / `--max-sleep-interval` | `sleep_interval` / `max_sleep_interval` | `3` / `10` |
| `--write-subs` | `writesubtitles` | `True` |
| `--write-auto-subs` | `writeautomaticsub` | `True` |
| `--sub-langs` | `subtitleslangs` | `["en", "ar"]` |
| `--sub-format` | `subtitlesformat` | `"srt/best"` |
| `--write-thumbnail` | `writethumbnail` | `True` |
| `--write-info-json` | `writeinfojson` | `True` |
| `--download-archive` | `download_archive` | `"archive.txt"` |
| `--match-filters` | `match_filter` | `yt_dlp.utils.match_filter_func("duration>60")` or a callable |
| `--ffmpeg-location` | `ffmpeg_location` | `"/opt/ffmpeg/bin"` |
| `--restrict-filenames` | `restrictfilenames` | `True` |
| `--windows-filenames` | `windowsfilenames` | `True` |
| `--no-overwrites` | `overwrites` | `False` |
| `--no-part` | `nopart` | `True` |
| `--cache-dir` | `cachedir` | `"/app/cache"` or `False` |
| `--extractor-args` | `extractor_args` | `{"youtube": {"player_client": ["mweb"]}}` |
| `--ignore-config` | handled by not loading config when embedding | |
| `--js-runtimes` / `--remote-components` | `js_runtimes` / `remote_components` (check `help(yt_dlp.YoutubeDL)` on your version) | e.g. `{"node": {}}` / `["ejs:github"]` |
| `--impersonate` | `impersonate` (an `ImpersonateTarget`) | check your version |
| `-x --audio-format mp3` | `postprocessors` entry `FFmpegExtractAudio` | see 4.4 |
| `--embed-thumbnail` | `writethumbnail: True` + `postprocessors` entry `EmbedThumbnail` | |
| `--embed-metadata` | `postprocessors` entry `FFmpegMetadata` | `{"key": "FFmpegMetadata", "add_metadata": True}` |
| `-v` | `verbose` | `True` |
| `--logger` (API only) | `logger` | object with `debug/info/warning/error` |
| progress | `progress_hooks`, `postprocessor_hooks` | list of callables |

The embedding API has no stability guarantee for option names. After upgrading yt-dlp, re-run your tests.

## 4.4 Post-processors in the Python API

```python
ydl_opts = {
    "format": "bestaudio/best",
    "writethumbnail": True,
    "postprocessors": [
        {"key": "FFmpegThumbnailsConvertor", "format": "jpg", "when": "before_dl"},
        {"key": "FFmpegExtractAudio", "preferredcodec": "mp3", "preferredquality": "192"},
        {"key": "FFmpegMetadata", "add_metadata": True, "add_chapters": True},
        {"key": "EmbedThumbnail"},
    ],
}
```

Other common keys: `FFmpegVideoConvertor` (`preferedformat`), `FFmpegVideoRemuxer`, `FFmpegEmbedSubtitle`, `FFmpegSubtitlesConvertor` (`format`), `FFmpegConcat`, `SponsorBlock` + `ModifyChapters`, `MetadataParser`, `FFmpegFixupM4a`/`FFmpegFixupM3u8`, `Exec`, `MoveFiles`. Order matters: the list runs in order within each `when` stage. Valid `when` stages come from `yt_dlp.utils.POSTPROCESS_WHEN` (pre_process, after_filter, video, before_dl, post_process, after_move, after_video, playlist).

Custom post-processor:

```python
class MyPP(yt_dlp.postprocessor.PostProcessor):
    def run(self, info):
        self.to_screen("Doing something")
        return [], info          # (files_to_delete, updated_info)

with yt_dlp.YoutubeDL() as ydl:
    ydl.add_post_processor(MyPP(), when="after_move")
    ydl.download(URLS)
```

## 4.5 Progress hooks

```python
def progress_hook(d: dict):
    status = d["status"]                       # "downloading" | "finished" | "error"
    if status == "downloading":
        done = d.get("downloaded_bytes") or 0
        total = d.get("total_bytes") or d.get("total_bytes_estimate")   # may be None (live, unknown size)
        speed = d.get("speed")                  # bytes/s or None
        eta = d.get("eta")                      # seconds or None
        frag = (d.get("fragment_index"), d.get("fragment_count"))       # DASH/HLS only
        percent = (done / total * 100) if total else None
    elif status == "finished":
        # a single FILE finished downloading (video and audio fire separately; merge/post-process comes after)
        path = d["filename"]
```

Hook dict fields: `status`, `filename`, `tmpfilename`, `downloaded_bytes`, `total_bytes`, `total_bytes_estimate`, `speed`, `eta`, `elapsed`, `fragment_index`, `fragment_count`, `info_dict`, `ctx_id`, and pre-formatted `_percent_str`, `_speed_str`, `_eta_str`, `_total_bytes_str` (do not parse the `_..._str` ones; they contain ANSI codes and change format).

Rules for a good progress UI:

- Many downloads are two files (video + audio) plus a merge step. Show a combined bar: track bytes per file (`info_dict["format_id"]` or `filename`) and sum, or show "Video 1/2", "Audio 2/2", "Merging...".
- Throttle UI updates to ~5 to 10 per second; hooks can fire very often.
- `total_bytes` can be missing or change. Fall back to `total_bytes_estimate`, then to an indeterminate spinner.
- `eta` and `speed` can be `None`; never divide by them without checking.
- Use `postprocessor_hooks` to show "Converting...", "Embedding thumbnail...", "Merging formats...":

```python
def pp_hook(d):
    # d["status"]: "started" | "processing" | "finished"
    # d["postprocessor"]: e.g. "FFmpegExtractAudio", "Merger", "MoveFiles"
    # d["info_dict"]
    ...
ydl_opts = {"progress_hooks": [progress_hook], "postprocessor_hooks": [pp_hook]}
```

## 4.6 Getting the final file path

```python
with yt_dlp.YoutubeDL(opts) as ydl:
    info = ydl.extract_info(url, download=True)
    info = ydl.sanitize_info(info)
    path = info["requested_downloads"][0]["filepath"]     # final path after post-processing and moves
```

Do not use `prepare_filename(info)` for audio extraction (extension changes after conversion) or for merged files. In CLI mode use `--print after_move:filepath`. For playlists, each entry in `info["entries"]` carries its own `requested_downloads`.

## 4.7 Build a "paste URL, pick quality, download" UI flow

Step 1: classify the URL (single video, playlist, channel, live).
Step 2: fetch metadata only (`download=False`), in a worker thread, with a timeout.
Step 3: show title, thumbnail, duration, channel, available qualities.
Step 4: user picks a preset (Best / 1080p / 720p / 480p / Audio MP3 / Audio original / Custom) and options (subtitles, thumbnail, SponsorBlock).
Step 5: build options from the preset (never from raw user strings), start the download job, stream progress.
Step 6: show completion with "Open file" and "Open folder".

Quality choices builder:

```python
def quality_choices(info: dict):
    fmts = info.get("formats") or []
    heights = sorted(
        {f["height"] for f in fmts if f.get("height") and f.get("vcodec") not in (None, "none")},
        reverse=True,
    )
    choices = []
    for h in heights:
        # approximate size: best video of that height + best audio
        v = [f for f in fmts if f.get("height") == h and f.get("vcodec") not in (None, "none")]
        size = max((f.get("filesize") or f.get("filesize_approx") or 0) for f in v) if v else 0
        choices.append({
            "label": f"{h}p",
            "format": f"bv*[height<={h}]+ba/b[height<={h}]",
            "approx_size": size,        # 0 means unknown; show "—", never "0 MB"
        })
    return choices

PRESETS = {
    "best":      {"format": "bv*+ba/b"},
    "mp4_1080":  {"format": "bv*[height<=1080][vcodec^=avc1]+ba[ext=m4a]/b[height<=1080]", "merge_output_format": "mp4"},
    "mp4_720":   {"format": "bv*[height<=720][vcodec^=avc1]+ba[ext=m4a]/b[height<=720]", "merge_output_format": "mp4"},
    "mp3":       {"format": "bestaudio/best", "postprocessors": [{"key": "FFmpegExtractAudio", "preferredcodec": "mp3", "preferredquality": "192"}]},
    "audio_orig":{"format": "bestaudio/best"},
}
```

Tips:

- Always include a final `/b` (or `/best`) fallback so a strict selector never produces "format not available".
- Never show formats with `vcodec == "none"` and `acodec == "none"` (storyboards, `mhtml`). Filter `ext == "mhtml"` out.
- Filesize is often unknown for DASH formats; the sum of `filesize_approx` is an estimate, label it "about".
- Offer "Audio only" as its own mode; it avoids downloading video entirely.
- For compatibility toggles use plain language ("Works on all devices (MP4/H.264)" vs "Smaller file (best codec)").

## 4.8 Playlists and channels in a program

```python
def list_playlist(url):
    opts = {"quiet": True, "extract_flat": "in_playlist", "skip_download": True}
    with yt_dlp.YoutubeDL(opts) as ydl:
        info = ydl.extract_info(url, download=False)
    return [
        {"id": e["id"], "title": e.get("title"), "url": e.get("url"), "duration": e.get("duration")}
        for e in (info.get("entries") or []) if e
    ]
```

- `extract_flat` is fast (one request per page) but metadata is partial (no formats, sometimes no duration). Fetch details lazily when the user selects an item.
- Entries can be `None` (private/deleted videos); skip them.
- Channels return nested playlists (one per tab). Use the `/videos` URL to avoid the tabs layer.
- Let users tick which items to download, then pass explicit URLs or `playlist_items` (`"1,3,5-9"`).
- Use `download_archive` so "download new videos only" works for channel monitoring.
- Add a hard cap (e.g. 500 items) and a confirmation for very large playlists.

## 4.9 Threads, queues, cancel, pause, resume

- One `YoutubeDL` instance per download job. Do not share instances across threads.
- Run downloads in worker threads/processes; the UI thread must stay free. Marshal hook calls to the UI thread with your framework's mechanism (Qt signals, `tk.after`, `asyncio.run_coroutine_threadsafe`, etc.).
- Limit parallel jobs (2 or 3). More parallel jobs on one IP raises the chance of 429/bot checks; use `concurrent_fragment_downloads` (-N) for speed inside one job instead.

Cancel (embedded):

```python
import threading, yt_dlp
from yt_dlp.utils import DownloadCancelled, DownloadError

class Job:
    def __init__(self, url, opts):
        self.url, self.opts = url, dict(opts)
        self.cancel_event = threading.Event()
        self.opts["progress_hooks"] = [self._hook]

    def _hook(self, d):
        if self.cancel_event.is_set():
            raise DownloadCancelled()          # aborts the transfer from inside the hook
        # ... forward progress to the UI ...

    def run(self):
        try:
            with yt_dlp.YoutubeDL(self.opts) as ydl:
                return ydl.download([self.url])
        except DownloadCancelled:
            return "cancelled"
        except DownloadError as e:
            return f"error: {e}"
```

(Raising `DownloadCancelled` from a hook is a documented-in-source pattern used by yt-dlp itself; test it on your yt-dlp version.)

Hard cancel: run the job in a separate process (`multiprocessing`) or as a subprocess and terminate it. Partial files stay as `*.part`; yt-dlp resumes them by default (`continuedl`), so "pause" = terminate the process, "resume" = start the same command again.

Cleanup on cancel: delete `*.part`, `*.ytdl` and temp fragment files only if the user chooses "cancel and delete"; keep them for "pause".

## 4.10 Error handling

```python
from yt_dlp.utils import (
    DownloadError, ExtractorError, UnavailableVideoError, GeoRestrictedError,
    PostProcessingError, ContentTooShortError, SameFileError, MaxDownloadsReached,
)

try:
    ...
except GeoRestrictedError: ...
except UnavailableVideoError: ...
except PostProcessingError: ...          # usually ffmpeg problems
except DownloadError as e:               # wraps most extraction/download failures
    msg = str(e)
    # e.exc_info[1] is the original exception (often ExtractorError) when available
```

Map technical errors to user-friendly messages (see table in 3.6). Always keep the raw message in a "Details" expander and in an exportable log. Redact URLs containing tokens, cookies and `Authorization` headers before logging.

Use a custom logger to capture yt-dlp's text output instead of printing:

```python
class QtLogger:
    def debug(self, msg):   # yt-dlp sends info messages through debug() too; messages starting with "[debug]" are verbose-only
        ...
    def info(self, msg): ...
    def warning(self, msg): ...
    def error(self, msg): ...
```

Retry policy for your program (on top of yt-dlp's own retries): up to 2 retries for network errors with exponential backoff (2 s, 8 s), 1 retry with a different `player_client` for client-dependent errors, no retry for "unavailable/private/removed".

## 4.11 Keeping yt-dlp up to date inside your app

- YouTube breakage is the normal state of affairs; make updating a first-class feature ("Update engine" button + automatic check at startup, e.g. once per day).
- Standalone binary: run `yt-dlp -U` (or `--update-to nightly`) as a subprocess and compare `--version` output before and after. If you ship the binary in a read-only location (Program Files, app bundle), keep a writable copy in the user's data dir and prefer that.
- pip installs: `python -m pip install -U "yt-dlp[default]"` into your app's own venv or target dir (`--target`), then reload the module (a restart is simplest). Importing `yt_dlp.version.__version__` gives the version string.
- Offer a channel switch: stable (default), nightly (fixes land first), pinned version for rollback.
- After an update, run a smoke test (extract info of a known public video with `--skip-download`) and roll back if it fails.
- Update ffmpeg and deno separately and rarely; they are not the usual cause of breakage.
- Exit code 100 from `yt-dlp -U` means the updated binary requires a restart (general knowledge).

## 4.12 Subprocess integration (any language)

Recommended base command (always):

```
yt-dlp --ignore-config --no-colors --encoding utf-8 --newline
```

(Add `--ignore-errors` only for playlist/batch jobs where one failing item must not stop the rest.)

Concrete flags for machine-readable output:

```bash
yt-dlp \
  --ignore-config --no-colors --quiet --progress --newline --no-warnings \
  --progress-template "download:PROG|%(progress.status)s|%(progress.downloaded_bytes|0)s|%(progress.total_bytes,progress.total_bytes_estimate|0)s|%(progress.speed|0)s|%(progress.eta|0)s|%(progress.fragment_index|0)s|%(progress.fragment_count|0)s" \
  --progress-template "postprocess:PP|%(progress.status)s|%(progress.postprocessor)s" \
  --print "after_move:FILE|%(filepath)s" \
  -f "bv*+ba/b" -P "home:/path/to/downloads" -P "temp:/path/to/tmp" \
  -o "%(title).150B [%(id)s].%(ext)s" \
  -- "https://www.youtube.com/watch?v=VIDEO_ID"
```

- `--progress-template` with `%()j` (JSON) is another option: build a one-line JSON object per progress update so parsing never breaks on delimiter characters. Give every field a default (`|0`), because a missing field otherwise renders as the literal text `NA`.
- `--progress-delta 0.2` throttles progress output (seconds between updates).
- Pass URLs after `--` so a URL can never be interpreted as an option.
- Fetch metadata as JSON: `yt-dlp --ignore-config -J --no-warnings --skip-download -- URL` (stdout is one JSON document; parse it with the JSON library of your language). For playlists add `--flat-playlist`.
- Read stdout and stderr concurrently (threads or async) to avoid pipe deadlocks; set `encoding="utf-8"` and `errors="replace"`.
- Windows: hide the console window (`CREATE_NO_WINDOW = 0x08000000` in `subprocess.Popen(creationflags=...)`).
- Exit codes: 0 success; 1 generic error; 2 option/config error; 101 `--max-downloads` reached (general knowledge, verify on your version).
- Kill on cancel: send SIGTERM / `terminate()`, wait 3 s, then kill. Also kill child ffmpeg processes if any remain.

Python subprocess example:

```python
import json, os, subprocess, sys, threading

CREATE_NO_WINDOW = 0x08000000 if sys.platform == "win32" else 0

BASE = ["--ignore-config", "--no-colors", "--no-warnings"]

def fetch_info(ytdlp, url, timeout=60):
    cmd = [ytdlp, *BASE, "-J", "--skip-download", "--no-playlist", "--", url]
    p = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8",
                       errors="replace", timeout=timeout, creationflags=CREATE_NO_WINDOW)
    if p.returncode != 0:
        raise RuntimeError(p.stderr.strip() or "yt-dlp failed")
    return json.loads(p.stdout)

def download(ytdlp, url, home, tmp, fmt, on_progress, extra=()):
    tpl = ("download:PROG|%(progress.status)s|%(progress.downloaded_bytes|0)s|"
           "%(progress.total_bytes,progress.total_bytes_estimate|0)s|%(progress.speed|0)s|%(progress.eta|0)s")
    cmd = [ytdlp, *BASE, "--quiet", "--progress", "--newline",
           "--progress-template", tpl,
           "--print", "after_move:FILE|%(filepath)s",
           "-f", fmt, "-P", f"home:{home}", "-P", f"temp:{tmp}",
           "-o", "%(title).150B [%(id)s].%(ext)s", *extra, "--", url]
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                            encoding="utf-8", errors="replace", creationflags=CREATE_NO_WINDOW)
    err_lines = []
    threading.Thread(target=lambda: err_lines.extend(proc.stderr), daemon=True).start()
    final_path = None
    for line in proc.stdout:
        line = line.rstrip("\n")
        if line.startswith("PROG|"):
            _, status, done, total, speed, eta = line.split("|")
            on_progress(status, int(float(done)), int(float(total)), float(speed), float(eta))
        elif line.startswith("FILE|"):
            final_path = line[5:]
    code = proc.wait()
    if code != 0:
        raise RuntimeError("".join(err_lines)[-2000:])
    return final_path
```

Node.js sketch:

```js
import { spawn } from "node:child_process";
import readline from "node:readline";

export function download(ytdlpPath, url, home) {
  const args = ["--ignore-config", "--no-colors", "--quiet", "--progress", "--newline",
    "--progress-template", "download:PROG|%(progress.downloaded_bytes|0)s|%(progress.total_bytes,progress.total_bytes_estimate|0)s",
    "--print", "after_move:FILE|%(filepath)s",
    "-P", `home:${home}`, "-f", "bv*+ba/b", "--", url];
  const child = spawn(ytdlpPath, args, { windowsHide: true });
  const rl = readline.createInterface({ input: child.stdout });
  rl.on("line", (l) => {
    if (l.startsWith("PROG|")) { /* parse and emit */ }
    if (l.startsWith("FILE|")) { /* final path */ }
  });
  return child;   // child.kill() cancels
}
```

## 4.13 Settings a good downloader exposes

Download folder; filename template (with presets and a validator); quality preset; container (MP4/MKV/WebM); audio format and bitrate; subtitles (languages, embed or separate, convert to SRT); thumbnail (save, embed); metadata embed; SponsorBlock categories; speed limit; concurrent fragments; concurrent jobs; retries; proxy; cookies file or browser; player client override; JS runtime path; ffmpeg path; update channel; "skip already downloaded" (archive); "delete partial files on cancel"; notifications; clipboard watcher; language and right-to-left layout support; dark mode; log export.

Persist settings as JSON and convert them to `ydl_opts` in ONE function. Unit-test that function: it is the heart of the app.

## 4.14 Security checklist

- Never build shell strings. Use argument arrays (`shell=False`). Pass the URL after `--`.
- Validate URLs: scheme must be http or https; reject `file://`, `javascript:`, and credentials in the URL.
- Never accept raw user-provided yt-dlp option strings, `--exec`, `--config-locations`, `--plugin-dirs`, `-o` with absolute paths, or `--cookies` pointing outside what the user selected. Provide checkboxes and sliders that map to a fixed, tested set of options.
- Sanitize filename templates: forbid `..`, absolute paths and path separators unless you explicitly allow subfolders under the download dir. Use `-P home:` for the root and `--restrict-filenames` or `--windows-filenames` as needed. Trim long names: `%(title).150B`.
- Use `--ignore-config` (CLI) or avoid loading config files (API) so a malicious or accidental config cannot alter behavior.
- Run yt-dlp, ffmpeg and deno from known absolute paths that your app installs, not from whatever is first on PATH.
- Check the checksum of downloaded binaries (`SHA2-256SUMS` from the release) before executing them. Update binaries only from official release URLs.
- Treat all remote metadata (titles, descriptions, thumbnails, subtitles) as untrusted text. Escape it in HTML, never `eval`, never put it into shell strings.
- Never log cookies, PO Tokens, `Authorization` headers, or full URLs with signed query strings. Redact before saving logs or sending crash reports.
- If you expose a local web UI: bind to `127.0.0.1` only, add CSRF protection and a random access token, and do not allow arbitrary output paths. Public "download any URL" servers are an abuse magnet (SSRF, bandwidth, legal liability). Do not host one without authentication, rate limits and an allow-list.
- Download only from allowed hosts if your app targets YouTube only (allow-list `youtube.com`, `youtu.be`, `music.youtube.com`, `m.youtube.com`).

## 4.15 Packaging and distribution

- **Python app**: PyInstaller/Nuitka bundle. yt-dlp has many lazily loaded modules, so use `--collect-all yt_dlp` (and `--collect-all yt_dlp_ejs`) to avoid missing-module errors. Ship `ffmpeg`/`ffprobe` next to the app and set `ffmpeg_location`.
- **Electron/Tauri/etc.**: bundle the standalone `yt-dlp` executable as a sidecar per platform (`yt-dlp.exe`, `yt-dlp_macos`, `yt-dlp_linux`), plus `ffmpeg`, `ffprobe` and `deno`. Official executables already include `yt-dlp-ejs`.
- **Updates**: keep the engine in a writable user-data folder and update it independently of the app (4.11).
- **Licenses**: yt-dlp is released under the Unlicense (public domain); ffmpeg builds are LGPL or GPL depending on the build; deno is MIT. If you redistribute ffmpeg, follow its license terms and provide the notices.
- **Android**: the community library `youtubedl-android` wraps yt-dlp with an embedded Python and ffmpeg; Termux is an alternative for power users. **iOS**: not realistic for the App Store (see 4.16).
- **Linux packaging**: Arch has `yt-dlp` and `ffmpeg` in the official repos, so a PKGBUILD can simply depend on them (`depends=('yt-dlp' 'ffmpeg' 'deno')`).

## 4.16 Legal and platform-policy notes

- YouTube's Terms of Service restrict downloading content except through features YouTube provides, and many videos are copyrighted. Present your app as a tool for content the user has the right to save (their own uploads, Creative Commons or public-domain videos, content with permission, personal archiving where the law allows). The legality of personal copies varies by country; do not claim it is legal everywhere.
- Do not implement DRM circumvention. yt-dlp does not decrypt DRM-protected streams, and your program should not add that.
- App stores: Google Play and the Apple App Store have rejected or removed apps whose main purpose is downloading YouTube videos. Plan for direct distribution (website, GitHub releases, F-Droid, AUR) rather than store distribution.
- Include a short in-app notice that users are responsible for complying with copyright law and site terms.
- Do not strip or hide attribution when you redistribute yt-dlp, and mention it in your About screen.

## 4.17 UX and architecture patterns

- **Queue model**: `Job {id, url, title, thumb, preset, status, progress, speed, eta, path, error, created_at}`. Statuses: `queued, fetching_info, downloading, post_processing, completed, failed, canceled, paused`.
- **History**: store completed jobs in SQLite (url, title, path, size, duration, date, preset). Use it for search, "open folder", "redownload", and duplicate detection (also use `download_archive`).
- **Thumbnails**: cache `i.ytimg.com/vi/VIDEO_ID/hqdefault.jpg` (or the `thumbnail` field) locally; avoid hotlinking in lists with hundreds of items.
- **Clipboard watcher**: detect YouTube URLs copied by the user and offer "Add to queue".
- **Drag and drop** URLs and `.txt` files with one URL per line.
- **Scheduling / channel monitor**: periodically run `--flat-playlist` on a channel with `--download-archive` and `--dateafter`, then queue the new items.
- **Notifications** on completion/failure; sound optional.
- **Disk checks**: verify free space against `filesize_approx` before starting; show a clear error when the disk is full.
- **Filename collisions**: include the id in the template (`%(title).150B [%(id)s].%(ext)s`) so two videos with the same title never collide.
- **RTL and Unicode**: titles can be Arabic, Hebrew, emoji, very long. Use `%(title).150B` (bytes) to stay under filesystem limits and `--windows-filenames` on Windows. Display titles with proper bidi support in the UI.
- **Accessibility**: keyboard-reachable controls, screen-reader labels for progress, high contrast.
- **Errors**: one clear sentence, then a "Show details" expander, "Retry", "Retry with another method", "Copy log".
- **Telemetry**: none by default. If you add crash reports, strip URLs, tokens and file paths.

## 4.18 Reference implementation: embedded Python downloader (complete)

```python
"""downloader.py: adapter layer between your app and yt-dlp (embedded mode)."""
from __future__ import annotations
import threading
from dataclasses import dataclass, field
from typing import Callable, Optional

import yt_dlp
from yt_dlp.utils import DownloadCancelled, DownloadError

ProgressCB = Callable[[dict], None]

PRESETS: dict[str, dict] = {
    "best": {"format": "bv*+ba/b"},
    "mp4_1080": {"format": "bv*[height<=1080][vcodec^=avc1]+ba[ext=m4a]/b[height<=1080]/bv*+ba/b",
                 "merge_output_format": "mp4"},
    "mp4_720": {"format": "bv*[height<=720][vcodec^=avc1]+ba[ext=m4a]/b[height<=720]/bv*+ba/b",
                "merge_output_format": "mp4"},
    "mp3": {"format": "bestaudio/best",
            "writethumbnail": True,
            "postprocessors": [
                {"key": "FFmpegThumbnailsConvertor", "format": "jpg", "when": "before_dl"},
                {"key": "FFmpegExtractAudio", "preferredcodec": "mp3", "preferredquality": "192"},
                {"key": "FFmpegMetadata", "add_metadata": True},
                {"key": "EmbedThumbnail"},
            ]},
    "audio_original": {"format": "bestaudio/best"},
}

CLIENT_FALLBACKS = [None, ["mweb"], ["tv"], ["web_safari"], ["android_vr"]]


@dataclass
class DownloadRequest:
    url: str
    out_dir: str
    preset: str = "best"
    subtitles: Optional[list[str]] = None      # e.g. ["en", "ar"]
    playlist: bool = False
    cookies_file: Optional[str] = None
    ffmpeg_location: Optional[str] = None
    rate_limit: Optional[int] = None           # bytes/s
    sponsorblock_remove: list[str] = field(default_factory=list)


def build_opts(req: DownloadRequest, client: Optional[list[str]] = None) -> dict:
    opts: dict = {
        "paths": {"home": req.out_dir},
        "outtmpl": "%(title).150B [%(id)s].%(ext)s",
        "noplaylist": not req.playlist,
        "quiet": True,
        "no_warnings": True,
        "retries": 10,
        "fragment_retries": 10,
        "concurrent_fragment_downloads": 4,
        "windowsfilenames": True,
        "continuedl": True,
    }
    preset = PRESETS[req.preset]
    opts.update({k: v for k, v in preset.items() if k != "postprocessors"})
    pps = list(preset.get("postprocessors", []))
    if req.subtitles:
        opts.update({"writesubtitles": True, "writeautomaticsub": True,
                     "subtitleslangs": req.subtitles, "subtitlesformat": "srt/best"})
    if req.sponsorblock_remove:
        pps += [{"key": "SponsorBlock", "categories": req.sponsorblock_remove, "when": "after_filter"},
                {"key": "ModifyChapters", "remove_sponsor_segments": req.sponsorblock_remove}]
    if pps:
        opts["postprocessors"] = pps
    if req.cookies_file:
        opts["cookiefile"] = req.cookies_file
    if req.ffmpeg_location:
        opts["ffmpeg_location"] = req.ffmpeg_location
    if req.rate_limit:
        opts["ratelimit"] = req.rate_limit
    if client:
        opts["extractor_args"] = {"youtube": {"player_client": client}}
    return opts


def probe(url: str, cookies_file: Optional[str] = None) -> dict:
    """Metadata only. Never downloads."""
    opts = {"quiet": True, "no_warnings": True, "skip_download": True, "noplaylist": True}
    if cookies_file:
        opts["cookiefile"] = cookies_file
    with yt_dlp.YoutubeDL(opts) as ydl:
        return ydl.sanitize_info(ydl.extract_info(url, download=False))


class DownloadJob:
    def __init__(self, req: DownloadRequest, on_progress: ProgressCB):
        self.req, self.on_progress = req, on_progress
        self.cancel_event = threading.Event()
        self.result_path: Optional[str] = None
        self.error: Optional[str] = None

    def _hook(self, d: dict):
        if self.cancel_event.is_set():
            raise DownloadCancelled()
        self.on_progress({
            "status": d["status"],
            "done": d.get("downloaded_bytes") or 0,
            "total": d.get("total_bytes") or d.get("total_bytes_estimate"),
            "speed": d.get("speed"),
            "eta": d.get("eta"),
            "file": d.get("filename"),
        })

    def _pp_hook(self, d: dict):
        self.on_progress({"status": f"pp_{d['status']}", "postprocessor": d.get("postprocessor")})

    def run(self) -> bool:
        last_error = None
        for client in CLIENT_FALLBACKS:
            if self.cancel_event.is_set():
                return False
            opts = build_opts(self.req, client)
            opts["progress_hooks"] = [self._hook]
            opts["postprocessor_hooks"] = [self._pp_hook]
            try:
                with yt_dlp.YoutubeDL(opts) as ydl:
                    info = ydl.sanitize_info(ydl.extract_info(self.req.url, download=True))
                reqs = info.get("requested_downloads") or []
                self.result_path = reqs[0]["filepath"] if reqs else None
                return True
            except DownloadCancelled:
                return False
            except DownloadError as e:
                last_error = str(e)
                if not _client_dependent(last_error):
                    break                      # unavailable/private/etc.: retrying will not help
        self.error = last_error
        return False

    def cancel(self):
        self.cancel_event.set()


def _client_dependent(msg: str) -> bool:
    m = msg.lower()
    return any(s in m for s in ("sign in to confirm", "requested format is not available",
                                "http error 403", "po token", "bot"))
```

Notes on this code: `FFmpegThumbnailsConvertor`, `EmbedThumbnail` and SponsorBlock keys are standard post-processor names; double check argument names with `help(yt_dlp.postprocessor)` on your version. For playlists, call `extract_info` once and handle `info["entries"]`.

## 4.19 Reference implementation: local web backend (FastAPI, progress via Server-Sent Events)

```python
# server.py: run with: uvicorn server:app --host 127.0.0.1 --port 8765
import asyncio, json, uuid
from concurrent.futures import ThreadPoolExecutor
from fastapi import FastAPI, HTTPException
from fastapi.responses import StreamingResponse
from pydantic import BaseModel, HttpUrl
from downloader import DownloadJob, DownloadRequest, probe

app = FastAPI()
pool = ThreadPoolExecutor(max_workers=2)
jobs: dict[str, dict] = {}

class StartBody(BaseModel):
    url: HttpUrl
    preset: str = "best"

ALLOWED_HOSTS = {"www.youtube.com", "youtube.com", "m.youtube.com", "music.youtube.com", "youtu.be"}

def check(url: str):
    from urllib.parse import urlparse
    if urlparse(url).hostname not in ALLOWED_HOSTS:
        raise HTTPException(400, "Unsupported host")

@app.get("/api/info")
def info(url: str):
    check(url)
    d = probe(url)
    return {k: d.get(k) for k in ("id", "title", "thumbnail", "duration", "uploader", "channel")}

@app.post("/api/jobs")
def start(body: StartBody):
    check(str(body.url))
    jid = uuid.uuid4().hex
    state = {"events": [], "done": False, "job": None}
    jobs[jid] = state
    req = DownloadRequest(url=str(body.url), out_dir="/srv/downloads", preset=body.preset)
    job = DownloadJob(req, on_progress=lambda e: state["events"].append(e))
    state["job"] = job
    def work():
        ok = job.run()
        state["events"].append({"status": "finished" if ok else "failed", "path": job.result_path, "error": job.error})
        state["done"] = True
    pool.submit(work)
    return {"id": jid}

@app.get("/api/jobs/{jid}/events")
async def events(jid: str):
    state = jobs.get(jid) or (_ for _ in ()).throw(HTTPException(404))
    async def gen():
        sent = 0
        while True:
            while sent < len(state["events"]):
                yield f"data: {json.dumps(state['events'][sent])}\n\n"
                sent += 1
            if state["done"] and sent >= len(state["events"]):
                break
            await asyncio.sleep(0.25)
    return StreamingResponse(gen(), media_type="text/event-stream")

@app.delete("/api/jobs/{jid}")
def cancel(jid: str):
    state = jobs.get(jid)
    if state and state["job"]:
        state["job"].cancel()
    return {"ok": True}
```

This is a local-only sketch. Add an access token, CSRF protection, persistent job storage and cleanup before using it beyond `127.0.0.1`.

## 4.20 Testing your integration

- Use short, public, stable test videos (yt-dlp's own docs use `https://www.youtube.com/watch?v=BaW_jenozKc`). Prefer videos you control for CI.
- Test with `--simulate`/`skip_download` for extraction logic and with a tiny real download for end-to-end.
- Unit test: option builder, URL validator, filename-template validator, progress aggregator, error classifier (feed it real error strings).
- Contract test against both stable and nightly yt-dlp on a schedule; alert when the info dict keys you rely on disappear.
- Mock `yt_dlp.YoutubeDL` in UI tests so they do not hit the network.
- Test cancel/resume (kill during download, restart, confirm resume from `.part`).
- Test paths: Unicode titles, emoji, Arabic, 300-character titles, Windows reserved names (`CON`, `NUL`), trailing dots/spaces, network drives, read-only folders, full disk.
- Test missing ffmpeg and missing JS runtime to make sure your error messages are helpful.

---

# PART 5: REFERENCE, RECIPES, GLOSSARY, TROUBLESHOOTING

## 5.1 Info dict: fields you can rely on (names as used by yt-dlp)

| Field | Type | Meaning |
|---|---|---|
| `id`, `title`, `fulltitle`, `description` | str | basic identity |
| `duration`, `duration_string` | int/str | seconds / `H:MM:SS` |
| `upload_date`, `release_date` | str `YYYYMMDD` | |
| `timestamp`, `release_timestamp` | int | unix time |
| `uploader`, `uploader_id`, `uploader_url` | str | |
| `channel`, `channel_id`, `channel_url`, `channel_follower_count` | | |
| `view_count`, `like_count`, `comment_count` | int | may be missing |
| `age_limit` | int | 0 or 18 |
| `categories`, `tags` | list | |
| `thumbnail`, `thumbnails` | str / list | best thumbnail URL / all with sizes |
| `chapters` | list | `{start_time, end_time, title}` |
| `subtitles`, `automatic_captions` | dict | language to list of `{ext, url, name}` |
| `formats` | list | every format: `format_id, ext, width, height, fps, vcodec, acodec, abr, vbr, tbr, filesize, filesize_approx, protocol, format_note, language, dynamic_range, url` |
| `requested_formats` | list | formats chosen for this download |
| `requested_downloads` | list | per download: `filepath`, `filename`, final `ext`, post-processed info |
| `format_id`, `ext`, `resolution`, `width`, `height`, `fps`, `vcodec`, `acodec` | | the selected format summary |
| `is_live`, `was_live`, `live_status`, `availability` | | `availability`: `public`, `unlisted`, `private`, `needs_auth`, `subscriber_only`, `premium_only` |
| `webpage_url`, `original_url` | str | |
| `playlist`, `playlist_id`, `playlist_title`, `playlist_index`, `n_entries` | | when inside a playlist |
| `extractor`, `extractor_key` | str | e.g. `youtube` / `Youtube` |
| `artist`, `album`, `track`, `release_year` | str | YouTube Music items |
| `_type` | str | `video`, `playlist`, `url` (unresolved entry), `url_transparent` |

Any field may be absent. Use `.get()` and defaults everywhere.

## 5.2 Format dict reading guide

- Video-only: `vcodec != "none"` and `acodec == "none"`.
- Audio-only: `vcodec == "none"` and `acodec != "none"`.
- Muxed (both): both `!= "none"`; on YouTube usually low resolution (360p/720p legacy formats).
- Storyboards/previews: `ext == "mhtml"`, `format_note == "storyboard"`: hide them.
- `protocol`: `https` (direct), `https+https` / `m3u8_native` (HLS), `http_dash_segments` (DASH fragments).
- `filesize` is exact; `filesize_approx` is estimated from bitrate and duration.
- `tbr` total bitrate (kbps), `vbr` video, `abr` audio.
- `dynamic_range`: `SDR`, `HDR10`, `HLG`.
- `language` exists for multi-audio-track videos (dubbed audio).

## 5.3 Ready-made recipes

```bash
# 1. Best quality, any container
yt-dlp "URL"

# 2. Maximum compatibility MP4 (H.264 + AAC), up to 1080p
yt-dlp -f "bv*[height<=1080][vcodec^=avc1]+ba[ext=m4a]/b[height<=1080][ext=mp4]/bv*+ba/b" --merge-output-format mp4 "URL"

# 3. Smallest acceptable video (480p max)
yt-dlp -S "res:480,+size,+br" "URL"

# 4. Podcast / music: MP3 192k with tags and cover
yt-dlp -x --audio-format mp3 --audio-quality 192K --embed-metadata --embed-thumbnail --convert-thumbnails jpg -o "%(artist,uploader)s - %(title)s.%(ext)s" "URL"

# 5. Lossless-as-possible audio (no re-encode)
yt-dlp -f "ba" -x --audio-format best "URL"

# 6. Whole playlist as numbered MP3 files, resumable
yt-dlp -x --audio-format mp3 -o "%(playlist_title)s/%(playlist_index)03d - %(title)s.%(ext)s" --download-archive archive.txt "PLAYLIST_URL"

# 7. Channel archive (videos + metadata + thumbnails + subs), polite and resumable
yt-dlp --download-archive archive.txt -o "%(channel)s/%(upload_date>%Y)s/%(upload_date)s - %(title).120B [%(id)s].%(ext)s" \
  --write-info-json --write-thumbnail --write-subs --write-auto-subs --sub-langs "en.*" \
  --embed-metadata --sleep-interval 3 --max-sleep-interval 10 --limit-rate 5M "CHANNEL_URL/videos"

# 8. Only new videos from a channel since last run
yt-dlp --download-archive archive.txt --break-on-existing --dateafter now-7days "CHANNEL_URL/videos"

# 9. Clip a section and re-encode edges precisely
yt-dlp --download-sections "*01:20-02:45" --force-keyframes-at-cuts -o "%(title)s [clip].%(ext)s" "URL"

# 10. Transcript pipeline: auto captions only, as SRT, no video
yt-dlp --skip-download --write-auto-subs --sub-langs "ar,en" --convert-subs srt -o "%(id)s.%(ext)s" "URL"

# 11. Video + soft subtitles + chapters in MKV
yt-dlp --merge-output-format mkv --embed-subs --sub-langs "en,ar" --embed-chapters --embed-metadata "URL"

# 12. 4K/HDR if present, else best
yt-dlp -S "res,hdr,vcodec:av01,acodec:opus" --merge-output-format mkv "URL"

# 13. Record a live stream safely
yt-dlp --live-from-start --hls-use-mpegts --wait-for-video 60 -o "%(title)s %(upload_date)s.%(ext)s" "URL"

# 14. Just print title and id of every video in a channel
yt-dlp --flat-playlist --print "%(id)s | %(title)s" "CHANNEL_URL/videos"

# 15. Get the direct media URL (expires quickly; do not store)
yt-dlp -g -f "b" "URL"

# 16. Download through a proxy with polite pacing
yt-dlp --proxy "socks5://127.0.0.1:1080" --sleep-requests 1 --sleep-interval 5 "URL"

# 17. Convert to a phone friendly 720p MP4 (re-encode, slower)
yt-dlp -f "bv*[height<=720]+ba/b" --recode-video mp4 --postprocessor-args "VideoConvertor:-c:v libx264 -crf 23 -c:a aac -b:a 128k" "URL"

# 18. Remove sponsors and add chapters for the rest
yt-dlp --sponsorblock-remove sponsor,selfpromo,intro,outro --embed-chapters "URL"

# 19. Debug a failure and produce a shareable log (redact before sharing!)
yt-dlp -vU "URL" 2>&1 | tee ytdlp-debug.log

# 20. Use a specific JS runtime path and remote EJS scripts
yt-dlp --js-runtimes "node:/usr/bin/node" --remote-components ejs:github "URL"
```

## 5.4 Glossary

| Term | Meaning |
|---|---|
| **DASH** | adaptive streaming: video and audio are separate files cut into fragments; yt-dlp downloads and merges them |
| **HLS / m3u8** | playlist-based streaming (used for live and some VOD) |
| **Fragment** | one small piece of a DASH/HLS stream; `-N` downloads several in parallel |
| **Muxing / merging** | combining video and audio streams into one container (ffmpeg) |
| **Remux** | changing container without re-encoding (fast, lossless) |
| **Recode / transcode** | re-encoding the streams (slow, lossy) |
| **itag** | YouTube's numeric id for a format (becomes `format_id`) |
| **GVS** | Google Video Server: the host that serves the media bytes |
| **SABR** | YouTube's newer adaptive streaming protocol; some clients return only SABR formats |
| **PO Token** | proof-of-origin token attesting that a request comes from a genuine client |
| **EJS** | External JavaScript: yt-dlp's system for running YouTube's JS challenges in an external runtime |
| **Extractor** | the site-specific module that turns a URL into an info dict |
| **Post-processor** | step after download (extract audio, embed thumbnail, SponsorBlock, convert, move) |
| **Info dict / info.json** | the metadata dictionary for a video; can be saved with `--write-info-json` |
| **Archive file** | text file of already-downloaded ids (`--download-archive`) |
| **Content binding** | tying a PO Token to a video id or session |

## 5.5 Troubleshooting (extended)

| Symptom | Likely cause | Fix |
|---|---|---|
| "No supported JavaScript runtime could be found" or missing formats on YouTube | no deno/node, or `yt-dlp-ejs` missing | install deno (or `--js-runtimes node`), `pip install -U yt-dlp-ejs`, or add `--remote-components ejs:github` |
| HTTP 403, "Sign in to confirm you're not a bot", missing formats | blocked IP, missing PO Token, outdated yt-dlp | update (try nightly), set another `player_client`, install a PO Token provider plugin, try `--cookies-from-browser` |
| HTTP 429 | too many requests | `--sleep-requests 1 --sleep-interval 5`, lower concurrency, `--limit-rate`, wait, change network |
| "Requested format is not available" | strict selector or client-specific/SABR/DRM formats | run `-F`, loosen `-f`, add `/b` fallback, try other clients |
| Video only, no sound (or sound only) | ffmpeg missing so formats were not merged | install ffmpeg, set `--ffmpeg-location` |
| MP3 has no cover art | WebP thumbnail not embeddable | add `--convert-thumbnails jpg` |
| Result will not play in QuickTime/TV | VP9/AV1/Opus in MP4/WebM | use the H.264 + AAC selector (recipe 2) |
| File name too long / invalid | long titles, forbidden characters | `%(title).150B`, `--windows-filenames`, `--restrict-filenames` |
| Download stalls or restarts | throttling, flaky network | `--throttled-rate 100K`, `-R infinite`, `--fragment-retries infinite`, lower `-N` |
| Subtitles missing | none exist, or wrong language code | `--list-subs`, add `--write-auto-subs`, check `--sub-langs` regex |
| Subtitles have repeated lines | YouTube auto-caption rolling cues | de-duplicate consecutive repeated lines yourself |
| "ffprobe not found" | only ffmpeg installed | install the full ffmpeg package (includes ffprobe) |
| Old extractor error on any site | yt-dlp too old | update first (`yt-dlp -U` or package manager) |
| Slow downloads | single connection or throttling | `-N 4` for DASH/HLS, optionally `--external-downloader aria2c --external-downloader-args "-x 8 -k 1M"` |
| Works in terminal, fails inside your app | different PATH/environment | use absolute paths for yt-dlp, ffmpeg, deno; pass `PATH` explicitly |
| Works for you, fails for users | their config file, old ffmpeg, no JS runtime, proxy/VPN | always use `--ignore-config`; run a self-diagnostic (see 5.6) |

## 5.6 Self-diagnostic routine for your app ("Check my setup")

1. `yt-dlp --version` (record it; warn when older than ~3 months).
2. Check for `ffmpeg -version` and `ffprobe -version`.
3. Check for a JS runtime: `deno --version` (or node 22+).
4. Check that `yt-dlp-ejs` is available (official binary, or `pip show yt-dlp-ejs`), else suggest `--remote-components ejs:github`.
5. Run `yt-dlp --ignore-config -J --skip-download --no-warnings -- "https://www.youtube.com/watch?v=BaW_jenozKc"` and report success or the first error line.
6. Show a summary with red/green checks and a "Fix" button per item (install/update/choose path).

## 5.7 Debugging and filing issues

- Re-run with `-v` (verbose): it prints version, Python, ffmpeg, JS runtime and plugin info and every request step.
- Use `yt-dlp -vU "URL"`. Always test on the latest nightly before reporting a bug.
- Remove personal data from logs: cookies, tokens, account names, private URLs.
- For format problems add `-F` output. For extraction problems add `--dump-json` (redacted).
- Search existing issues before filing; include the exact command (with `--ignore-config`) and the verbose log.

## 5.8 Quick decision guide for an agent answering a user

| User wants | Do this |
|---|---|
| "Download this video" | `yt-dlp "URL"`, ask only if the URL is ambiguous (playlist or single) |
| "As MP3" | recipe 4; mention ffmpeg requirement |
| "720p" or "1080p" | `-S "res:720"` or the capped `-f` selector with `/b` fallback |
| "Works on my phone/TV" | H.264 + AAC MP4 (recipe 2) |
| "Whole playlist/channel" | add `--download-archive`, naming with `%(playlist_index)03d`, sleeps, confirm size |
| "Subtitles/transcript" | recipe 10; mention auto-caption duplicates |
| "It fails with bot/403/sign-in" | update, JS runtime, client fallback, PO Token plugin, cookies (in this order) |
| "I am building an app" | Part 4: pick embed vs subprocess, use `--ignore-config`, build options from presets, show progress, support cancel, auto-update engine |
| Unsafe or unauthorized request (DRM bypass, mass scraping with evasion, redistributing copyrighted media) | decline that part, explain the limit, offer legal alternatives |

## 5.9 Examples

### Example 1: Download a YouTube playlist as MP3 with metadata and thumbnails

User prompt: "Download all videos from this YouTube playlist as high-quality MP3 files with embedded album art and metadata. Organize them by playlist index number. Playlist URL: https://youtube.com/playlist?list=PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf"

The agent will:

1. Verify yt-dlp and ffmpeg are installed.
2. Run `yt-dlp -x --audio-format mp3 --audio-quality 0 --embed-thumbnail --embed-metadata --convert-thumbnails jpg -o "%(playlist_index)03d - %(title)s.%(ext)s" --download-archive archive.txt "PLAYLIST_URL"`.
3. The archive file ensures re-running the command skips already-downloaded tracks.
4. Report how many files were downloaded and their total size.

### Example 2: Extract audio from a conference talk and generate subtitles

User prompt: "Download this conference talk as 720p MP4 with English subtitles embedded, then also extract just the audio as WAV for transcription: https://youtube.com/watch?v=dQw4w9WgXcQ"

The agent will:

1. Download the video with embedded subtitles: `yt-dlp -f "bestvideo[height<=720]+bestaudio" --merge-output-format mp4 --embed-subs --sub-langs en --write-auto-subs "URL"`.
2. Extract audio separately: `yt-dlp -x --audio-format wav -o "talk-audio.%(ext)s" "URL"`.
3. Confirm both files exist and report their sizes and durations.

### Example 3: Subtitles only, as plain SRT

User prompt: "I only need the Arabic or English subtitles of this video as SRT files."

The agent will:

1. List what exists: `yt-dlp --list-subs "URL"`.
2. Run `yt-dlp --skip-download --write-subs --write-auto-subs --sub-langs "ar,en" --convert-subs srt -o "%(id)s.%(ext)s" "URL"`.
3. Report which language files were created.

### Example 4: "Build me a YouTube downloader app"

User prompt: "I want to build a desktop app that downloads YouTube videos. Which stack and how?"

The agent will:

1. Ask (or infer) the language/UI toolkit. Python: embed yt-dlp (4.2 to 4.10, reference code in 4.18). Other languages: sidecar binary (4.12).
2. Propose the flow in 4.7: probe, pick a preset, download, progress, open folder.
3. Include: engine updater (4.11), `--ignore-config`, preset-based options, cancel support, error mapping (3.6), ffmpeg + deno bundling (4.15), security (4.14), legal notice (4.16).
4. Provide code from 4.18 or 4.12 adapted to the chosen stack and a test plan from 4.20.

### Example 5: "It says Sign in to confirm you're not a bot"

The agent will:

1. Ask for the yt-dlp version; run or suggest `yt-dlp -U` (or `--update-to nightly`).
2. Check the JS runtime and `yt-dlp-ejs` (1.1) and retry.
3. Retry with `--extractor-args "youtube:player_client=mweb"` then `tv`.
4. Suggest a PO Token provider plugin (3.3), then `--cookies-from-browser` as a last resort with the account-risk warning.
5. If all fail, request the `-v` log (redacted) and check for a known issue.

## 5.10 Guidelines (summary)

- Always install ffmpeg (with ffprobe) alongside yt-dlp.
- Install a supported JavaScript runtime (deno recommended) for YouTube; without it formats go missing and downloads may fail.
- Use `--download-archive archive.txt` for playlists and channels.
- Apply rate limiting (`--limit-rate`, `--sleep-interval`) for batch downloads.
- Use `-S "res:1080"` or `-f "bestvideo[height<=1080]+bestaudio/best[height<=1080]"` as the default to avoid unnecessarily large 4K files.
- Keep yt-dlp updated; extractors break frequently.
- `-N` speeds up one download by fetching fragments in parallel; it does not download several videos at once.
- Quote URLs in shell commands (they contain `&` and `?`), and in programs pass them as arguments after `--`.
- Always pass `--ignore-config` from programs.
- Select formats by properties (height, codec, ext), never by hardcoded `format_id`.
- Never log cookies or tokens.
- Download only content you have the right to save.

---

# VERIFICATION STATUS (read before relying on a flag)

**Checked against current official docs, wiki or package pages (found while building this file):**

- External JavaScript runtime requirement since 2025.11.12; supported runtimes, minimum versions (Deno 2.3, Node 22, QuickJS 2023-12-9, Bun 1.2.11 and deprecated, max 1.3.14); `--js-runtimes`, `--no-js-runtimes`, `--remote-components ejs:npm|ejs:github`, `--no-remote-components`; `yt-dlp-ejs` bundling and `pip install -U yt-dlp-ejs`.
- PO Token guide content: which clients need GVS/player/subs tokens, Premium and HLS exceptions, content binding, `po_token` extractor argument syntax, `player_client` argument, plugin names and their options (`bgutil` HTTP/script args, `getpot-wpc` options, `rustypipe` provider).
- Python embedding API: `YoutubeDL`, `extract_info`, `download`, `download_with_info_file`, `sanitize_info`, `add_post_processor`, progress hooks and logger, custom `PostProcessor`, `POSTPROCESS_WHEN`, the warning that `extract_info` results are not guaranteed JSON serializable.
- CLI: `--update-to [CHANNEL]@[TAG]`, retries defaults (10 or infinite) and `--retry-sleep` syntax, `--break-on-existing`, `--skip-playlist-after-errors`, `--max-downloads`, `--impersonate` description, `--match-filters`, `--print`, `--paths`, `--concat-playlist`, `--wait-for-video`, `--parse-metadata`, `--replace-in-metadata`, `--progress-template` JSON pattern with `|0` defaults.

**Written from general knowledge of yt-dlp (stable for years, but not re-checked in this session; test before shipping):**

- Format selector operators and sort-field details, output-template flags (`B`, `D`, `U`, `S`, `l`, `q`), SponsorBlock category list and flags, `--download-sections` and `--force-keyframes-at-cuts`, `--hls-use-mpegts`, `--live-from-start`.
- Exit codes (2 and 101), exit code 100 on update, raising `DownloadCancelled` from a hook to cancel, the exact Python option names for `js_runtimes`/`remote_components`/`impersonate`, post-processor argument names (`FFmpegThumbnailsConvertor`, `SponsorBlock`, `ModifyChapters`).
- Browser cookie caveats on Windows, itag examples, YouTube codec/resolution availability, store-policy statements, and the specific error-message substrings in 3.6.
- The reference implementations in 4.12, 4.18 and 4.19 were not executed in this session (no network access in the sandbox). Run them against a test video before relying on them.

YouTube changes frequently. If a client name, flag or behavior here disagrees with `yt-dlp --help`, the wiki, or `help(yt_dlp.YoutubeDL)` on the installed version, trust the installed version.

# Metadata

- Source: terminal-skills (Content category) yt-dlp skill v1.1.0 (Oct 25, 2026), extended to 2.0.0 with Parts 2 to 5.
- Related skills: ffmpeg, audiowaveform, gallery-dl, sox, youtube-transcription.
- License: Apache-2.0
