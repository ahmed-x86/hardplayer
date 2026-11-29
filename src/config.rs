//! Configuration, cache files, resume positions and small platform helpers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "avi", "ts", "m4v", "mov"];

pub fn cache_dir() -> PathBuf {
    home().join(".cache").join("hardplayer")
}

pub fn config_dir() -> PathBuf {
    home().join(".config").join("hardplayer")
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn read_trimmed(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim();
    if text.is_empty() { None } else { Some(text.to_owned()) }
}

fn write_file(path: &Path, value: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, value)
}

/// Persisted user choices (mirrors the original `~/.cache/hardplayer/*.txt` files).
#[derive(Debug, Clone)]
pub struct Settings {
    pub hwdec: Option<String>,
    pub yt_extension: Option<String>,
    pub download_dir: Option<PathBuf>,
}

impl Settings {
    pub fn load() -> Self {
        let dir = cache_dir();
        Self {
            hwdec: read_trimmed(&dir.join("hw.txt")),
            yt_extension: read_trimmed(&dir.join("youtube_video_ext.txt")),
            download_dir: read_trimmed(&dir.join("download_path.txt")).map(PathBuf::from),
        }
    }

    pub fn save_hwdec(&mut self, value: &str) -> std::io::Result<()> {
        self.hwdec = Some(value.to_owned());
        write_file(&cache_dir().join("hw.txt"), value)
    }

    pub fn reset_hwdec(&mut self) -> std::io::Result<()> {
        self.hwdec = None;
        let path = cache_dir().join("hw.txt");
        if path.exists() { fs::remove_file(path)?; }
        Ok(())
    }

    pub fn save_extension(&mut self, ext: &str) -> std::io::Result<()> {
        self.yt_extension = Some(ext.to_owned());
        write_file(&cache_dir().join("youtube_video_ext.txt"), ext)
    }

    pub fn reset_extension(&mut self) -> std::io::Result<()> {
        self.yt_extension = None;
        let path = cache_dir().join("youtube_video_ext.txt");
        if path.exists() { fs::remove_file(path)?; }
        Ok(())
    }

    pub fn save_download_dir(&mut self, dir: &Path) -> std::io::Result<()> {
        self.download_dir = Some(dir.to_path_buf());
        write_file(&cache_dir().join("download_path.txt"), &dir.to_string_lossy())
    }

    pub fn reset_download_dir(&mut self) -> std::io::Result<()> {
        self.download_dir = None;
        let path = cache_dir().join("download_path.txt");
        if path.exists() { fs::remove_file(path)?; }
        Ok(())
    }

    pub fn extension(&self) -> &str {
        self.yt_extension.as_deref().unwrap_or("mp4")
    }

    pub fn download_dir(&self) -> PathBuf {
        self.download_dir
            .clone()
            .filter(|p| p.exists())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }
}

/// Resume positions, stored as JSON in `~/.config/hardplayer/resume_data.json`.
#[derive(Debug, Default)]
pub struct ResumeStore {
    path: PathBuf,
    data: HashMap<String, f64>,
}

impl ResumeStore {
    pub fn load() -> Self {
        let path = config_dir().join("resume_data.json");
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<HashMap<String, f64>>(&text).ok())
            .unwrap_or_default();
        Self { path, data }
    }

    pub fn get(&self, source: &str) -> f64 {
        self.data.get(source).copied().unwrap_or(0.0)
    }

    pub fn save(&mut self, source: &str, position: f64, duration: Option<f64>) {
        if source.is_empty() || position < 0.0 {
            return;
        }
        if let Some(duration) = duration {
            if duration > 0.0 && duration - position < 5.0 {
                self.clear(source);
                return;
            }
        }
        if position < 5.0 {
            return;
        }
        self.data.insert(source.to_owned(), position);
        self.flush();
    }

    pub fn clear(&mut self, source: &str) {
        if self.data.remove(source).is_some() {
            self.flush();
        }
    }

    fn flush(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.data) {
            let _ = fs::write(&self.path, text);
        }
    }
}

