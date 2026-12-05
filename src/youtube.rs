//! YouTube and multi-site media engine backed by the `yt-dlp` binary.
//!
//! Covers URL validation/normalization, JS runtime & setup diagnostics,
//! metadata probing, format & post-processing selection, machine-readable
//! progress streaming (without pipe deadlocks), client fallbacks, error
//! mapping, secret redaction, and engine updates.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config;

pub const DEFAULT_TEMPLATE: &str = "%(title).150B [%(id)s].%(ext)s";
pub const SMOKE_TEST_URL: &str = "https://www.youtube.com/watch?v=BaW_jenozKc";

pub const CONTROL_NONE: u8 = 0;
pub const CONTROL_PAUSE: u8 = 1;
pub const CONTROL_CANCEL_KEEP: u8 = 2;
pub const CONTROL_CANCEL_DELETE: u8 = 3;

const CLIENT_FALLBACKS: &[Option<&str>] = &[
    None,
    Some("mweb"),
    Some("tv"),
    Some("web_safari"),
    Some("android_vr"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlKind {
    SingleVideo,
    Playlist,
    VideoInPlaylist,
    Channel,
    Live,
    OtherSupported,
}

#[derive(Debug, Clone)]
pub struct YtVideo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub uploader: String,
    pub duration: f64,
}

#[derive(Debug, Clone)]
pub struct SubtitleTrack {
    pub code: String,
    pub name: String,
    pub auto: bool,
}

#[derive(Debug, Clone)]
pub struct QualityChoice {
    pub id: String,
    pub label: String,
    pub approx_bytes: u64,
    pub has_h264: bool,
}

#[derive(Debug, Clone)]
pub struct ProbeInfo {
    pub url: String,
    pub id: String,
    pub playlist_title: String,
    pub title: String,
    pub uploader: String,
    pub duration: f64,
    pub is_live: bool,
    pub live_status: String,
    pub is_playlist: bool,
    pub playlist_count: usize,
    pub qualities: Vec<QualityChoice>,
    pub subtitle_langs: Vec<SubtitleTrack>,
    pub chapters_count: usize,
    pub entries: Vec<YtVideo>,
}

#[derive(Debug, Clone)]
pub struct YtSettings {
    pub compat_h264: bool,
    pub audio_format: String,
    pub audio_quality: String,
    pub sub_langs: String,
    pub embed_subs: bool,
    pub sponsorblock_mode: String,
    pub sponsorblock_cats: String,
    pub rate_limit: String,
    pub concurrent_fragments: u8,
    pub concurrent_jobs: u8,
    pub retries: u32,
    pub proxy: String,
    pub cookies_mode: String,
    pub cookies_browser: String,
    pub cookies_file: String,
    pub player_client: String,
    pub js_runtime: String,
    pub remote_ejs: bool,
    pub impersonate: bool,
    pub restrict_filenames: bool,
    pub use_archive: bool,
    pub delete_part_on_cancel: bool,
    pub filename_template: String,
    pub update_channel: String,
    pub use_aria2: bool,
}

impl Default for YtSettings {
    fn default() -> Self {
        Self {
            compat_h264: false,
            audio_format: "mp3".to_owned(),
            audio_quality: "192K".to_owned(),
            sub_langs: "en,ar".to_owned(),
            embed_subs: true,
            sponsorblock_mode: "off".to_owned(),
            sponsorblock_cats: "sponsor,selfpromo,intro,outro".to_owned(),
            rate_limit: String::new(),
            concurrent_fragments: 4,
            concurrent_jobs: 2,
            retries: 10,
            proxy: String::new(),
            cookies_mode: "none".to_owned(),
            cookies_browser: "firefox".to_owned(),
            cookies_file: String::new(),
            player_client: "auto".to_owned(),
            js_runtime: "auto".to_owned(),
            remote_ejs: true,
            impersonate: false,
            restrict_filenames: false,
            use_archive: false,
            delete_part_on_cancel: true,
            filename_template: DEFAULT_TEMPLATE.to_owned(),
            update_channel: "stable".to_owned(),
            use_aria2: false,
        }
    }
}

impl YtSettings {
    pub fn settings_path() -> PathBuf {
        config::config_dir().join("yt_settings.json")
    }

    pub fn archive_path() -> PathBuf {
        config::data_dir().join("archive.txt")
    }

    pub fn temp_dir() -> PathBuf {
        std::env::temp_dir().join("hardplayer_yt_tmp")
    }

    pub fn load() -> Self {
        let Ok(text) = fs::read_to_string(Self::settings_path()) else {
            return Self::default();
        };
        let Ok(val) = serde_json::from_str::<Value>(&text) else {
            return Self::default();
        };
        let mut s = Self::default();
        if let Some(v) = val.get("compat_h264").and_then(Value::as_bool) {
            s.compat_h264 = v;
        }
        if let Some(v) = val.get("audio_format").and_then(Value::as_str) {
            s.audio_format = v.to_owned();
        }
        if let Some(v) = val.get("audio_quality").and_then(Value::as_str) {
            s.audio_quality = v.to_owned();
        }
        if let Some(v) = val.get("sub_langs").and_then(Value::as_str) {
            s.sub_langs = v.to_owned();
        }
        if let Some(v) = val.get("embed_subs").and_then(Value::as_bool) {
            s.embed_subs = v;
        }
        if let Some(v) = val.get("sponsorblock_mode").and_then(Value::as_str) {
            s.sponsorblock_mode = v.to_owned();
        }
        if let Some(v) = val.get("sponsorblock_cats").and_then(Value::as_str) {
            s.sponsorblock_cats = v.to_owned();
        }
        if let Some(v) = val.get("rate_limit").and_then(Value::as_str) {
            s.rate_limit = v.to_owned();
        }
        if let Some(v) = val.get("concurrent_fragments").and_then(Value::as_u64) {
            s.concurrent_fragments = (v as u8).clamp(1, 16);
        }
        if let Some(v) = val.get("concurrent_jobs").and_then(Value::as_u64) {
            s.concurrent_jobs = (v as u8).clamp(1, 3);
        }
        if let Some(v) = val.get("retries").and_then(Value::as_u64) {
            s.retries = (v as u32).clamp(1, 100);
        }
        if let Some(v) = val.get("proxy").and_then(Value::as_str) {
            s.proxy = v.to_owned();
        }
        if let Some(v) = val.get("cookies_mode").and_then(Value::as_str) {
            s.cookies_mode = v.to_owned();
        }
        if let Some(v) = val.get("cookies_browser").and_then(Value::as_str) {
            s.cookies_browser = v.to_owned();
        }
        if let Some(v) = val.get("cookies_file").and_then(Value::as_str) {
            s.cookies_file = v.to_owned();
        }
        if let Some(v) = val.get("player_client").and_then(Value::as_str) {
            s.player_client = v.to_owned();
        }
        if let Some(v) = val.get("js_runtime").and_then(Value::as_str) {
            s.js_runtime = v.to_owned();
        }
        if let Some(v) = val.get("remote_ejs").and_then(Value::as_bool) {
            s.remote_ejs = v;
        }
        if let Some(v) = val.get("impersonate").and_then(Value::as_bool) {
            s.impersonate = v;
        }
        if let Some(v) = val.get("restrict_filenames").and_then(Value::as_bool) {
            s.restrict_filenames = v;
        }
        if let Some(v) = val.get("use_archive").and_then(Value::as_bool) {
            s.use_archive = v;
        }
        if let Some(v) = val.get("delete_part_on_cancel").and_then(Value::as_bool) {
            s.delete_part_on_cancel = v;
        }
        if let Some(v) = val.get("filename_template").and_then(Value::as_str) {
            if validate_filename_template(v).is_ok() {
                s.filename_template = v.to_owned();
            }
        }
        if let Some(v) = val.get("update_channel").and_then(Value::as_str) {
            s.update_channel = v.to_owned();
        }
        if let Some(v) = val.get("use_aria2").and_then(Value::as_bool) {
            s.use_aria2 = v;
        }
        s
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::settings_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let val = json!({
            "compat_h264": self.compat_h264,
            "audio_format": self.audio_format,
            "audio_quality": self.audio_quality,
            "sub_langs": self.sub_langs,
            "embed_subs": self.embed_subs,
            "sponsorblock_mode": self.sponsorblock_mode,
            "sponsorblock_cats": self.sponsorblock_cats,
            "rate_limit": self.rate_limit,
            "concurrent_fragments": self.concurrent_fragments,
            "concurrent_jobs": self.concurrent_jobs,
            "retries": self.retries,
            "proxy": self.proxy,
            "cookies_mode": self.cookies_mode,
            "cookies_browser": self.cookies_browser,
            "cookies_file": self.cookies_file,
            "player_client": self.player_client,
            "js_runtime": self.js_runtime,
            "remote_ejs": self.remote_ejs,
            "impersonate": self.impersonate,
            "restrict_filenames": self.restrict_filenames,
            "use_archive": self.use_archive,
            "delete_part_on_cancel": self.delete_part_on_cancel,
            "filename_template": self.filename_template,
            "update_channel": self.update_channel,
            "use_aria2": self.use_aria2,
        });
        let text = serde_json::to_string_pretty(&val).unwrap_or_default();
        fs::write(path, text)
    }

    /// Build the `ytdl-raw-options` value for libmpv's `ytdl_hook`.
    ///
    /// mpv parses the value as a comma separated `key=value` list, so a value that
    /// itself contains a comma (the default `sub-langs=en,ar`!) has to be escaped
    /// with mpv's `%len%value` syntax.  Without that the *whole* option is
    /// rejected and mpv silently keeps the previous value, which meant none of the
    /// engine settings (cookies, proxy, JS runtime, player client) ever reached
    /// yt-dlp.  Flags the installed yt-dlp does not know are left out, because an
    /// unknown flag makes yt-dlp abort and the stream never starts.
    pub fn mpv_ytdl_raw_options(&self) -> String {
        let caps = engine_caps();
        let mut pairs = vec![
            mpv_kv("ignore-config", ""),
            mpv_kv("write-subs", ""),
            mpv_kv("write-auto-subs", ""),
            mpv_kv("sub-langs", &sanitize_sub_langs(&self.sub_langs)),
        ];
        if !self.proxy.trim().is_empty() {
            pairs.push(mpv_kv("proxy", self.proxy.trim()));
        }
        match self.cookies_mode.as_str() {
            "browser" if !self.cookies_browser.trim().is_empty() => {
                pairs.push(mpv_kv("cookies-from-browser", self.cookies_browser.trim()));
            }
            "file" if !self.cookies_file.trim().is_empty() => {
                pairs.push(mpv_kv("cookies", self.cookies_file.trim()));
            }
            _ => {}
        }
        if self.player_client != "auto" && !self.player_client.trim().is_empty() {
            pairs.push(mpv_kv(
                "extractor-args",
                &format!("youtube:player_client={}", self.player_client.trim()),
            ));
        }
        for (flag, value) in engine_flags(self, &caps) {
            pairs.push(mpv_kv(flag, value.as_deref().unwrap_or("")));
        }
        if self.impersonate && caps.has_impersonate {
            pairs.push(mpv_kv("impersonate", "chrome"));
        }
        pairs.join(",")
    }
}

/// Format one `key=value` item of an mpv key/value list option.
///
/// Values containing list syntax characters use mpv's `%len%value` escape, where
/// `len` is the byte length of the value.
pub fn mpv_kv(key: &str, value: &str) -> String {
    if value.is_empty() {
        format!("{key}=")
    } else if value.contains([',', '%', '"', '\'', '[', ']', ' ', '\t']) {
        format!("{key}=%{}%{value}", value.len())
    } else {
        format!("{key}={value}")
    }
}

#[derive(Debug, Clone)]
pub struct DownloadRequest {
    pub url: String,
    pub quality: String,
    pub container: String,
    pub compat_h264: bool,
    pub audio_only: bool,
    pub audio_format: String,
    pub audio_quality: String,
    pub subs: bool,
    pub sub_langs: String,
    pub embed_subs: bool,
    pub thumb: bool,
    pub chapters: bool,
    pub embed_metadata: bool,
    pub write_info_json: bool,
    pub split_chapters: bool,
    pub sponsorblock_mode: String,
    pub sponsorblock_cats: String,
    pub clip_range: String,
    pub exact_cuts: bool,
    pub download_playlist: bool,
    pub playlist_items: String,
    pub live_from_start: bool,
    pub wait_for_video: Option<u32>,
    pub hls_mpegts: bool,
    pub output_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl Default for DownloadRequest {
    fn default() -> Self {
        Self {
            url: String::new(),
            quality: "best".to_owned(),
            container: "mp4".to_owned(),
            compat_h264: false,
            audio_only: false,
            audio_format: "mp3".to_owned(),
            audio_quality: "192K".to_owned(),
            subs: false,
            sub_langs: "en,ar".to_owned(),
            embed_subs: true,
            thumb: false,
            chapters: false,
            embed_metadata: true,
            write_info_json: false,
            split_chapters: false,
            sponsorblock_mode: "off".to_owned(),
            sponsorblock_cats: "sponsor,selfpromo,intro,outro".to_owned(),
            clip_range: String::new(),
            exact_cuts: false,
            download_playlist: false,
            playlist_items: String::new(),
            live_from_start: false,
            wait_for_video: None,
            hls_mpegts: false,
            output_dir: PathBuf::from("."),
            temp_dir: YtSettings::temp_dir(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub progress: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: f64,
    pub eta_secs: u64,
    pub frag_index: u32,
    pub frag_count: u32,
    pub status_line: String,
}

#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub final_path: PathBuf,
    pub all_paths: Vec<PathBuf>,
    pub log: String,
}

#[derive(Debug, Clone)]
pub enum DownloadFailure {
    Paused {
        log: String,
    },
    Canceled {
        log: String,
    },
    Error {
        friendly: String,
        raw: String,
        client_dependent: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct DownloadOptions {
    pub subs: bool,
    pub thumb: bool,
    pub chapters: bool,
    pub metadata: bool,
}

#[derive(Debug, Clone)]
pub struct SetupReport {
    pub ytdlp_path: String,
    pub ytdlp_managed: bool,
    pub ytdlp_version: Option<String>,
    pub ffmpeg_version: Option<String>,
    pub ffprobe_version: Option<String>,
    pub js_runtime: Option<(String, String)>,
    pub ejs_available: bool,
    pub aria2_available: bool,
    pub smoke_ok: Option<bool>,
    pub smoke_detail: String,
}

impl SetupReport {
    pub fn format_summary(&self) -> String {
        let mut lines = Vec::new();
        let src = if self.ytdlp_managed { "managed" } else { "system" };
        lines.push(format!(
            "[{}] yt-dlp ({src}): {}  ({})",
            if self.ytdlp_version.is_some() { "OK" } else { "MISSING" },
            self.ytdlp_version.as_deref().unwrap_or("not found"),
            self.ytdlp_path
        ));
        lines.push(format!(
            "[{}] ffmpeg: {}",
            if self.ffmpeg_version.is_some() { "OK" } else { "MISSING" },
            self.ffmpeg_version.as_deref().unwrap_or("not found in PATH")
        ));
        lines.push(format!(
            "[{}] ffprobe: {}",
            if self.ffprobe_version.is_some() { "OK" } else { "MISSING" },
            self.ffprobe_version.as_deref().unwrap_or("not found in PATH")
        ));
        lines.push(format!(
            "[{}] JS runtime: {}",
            if self.js_runtime.is_some() { "OK" } else { "WARN" },
            self.js_runtime
                .as_ref()
                .map(|(n, v)| format!("{n} {v}"))
                .unwrap_or_else(|| "none found (install deno >= 2.3 or node >= 22)".to_owned())
        ));
        lines.push(format!(
            "[{}] yt-dlp-ejs: {}",
            if self.ejs_available { "OK" } else { "WARN" },
            if self.ejs_available {
                "available (or bundled)"
            } else {
                "not detected locally (Remote EJS fallback enabled)"
            }
        ));
        lines.push(format!(
            "[{}] aria2c: {}",
            if self.aria2_available { "OK" } else { "INFO" },
            if self.aria2_available { "available" } else { "not installed (optional)" }
        ));
        if let Some(ok) = self.smoke_ok {
            lines.push(format!(
                "[{}] Smoke test: {}",
                if ok { "OK" } else { "FAIL" },
                self.smoke_detail
            ));
        }
        lines.join("\n")
    }
}

// ----------------------------------------------------------------------
// Binary resolution, JS runtime detection, diagnostics & engine updates
// ----------------------------------------------------------------------

pub fn managed_ytdlp_path() -> PathBuf {
    config::data_dir().join("bin").join("yt-dlp")
}

pub fn is_managed_ytdlp() -> bool {
    let p = managed_ytdlp_path();
    p.is_file() && is_executable(&p)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The yt-dlp executable to use: the managed copy when installed, otherwise the
/// system one resolved to an absolute path.
///
/// Resolving it ourselves matters because a player started from a desktop
/// launcher often has a `PATH` without `~/.local/bin` (pipx / pip --user), and
/// mpv's own ytdl hook would then report "youtube-dl failed: not found".
pub fn ytdlp_bin() -> PathBuf {
    let managed = managed_ytdlp_path();
    if is_managed_ytdlp() {
        return managed;
    }
    find_in_path("yt-dlp").unwrap_or_else(|| PathBuf::from("yt-dlp"))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join("bin"));
    }
    for dir in ["/usr/local/bin", "/usr/bin", "/bin"] {
        dirs.push(PathBuf::from(dir));
    }
    dirs.into_iter()
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file() && is_executable(candidate))
}

// ----------------------------------------------------------------------
// Engine capability probing
// ----------------------------------------------------------------------

/// What the installed yt-dlp understands, probed once per binary and cached.
#[derive(Debug, Clone, Default)]
pub struct EngineCaps {
    pub version: Option<String>,
    pub has_js_runtimes: bool,
    pub has_remote_components: bool,
    pub has_impersonate: bool,
    /// The `yt-dlp-ejs` challenge solver ships with (or is importable by) this yt-dlp.
    pub ejs_available: bool,
    /// Name of the JS runtime found on this machine (`deno`, `node`, `quickjs`, `bun`).
    pub detected_js: Option<String>,
}

static ENGINE_CAPS: Mutex<Option<(PathBuf, EngineCaps)>> = Mutex::new(None);

/// Forget the cached capabilities (call after updating / installing yt-dlp).
pub fn invalidate_engine_caps() {
    if let Ok(mut guard) = ENGINE_CAPS.lock() {
        *guard = None;
    }
}

pub fn engine_caps() -> EngineCaps {
    let bin = ytdlp_bin();
    if let Ok(guard) = ENGINE_CAPS.lock() {
        if let Some((path, caps)) = guard.as_ref() {
            if *path == bin {
                return caps.clone();
            }
        }
    }
    let caps = probe_engine_caps(&bin);
    if caps.version.is_some() {
        if let Ok(mut guard) = ENGINE_CAPS.lock() {
            *guard = Some((bin, caps.clone()));
        }
    }
    caps
}

fn probe_engine_caps(bin: &Path) -> EngineCaps {
    let version = Command::new(bin)
        .args(["--ignore-config", "--version"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|text| !text.is_empty());
    if version.is_none() {
        return EngineCaps::default();
    }
    let help = Command::new(bin)
        .args(["--ignore-config", "--help"])
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    EngineCaps {
        version,
        has_js_runtimes: help.contains("--js-runtimes"),
        has_remote_components: help.contains("--remote-components"),
        has_impersonate: help.contains("--impersonate"),
        ejs_available: is_ejs_available(),
        detected_js: detect_js_runtime().map(|(name, _)| name),
    }
}

/// yt-dlp flags that depend on the installed engine, as `(flag, value)` pairs
/// without the leading dashes.  Shared by the CLI path (downloads, search,
/// probing) and by mpv's ytdl hook so both behave the same.
fn engine_flags(settings: &YtSettings, caps: &EngineCaps) -> Vec<(&'static str, Option<String>)> {
    let mut flags: Vec<(&'static str, Option<String>)> = Vec::new();
    if caps.has_js_runtimes {
        match settings.js_runtime.trim() {
            "none" => flags.push(("no-js-runtimes", None)),
            "auto" | "" => {
                // yt-dlp only enables Deno by default.  If the machine has Node,
                // Bun or QuickJS instead, tell yt-dlp to use it; otherwise YouTube
                // formats fail with "n challenge solving failed".
                if let Some(name) = caps.detected_js.as_deref() {
                    if name != "deno" {
                        flags.push(("js-runtimes", Some(name.to_owned())));
                    }
                }
            }
            other => {
                flags.push(("no-js-runtimes", None));
                flags.push(("js-runtimes", Some(other.to_owned())));
            }
        }
    }
    if settings.remote_ejs && caps.has_remote_components && !caps.ejs_available {
        flags.push(("remote-components", Some("ejs:github".to_owned())));
    }
    flags
}

pub fn detect_js_runtime() -> Option<(String, String)> {
    if let Some(out) = config::run("deno", &["--version"]) {
        if let Some(line) = out.lines().next() {
            let ver = line.trim().trim_start_matches("deno ").to_owned();
            return Some(("deno".to_owned(), ver));
        }
    }
    if let Some(out) = config::run("node", &["--version"]) {
        if let Some(line) = out.lines().next() {
            return Some(("node".to_owned(), line.trim().to_owned()));
        }
    }
    if Command::new("qjs").arg("--help").output().is_ok() {
        return Some(("quickjs".to_owned(), "qjs".to_owned()));
    }
    if let Some(out) = config::run("bun", &["--version"]) {
        if let Some(line) = out.lines().next() {
            return Some(("bun".to_owned(), line.trim().to_owned()));
        }
    }
    None
}

pub fn is_ejs_available() -> bool {
    if is_managed_ytdlp() {
        return true;
    }
    Command::new("python3")
        .args(["-c", "import yt_dlp_ejs"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn check_setup(run_smoke: bool, settings: &YtSettings) -> SetupReport {
    let bin = ytdlp_bin();
    let ytdlp_version = Command::new(&bin)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());

    let ffmpeg_version = config::run("ffmpeg", &["-version"])
        .and_then(|s| s.lines().next().map(|l| l.trim().to_owned()));
    let ffprobe_version = config::run("ffprobe", &["-version"])
        .and_then(|s| s.lines().next().map(|l| l.trim().to_owned()));
    let js_runtime = detect_js_runtime();
    let ejs_available = is_ejs_available();
    let aria2_available = Command::new("aria2c")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);

    let (smoke_ok, smoke_detail) = if run_smoke {
        match run_smoke_test(&bin, settings) {
            Ok(title) => (Some(true), format!("extracted metadata for \"{title}\"")),
            Err(err) => (Some(false), err),
        }
    } else {
        (None, String::new())
    };

    SetupReport {
        ytdlp_path: bin.display().to_string(),
        ytdlp_managed: is_managed_ytdlp(),
        ytdlp_version,
        ffmpeg_version,
        ffprobe_version,
        js_runtime,
        ejs_available,
        aria2_available,
        smoke_ok,
        smoke_detail,
    }
}

fn run_smoke_test(bin: &Path, settings: &YtSettings) -> Result<String, String> {
    let mut args = vec![
        "--ignore-config".to_owned(),
        "--no-colors".to_owned(),
        "--encoding".to_owned(),
        "utf-8".to_owned(),
        "-J".to_owned(),
        "--skip-download".to_owned(),
        "--no-warnings".to_owned(),
    ];
    append_js_runtime_args(&mut args, settings);
    args.push("--".to_owned());
    args.push(SMOKE_TEST_URL.to_owned());

    let out = Command::new(bin)
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to start yt-dlp: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err.lines().next().unwrap_or("Smoke test failed").trim();
        return Err(redact_secrets(first));
    }
    let val: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Invalid JSON from yt-dlp: {e}"))?;
    let title = val
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Test video")
        .to_owned();
    Ok(title)
}

pub fn update_ytdlp(channel: &str, settings: &YtSettings) -> Result<String, String> {
    let bin = ytdlp_bin();
    let chan = match channel {
        "nightly" => "nightly",
        _ => "stable",
    };
    let before = Command::new(&bin)
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned());

    let out = Command::new(&bin)
        .args(["--ignore-config", "--update-to", chan])
        .output()
        .map_err(|e| format!("Could not run yt-dlp -U: {e}"))?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lower = combined.to_lowercase();

    if lower.contains("installed via")
        || lower.contains("package manager")
        || lower.contains("permission denied")
        || lower.contains("you installed yt-dlp with")
    {
        return Err(
            "System yt-dlp is managed by your OS package manager (e.g. pacman -Syu yt-dlp). \
             Click 'Install Managed Binary' to keep an auto-updatable copy in HardPlayer's data folder."
                .to_owned(),
        );
    }

    let code = out.status.code().unwrap_or(1);
    if !out.status.success() && code != 100 {
        let first = combined.lines().find(|l| !l.trim().is_empty()).unwrap_or("Update failed");
        return Err(redact_secrets(first));
    }

    invalidate_engine_caps();
    let after = Command::new(&bin)
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned());

    if let Err(err) = run_smoke_test(&bin, settings) {
        return Err(format!("Updated ({before} -> {after}) but smoke test failed: {err}"));
    }

    Ok(format!("yt-dlp updated ({before} -> {after}) and smoke test passed"))
}

/// Download and SHA256-verify the standalone official Linux release binary into `~/.local/share/hardplayer/bin/yt-dlp`.
pub fn install_managed_ytdlp(channel: &str, settings: &YtSettings) -> Result<String, String> {
    let bin_dir = config::data_dir().join("bin");
    fs::create_dir_all(&bin_dir).map_err(|e| format!("Could not create bin dir: {e}"))?;

    let repo = if channel == "nightly" {
        "yt-dlp/yt-dlp-nightly-builds"
    } else {
        "yt-dlp/yt-dlp"
    };
    let bin_url = format!("https://github.com/{repo}/releases/latest/download/yt-dlp_linux");
    let sums_url = format!("https://github.com/{repo}/releases/latest/download/SHA2-256SUMS");

    let staging_bin = bin_dir.join("yt-dlp_linux");
    let sums_path = bin_dir.join("SHA2-256SUMS");
    let final_bin = managed_ytdlp_path();
    let backup_bin = bin_dir.join("yt-dlp.bak");

    let dl_bin = Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&staging_bin)
        .arg(&bin_url)
        .output()
        .map_err(|e| format!("curl is required to download yt-dlp: {e}"))?;
    if !dl_bin.status.success() {
        let _ = fs::remove_file(&staging_bin);
        return Err("Failed to download yt-dlp_linux from GitHub releases".to_owned());
    }

    let dl_sums = Command::new("curl")
        .args(["-fsSL", "-o"])
        .arg(&sums_path)
        .arg(&sums_url)
        .output()
        .map_err(|e| format!("Failed to download SHA2-256SUMS: {e}"))?;
    if !dl_sums.status.success() {
        let _ = fs::remove_file(&staging_bin);
        return Err("Failed to download SHA2-256SUMS for verification".to_owned());
    }

    let verify = Command::new("sha256sum")
        .args(["-c", "--ignore-missing"])
        .arg(&sums_path)
        .current_dir(&bin_dir)
        .output()
        .map_err(|e| format!("sha256sum check failed to start: {e}"))?;
    let _ = fs::remove_file(&sums_path);
    if !verify.status.success() {
        let _ = fs::remove_file(&staging_bin);
        return Err("SHA2-256 checksum verification failed; download rejected".to_owned());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&staging_bin, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Could not set executable permissions: {e}"))?;
    }

    if final_bin.exists() {
        let _ = fs::copy(&final_bin, &backup_bin);
    }
    fs::rename(&staging_bin, &final_bin)
        .map_err(|e| format!("Could not move verified binary into place: {e}"))?;
    invalidate_engine_caps();

    if let Err(err) = run_smoke_test(&final_bin, settings) {
        if backup_bin.exists() {
            let _ = fs::rename(&backup_bin, &final_bin);
        } else {
            let _ = fs::remove_file(&final_bin);
        }
        invalidate_engine_caps();
        return Err(format!("Managed binary failed smoke test and was rolled back: {err}"));
    }
    let _ = fs::remove_file(&backup_bin);

    let ver = Command::new(&final_bin)
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "installed".to_owned());
    Ok(format!("Installed verified managed yt-dlp ({ver})"))
}

pub fn remove_managed_ytdlp() -> Result<(), String> {
    let p = managed_ytdlp_path();
    if p.exists() {
        fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    invalidate_engine_caps();
    Ok(())
}

// ----------------------------------------------------------------------
// URL validation, normalization & classification (§3.1, §4.14)
// ----------------------------------------------------------------------

pub fn is_url(text: &str) -> bool {
    let t = text.trim();
    if t.starts_with("http://") || t.starts_with("https://") {
        return true;
    }
    let lower = t.to_lowercase();
    lower.starts_with("youtu.be/")
        || lower.starts_with("youtube.com/")
        || lower.starts_with("www.youtube.com/")
        || lower.starts_with("m.youtube.com/")
        || lower.starts_with("music.youtube.com/")
}

pub fn is_youtube(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("youtube.com") || lower.contains("youtu.be")
}

/// Validate and normalize an input URL according to §3.1 and §4.14:
/// - trims whitespace
/// - adds `https://` for bare YouTube domain links
/// - rejects non-http(s) schemes (`file://`, `javascript:`, etc.)
/// - rejects embedded credentials (`user:pass@host`) in URL authority
/// - strips tracking parameters (`si=`, `feature=`, `pp=`)
pub fn normalize_and_validate_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a URL first".to_owned());
    }
    if trimmed.contains(['\n', '\r', '\0']) {
        return Err("Invalid characters in URL".to_owned());
    }

    let with_scheme = if let Some(idx) = trimmed.find("://") {
        let scheme = trimmed[..idx].to_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(format!("Unsupported URL scheme '{scheme}://'; only http/https allowed"));
        }
        trimmed.to_owned()
    } else if trimmed.to_lowercase().starts_with("javascript:")
        || trimmed.to_lowercase().starts_with("data:")
        || trimmed.to_lowercase().starts_with("file:")
    {
        return Err("Unsupported URL scheme; only http/https allowed".to_owned());
    } else if is_url(trimmed) {
        format!("https://{trimmed}")
    } else {
        return Err("Invalid URL (must start with http:// or https://)".to_owned());
    };

    let after_scheme = with_scheme
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or("");
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty() || !authority.contains('.') {
        return Err("Invalid URL host".to_owned());
    }
    if authority.contains('@') {
        return Err("Credentials in URLs are not allowed".to_owned());
    }

    Ok(strip_tracking_params(&with_scheme))
}

