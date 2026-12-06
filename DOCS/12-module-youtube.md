# 12 — Module `youtube` (`src/youtube.rs`) — the yt-dlp engine

The largest module (≈2 700 lines incl. tests). It is a **stateless
engine**: every function takes plain data (URL, `YtSettings`,
`DownloadRequest`) and returns owned results. Concurrency policy lives in
`yt_manager.rs`; UI vocabulary lives in `app.rs`.

Contents, top to bottom:

1. constants & core types
2. `YtSettings` (load/save + mpv raw-options builder)
3. binary resolution, engine-capability probing, JS-runtime detection
4. setup diagnostics, yt-dlp update, managed-binary install/remove
5. URL validation/normalization/classification
6. command-building helpers + secret redaction + error classification
7. search / playlist / info / subtitles fetching and parsing
8. quality extraction + `probe_url`
9. subtitle download + auto-caption de-duplication
10. format selectors + `build_download_args`
11. machine-line progress parser + process lifecycle + `run_download`
12. legacy `download()` wrapper + unit tests

## Constants & types

- `DEFAULT_TEMPLATE = "%(title).150B [%(id)s].%(ext)s"`,
  `SMOKE_TEST_URL` (a stable reference video used by diagnostics).
- Control codes shared with the queue manager: `CONTROL_NONE=0`,
  `CONTROL_PAUSE=1`, `CONTROL_CANCEL_KEEP=2`, `CONTROL_CANCEL_DELETE=3`
  (an `AtomicU8` per job).
- `CLIENT_FALLBACKS = [None, mweb, tv, web_safari, android_vr]` — the
  player-client rotation for `auto` mode.
- `UrlKind`: `SingleVideo, Playlist, VideoInPlaylist, Channel, Live,
  OtherSupported`.
- `YtVideo { id, title, url, uploader, duration }`,
  `SubtitleTrack { code, name, auto }` (auto codes are prefixed `auto-`),
  `QualityChoice { id, label, approx_bytes, has_h264 }`.
- `ProbeInfo` — everything one `-J` metadata fetch yields: title,
  uploader, id, duration, `is_live`/`live_status`, playlist flag+count+
  entries, chapters count, subtitle tracks, quality choices.
- `DownloadRequest` — the full download form (mirrors
  `build_request_from_ui` in app.rs; see that chapter for the field list)
  with a sane `Default`.
- `DownloadProgress { progress, downloaded/total_bytes, speed_bps,
  eta_secs, frag_index/count, status_line }` — emitted by `run_download`.
- `DownloadOutcome { final_path, all_paths, log }`,
  `DownloadFailure::{Paused, Canceled, Error{friendly, raw,
  client_dependent}}`.
- `SetupReport` + `format_summary()` — `[OK]/[WARN]/[MISSING]` lines for
  the Setup tab.
- `ParsedLine::{Download, PostProcess, FinalFile}` — machine progress
  protocol (below).

## `YtSettings`

26 fields (player client, JS runtime, cookies mode/browser/file, proxy,
rate limit, `-N` fragments, concurrent jobs, retries, SponsorBlock
mode/categories, subtitle langs/embed, audio format/quality, H.264 compat,
filename template, archive, restrict-filenames, delete-part-on-cancel,
update channel, aria2, impersonate, remote-EJS). Defaults are conservative
(`sub-langs=en,ar`, fragments 4, jobs 2, retries 10, template = default).

- `load()` — reads `~/.config/hardplayer/yt_settings.json` field-by-field
  with clamps (fragments 1–16, jobs 1–3, retries 1–100); an invalid stored
  filename template is dropped back to the default. Missing/corrupt file
  → `default()`.
- `save()` — writes the same JSON (pretty-printed, parent dirs created).
- `settings_path()`, `archive_path()` (`…/data/hardplayer/archive.txt`),
  `temp_dir()` (`$TMPDIR/hardplayer_yt_tmp`).
- `mpv_ytdl_raw_options()` — builds the `key=value,…` string for mpv’s
  `ytdl-raw-options` so *streaming* uses the same cookies/proxy/client/
  JS-runtime choices as downloads. Values containing list syntax are
  escaped with `mpv_kv()` (`%<byte-len>%<value>`); capability-unknown
  flags are omitted (an unknown flag aborts yt-dlp inside mpv silently).