/// Locale-independent time formatting shared by the UI and dialogs.
pub fn format_time(seconds: f64, force_hours: bool) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "00:00".to_owned();
    }
    let total = seconds as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 || force_hours {
        format!("{hours:02}:{minutes:02}:{secs:02}")
    } else {
        format!("{minutes:02}:{secs:02}")
    }
}

/// Detected decoding backends, mirroring the original `hw_decoding.py`.
pub fn hardware_options() -> Vec<(String, String)> {
    let mut options = vec![("CPU (Software Decoding)".to_owned(), "no".to_owned())];

    let gpu_info = run("lspci", &[]).unwrap_or_default().to_lowercase();
    if gpu_info.contains("intel") {
        options.push(("Intel GPU (vaapi)".to_owned(), "vaapi".to_owned()));
    }
    if gpu_info.contains("amd") || gpu_info.contains("ati") {
        options.push(("AMD GPU (vaapi)".to_owned(), "vaapi".to_owned()));
    }
    if gpu_info.contains("nvidia") {
        let has_smi = Command::new("nvidia-smi")
            .arg("--query-gpu=compute_cap")
            .arg("--format=csv,noheader")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if has_smi {
            let cc = run(
                "nvidia-smi",
                &["--query-gpu=compute_cap", "--format=csv,noheader"],
            )
            .unwrap_or_default();
            let major = cc
                .split('.')
                .next()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(6);
            if major < 6 {
                options.push((
                    "Nvidia GPU (Maxwell/Older, nvdec-copy)".to_owned(),
                    "nvdec-copy".to_owned(),
                ));
            } else {
                options.push(("Nvidia GPU (nvdec)".to_owned(), "nvdec".to_owned()));
            }
        } else {
            options.push(("Nvidia GPU (nvdec-copy)".to_owned(), "nvdec-copy".to_owned()));
        }
    }
    if run("lsmod", &[]).unwrap_or_default().to_lowercase().contains("nouveau") {
        options.push(("Nvidia Open Source (vaapi)".to_owned(), "vaapi".to_owned()));
    }
    options
}

pub fn run(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn zenity(args: &[&str]) -> Option<String> {
    let out = Command::new("zenity").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if value.is_empty() { None } else { Some(value) }
}

pub fn pick_file(title: &str, video_only: bool) -> Option<PathBuf> {
    let title_arg = format!("--title={title}");
    let mut args = vec!["--file-selection", title_arg.as_str()];
    if video_only {
        args.push("--file-filter=Video files | *.mp4 *.mkv *.webm *.avi *.ts *.m4v *.mov");
    }
    args.push("--file-filter=All files | *");
    zenity(&args).map(PathBuf::from)
}

pub fn pick_folder(title: &str) -> Option<PathBuf> {
    zenity(&["--file-selection", "--directory", &format!("--title={title}")]).map(PathBuf::from)
}

/// Files in the same folder as `file`, in the same order as the Python version.
pub fn scan_folder(file: &Path) -> Vec<PathBuf> {
    let Some(folder) = file.parent() else {
        return vec![file.to_path_buf()];
    };
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(folder) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
                    files.push(path);
                }
            }
        }
    }
    files.sort();
    if !files.iter().any(|p| p == file) {
        files.push(file.to_path_buf());
        files.sort();
    }
    files
}

pub fn ffmpeg_version() -> String {
    let mut text = String::new();
    match run("ffmpeg", &["-version"]) {
        Some(out) => {
            for line in out.lines().take(2) {
                text.push_str(line);
                text.push('\n');
            }
        }
        None => text.push_str("FFmpeg was not found in PATH.\n"),
    }
    if let Some(out) = run("mpv", &["--version"]) {
        if let Some(line) = out.lines().next() {
            text.push('\n');
            text.push_str(line);
        }
    }
    text.push_str(&format!(
        "\n\nyt-dlp: {}",
        if Command::new("yt-dlp").arg("--version").output().is_ok() {
            "available"
        } else {
            "missing"
        }
    ));
    text
}