fn strip_tracking_params(url: &str) -> String {
    let Some((base, query_and_frag)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, frag) = match query_and_frag.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (query_and_frag, None),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|part| {
            let key = part.split('=').next().unwrap_or("");
            !part.is_empty()
                && !matches!(key, "si" | "feature" | "pp" | "ab_channel" | "app")
        })
        .collect();

    let mut out = base.to_owned();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

pub fn classify_url(url: &str) -> UrlKind {
    if !is_youtube(url) {
        return UrlKind::OtherSupported;
    }
    let lower = url.to_lowercase();
    if lower.contains("/@")
        || lower.contains("/channel/")
        || lower.contains("/c/")
        || lower.contains("/user/")
        || lower.ends_with("/videos")
        || lower.ends_with("/shorts")
        || lower.ends_with("/streams")
        || lower.ends_with("/playlists")
    {
        return UrlKind::Channel;
    }
    let pl = is_playlist(url);
    let vid = has_video_id(url);
    if pl && vid {
        UrlKind::VideoInPlaylist
    } else if pl {
        UrlKind::Playlist
    } else if lower.contains("/live/") {
        UrlKind::Live
    } else {
        UrlKind::SingleVideo
    }
}

/// Keep only the video id, dropping list/index/t parameters.
pub fn clean_youtube_url(url: &str) -> String {
    let trimmed = normalize_and_validate_url(url).unwrap_or_else(|_| url.trim().to_owned());
    if let Some(rest) = trimmed.split("youtu.be/").nth(1) {
        let id = rest.split(['?', '&', '/', '#']).next().unwrap_or("");
        if !id.is_empty() {
            return format!("https://www.youtube.com/watch?v={id}");
        }
    }
    for marker in ["/shorts/", "/live/", "/embed/"] {
        if let Some(rest) = trimmed.split(marker).nth(1) {
            let id = rest.split(['?', '&', '/', '#']).next().unwrap_or("");
            if !id.is_empty() {
                return format!("https://www.youtube.com/watch?v={id}");
            }
        }
    }
    if let Some(query) = trimmed.split(['?', '&']).find(|part| part.starts_with("v=")) {
        let id = query.trim_start_matches("v=").split('#').next().unwrap_or("");
        if !id.is_empty() {
            if trimmed.to_lowercase().contains("music.youtube.com") {
                return format!("https://music.youtube.com/watch?v={id}");
            }
            return format!("https://www.youtube.com/watch?v={id}");
        }
    }
    trimmed
}

