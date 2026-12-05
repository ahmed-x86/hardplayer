---
name: mpv-ytdlp-youtube
description: Commands, options and recipes for playing YouTube (and other sites) videos with mpv and yt-dlp - streaming, quality/format selection, audio-only, playlists, search, cookies, subtitles, piping, config files and troubleshooting. Use when the user wants to watch, stream, or download YouTube content from a terminal with mpv / yt-dlp.
---

# mpv + yt-dlp: playing YouTube from the terminal

## How they fit together
- mpv has a built-in hook (`ytdl_hook.lua`) that calls `yt-dlp` automatically for URLs from supported sites. No pipe is needed: `mpv URL` just works if `yt-dlp` is in `PATH`.
- The hook searches for an executable named `yt-dlp`, `yt-dlp_x86` or `youtube-dl` (in that order) unless `ytdl_path` is set.
- The hook runs roughly: `yt-dlp --no-warnings -J --flat-playlist --sub-format ass/srt/best --format bestvideo+bestaudio/best --all-subs --no-playlist -- URL`. mpv then plays the resulting video+audio streams.
- `ffmpeg` is required by yt-dlp for merging separate video and audio streams when downloading. Recent YouTube support also needs a JavaScript runtime (e.g. Node.js) in `PATH` for yt-dlp.

## Install (Arch Linux)
```bash
sudo pacman -S mpv yt-dlp ffmpeg nodejs
yt-dlp -U          # self-update (only for the standalone binary / release install)
```
Keep yt-dlp fresh: most "it stopped working" problems are an outdated yt-dlp. Other install methods: `pipx install yt-dlp`, or download the binary from the GitHub releases page into `/usr/local/bin` and `chmod a+rx`.

## 1. Basic playback with mpv
```bash
mpv "https://www.youtube.com/watch?v=VIDEO_ID"
mpv "https://youtu.be/VIDEO_ID"
mpv "https://www.youtube.com/playlist?list=PLAYLIST_ID"     # whole playlist
mpv --no-video "URL"                                        # audio only (no window)
mpv --force-window=immediate "URL"                          # open window right away
mpv --ytdl=no "URL"                                         # disable the yt-dlp hook
mpv "ytdl://VIDEO_ID_OR_URL"                                # force the hook for a URL
mpv --start=01:30 "URL"                                     # start at a time
mpv --loop-file=inf "URL"                                   # loop the video
mpv --volume=60 --speed=1.5 "URL"
mpv --fs "URL"                                              # fullscreen
```

### Quality / format selection in mpv (`--ytdl-format`)
`--ytdl-format` takes a yt-dlp format selector (same syntax as `yt-dlp -f`).
```bash
mpv --ytdl-format="bestvideo[height<=1080]+bestaudio/best[height<=1080]" URL
mpv --ytdl-format="bv*[height<=720]+ba/b[height<=720]" URL
mpv --ytdl-format="bestvideo[height<=?480]+bestaudio/best" URL
mpv --ytdl-format="bestvideo[vcodec^=avc1]+bestaudio/best" URL    # H.264 only (best HW decode compatibility)
mpv --ytdl-format="bestvideo[ext=mp4]+bestaudio[ext=m4a]/best[ext=mp4]/best" URL
mpv --ytdl-format=ba --no-video URL                               # audio only, best quality
mpv --ytdl-format=worst URL                                       # lowest quality, low bandwidth
mpv --ytdl-format=18 URL                                          # a specific format ID (360p mp4)
```

### Cookies / login (age-restricted, members-only, private, bot checks)
`--ytdl-raw-options` passes yt-dlp options in `key=value` form (without the leading `--`, separated by commas).
```bash
mpv --ytdl-raw-options=cookies-from-browser=firefox URL
mpv --ytdl-raw-options=cookies-from-browser=chrome URL
mpv --ytdl-raw-options=cookies=/path/to/cookies.txt URL
mpv --ytdl-raw-options=username=USER,password=PASS URL
mpv --ytdl-raw-options=cookies-from-browser=firefox,proxy=socks5://127.0.0.1:1080 URL
```
Notes:
- Firefox cookies are usually the easiest; Chrome cookies are encrypted with a keyring key (Flatpak Chrome: `--cookies-from-browser chrome:~/.var/app/com.google.Chrome/`).
- Export a cookies file once: `yt-dlp --cookies-from-browser chrome --cookies cookies.txt --skip-download https://www.youtube.com/`. That file contains cookies for ALL sites: protect it.

