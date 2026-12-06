# 22 — Security and privacy notes

HardPlayer downloads and plays arbitrary URLs and shells out to several
binaries. This chapter collects the guardrails that exist today and the
advice that comes with the features.

## URL validation (`youtube::normalize_and_validate_url`)
Every user-supplied URL (landing field, dialogs, batch files, CLI) is
normalized/validated before use:
- only `http://`/`https://` (bare YouTube hosts gain `https://`);
  `file:`, `data:`, `javascript:` and other schemes are rejected;
- embedded credentials (`user:pass@host`) are rejected, so secrets can’t
  ride along in a pasted link;
- control characters/newlines/NUL rejected;
- host must be non-empty with a dot;
- tracking parameters (`si`, `feature`, `pp`, `ab_channel`, `app`)
  stripped.
URLs are always passed to yt-dlp after a `--` separator, so a URL
beginning with `-` can’t be interpreted as a flag. The same normalization
feeds history/queue de-duplication (`clean_youtube_url`).

## Filename-template guard
User templates (`YtSettings.filename_template`, also validated before
saving in `Core::save_yt_settings`) must not contain absolute paths,
`..`, or NUL — `validate_filename_template` rejects them, preventing a
crafted settings file/paste from writing downloads outside the chosen
download directory. Playlist templates are composed internally, never
from user input.

## Secret handling in logs and errors
- `redact_secrets()` is applied to **every** yt-dlp-derived string that
  reaches the UI or a returned outcome (download failures store the raw
  text for the expandable log — redacted). It masks `Authorization:`/
  `Cookie:`/`Set-Cookie:` header lines and values of `sig=`,
  `signature=`, `token=`, `po_token=`, `key=`, `pass=`, `password=`.
- Smoke-test and update errors pass through the same redaction.
- mpv ytdl-hook lines are echoed to stderr (`[mpv:…]`) — terminal logs
  from a playback session can contain signed stream URLs; don’t paste
  full logs into public bug reports without trimming.

## Cookies, proxy, impersonation — user beware
The engine settings can use browser cookies (`--cookies-from-browser`)
or a `cookies.txt` file, a proxy URL, and player-client impersonation
clients. Notes baked into the UI and worth repeating:
- Cookies are *referenced*, never copied into HardPlayer’s files; the
  browser/file path is the only stored reference (`yt_settings.json`).
- Using personal-account cookies with automation can trigger account
  flags/bans — the settings tab warns about this. Prefer the managed
  yt-dlp, a JS runtime, and client rotation first; cookies are the last
  resort for genuinely-restricted public content.
- A proxy may embed credentials (`user:pass@host`) — unlike pasted URLs,
  those are stored verbatim in `yt_settings.json`; protect that file.
- `--ignore-config` is passed to yt-dlp and mpv runs with `config=no`:
  neither inherits ambient config files that might alter behavior.
  (The ytdl-hook path uses `ignore-config=` in raw options for the same
  reason.)

## Process execution hygiene
- yt-dlp/ffmpeg are spawned from an argv array (no shell), with the
  binary resolved to an absolute path (chapter 21).
- Download/conversion children are stopped gracefully (SIGTERM → 3s →
  SIGKILL) for pause/cancel; `.part` cleanup is confined to the
  configured temp/output directories and specific suffixes
  (`.part`, `.ytdl`, `.part-Frag*`) — it never recurses arbitrarily.
- The managed-binary installer verifies SHA-256 before executing
  anything, keeps a backup, smoke-tests, and rolls back on failure —
  the downloaded file is never run unverified.
- Archive files and history live under the user’s data dir only.

## Privacy characteristics
- No telemetry, no crash reporting, no update checks beyond the manual
  buttons in Setup & Update.
- Network activity: libmpv/yt-dlp requests to the media sites you open;
  the managed-binary install/update buttons contact GitHub releases.
- On-disk traces: chapter 18 lists them (history, resume keys — full
  URLs, settings including any proxy). Deleting
  `~/.config/hardplayer`, `~/.cache/hardplayer` and
  `~/.local/share/hardplayer` removes all of it (plus `archive.txt`).
- Downloads respect site terms/copyright — the Download tab carries the
  reminder; subtitle/download features assume you have the right to save
  the content.