pub fn has_video_id(url: &str) -> bool {
    url.split(['?', '&']).any(|part| part.starts_with("v="))
        || url.contains("youtu.be/")
        || url.contains("/shorts/")
        || url.contains("/live/")
        || url.contains("/embed/")
}

pub fn is_playlist(url: &str) -> bool {
    url.contains("list=") || url.contains("playlist?")
}

/// Parse URLs from multi-line text or `.txt` batch file contents (ignoring `#`/`;` comments).
pub fn parse_batch_urls(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Ok(valid) = normalize_and_validate_url(trimmed) {
            if seen.insert(valid.clone()) {
                urls.push(valid);
            }
        }
    }
    urls
}

// ----------------------------------------------------------------------
// Shared yt-dlp command helpers & secret redaction
// ----------------------------------------------------------------------

fn append_js_runtime_args(args: &mut Vec<String>, settings: &YtSettings) {
    for (flag, value) in engine_flags(settings, &engine_caps()) {
        args.push(format!("--{flag}"));
        if let Some(value) = value {
            args.push(value);
        }
    }
}

fn append_network_auth_args(
    args: &mut Vec<String>,
    settings: &YtSettings,
    client_override: Option<&str>,
) {
    if !settings.proxy.trim().is_empty() {
        args.push("--proxy".to_owned());
        args.push(settings.proxy.trim().to_owned());
    }
    match settings.cookies_mode.as_str() {
        "browser" if !settings.cookies_browser.trim().is_empty() => {
            args.push("--cookies-from-browser".to_owned());
            args.push(settings.cookies_browser.trim().to_owned());
        }
        "file" if !settings.cookies_file.trim().is_empty() => {
            args.push("--cookies".to_owned());
            args.push(settings.cookies_file.trim().to_owned());
        }
        _ => {}
    }
    let client = client_override.or_else(|| {
        if settings.player_client == "auto" || settings.player_client.trim().is_empty() {
            None
        } else {
            Some(settings.player_client.as_str())
        }
    });
    if let Some(c) = client {
        args.push("--extractor-args".to_owned());
        args.push(format!("youtube:player_client={c}"));
    }
    append_js_runtime_args(args, settings);
}