### Hook script options (`--script-opts=ytdl_hook-...`)
```bash
mpv --script-opts=ytdl_hook-ytdl_path=/home/USER/.local/bin/yt-dlp URL    # point to a specific yt-dlp
mpv --script-opts=ytdl_hook-use_manifests=yes URL                          # use DASH/HLS manifests (helps Twitch VODs)
mpv --script-opts=ytdl_hook-try_ytdl_first=yes URL                         # try yt-dlp before mpv's own demuxer
mpv --script-opts=ytdl_hook-all_formats=yes URL                            # expose all formats as tracks
```
Defaults seen in the hook source: `include` matches youtube.com / youtu.be / twitch.tv URLs, `try_ytdl_first=false`, `use_manifests=false`, `all_formats=false`, `thumbnails=none`, `ytdl_path=""`.
Same options can go in `~/.config/mpv/script-opts/ytdl_hook.conf` (e.g. `ytdl_path=/home/USER/.local/bin/yt-dlp`).
On Windows use double backslashes in Lua paths: `ytdl_path = "D:\\yt-dlp.exe"`.

### Search YouTube and play the result
```bash
mpv "ytdl://ytsearch:lofi hip hop"                 # first result
mpv "ytdl://ytsearch5:lofi hip hop"                # first 5 results as a playlist
mpv --no-video "ytdl://ytsearch10:arabic nasheed"
```

### Playlists
```bash
mpv "https://www.youtube.com/playlist?list=PLAYLIST_ID"
mpv --shuffle "PLAYLIST_URL"
mpv --playlist-start=5 "PLAYLIST_URL"              # start at the 6th item (0-based)
mpv --loop-playlist=inf "PLAYLIST_URL"
mpv --ytdl-raw-options=yes-playlist= "https://www.youtube.com/watch?v=ID&list=PLAYLIST_ID"   # play the whole list instead of only the one video
```
Inside mpv: `<` / `>` previous/next item, `Shift+Enter`/`Enter` navigate, `q` quit, `Space` pause, `f` fullscreen, `9`/`0` volume, `[` `]` speed, `j` cycle subtitles.

### Subtitles
```bash
mpv --slang=en,ar URL               # prefer English then Arabic subtitles (the hook fetches all subs)
mpv --sub-auto=fuzzy URL
mpv --ytdl-raw-options=write-auto-subs=,sub-langs=en URL   # include auto-generated captions
```

### Hardware decoding / output
```bash
mpv --hwdec=auto URL
mpv --vo=gpu URL                    # or --vo=gpu-next
mpv --hwdec=auto --ytdl-format="bv*[vcodec^=avc1][height<=1080]+ba/b" URL
```

## 2. Persistent configuration (`~/.config/mpv/mpv.conf`)
```ini
# yt-dlp integration
ytdl=yes
ytdl-format=bestvideo[height<=1080]+bestaudio/best[height<=1080]
ytdl-raw-options=cookies-from-browser=firefox

# rendering
hwdec=auto
vo=gpu

# screenshots
screenshot-directory=~/Pictures/mpv_screenshots/

# profiles you can call with: mpv --profile=yt720 URL
[yt720]
ytdl-format=bv*[height<=720]+ba/b[height<=720]

[audio-only]
no-video=
ytdl-format=bestaudio/best
```
Optional UI extras: `uosc` (modern UI) and `thumbfast` (seek thumbnails).

## 3. Piping yt-dlp into mpv (alternative to the built-in hook)
```bash
yt-dlp -o - "URL" | mpv -                          # stream to stdout, mpv reads stdin
yt-dlp -f b -o - "URL" | mpv -                      # best single combined format: safest for piping
# Avoid "bv+ba" when piping: separate streams must be merged by ffmpeg, which is unreliable on a pipe.
mpv "$(yt-dlp -g -f b "URL")"                       # print direct stream URL (-g) and give it to mpv
```
Piping gives no seeking. Prefer plain `mpv URL` whenever possible.

## 4. yt-dlp command reference

### Inspect
```bash
yt-dlp -F URL                  # list formats (IDs, resolution, codecs, size)
yt-dlp -j URL                  # JSON metadata for one video
yt-dlp -J URL                  # JSON for the whole playlist
yt-dlp --print "%(title)s - %(uploader)s" URL
yt-dlp --list-subs URL         # available subtitles
yt-dlp --list-extractors       # supported sites
yt-dlp --version
yt-dlp --verbose URL           # debug output
```