- `mpv_kv(key, value)` — the escaping helper (also used for
  `script-opts` yt-dlp path).

## Binary resolution & capability probing

- `managed_ytdlp_path()` = `data_dir()/bin/yt-dlp`;
  `is_managed_ytdlp()` checks file + exec bit.
- `ytdlp_bin()` — managed copy if installed, else the first `yt-dlp` in
  `PATH`, then `~/.local/bin`, `~/bin`, `/usr/local/bin`, `/usr/bin`,
  `/bin` (absolute resolution matters: GUI launchers often lack
  `~/.local/bin`), else the bare name `"yt-dlp"`.
- `engine_caps()` (cached per binary path in a static `Mutex`, invalidated
  on update/install via `invalidate_engine_caps()`): probes `--version`
  and `--help` for `--js-runtimes`, `--remote-components`,
  `--impersonate`; detects EJS availability and the local JS runtime.
  `EngineCaps { version, has_js_runtimes, has_remote_components,
  has_impersonate, ejs_available, detected_js }`.
- `engine_flags(settings, caps)` — translates settings into only the
  flags this yt-dlp understands: explicit JS runtime (with
  `--no-js-runtimes` guard), `auto` → the locally detected non-Deno
  runtime when present (yt-dlp defaults to Deno only; Node/Bun/QuickJS
  machines otherwise fail challenges), and `--remote-components
  ejs:github` when remote-EJS is on and EJS isn’t local.
- `detect_js_runtime()` — tries `deno`, `node`, `qjs` (→ `quickjs`),
  `bun`; returns `(name, version-line)`.
- `is_ejs_available()` — true for managed binaries (bundled solver), else
  `python3 -c "import yt_dlp_ejs"` probe.

Shared command helpers:
- `base_ytdlp_args()` = `--ignore-config --no-colors --encoding utf-8
  --no-warnings` (used by *every* invocation in the module).
- `append_network_auth_args(args, settings, client_override)` — proxy,
  cookies (browser/file), `--extractor-args youtube:player_client=…`,
  then JS-runtime flags. The `client_override` is how fallback rotation
  forces a client per attempt.
- URL arguments are always passed after a `--` separator.

## Setup, update, managed binary

- `check_setup(run_smoke, settings) -> SetupReport` — versions of yt-dlp
  (resolved path), ffmpeg, ffprobe, JS runtime, EJS, aria2c; optional
  live smoke test.
- `run_smoke_test(bin, settings)` — `-J --skip-download` on
  `SMOKE_TEST_URL` with the engine’s JS flags; returns the video title or
  a redacted first error line.
- `update_ytdlp(channel, settings)` — runs `yt-dlp --ignore-config
  --update-to <stable|nightly>`; detects package-manager-managed installs
  (“installed via …/package manager/permission denied”) and returns
  guidance instead of a cryptic failure; treats exit 100 as the known
  “already latest” style outcome; invalidates caps, re-reads version,
  and smoke-tests — reporting `before -> after`.
- `install_managed_ytdlp(channel, settings)` — downloads `yt-dlp_linux`
  + `SHA2-256SUMS` from the official GitHub release (stable:
  `yt-dlp/yt-dlp`; nightly: `yt-dlp/yt-dlp-nightly-builds`) with `curl
  -fsSL`, verifies with `sha256sum -c --ignore-missing`, chmods 755,
  keeps a `.bak` of the previous binary, renames into place, smoke-tests,
  and **rolls back** on failure. `remove_managed_ytdlp()` deletes the
  managed copy (system yt-dlp takes over again).

## URL handling

- `is_url` — `http(s)://` or bare YouTube hosts; `is_youtube` — contains
  `youtube.com`/`youtu.be`.
- `normalize_and_validate_url(raw)` — trims; rejects newlines/NUL;
  scheme must be http/https (`javascript:`/`data:`/`file:` and any other
  scheme rejected); bare YouTube hosts get `https://`; host must be
  non-empty and contain a dot; **embedded credentials (`user:pass@`)
  rejected**; tracking params stripped (`si, feature, pp, ab_channel,
  app`) preserving fragments.