fn base_ytdlp_args() -> Vec<String> {
    vec![
        "--ignore-config".to_owned(),
        "--no-colors".to_owned(),
        "--encoding".to_owned(),
        "utf-8".to_owned(),
        "--no-warnings".to_owned(),
    ]
}

/// Redact cookies, PO tokens, Authorization headers and sensitive query values before logging.
pub fn redact_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, line) in input.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let lower = line.to_lowercase();
        if lower.contains("authorization:") || lower.contains("cookie:") || lower.contains("set-cookie:") {
            out.push_str("[REDACTED HEADER]");
            continue;
        }
        let mut redacted = line.to_owned();
        for key in ["sig=", "signature=", "token=", "po_token=", "key=", "pass=", "password="] {
            if let Some(pos) = redacted.to_lowercase().find(key) {
                let start = pos + key.len();
                let end = redacted[start..]
                    .find(['&', ' ', '"', '\''])
                    .map(|off| start + off)
                    .unwrap_or(redacted.len());
                redacted.replace_range(start..end, "REDACTED");
            }
        }
        out.push_str(&redacted);
    }
    out
}

pub fn classify_error(raw: &str) -> (String, bool) {
    let m = raw.to_lowercase();
    if m.contains("sign in to confirm you're not a bot") || m.contains("not a bot") {
        return (
            "YouTube bot check triggered. Try updating yt-dlp, enabling Remote EJS/Deno, switching player client, or using browser cookies.".to_owned(),
            true,
        );
    }
    if m.contains("sign in to confirm your age") || m.contains("age-restricted") {
        return (
            "Age-restricted video. Enable browser cookies or a cookies.txt file in Engine Settings.".to_owned(),
            false,
        );
    }
    if m.contains("private video") {
        return (
            "This video is private. Cookies only help if your logged-in account has access.".to_owned(),
            false,
        );
    }
    if m.contains("video unavailable") || m.contains("this video is no longer available") {
        return ("Video is unavailable or has been removed.".to_owned(), false);
    }
    if m.contains("not made this video available in your country") {
        return (
            "Video is geo-blocked in your region. Configure a proxy in Engine Settings.".to_owned(),
            false,
        );
    }
    if m.contains("premieres in") || m.contains("this live event will begin in") {
        return (
            "This stream/premiere has not started yet. Enable 'Wait for live' to poll until it begins.".to_owned(),
            false,
        );
    }
    if m.contains("join this channel to get access") {
        return (
            "Members-only video. Enable cookies from a member account in Engine Settings.".to_owned(),
            false,
        );
    }
    if m.contains("http error 403") {
        return (
            "HTTP 403 Forbidden (blocked or expired URL). Try another player client or update yt-dlp.".to_owned(),
            true,
        );
    }
    if m.contains("http error 429") || m.contains("too many requests") {
        return (
            "HTTP 429 Rate Limited. Lower concurrent jobs/fragments or set a speed limit and wait briefly.".to_owned(),
            false,
        );
    }
    if m.contains("no such option") || m.contains("unrecognized arguments") || m.contains("ambiguous option") {
        return (
            "This yt-dlp is too old for the options HardPlayer passes. Open YouTube > Download Center > Setup & Update and install the managed binary (or run: yt-dlp -U).".to_owned(),
            false,
        );
    }
    if m.contains("n challenge") || m.contains("challenge solving failed") || m.contains("only images are available") {
        return (
            "YouTube's JavaScript challenge could not be solved. Install Deno (or Node 20+), then update yt-dlp in Setup & Update.".to_owned(),
            false,
        );
    }
    if m.contains("requested format is not available") {
        return (
            "Requested quality/format is not available for this video. Try 'Best' or another player client.".to_owned(),
            true,
        );
    }
    if m.contains("ffmpeg not found") || m.contains("ffprobe not found") {
        return ("ffmpeg/ffprobe was not found in PATH. Install ffmpeg to merge/convert streams.".to_owned(), false);
    }
    if m.contains("no supported javascript runtime") {
        return (
            "No supported JS runtime found (Deno >= 2.3 or Node >= 22 needed for YouTube).".to_owned(),
            false,
        );
    }
    if m.contains("po token") {
        return (
            "YouTube requested a PO Token. Try switching player client (tv / web_safari / android_vr).".to_owned(),
            true,
        );
    }
    if m.contains("unable to download video data") || m.contains("not found") && m.contains("fragment") {
        return (
            "Network/fragment download error. Lower concurrent fragments (-N) and retry.".to_owned(),
            false,
        );
    }
    let fallback = raw
        .lines()
        .rev()
        .find(|l| l.contains("ERROR") || !l.trim().is_empty())
        .unwrap_or("yt-dlp failed")
        .trim()
        .to_owned();
    (redact_secrets(&fallback), false)
}

// ----------------------------------------------------------------------
// Search, Playlist Listing & Probing
// ----------------------------------------------------------------------

fn video_url(data: &Value) -> Option<String> {
    if let Some(url) = data.get("url").and_then(Value::as_str) {
        if url.starts_with("http") {
            return Some(url.to_owned());
        }
        if !url.is_empty() && !url.contains('/') {
            return Some(format!("https://www.youtube.com/watch?v={url}"));
        }
    }
    if let Some(url) = data.get("webpage_url").and_then(Value::as_str) {
        if url.starts_with("http") {
            return Some(url.to_owned());
        }
    }
    data.get("id")
        .and_then(Value::as_str)
        .map(|id| format!("https://www.youtube.com/watch?v={id}"))
}

fn parse_video_value(data: &Value) -> Option<YtVideo> {
    if data.is_null() {
        return None;
    }
    let url = video_url(data)?;
    let title = data
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("YouTube video")
        .to_owned();
    if title == "[Deleted video]" || title == "[Private video]" {
        return None;
    }
    Some(YtVideo {
        id: data.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
        title,
        url,
        uploader: data
            .get("uploader")
            .or_else(|| data.get("channel"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        duration: data
            .get("duration")
            .and_then(Value::as_f64)
            .or_else(|| data.get("duration").and_then(Value::as_i64).map(|v| v as f64))
            .unwrap_or(0.0),
    })
}

fn parse_json_lines(text: &str) -> Vec<YtVideo> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|data| parse_video_value(&data))
        .collect()
}

