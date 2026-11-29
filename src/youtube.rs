//! YouTube integration through the system `yt-dlp` binary.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct YtVideo {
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

pub fn is_url(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

pub fn is_youtube(text: &str) -> bool {
    text.contains("youtube.com") || text.contains("youtu.be")
}

/// Keep only the video id, dropping list/index/t parameters (same as the Python helper).
pub fn clean_youtube_url(url: &str) -> String {
    let trimmed = url.trim();
    if let Some(rest) = trimmed.split("youtu.be/").nth(1) {
        let id = rest.split(['?', '&', '/']).next().unwrap_or("");
        if !id.is_empty() {
            return format!("https://www.youtube.com/watch?v={id}");
        }
    }
    if let Some(rest) = trimmed.split("/shorts/").nth(1) {
        let id = rest.split(['?', '&', '/']).next().unwrap_or("");
        if !id.is_empty() {
            return format!("https://www.youtube.com/watch?v={id}");
        }
    }
    if let Some(query) = trimmed.split(['?', '&']).find(|part| part.starts_with("v=")) {
        let id = query.trim_start_matches("v=");
        if !id.is_empty() {
            return format!("https://www.youtube.com/watch?v={id}");
        }
    }
    trimmed.to_owned()
}

pub fn has_video_id(url: &str) -> bool {
    url.split(['?', '&']).any(|part| part.starts_with("v=")) || url.contains("youtu.be/") || url.contains("/shorts/")
}

pub fn is_playlist(url: &str) -> bool {
    url.contains("list=") || url.contains("playlist?")
}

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

fn parse_json_lines(text: &str) -> Vec<YtVideo> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|data| {
            let url = video_url(&data)?;
            Some(YtVideo {
                title: data
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("YouTube video")
                    .to_owned(),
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
        })
        .collect()
}

pub fn search(query: &str) -> Result<Vec<YtVideo>, String> {
    let target = format!("ytsearch5:{query}");
    let output = Command::new("yt-dlp")
        .args([
            &target,
            "--dump-json",
            "--flat-playlist",
            "--no-warnings",
            "--ignore-errors",
        ])
        .output()
        .map_err(|e| format!("yt-dlp could not be started: {e}"))?;
    if !output.status.success() && output.stdout.is_empty() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(parse_json_lines(&String::from_utf8_lossy(&output.stdout)))
}

pub fn fetch_playlist(url: &str) -> Vec<YtVideo> {
    let Ok(output) = Command::new("yt-dlp")
        .args([
            "--flat-playlist",
            "--dump-json",
            "--ignore-errors",
            "--no-warnings",
            url,
        ])
        .output()
    else {
        return Vec::new();
    };
    parse_json_lines(&String::from_utf8_lossy(&output.stdout))
}

pub fn fetch_first_video(url: &str) -> Option<String> {
    let output = Command::new("yt-dlp")
        .args([
            "--flat-playlist",
            "--playlist-items",
            "1",
            "--dump-json",
            "--no-warnings",
            url,
        ])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let data: Value = serde_json::from_str(text.lines().next()?).ok()?;
    video_url(&data)
}

pub fn fetch_info(url: &str) -> Option<Value> {
    let output = Command::new("yt-dlp")
        .args(["--dump-json", "--no-warnings", "--skip-download", url])
        .output()
        .ok()?;
    serde_json::from_str(&String::from_utf8_lossy(&output.stdout)).ok()
}

pub fn fetch_subtitles(url: &str) -> Vec<SubtitleTrack> {
    let Some(info) = fetch_info(url) else {
        return Vec::new();
    };
    let mut tracks = Vec::new();
    if let Some(subs) = info.get("subtitles").and_then(Value::as_object) {
        for (code, formats) in subs {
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

/// Download a subtitle track next to the OS temp directory and return the file path.
pub fn download_subtitle(url: &str, code: &str) -> Option<PathBuf> {
    let auto = code.starts_with("auto-");
    let lang = code.replace("auto-", "");
    let dir = std::env::temp_dir().join("hardplayer_subs");
    let _ = std::fs::create_dir_all(&dir);
    let stem = format!("sub_{}_{}", std::process::id(), lang.replace(['/', ':'], "_"));
    let template = dir.join(format!("{stem}.%(ext)s"));

    let mut cmd = Command::new("yt-dlp");
    cmd.args(["--skip-download", "--no-warnings", "--quiet"]);
    if auto {
        cmd.args(["--write-auto-subs", "--sub-langs", &lang]);
    } else {
        cmd.args(["--write-subs", "--sub-langs", &lang]);
    }
    cmd.arg("-o").arg(&template).arg(url);
    let _ = cmd.output();

    for ext in ["vtt", "srt", "ass", "lrc", "json3"] {
        let path = dir.join(format!("{stem}.{ext}"));
        if path.exists() {
            return Some(path);
        }
    }
    None
}

pub fn format_for(quality: &str) -> &'static str {
    match quality {
        "1080p" => "bestvideo[height<=1080]+bestaudio/best[height<=1080]",
        "720p" => "bestvideo[height<=720]+bestaudio/best[height<=720]",
        "480p" => "bestvideo[height<=480]+bestaudio/best[height<=480]",
        "audio" => "bestaudio/best",
        _ => "bestvideo+bestaudio/best",
    }
}

#[derive(Debug, Clone, Default)]
pub struct DownloadOptions {
    pub subs: bool,
    pub thumb: bool,
    pub chapters: bool,
    pub metadata: bool,
}

pub struct Canceller {
    cancel: Arc<AtomicBool>,
    child: Arc<Mutex<Option<std::process::Child>>>,
}

impl Canceller {
    pub fn new(cancel: Arc<AtomicBool>, child: Arc<Mutex<Option<std::process::Child>>>) -> Self {
        Self { cancel, child }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Ok(mut child) = self.child.lock() {
            if let Some(child) = child.as_mut() {
                let _ = child.kill();
            }
        }
    }
}

/// Download a YouTube video. Progress is reported as (0.0..=1.0, status line).
pub fn download(
    url: &str,
    quality: &str,
    options: &DownloadOptions,
    output_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<std::process::Child>>>,
    mut progress: impl FnMut(f64, String),
) -> Result<PathBuf, String> {
    if !output_dir.exists() {
        return Err(format!("Download folder does not exist: {}", output_dir.display()));
    }
    let template = output_dir.join("%(title)s [%(id)s].%(ext)s");
    let mut cmd = Command::new("yt-dlp");
    cmd.arg("-f")
        .arg(format_for(quality))
        .arg("-o")
        .arg(&template)
        .arg("--newline")
        .arg("--ignore-errors")
        .arg("--no-warnings");

    if options.subs {
        cmd.args([
            "--write-subs",
            "--write-auto-subs",
            "--sub-langs",
            "en,ar,all",
            "--convert-subs",
            "srt",
            "--embed-subs",
        ]);
    }
    if options.thumb {
        cmd.args(["--write-thumbnail", "--convert-thumbnails", "jpg", "--embed-thumbnail"]);
    }
    if options.chapters {
        cmd.arg("--embed-chapters");
    }
    if options.metadata {
        cmd.arg("--write-info-json");
    }
    cmd.arg(url);

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut process = cmd
        .spawn()
        .map_err(|e| format!("Could not start yt-dlp: {e}"))?;
    let stdout = process.stdout.take();
    let stderr = process.stderr.take();
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(process);
    }

    let mut last_path: Option<PathBuf> = None;
    let mut last_percent = 0.0_f64;

    if let Some(stdout) = stdout {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if let Some(rest) = line.split("Destination:").nth(1) {
                last_path = Some(PathBuf::from(rest.trim()));
                progress(last_percent, format!("Downloading {}", rest.trim()));
            }
            if let Some(rest) = line.split("Merging formats into").nth(1) {
                let path = rest.trim().trim_matches('"');
                last_path = Some(PathBuf::from(path));
                progress(1.0, "Merging video and audio…".to_owned());
            }
            if let Some(percent) = parse_percent(&line) {
                last_percent = percent / 100.0;
                let detail = line
                    .split("[download]")
                    .nth(1)
                    .map(str::trim)
                    .unwrap_or(line.trim());
                progress(last_percent, detail.to_owned());
            }
            if line.contains("[ExtractAudio]") || line.contains("[Fixup") {
                progress(last_percent, "Post-processing…".to_owned());
            }
        }
    }
    if let Some(stderr) = stderr {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if line.contains("ERROR") {
                return Err(line.trim().to_owned());
            }
        }
    }

    let status = child_slot
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
        .map(|mut child| child.wait())
        .transpose()
        .map_err(|e| e.to_string())?;

    if cancel.load(Ordering::Relaxed) {
        return Err("Download cancelled".to_owned());
    }
    if let Some(status) = status {
        if !status.success() {
            return Err(format!("yt-dlp exited with status {status}"));
        }
    }
    if let Some(path) = last_path {
        // yt-dlp reports the merged file at the end; prefer an existing file.
        if path.exists() {
            progress(1.0, "Done".to_owned());
            return Ok(path);
        }
    }
    // Fall back to the newest file in the output directory.
    let newest = std::fs::read_dir(&output_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .max_by_key(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok());
    newest.ok_or_else(|| "Download finished but the output file was not found".to_owned())
}

fn parse_percent(line: &str) -> Option<f64> {
    let marker = line.find("[download]")?;
    let rest = &line[marker + "[download]".len()..];
    let token = rest.split_whitespace().find(|token| token.ends_with('%'))?;
    token.trim_end_matches('%').parse::<f64>().ok()
}

pub fn apply_subtitle_args(cmd: &mut Vec<String>, subs: bool) {
    if subs {
        cmd.extend(
            ["--write-subs", "--write-auto-subs", "--sub-langs", "en,ar", "--convert-subs", "srt", "--embed-subs"]
                .iter()
                .map(|s| (*s).to_owned()),
        );
    }
}