- `classify_url()` — Channel (`/@`, `/channel/`, `/c/`, `/user/`,
  trailing `/videos|shorts|streams|playlists`), VideoInPlaylist
  (video id + `list=`), Playlist, Live (`/live/`), SingleVideo,
  OtherSupported (non-YouTube).
- `clean_youtube_url()` — reduces any YouTube URL to
  `https://www.youtube.com/watch?v=<id>` (music keeps its host) for
  playback/dedup/history keys.
- `has_video_id()`, `is_playlist()` (`list=` or `playlist?`),
  `parse_batch_urls(text)` — line-wise valid+normalized URLs, `#`/`;`
  comments skipped, order-preserving de-dup.

## Fetching metadata

All fetchers run yt-dlp with `--dump-json` and parse JSON (never scrape):

- `search`/`search_with(query, count, newest, settings)` —
  `ytsearch<count>:` or `ytsearchdate<count>:` with `--flat-playlist
  --ignore-errors`; JSON lines → `YtVideo`s (deleted/private titles
  dropped; bare ids expanded to watch URLs). Errors classified.
- `fetch_playlist_with(url, settings)` — flat entries list.
- `fetch_first_video(url)` — `--playlist-items 1`, first entry’s URL.
- `fetch_info(url)` — full `-J` for one video (no playlist).
- `extract_subtitle_tracks(info)` — `subtitles` (manual) +
  `automatic_captions` (auto, `auto-` prefixed), `live_chat` excluded,
  sorted by name.
- `fetch_subtitles(url)` = fetch_info + extract.
- `extract_quality_choices(info)` — groups `formats` by height ≥144
  (storyboards `mhtml` skipped), tracking max size per height (video-only
  formats add the best audio-only size) and any-H.264; emits `best`,
  per-height (`1080p`, `1440p (2K)`, `2160p (4K)`, …) descending, then
  `audio`. Falls back to `default_quality_choices()` when no formats.
- `probe_url(raw, settings, allow_playlist)` — `-J --skip-download`,
  playlist mode when allowed and classified so; tries client fallbacks
  only for `client_dependent` errors; returns `ProbeInfo` (qualities are
  the static defaults for playlists).

## Subtitles download

- `download_subtitle(url, code)` — `code` may be `auto-<lang>`; downloads
  with `--convert-subs srt` to `$TMPDIR/hardplayer_subs/sub_<pid>_<lang>…`
  and returns whichever of srt/vtt/ass/lrc/json3 appears.
- `deduplicate_srt(srt)` — removes consecutive duplicate text lines
  (rolling auto-captions repeat the previous cue), applied to auto SRTs.

## Format selection & download arguments

- `format_for(quality)` — playback selector for mpv’s `ytdl-format`
  (`bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b` style, `ba/b` for
  audio, `bv*+ba/b` for best).
- `build_format_selector(quality, compat_h264)` — download selector;
  compat mode prefers `avc1` video + `m4a` audio / mp4 mux, then relaxes
  step by step.
- `validate_filename_template(tpl)` — rejects absolute paths, `..`, NUL
  (path-traversal guard); empty → default template.
- `sanitize_sub_langs(raw)` — trims/joins; empty → `en,ar`; `all` gains
  `-live_chat` exclusion if absent.
- `build_download_args(req, settings, client_override)` — assembles the
  full argv:
  - base args + `--quiet --progress --newline --progress-delta 0.2`,
    two `--progress-template`s (download `PROG|…` and postprocess
    `PP|…`, fields: status, downloaded, total|estimate, speed, eta,
    fragment index/count), `--print after_move:FILE|%(filepath)s`;
  - `-c -R <retries> --fragment-retries <retries> --retry-sleep exp=1:30
    -N <fragments>`, `-P home:<output> -P temp:<temp>`, `-o <template>`
    (playlist downloads prepend `%(playlist_title).80B/%(playlist_index)03d -`);
  - `--restrict-filenames` or `--windows-filenames`;
  - audio-only: `-f ba/b -x [--audio-format/--audio-quality]`;
    video: `-f <selector> [--merge-output-format <container>]`;
  - subs (video only): `--write-subs --write-auto-subs --sub-langs …
    --convert-subs srt [--embed-subs]`; thumbnail/chapters/metadata/
    info-json/split-chapters flags;
  - SponsorBlock `--sponsorblock-mark|remove <cats>`;
  - clip: `--download-sections *<range>` (leading `*` added for ranges)
    + `--force-keyframes-at-cuts` when exact;
  - playlist: `--yes-playlist --ignore-errors [--playlist-items …]` else
    `--no-playlist`; live flags (`--live-from-start`, `--wait-for-video
    <secs>`, `--hls-use-mpegts`);
  - archive (`--download-archive`), `--limit-rate`;
  - aria2c external downloader (`-x 8 -k 1M`) when enabled *and* present;
  - network/auth args; `--`; normalized URL.