pub fn search(query: &str) -> Result<Vec<YtVideo>, String> {
    search_with(query, 8, false, &YtSettings::default())
}

pub fn search_with(
    query: &str,
    count: usize,
    newest: bool,
    settings: &YtSettings,
) -> Result<Vec<YtVideo>, String> {
    let prefix = if newest { "ytsearchdate" } else { "ytsearch" };
    let target = format!("{prefix}{}:{query}", count.clamp(1, 25));
    let mut args = base_ytdlp_args();
    args.extend([
        "--dump-json".to_owned(),
        "--flat-playlist".to_owned(),
        "--ignore-errors".to_owned(),
    ]);
    append_network_auth_args(&mut args, settings, None);
    args.push("--".to_owned());
    args.push(target);

    let output = Command::new(ytdlp_bin())
        .args(&args)
        .output()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    if !output.status.success() && output.stdout.is_empty() {
        let (friendly, _) = classify_error(&String::from_utf8_lossy(&output.stderr));
        return Err(friendly);
    }
    Ok(parse_json_lines(&String::from_utf8_lossy(&output.stdout)))
}

pub fn fetch_playlist(url: &str) -> Vec<YtVideo> {
    fetch_playlist_with(url, &YtSettings::default()).unwrap_or_default()
}

pub fn fetch_playlist_with(url: &str, settings: &YtSettings) -> Result<Vec<YtVideo>, String> {
    let url = normalize_and_validate_url(url)?;
    let mut args = base_ytdlp_args();
    args.extend([
        "--flat-playlist".to_owned(),
        "--dump-json".to_owned(),
        "--ignore-errors".to_owned(),
    ]);
    append_network_auth_args(&mut args, settings, None);
    args.push("--".to_owned());
    args.push(url);

    let output = Command::new(ytdlp_bin())
        .args(&args)
        .output()
        .map_err(|e| format!("yt-dlp could not start: {e}"))?;
    Ok(parse_json_lines(&String::from_utf8_lossy(&output.stdout)))
}

pub fn fetch_first_video(url: &str) -> Option<String> {
    let url = normalize_and_validate_url(url).ok()?;
    let mut args = base_ytdlp_args();
    args.extend([
        "--flat-playlist".to_owned(),
        "--playlist-items".to_owned(),
        "1".to_owned(),
        "--dump-json".to_owned(),
        "--".to_owned(),
        url,
    ]);
    let output = Command::new(ytdlp_bin()).args(&args).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let data: Value = serde_json::from_str(text.lines().next()?).ok()?;
    video_url(&data)
}

pub fn fetch_info(url: &str) -> Option<Value> {
    let url = normalize_and_validate_url(url).ok()?;
    let mut args = base_ytdlp_args();
    args.extend([
        "--dump-json".to_owned(),
        "--skip-download".to_owned(),
        "--no-playlist".to_owned(),
        "--".to_owned(),
        url,
    ]);
    let output = Command::new(ytdlp_bin()).args(&args).output().ok()?;
    serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).ok()
}