### Format selection (`-f`)
Selectors: `b`/`best` (best combined audio+video), `bv`/`bestvideo` (video only), `ba`/`bestaudio` (audio only), `b*`, `bv*`, `ba*` (formats that contain video/audio, may include both), `worst`, `wv`, `wa`, a file extension (`mp4`, `webm`, `m4a`), or a format ID from `-F`.
Operators: `+` merge (needs ffmpeg), `/` fallback in order of preference, `,` download several separately, `[...]` filters, `( )` grouping.
```bash
yt-dlp URL                                         # default: bv*+ba/b
yt-dlp -f "bv*+ba/b" URL
yt-dlp -f 22/17/18 URL                             # try ID 22, then 17, then 18
yt-dlp -f 137+140 URL                              # explicit video ID + audio ID
yt-dlp -f "bestvideo[height<=1080]+bestaudio/best" URL
yt-dlp -f "bestvideo[height=720]+bestaudio" URL
yt-dlp -f "bestvideo[height>=720]+bestaudio/best" URL
yt-dlp -f "bestvideo[ext=mp4]+bestaudio[ext=m4a]/best[ext=mp4]/best" URL
yt-dlp -f "bestvideo[vcodec^=avc1]+bestaudio[acodec^=mp4a]/best[ext=mp4]" --merge-output-format mp4 URL   # max compatibility H.264/AAC
yt-dlp -f "bestvideo[vcodec!=h265]+bestaudio" URL  # exclude a codec
yt-dlp -f "best[filesize<50M]" URL                 # size limit
yt-dlp -f "bestvideo,bestaudio" -o "%(title)s.f%(format_id)s.%(ext)s" URL   # two separate files
yt-dlp -f - URL                                    # choose a format interactively
yt-dlp --max-filesize 100M URL
```
Sorting instead of filtering (`-S`):
```bash
yt-dlp -S "res:1080" URL            # best up to 1080p
yt-dlp -S "res:480" URL             # save bandwidth
yt-dlp -S "+size" URL               # smallest file
yt-dlp -S "res,fps,vcodec:h264" URL
```

### Audio extraction (needs ffmpeg)
```bash
yt-dlp -x URL                                   # extract audio
yt-dlp -x -f bestaudio URL
yt-dlp -x --audio-format mp3 URL
yt-dlp -x --audio-format mp3 --audio-quality 0 URL
yt-dlp -x --audio-format m4a --embed-thumbnail --add-metadata URL
yt-dlp --preset-alias mp3 URL                   # preset aliases: mp3, mp4 (newer versions)
```

### Output naming and location (`-o`)
```bash
yt-dlp -o "~/Videos/%(title)s.%(ext)s" URL
yt-dlp -o "%(upload_date>%Y%m%d)s - %(title)s.%(ext)s" URL
yt-dlp -o "%(playlist)s/%(playlist_index)02d - %(title)s.%(ext)s" PLAYLIST_URL
yt-dlp -o "%(channel)s/%(title)s [%(id)s].%(ext)s" URL
yt-dlp -P ~/Videos URL                          # target directory
yt-dlp --restrict-filenames URL
yt-dlp --merge-output-format mkv URL            # container for merged result (mp4, mkv, webm, mov)
```
Default template: `%(title)s [%(id)s].%(ext)s`.

### Playlists and channels
```bash
yt-dlp PLAYLIST_URL
yt-dlp --no-playlist "https://www.youtube.com/watch?v=ID&list=PL..."   # only the single video
yt-dlp --yes-playlist URL
yt-dlp --playlist-items 1-5,8 PLAYLIST_URL
yt-dlp --playlist-start 3 --playlist-end 10 PLAYLIST_URL
yt-dlp --playlist-reverse PLAYLIST_URL
yt-dlp --flat-playlist --print "%(id)s %(title)s" PLAYLIST_URL          # list only, no download
yt-dlp --download-archive archive.txt PLAYLIST_URL                      # skip already-downloaded items
yt-dlp -I 1:5 PLAYLIST_URL                                              # short form of --playlist-items
yt-dlp --dateafter 20240101 CHANNEL_URL
```

### Search
```bash
yt-dlp "ytsearch5:query" --flat-playlist --print "%(id)s | %(title)s"
yt-dlp "ytsearch1:query"                                  # download first match
yt-dlp "ytsearchdate5:query"                              # newest first
```

### Subtitles, metadata, thumbnails
```bash
yt-dlp --write-subs --sub-langs en,ar URL
yt-dlp --write-subs --write-auto-subs --sub-langs all URL
yt-dlp --embed-subs --sub-langs en URL
yt-dlp --convert-subs srt URL
yt-dlp --embed-metadata --embed-thumbnail URL
yt-dlp --write-thumbnail URL
yt-dlp --add-metadata URL
yt-dlp --write-comments URL
yt-dlp --write-description --write-info-json URL
```

### Cookies / authentication
```bash
yt-dlp --cookies-from-browser firefox URL
yt-dlp --cookies-from-browser chrome URL
yt-dlp --cookies-from-browser chrome --cookies cookies.txt --skip-download URL   # export cookies file
yt-dlp --cookies cookies.txt URL
yt-dlp --netrc URL                       # credentials from ~/.netrc
yt-dlp -u USER -p PASS URL
```