## Machine progress & `run_download`

`parse_machine_line()` parses the three template prefixes into
`ParsedLine`. `run_download(req, settings, control, child_slot,
client_force, on_progress)`:

1. Validates output dir exists; creates temp dir.
2. Client attempts: forced client only, else `CLIENT_FALLBACKS` when
   setting is `auto`, else a single default attempt.
3. Per attempt: check control flag (pause/cancel → outcomes; cancel-delete
   also cleans `.part`/`.ytdl`/`part-Frag` files in temp+output via
   `cleanup_partial_files`), emit “Retrying with client …” progress,
   build args, spawn yt-dlp with piped stdout/stderr, store the child in
   `child_slot`.
4. **stderr is drained on a helper thread** — reading stdout alone can
   deadlock when the stderr pipe fills; the helper collects it for the log.
5. stdout lines → progress events: download %/sizes/speed/ETA/fragments
   (stream-finished → “finalizing”), postprocessor labels mapped to
   friendly text (Merger → “Merging video & audio…”, FFmpegExtractAudio,
   EmbedThumbnail, FFmpegMetadata, FFmpegEmbedSubtitle, MoveFiles,
   SponsorBlock/ModifyChapters), `FILE|` paths collected. Non-matching
   lines accumulate into the log. Control flag is re-checked per line.
6. Join stderr, wait for the child, re-check control (pause/cancel win
   over the exit status).
7. Success = exit ok and (a final file was reported or stderr has no
   ERROR): final path = newest existing reported file, else the most
   recently modified file in the output dir (covers archive-skips);
   absence → friendly error. Failure → `classify_error(stderr)`; loop to
   the next client only when `client_dependent` and attempts remain.
8. All returned logs/errors are `redact_secrets()`-filtered.

`stop_child_gracefully(child_slot)` — SIGTERM via `kill -TERM <pid>`,
poll `try_wait` for up to 3s, then `Child::kill` (SIGKILL). Used by the
queue manager for pause/cancel so `.part` files stay resumable.

## Error classification & redaction

`classify_error(raw) -> (friendly, client_dependent)` maps yt-dlp stderr
to actionable messages: bot check (client-dependent), age-restricted,
private, unavailable, geo-block, not-yet-premiered, members-only, 403
(client-dependent), 429 (suggest fewer fragments/limit), unknown-option
(yt-dlp too old → managed binary), JS-challenge failures, format
unavailable (client-dependent), ffmpeg missing, no JS runtime, PO-token
(client-dependent), fragment/network errors; fallback = last ERROR line,
redacted.

`redact_secrets(text)` — replaces whole `Authorization:`/`Cookie:`/
`Set-Cookie:` lines with `[REDACTED HEADER]` and masks values of
`sig=, signature=, token=, po_token=, key=, pass=, password=` up to the
next delimiter.

## Legacy wrapper & tests

`Canceller` + `download(url, quality, options, out_dir, cancel, slot,
progress)` wrap `run_download` with an older bool-cancel API (currently
unused by the app — the queue manager is the live path; kept for
compatibility).

Unit tests (`#[cfg(test)]`, run with `cargo test`) cover: URL validation
(schemes/tracking/credentials), classification variants, format-selector
fallbacks, template traversal rejection, sub-langs `all` handling,
download-args security/template content, machine-line parsing, error
classifier mappings, secret redaction, quality-choice filtering
(storyboards), and SRT de-duplication.