fn extract_subtitle_tracks(info: &Value) -> Vec<SubtitleTrack> {
    let mut tracks = Vec::new();
    if let Some(subs) = info.get("subtitles").and_then(Value::as_object) {
        for (code, formats) in subs {
            if code == "live_chat" {
                continue;
            }
            let name = formats
                .get(0)
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(code);
            tracks.push(SubtitleTrack {
                code: code.clone(),
                name: name.to_owned(),
                auto: false,
            });
        }
    }
    if let Some(subs) = info.get("automatic_captions").and_then(Value::as_object) {
        for (code, formats) in subs {
            let name = formats
                .get(0)
                .and_then(|f| f.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(code);
            tracks.push(SubtitleTrack {
                code: format!("auto-{code}"),
                name: format!("{name} (auto)"),
                auto: true,
            });
        }
    }
    tracks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    tracks
}

pub fn fetch_subtitles(url: &str) -> Vec<SubtitleTrack> {
    let Some(info) = fetch_info(url) else {
        return Vec::new();
    };
    extract_subtitle_tracks(&info)
}

/// Build quality choices from `info["formats"]`, skipping storyboards (`mhtml`) and estimating sizes.
pub fn extract_quality_choices(info: &Value) -> Vec<QualityChoice> {
    let Some(formats) = info.get("formats").and_then(Value::as_array) else {
        return default_quality_choices();
    };

    let best_audio_bytes: u64 = formats
        .iter()
        .filter(|f| {
            f.get("vcodec").and_then(Value::as_str) == Some("none")
                && f.get("acodec").and_then(Value::as_str).unwrap_or("none") != "none"
        })
        .filter_map(|f| {
            f.get("filesize")
                .or_else(|| f.get("filesize_approx"))
                .and_then(Value::as_u64)
        })
        .max()
        .unwrap_or(0);

    let mut by_height: BTreeMap<u64, (u64, bool)> = BTreeMap::new();
    for f in formats {
        if f.get("ext").and_then(Value::as_str) == Some("mhtml") {
            continue;
        }
        let vcodec = f.get("vcodec").and_then(Value::as_str).unwrap_or("none");
        if vcodec == "none" {
            continue;
        }
        let Some(h) = f.get("height").and_then(Value::as_u64).filter(|&h| h >= 144) else {
            continue;
        };
        let acodec = f.get("acodec").and_then(Value::as_str).unwrap_or("none");
        let fsize = f
            .get("filesize")
            .or_else(|| f.get("filesize_approx"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let total = if fsize > 0 && acodec == "none" {
            fsize.saturating_add(best_audio_bytes)
        } else {
            fsize
        };
        let is_h264 = vcodec.starts_with("avc1") || vcodec.starts_with("h264");
        let entry = by_height.entry(h).or_insert((0, false));
        if total > entry.0 {
            entry.0 = total;
        }
        entry.1 |= is_h264;
    }

    if by_height.is_empty() {
        return default_quality_choices();
    }

    let mut out = Vec::new();
    let best_size = by_height.values().map(|(s, _)| *s).max().unwrap_or(0);
    out.push(QualityChoice {
        id: "best".to_owned(),
        label: "Best".to_owned(),
        approx_bytes: best_size,
        has_h264: by_height.values().any(|(_, h264)| *h264),
    });

    for (h, (size, h264)) in by_height.into_iter().rev() {
        let id = format!("{h}p");
        let label = match h {
            2160 => "2160p (4K)".to_owned(),
            1440 => "1440p (2K)".to_owned(),
            _ => id.clone(),
        };
        out.push(QualityChoice {
            id,
            label,
            approx_bytes: size,
            has_h264: h264,
        });
    }
    out.push(QualityChoice {
        id: "audio".to_owned(),
        label: "Audio only".to_owned(),
        approx_bytes: best_audio_bytes,
        has_h264: false,
    });
    out
}

pub fn default_quality_choices() -> Vec<QualityChoice> {
    [
        ("best", "Best"),
        ("1080p", "1080p"),
        ("720p", "720p"),
        ("480p", "480p"),
        ("audio", "Audio only"),
    ]
    .into_iter()
    .map(|(id, label)| QualityChoice {
        id: id.to_owned(),
        label: label.to_owned(),
        approx_bytes: 0,
        has_h264: true,
    })
    .collect()
}

pub fn probe_url(
    raw_url: &str,
    settings: &YtSettings,
    allow_playlist: bool,
) -> Result<ProbeInfo, String> {
    let url = normalize_and_validate_url(raw_url)?;
    let kind = classify_url(&url);
    let is_pl_mode = allow_playlist
        && matches!(
            kind,
            UrlKind::Playlist | UrlKind::VideoInPlaylist | UrlKind::Channel
        );

    let clients: &[Option<&str>] = if settings.player_client == "auto" {
        CLIENT_FALLBACKS
    } else {
        &[None]
    };

    let mut last_err = String::new();
    for client in clients {
        let mut args = base_ytdlp_args();
        args.push("-J".to_owned());
        args.push("--skip-download".to_owned());
        if is_pl_mode {
            args.push("--flat-playlist".to_owned());
            args.push("--yes-playlist".to_owned());
        } else {
            args.push("--no-playlist".to_owned());
        }
        append_network_auth_args(&mut args, settings, *client);
        args.push("--".to_owned());
        args.push(url.clone());

        let out = Command::new(ytdlp_bin())
            .args(&args)
            .output()
            .map_err(|e| format!("yt-dlp could not start: {e}"))?;

        if !out.status.success() {
            let raw_err = String::from_utf8_lossy(&out.stderr).into_owned();
            let (friendly, client_dep) = classify_error(&raw_err);
            last_err = friendly;
            if !client_dep {
                return Err(last_err);
            }
            continue;
        }

        let info: Value = serde_json::from_slice(&out.stdout)
            .map_err(|e| format!("Could not parse yt-dlp metadata: {e}"))?;

        let entries: Vec<YtVideo> = info
            .get("entries")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(parse_video_value).collect())
            .unwrap_or_default();

        let is_playlist = !entries.is_empty()
            || info.get("_type").and_then(Value::as_str) == Some("playlist");

        let title = info
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .to_owned();
        let uploader = info
            .get("uploader")
            .or_else(|| info.get("channel"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let duration = info
            .get("duration")
            .and_then(Value::as_f64)
            .or_else(|| info.get("duration").and_then(Value::as_i64).map(|v| v as f64))
            .unwrap_or(0.0);
        let is_live = info.get("is_live").and_then(Value::as_bool).unwrap_or(false);
        let live_status = info
            .get("live_status")
            .and_then(Value::as_str)
            .unwrap_or("not_live")
            .to_owned();
        let chapters_count = info
            .get("chapters")
            .and_then(Value::as_array)
            .map(|c| c.len())
            .unwrap_or(0);

        return Ok(ProbeInfo {
            url,
            id: info.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
            playlist_title: if is_playlist { title.clone() } else { String::new() },
            playlist_count: entries.len(),
            title,
            uploader,
            duration,
            is_live,
            live_status,
            is_playlist,
            qualities: if is_playlist {
                default_quality_choices()
            } else {
                extract_quality_choices(&info)
            },
            subtitle_langs: extract_subtitle_tracks(&info),
            chapters_count,
            entries,
        });
    }

    Err(if last_err.is_empty() {
        "Could not fetch video information".to_owned()
    } else {
        last_err
    })
}

// ----------------------------------------------------------------------
// Subtitle download + auto-caption rolling-cue deduplication (§1.5)
// ----------------------------------------------------------------------

/// Clean consecutive duplicate lines commonly emitted by YouTube auto-captions.
pub fn deduplicate_srt(srt: &str) -> String {
    let mut out = Vec::new();
    let mut prev_line = String::new();
    for block in srt.split("\n\n") {
        let lines: Vec<&str> = block.lines().collect();
        if lines.len() < 3 {
            if !block.trim().is_empty() {
                out.push(block.to_owned());
            }
            continue;
        }
        let header = &lines[..2];
        let mut kept_text = Vec::new();
        for &line in &lines[2..] {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed == prev_line {
                continue;
            }
            prev_line = trimmed.to_owned();
            kept_text.push(line);
        }
        if !kept_text.is_empty() {
            let mut rebuilt = Vec::with_capacity(2 + kept_text.len());
            rebuilt.extend_from_slice(header);
            rebuilt.extend_from_slice(&kept_text);
            out.push(rebuilt.join("\n"));
        }
    }
    out.join("\n\n")
}

/// Download a subtitle track to the OS temp directory and return the file path.
pub fn download_subtitle(url: &str, code: &str) -> Option<PathBuf> {
    let url = normalize_and_validate_url(url).ok()?;
    let auto = code.starts_with("auto-");
    let lang = code.trim_start_matches("auto-");
    let dir = std::env::temp_dir().join("hardplayer_subs");
    let _ = fs::create_dir_all(&dir);
    let stem = format!("sub_{}_{}", std::process::id(), lang.replace(['/', ':'], "_"));
    let template = dir.join(format!("{stem}.%(ext)s"));

    let mut args = base_ytdlp_args();
    args.extend([
        "--skip-download".to_owned(),
        "--quiet".to_owned(),
        "--convert-subs".to_owned(),
        "srt".to_owned(),
    ]);
    if auto {
        args.extend(["--write-auto-subs".to_owned(), "--sub-langs".to_owned(), lang.to_owned()]);
    } else {
        args.extend(["--write-subs".to_owned(), "--sub-langs".to_owned(), lang.to_owned()]);
    }
    args.push("-o".to_owned());
    args.push(template.to_string_lossy().into_owned());
    args.push("--".to_owned());
    args.push(url);

    let _ = Command::new(ytdlp_bin()).args(&args).output();

    for ext in ["srt", "vtt", "ass", "lrc", "json3"] {
        let path = dir.join(format!("{stem}.{lang}.{ext}"));
        let alt = dir.join(format!("{stem}.{ext}"));
        let found = if path.exists() {
            Some(path)
        } else if alt.exists() {
            Some(alt)
        } else {
            None
        };
        if let Some(p) = found {
            if auto && ext == "srt" {
                if let Ok(raw) = fs::read_to_string(&p) {
                    let cleaned = deduplicate_srt(&raw);
                    if !cleaned.is_empty() {
                        let _ = fs::write(&p, cleaned);
                    }
                }
            }
            return Some(p);
        }
    }
    None
}

// ----------------------------------------------------------------------
// Format selection & option building (§2.1, §2.2, §4.7, §4.14, §4.18)
// ----------------------------------------------------------------------

pub fn format_for(quality: &str) -> &'static str {
    match quality {
        "2160p" => "bv*[height<=2160]+ba/b[height<=2160]/bv*+ba/b",
        "1440p" => "bv*[height<=1440]+ba/b[height<=1440]/bv*+ba/b",
        "1080p" => "bv*[height<=1080]+ba/b[height<=1080]/bv*+ba/b",
        "720p" => "bv*[height<=720]+ba/b[height<=720]/bv*+ba/b",
        "480p" => "bv*[height<=480]+ba/b[height<=480]/bv*+ba/b",
        "360p" => "bv*[height<=360]+ba/b[height<=360]/bv*+ba/b",
        "audio" => "ba/b",
        _ => "bv*+ba/b",
    }
}

pub fn build_format_selector(quality: &str, compat_h264: bool) -> String {
    if quality == "audio" {
        return "ba/b".to_owned();
    }
    let height: Option<u32> = quality.trim_end_matches('p').parse().ok();
    match (height, compat_h264) {
        (Some(h), true) => format!(
            "bv*[height<={h}][vcodec^=avc1]+ba[ext=m4a]/b[height<={h}][ext=mp4]/bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b"
        ),
        (None, true) => {
            "bv*[vcodec^=avc1]+ba[ext=m4a]/b[ext=mp4]/bv*+ba/b".to_owned()
        }
        (Some(h), false) => format!("bv*[height<={h}]+ba/b[height<={h}]/bv*+ba/b"),
        (None, false) => "bv*+ba/b".to_owned(),
    }
}

pub fn validate_filename_template(tpl: &str) -> Result<String, String> {
    let t = tpl.trim();
    if t.is_empty() {
        return Ok(DEFAULT_TEMPLATE.to_owned());
    }
    if t.starts_with('/') || t.starts_with('\\') || t.contains("..") || t.contains('\0') {
        return Err("Filename template cannot contain absolute paths or '..'".to_owned());
    }
    Ok(t.to_owned())
}

pub fn sanitize_sub_langs(raw: &str) -> String {
    let cleaned: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.is_empty() {
        return "en,ar".to_owned();
    }
    let joined = cleaned.join(",");
    if cleaned.contains(&"all") && !cleaned.contains(&"-live_chat") {
        format!("{joined},-live_chat")
    } else {
        joined
    }
}

pub fn build_download_args(
    req: &DownloadRequest,
    settings: &YtSettings,
    client_override: Option<&str>,
) -> Result<Vec<String>, String> {
    let url = normalize_and_validate_url(&req.url)?;
    let base_tpl = validate_filename_template(&settings.filename_template)?;
    let out_tpl = if req.download_playlist && !base_tpl.contains("playlist") {
        format!("%(playlist_title).80B/%(playlist_index)03d - {base_tpl}")
    } else {
        base_tpl
    };

    let progress_tpl = "download:PROG|%(progress.status)s|%(progress.downloaded_bytes|0)s|%(progress.total_bytes,progress.total_bytes_estimate|0)s|%(progress.speed|0)s|%(progress.eta|0)s|%(progress.fragment_index|0)s|%(progress.fragment_count|0)s";

    let mut args = base_ytdlp_args();
    args.extend([
        "--quiet".to_owned(),
        "--progress".to_owned(),
        "--newline".to_owned(),
        "--progress-delta".to_owned(),
        "0.2".to_owned(),
        "--progress-template".to_owned(),
        progress_tpl.to_owned(),
        "--progress-template".to_owned(),
        "postprocess:PP|%(progress.status)s|%(progress.postprocessor)s".to_owned(),
        "--print".to_owned(),
        "after_move:FILE|%(filepath)s".to_owned(),
        "-c".to_owned(),
        "-R".to_owned(),
        settings.retries.to_string(),
        "--fragment-retries".to_owned(),
        settings.retries.to_string(),
        "--retry-sleep".to_owned(),
        "exp=1:30".to_owned(),
        "-N".to_owned(),
        settings.concurrent_fragments.clamp(1, 16).to_string(),
        "-P".to_owned(),
        format!("home:{}", req.output_dir.display()),
        "-P".to_owned(),
        format!("temp:{}", req.temp_dir.display()),
        "-o".to_owned(),
        out_tpl,
    ]);

    if settings.restrict_filenames {
        args.push("--restrict-filenames".to_owned());
    } else {
        args.push("--windows-filenames".to_owned());
    }

    if req.audio_only || req.quality == "audio" {
        args.push("-f".to_owned());
        args.push("ba/b".to_owned());
        args.push("-x".to_owned());
        let fmt = req.audio_format.trim();
        if !fmt.is_empty() && fmt != "best" {
            args.push("--audio-format".to_owned());
            args.push(fmt.to_owned());
            if !req.audio_quality.trim().is_empty() && matches!(fmt, "mp3" | "m4a" | "aac" | "opus" | "vorbis") {
                args.push("--audio-quality".to_owned());
                args.push(req.audio_quality.trim().to_owned());
            }
        }
    } else {
        args.push("-f".to_owned());
        args.push(build_format_selector(&req.quality, req.compat_h264));
        if matches!(req.container.as_str(), "mp4" | "mkv" | "webm") {
            args.push("--merge-output-format".to_owned());
            args.push(req.container.clone());
        }
    }

    if req.subs && !(req.audio_only || req.quality == "audio") {
        let langs = sanitize_sub_langs(&req.sub_langs);
        args.extend([
            "--write-subs".to_owned(),
            "--write-auto-subs".to_owned(),
            "--sub-langs".to_owned(),
            langs,
            "--convert-subs".to_owned(),
            "srt".to_owned(),
        ]);
        if req.embed_subs && matches!(req.container.as_str(), "mp4" | "mkv" | "webm") {
            args.push("--embed-subs".to_owned());
        }
    }

    if req.thumb {
        args.extend([
            "--write-thumbnail".to_owned(),
            "--convert-thumbnails".to_owned(),
            "jpg".to_owned(),
            "--embed-thumbnail".to_owned(),
        ]);
    }
    if req.chapters {
        args.push("--embed-chapters".to_owned());
    }
    if req.embed_metadata {
        args.push("--embed-metadata".to_owned());
    }
    if req.write_info_json {
        args.push("--write-info-json".to_owned());
    }
    if req.split_chapters {
        args.push("--split-chapters".to_owned());
    }

    match req.sponsorblock_mode.as_str() {
        "mark" if !req.sponsorblock_cats.trim().is_empty() => {
            args.push("--sponsorblock-mark".to_owned());
            args.push(req.sponsorblock_cats.trim().to_owned());
        }
        "remove" if !req.sponsorblock_cats.trim().is_empty() => {
            args.push("--sponsorblock-remove".to_owned());
            args.push(req.sponsorblock_cats.trim().to_owned());
        }
        _ => {}
    }

    let clip = req.clip_range.trim();
    if !clip.is_empty() {
        let formatted_clip = if clip.starts_with('*') || !clip.contains('-') {
            clip.to_owned()
        } else {
            format!("*{clip}")
        };
        args.push("--download-sections".to_owned());
        args.push(formatted_clip);
        if req.exact_cuts {
            args.push("--force-keyframes-at-cuts".to_owned());
        }
    }

    if req.download_playlist {
        args.push("--yes-playlist".to_owned());
        args.push("--ignore-errors".to_owned());
        if !req.playlist_items.trim().is_empty() {
            args.push("--playlist-items".to_owned());
            args.push(req.playlist_items.trim().to_owned());
        }
    } else {
        args.push("--no-playlist".to_owned());
    }

    if req.live_from_start {
        args.push("--live-from-start".to_owned());
    }
    if let Some(secs) = req.wait_for_video {
        if secs > 0 {
            args.push("--wait-for-video".to_owned());
            args.push(secs.to_string());
        }
    }
    if req.hls_mpegts {
        args.push("--hls-use-mpegts".to_owned());
    }

    if settings.use_archive {
        let archive = YtSettings::archive_path();
        if let Some(parent) = archive.parent() {
            let _ = fs::create_dir_all(parent);
        }
        args.push("--download-archive".to_owned());
        args.push(archive.to_string_lossy().into_owned());
    }

    if !settings.rate_limit.trim().is_empty() {
        args.push("--limit-rate".to_owned());
        args.push(settings.rate_limit.trim().to_owned());
    }

    if settings.use_aria2 && Command::new("aria2c").arg("--version").output().is_ok() {
        args.push("--external-downloader".to_owned());
        args.push("aria2c".to_owned());
        args.push("--external-downloader-args".to_owned());
        args.push("aria2c:-x 8 -k 1M".to_owned());
    }

    append_network_auth_args(&mut args, settings, client_override);

    args.push("--".to_owned());
    args.push(url);
    Ok(args)
}

// ----------------------------------------------------------------------
// Machine-readable progress parser & process lifecycle (§4.9, §4.12)
// ----------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub enum ParsedLine {
    Download {
        status: String,
        downloaded: u64,
        total: u64,
        speed: f64,
        eta: u64,
        frag_idx: u32,
        frag_count: u32,
    },
    PostProcess {
        status: String,
        processor: String,
    },
    FinalFile(PathBuf),
}

pub fn parse_machine_line(line: &str) -> Option<ParsedLine> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("PROG|") {
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() >= 7 {
            let parse_u64 = |s: &str| -> u64 {
                s.trim().parse::<f64>().ok().map(|v| v.max(0.0) as u64).unwrap_or(0)
            };
            let parse_f64 = |s: &str| -> f64 {
                s.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0)
            };
            let parse_u32 = |s: &str| -> u32 {
                s.trim().parse::<f64>().ok().map(|v| v.max(0.0) as u32).unwrap_or(0)
            };
            return Some(ParsedLine::Download {
                status: parts[0].to_owned(),
                downloaded: parse_u64(parts[1]),
                total: parse_u64(parts[2]),
                speed: parse_f64(parts[3]),
                eta: parse_u64(parts[4]),
                frag_idx: parse_u32(parts[5]),
                frag_count: parse_u32(parts[6]),
            });
        }
    } else if let Some(rest) = line.strip_prefix("PP|") {
        let mut parts = rest.splitn(2, '|');
        let status = parts.next().unwrap_or("").to_owned();
        let processor = parts.next().unwrap_or("").to_owned();
        return Some(ParsedLine::PostProcess { status, processor });
    } else if let Some(rest) = line.strip_prefix("FILE|") {
        let p = rest.trim();
        if !p.is_empty() {
            return Some(ParsedLine::FinalFile(PathBuf::from(p)));
        }
    }
    None
}