### Network / speed
```bash
yt-dlp --proxy socks5://127.0.0.1:1080 URL
yt-dlp -r 2M URL                                         # rate limit
yt-dlp -N 4 URL                                          # concurrent fragments
yt-dlp --downloader aria2c --downloader-args "aria2c:-x 16 -k 1M" URL
yt-dlp --geo-bypass URL
yt-dlp --retries 10 --fragment-retries 10 URL
```

### SponsorBlock
```bash
yt-dlp --sponsorblock-mark all URL
yt-dlp --sponsorblock-remove sponsor,selfpromo URL
```

### Live streams and sections
```bash
yt-dlp --live-from-start URL
yt-dlp --download-sections "*10:15-12:00" URL
yt-dlp --download-sections "*10:15-inf" URL
```

### Config file (`~/.config/yt-dlp/config`)
```
# preferred quality
-f bestvideo[height<=?1080]+bestaudio/best
# save location
-o ~/Videos/%(title)s.%(ext)s
--embed-metadata
--embed-thumbnail
--merge-output-format mkv
```
Use another file with `--config-locations PATH`; skip all configs with `--ignore-config`.

## 5. Troubleshooting checklist
1. Update yt-dlp first (`yt-dlp -U`, `pipx upgrade yt-dlp`, or `sudo pacman -Syu`). If the packaged version is stale, install the nightly/master build: `pipx install https://github.com/yt-dlp/yt-dlp/archive/master.tar.gz`.
2. Make sure mpv uses the yt-dlp you think it does: `which yt-dlp; whereis yt-dlp`, then force it with `--script-opts=ytdl_hook-ytdl_path=/full/path/yt-dlp`. Flatpak/Snap mpv may not see your `~/.local/bin` yt-dlp.
3. Get a log: `mpv -v --no-config URL` (look for lines starting with `[ytdl_hook]`).
4. Test a simple format to isolate the problem: `mpv --no-config --ytdl-format=ba URL` or `--ytdl-format=18`.
5. Test yt-dlp alone: `yt-dlp -F URL` and `yt-dlp -v URL`.
6. Errors such as "Sign in to confirm you are not a bot", age restriction or private videos: pass cookies (`--ytdl-raw-options=cookies-from-browser=firefox`).
7. Missing formats or "n challenge" problems: install a JS runtime (`nodejs`) and update yt-dlp.
8. `ModuleNotFoundError: No module named 'yt_dlp'` in `[ytdl_hook]`: the yt-dlp wrapper points at a broken Python env; reinstall it (pipx) or use the standalone binary.
9. "EDL" / fragment errors with DASH formats after a yt-dlp update: update both mpv and yt-dlp; as a workaround use a simpler format (`--ytdl-format=18` or `b`) or `--script-opts=ytdl_hook-use_manifests=yes`.
10. "youtube-dl failed: not found or not enough permissions": the executable is not in PATH or not executable (`chmod a+rx`).
11. Unsupported URL from a site: update yt-dlp; the site may need a newer extractor.
12. Too slow or stutter: lower the resolution (`height<=720`), use H.264 (`vcodec^=avc1`) with `--hwdec=auto`.

## 6. Quick recipes for an AI assistant
- "Play this YouTube link": `mpv "URL"`.
- "Play in 720p": `mpv --ytdl-format="bv*[height<=720]+ba/b[height<=720]" "URL"`.
- "Only audio": `mpv --no-video --ytdl-format=bestaudio "URL"`.
- "Search and play": `mpv "ytdl://ytsearch1:QUERY"`.
- "Play a playlist shuffled": `mpv --shuffle "PLAYLIST_URL"`.
- "Needs login": add `--ytdl-raw-options=cookies-from-browser=firefox`.
- "Download best mp4": `yt-dlp -f "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/b" "URL"`.
- "Download mp3": `yt-dlp -x --audio-format mp3 "URL"`.
- "List formats": `yt-dlp -F "URL"`.
- Always quote URLs (they contain `&` and `?`), and tell the user when a command needs ffmpeg, cookies, or a JS runtime.

## Sources
- yt-dlp README and format selection docs: https://github.com/yt-dlp/yt-dlp#format-selection
- yt-dlp FAQ wiki (cookies, piping to players): https://github.com/yt-dlp/yt-dlp/wiki/FAQ
- Arch Wiki yt-dlp page: https://wiki.archlinux.org/title/Yt-dlp
- mpv `ytdl_hook.lua` source (Debian sources): https://sources.debian.org/src/mpv/0.41.0-2/player/lua/ytdl_hook.lua
- mpv manual (`--ytdl`, `--ytdl-format`, `--ytdl-raw-options`): https://mpv.io/manual/stable/
- yt-x project (mpv.conf tips): https://github.com/harilvfs/yt-x