/// Gracefully stop a running child: SIGTERM first, wait up to 3s, then SIGKILL.
pub fn stop_child_gracefully(child_slot: &Arc<Mutex<Option<Child>>>) {
    let pid = {
        let guard = child_slot.lock().ok();
        guard.and_then(|g| g.as_ref().map(Child::id))
    };
    if let Some(pid) = pid {
        let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).output();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(mut guard) = child_slot.lock() {
                if let Some(child) = guard.as_mut() {
                    if let Ok(Some(_)) = child.try_wait() {
                        return;
                    }
                } else {
                    return;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        if let Ok(mut guard) = child_slot.lock() {
            if let Some(child) = guard.as_mut() {
                let _ = child.kill();
            }
        }
    }
}

fn cleanup_partial_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with(".part") || name.ends_with(".ytdl") || name.contains(".part-Frag") {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn run_download(
    req: &DownloadRequest,
    settings: &YtSettings,
    control: Arc<AtomicU8>,
    child_slot: Arc<Mutex<Option<Child>>>,
    client_force: Option<&str>,
    mut on_progress: impl FnMut(DownloadProgress),
) -> Result<DownloadOutcome, DownloadFailure> {
    if !req.output_dir.exists() {
        return Err(DownloadFailure::Error {
            friendly: format!("Download folder does not exist: {}", req.output_dir.display()),
            raw: String::new(),
            client_dependent: false,
        });
    }
    let _ = fs::create_dir_all(&req.temp_dir);

    let clients: Vec<Option<&str>> = if let Some(forced) = client_force {
        vec![Some(forced)]
    } else if settings.player_client == "auto" {
        CLIENT_FALLBACKS.to_vec()
    } else {
        vec![None]
    };

    let mut full_log = String::new();
    let total_attempts = clients.len();

    for (attempt_idx, client) in clients.into_iter().enumerate() {
        let sig = control.load(Ordering::Relaxed);
        if sig == CONTROL_PAUSE {
            return Err(DownloadFailure::Paused {
                log: redact_secrets(&full_log),
            });
        }
        if sig == CONTROL_CANCEL_KEEP || sig == CONTROL_CANCEL_DELETE {
            if sig == CONTROL_CANCEL_DELETE {
                cleanup_partial_files(&req.temp_dir);
                cleanup_partial_files(&req.output_dir);
            }
            return Err(DownloadFailure::Canceled {
                log: redact_secrets(&full_log),
            });
        }

        if let Some(c) = client {
            on_progress(DownloadProgress {
                progress: 0.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bps: 0.0,
                eta_secs: 0,
                frag_index: 0,
                frag_count: 0,
                status_line: format!(
                    "Retrying with client '{c}' ({}/{total_attempts})…",
                    attempt_idx + 1
                ),
            });
        }

        let args = build_download_args(req, settings, client).map_err(|msg| {
            DownloadFailure::Error {
                friendly: msg.clone(),
                raw: msg,
                client_dependent: false,
            }
        })?;

        let mut cmd = Command::new(ytdlp_bin());
        cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut process = cmd.spawn().map_err(|e| DownloadFailure::Error {
            friendly: format!("Could not start yt-dlp: {e}"),
            raw: e.to_string(),
            client_dependent: false,
        })?;

        let stdout = process.stdout.take();
        let stderr = process.stderr.take();
        if let Ok(mut slot) = child_slot.lock() {
            *slot = Some(process);
        }

        // Read stderr concurrently on a helper thread to prevent pipe deadlocks (§4.12).
        let stderr_handle = thread::spawn(move || {
            let mut buf = String::new();
            if let Some(err) = stderr {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    buf.push_str(&line);
                    buf.push('\n');
                }
            }
            buf
        });

        let mut final_files: Vec<PathBuf> = Vec::new();
        let mut stream_index: u32 = 1;
        let mut last_percent = 0.0_f64;

        if let Some(out) = stdout {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if control.load(Ordering::Relaxed) != CONTROL_NONE {
                    break;
                }
                match parse_machine_line(&line) {
                    Some(ParsedLine::Download {
                        status,
                        downloaded,
                        total,
                        speed,
                        eta,
                        frag_idx,
                        frag_count,
                    }) => {
                        let pct = if total > 0 {
                            (downloaded as f64 / total as f64).clamp(0.0, 1.0)
                        } else {
                            last_percent
                        };
                        last_percent = pct;
                        if status == "finished" {
                            stream_index = stream_index.saturating_add(1);
                            on_progress(DownloadProgress {
                                progress: 1.0,
                                downloaded_bytes: downloaded,
                                total_bytes: total,
                                speed_bps: 0.0,
                                eta_secs: 0,
                                frag_index: frag_idx,
                                frag_count,
                                status_line: "Stream finished — finalizing…".to_owned(),
                            });
                        } else {
                            let size_part = if total > 0 {
                                format!(
                                    "{} / {}",
                                    config::format_bytes(downloaded),
                                    config::format_bytes(total)
                                )
                            } else if downloaded > 0 {
                                config::format_bytes(downloaded)
                            } else {
                                "Downloading…".to_owned()
                            };
                            let frag_part = if frag_count > 0 {
                                format!(" · frag {frag_idx}/{frag_count}")
                            } else {
                                String::new()
                            };
                            let eta_part = if eta > 0 {
                                format!(" · ETA {}", config::format_time(eta as f64, eta >= 3600))
                            } else {
                                String::new()
                            };
                            on_progress(DownloadProgress {
                                progress: pct,
                                downloaded_bytes: downloaded,
                                total_bytes: total,
                                speed_bps: speed,
                                eta_secs: eta,
                                frag_index: frag_idx,
                                frag_count,
                                status_line: format!(
                                    "{:.0}% · {size_part} · {}{eta_part}{frag_part}",
                                    pct * 100.0,
                                    config::format_speed(speed)
                                ),
                            });
                        }
                    }
                    Some(ParsedLine::PostProcess { status, processor }) => {
                        let label = match processor.as_str() {
                            "Merger" => "Merging video & audio…".to_owned(),
                            "FFmpegExtractAudio" => "Converting audio…".to_owned(),
                            "EmbedThumbnail" => "Embedding thumbnail…".to_owned(),
                            "FFmpegMetadata" => "Embedding metadata…".to_owned(),
                            "FFmpegEmbedSubtitle" => "Embedding subtitles…".to_owned(),
                            "MoveFiles" => "Moving final file…".to_owned(),
                            "SponsorBlock" | "ModifyChapters" => "Applying SponsorBlock…".to_owned(),
                            other if !other.is_empty() => format!("{other} ({status})…"),
                            _ => "Post-processing…".to_owned(),
                        };
                        on_progress(DownloadProgress {
                            progress: 1.0,
                            downloaded_bytes: 0,
                            total_bytes: 0,
                            speed_bps: 0.0,
                            eta_secs: 0,
                            frag_index: 0,
                            frag_count: 0,
                            status_line: label,
                        });
                    }
                    Some(ParsedLine::FinalFile(p)) => {
                        final_files.push(p);
                    }
                    None => {
                        if !line.trim().is_empty() {
                            full_log.push_str(&line);
                            full_log.push('\n');
                        }
                    }
                }
            }
        }

        let stderr_text = stderr_handle.join().unwrap_or_default();
        if !stderr_text.is_empty() {
            full_log.push_str(&stderr_text);
        }

        let status = child_slot
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .map(|mut child| child.wait())
            .transpose()
            .map_err(|e| DownloadFailure::Error {
                friendly: e.to_string(),
                raw: e.to_string(),
                client_dependent: false,
            })?;

        let sig_after = control.load(Ordering::Relaxed);
        if sig_after == CONTROL_PAUSE {
            return Err(DownloadFailure::Paused {
                log: redact_secrets(&full_log),
            });
        }
        if sig_after == CONTROL_CANCEL_KEEP || sig_after == CONTROL_CANCEL_DELETE {
            if sig_after == CONTROL_CANCEL_DELETE {
                cleanup_partial_files(&req.temp_dir);
                cleanup_partial_files(&req.output_dir);
            }
            return Err(DownloadFailure::Canceled {
                log: redact_secrets(&full_log),
            });
        }

        let ok = status.map(|s| s.success()).unwrap_or(false);
        if ok && (!final_files.is_empty() || !stderr_text.contains("ERROR")) {
            let final_path = final_files
                .iter()
                .rev()
                .find(|p| p.exists())
                .cloned()
                .or_else(|| {
                    fs::read_dir(&req.output_dir)
                        .ok()?
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_file())
                        .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
                })
                .ok_or_else(|| DownloadFailure::Error {
                    friendly: "Download finished (or skipped by archive), no new output file produced.".to_owned(),
                    raw: redact_secrets(&full_log),
                    client_dependent: false,
                })?;
            return Ok(DownloadOutcome {
                final_path,
                all_paths: final_files,
                log: redact_secrets(&full_log),
            });
        }

        let (friendly, client_dependent) = classify_error(&stderr_text);
        let has_more = attempt_idx + 1 < total_attempts;
        if client_dependent && has_more {
            continue;
        }
        return Err(DownloadFailure::Error {
            friendly,
            raw: redact_secrets(&full_log),
            client_dependent,
        });
    }

    Err(DownloadFailure::Error {
        friendly: "Download failed after trying fallback clients".to_owned(),
        raw: redact_secrets(&full_log),
        client_dependent: true,
    })
}

/// Legacy compatibility wrapper around `run_download`.
pub struct Canceller {
    cancel: Arc<AtomicBool>,
    control: Arc<AtomicU8>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Canceller {
    pub fn new(cancel: Arc<AtomicBool>, child: Arc<Mutex<Option<Child>>>) -> Self {
        Self {
            cancel,
            control: Arc::new(AtomicU8::new(CONTROL_NONE)),
            child,
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.control.store(CONTROL_CANCEL_DELETE, Ordering::Relaxed);
        stop_child_gracefully(&self.child);
    }
}

pub fn download(
    url: &str,
    quality: &str,
    options: &DownloadOptions,
    output_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
    mut progress: impl FnMut(f64, String),
) -> Result<PathBuf, String> {
    let settings = YtSettings::load();
    let control = Arc::new(AtomicU8::new(CONTROL_NONE));
    let control_poll = control.clone();
    let cancel_poll = cancel.clone();
    let req = DownloadRequest {
        url: url.to_owned(),
        quality: quality.to_owned(),
        audio_only: quality == "audio",
        subs: options.subs,
        thumb: options.thumb,
        chapters: options.chapters,
        embed_metadata: options.metadata,
        write_info_json: options.metadata,
        output_dir,
        ..DownloadRequest::default()
    };
    let res = run_download(&req, &settings, control, child_slot, None, |ev| {
        if cancel_poll.load(Ordering::Relaxed) {
            control_poll.store(CONTROL_CANCEL_DELETE, Ordering::Relaxed);
        }
        progress(ev.progress, ev.status_line);
    });
    match res {
        Ok(out) => Ok(out.final_path),
        Err(DownloadFailure::Paused { .. }) => Err("Download paused".to_owned()),
        Err(DownloadFailure::Canceled { .. }) => Err("Download cancelled".to_owned()),
        Err(DownloadFailure::Error { friendly, .. }) => Err(friendly),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation_handles_schemes_tracking_and_credentials() {
        assert_eq!(
            normalize_and_validate_url("  youtu.be/BaW_jenozKc?si=abc123&t=10 ").unwrap(),
            "https://youtu.be/BaW_jenozKc?t=10"
        );
        assert_eq!(
            normalize_and_validate_url("https://www.youtube.com/@NetworkChuck/videos").unwrap(),
            "https://www.youtube.com/@NetworkChuck/videos"
        );
        assert!(normalize_and_validate_url("file:///etc/passwd").is_err());
        assert!(normalize_and_validate_url("javascript:alert(1)").is_err());
        assert!(normalize_and_validate_url("https://user:pass@youtube.com/watch?v=1").is_err());
    }

    #[test]
    fn classify_url_variants() {
        assert_eq!(
            classify_url("https://www.youtube.com/watch?v=BaW_jenozKc"),
            UrlKind::SingleVideo
        );
        assert_eq!(
            classify_url("https://www.youtube.com/playlist?list=PL123"),
            UrlKind::Playlist
        );
        assert_eq!(
            classify_url("https://www.youtube.com/watch?v=abc&list=PL123"),
            UrlKind::VideoInPlaylist
        );
        assert_eq!(
            classify_url("https://www.youtube.com/@handle/videos"),
            UrlKind::Channel
        );
        assert_eq!(
            classify_url("https://www.tiktok.com/@nasa/video/123"),
            UrlKind::OtherSupported
        );
    }

    #[test]
    fn format_selector_has_fallback() {
        let sel = build_format_selector("1080p", true);
        assert!(sel.contains("avc1"));
        assert!(sel.ends_with("/b"));
        assert_eq!(build_format_selector("audio", false), "ba/b");
    }

    #[test]
    fn template_validation_blocks_traversal() {
        assert!(validate_filename_template("../evil.%(ext)s").is_err());
        assert!(validate_filename_template("/tmp/evil.%(ext)s").is_err());
        assert_eq!(
            validate_filename_template("").unwrap(),
            "%(title).150B [%(id)s].%(ext)s"
        );
    }

    #[test]
    fn sub_langs_excludes_live_chat_when_all() {
        assert_eq!(sanitize_sub_langs("all"), "all,-live_chat");
        assert_eq!(sanitize_sub_langs("en, ar"), "en,ar");
    }

    #[test]
    fn build_download_args_includes_security_and_templates() {
        let req = DownloadRequest {
            url: "https://youtu.be/BaW_jenozKc?si=tracking".to_owned(),
            quality: "720p".to_owned(),
            container: "mkv".to_owned(),
            compat_h264: false,
            output_dir: PathBuf::from("/tmp/out"),
            temp_dir: PathBuf::from("/tmp/tmp"),
            sponsorblock_mode: "remove".to_owned(),
            clip_range: "01:00-02:00".to_owned(),
            ..DownloadRequest::default()
        };
        let args = build_download_args(&req, &YtSettings::default(), None).unwrap();
        assert!(args.contains(&"--ignore-config".to_owned()));
        assert!(args.contains(&"--no-colors".to_owned()));
        assert!(args.contains(&"--merge-output-format".to_owned()));
        assert!(args.contains(&"mkv".to_owned()));
        assert!(args.contains(&"--no-playlist".to_owned()));
        assert!(!args.contains(&"--ignore-errors".to_owned()));
        assert!(args.contains(&"*01:00-02:00".to_owned()));
        let len = args.len();
        assert_eq!(args[len - 2], "--");
        assert_eq!(args[len - 1], "https://youtu.be/BaW_jenozKc");
    }

    #[test]
    fn machine_line_parses_progress_pp_and_file() {
        let dl = parse_machine_line("PROG|downloading|1024|2048|512.5|2|3|10").unwrap();
        assert_eq!(
            dl,
            ParsedLine::Download {
                status: "downloading".to_owned(),
                downloaded: 1024,
                total: 2048,
                speed: 512.5,
                eta: 2,
                frag_idx: 3,
                frag_count: 10,
            }
        );
        let pp = parse_machine_line("PP|started|Merger").unwrap();
        assert_eq!(
            pp,
            ParsedLine::PostProcess {
                status: "started".to_owned(),
                processor: "Merger".to_owned(),
            }
        );
        let file = parse_machine_line("FILE|/tmp/video.mp4").unwrap();
        assert_eq!(file, ParsedLine::FinalFile(PathBuf::from("/tmp/video.mp4")));
    }

    #[test]
    fn error_classifier_maps_common_youtube_errors() {
        let (msg, client_dep) = classify_error("ERROR: Sign in to confirm you're not a bot");
        assert!(client_dep);
        assert!(msg.contains("bot check"));

        let (msg2, client_dep2) = classify_error("ERROR: Private video");
        assert!(!client_dep2);
        assert!(msg2.contains("private"));
    }

    #[test]
    fn redact_secrets_hides_tokens_and_headers() {
        let s = "Authorization: Bearer abc123\nhttps://example.com?po_token=SECRET123&v=1";
        let r = redact_secrets(s);
        assert!(!r.contains("abc123"));
        assert!(!r.contains("SECRET123"));
        assert!(r.contains("v=1"));
    }

    #[test]
    fn extract_quality_choices_filters_storyboards() {
        let info = json!({
            "formats": [
                {"ext": "mhtml", "vcodec": "none", "acodec": "none", "height": 90},
                {"ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "filesize": 1_000_000},
                {"ext": "mp4", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "filesize": 10_000_000},
                {"ext": "webm", "vcodec": "vp9", "acodec": "none", "height": 720, "filesize_approx": 5_000_000}
            ]
        });
        let choices = extract_quality_choices(&info);
        assert_eq!(choices[0].id, "best");
        assert_eq!(choices[1].id, "1080p");
        assert_eq!(choices[1].approx_bytes, 11_000_000);
        assert!(choices[1].has_h264);
        assert_eq!(choices[2].id, "720p");
        assert!(!choices[2].has_h264);
        assert_eq!(choices.last().unwrap().id, "audio");
    }

    #[test]
    fn deduplicate_srt_removes_rolling_duplicates() {
        let raw = "1\n00:00:01,000 --> 00:00:02,000\nHello world\n\n2\n00:00:02,000 --> 00:00:03,000\nHello world\nNext line\n";
        let clean = deduplicate_srt(raw);
        assert_eq!(
            clean,
            "1\n00:00:01,000 --> 00:00:02,000\nHello world\n\n2\n00:00:02,000 --> 00:00:03,000\nNext line"
        );
    }
}
