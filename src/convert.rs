//! Video/audio/image conversion through the system `ffmpeg`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct Canceller {
    pub cancel: Arc<AtomicBool>,
    pub child: Arc<Mutex<Option<std::process::Child>>>,
}

impl Canceller {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Ok(mut child) = self.child.lock() {
            if let Some(child) = child.as_mut() {
                let _ = child.kill();
            }
        }
    }
}

fn output_path(mode: &str, input: &Path) -> PathBuf {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let dir = input.parent().unwrap_or_else(|| Path::new("."));
    let (suffix, ext) = match mode {
        "To MP4" => ("_converted", "mp4"),
        "To MKV" => ("_converted", "mkv"),
        "To WebM" => ("_converted", "webm"),
        "To DaVinci" => ("_davinci", "mov"),
        "Mute Video" => ("_muted", "mp4"),
        "To MP3" => ("_audio", "mp3"),
        "Extract Audio" => ("_extracted", "m4a"),
        "To JPG" => ("_frame", "jpg"),
        "To WebP" => ("_animated", "webp"),
        "To GIF" => ("_animated", "gif"),
        _ => ("_converted", "mp4"),
    };
    dir.join(format!("{stem}{suffix}.{ext}"))
}

pub fn build_command(mode: &str, encoder: &str, input: &Path, output: &Path) -> Vec<String> {
    let input = input.to_string_lossy().into_owned();
    let output = output.to_string_lossy().into_owned();
    let nvenc = encoder.contains("NVENC");
    let cuda = encoder.contains("CUDA");

    let mut args: Vec<String> = vec!["-y".into()];
    if cuda {
        args.extend(["-hwaccel".into(), "cuda".into()]);
    }
    if nvenc {
        args.extend([
            "-hwaccel".into(),
            "cuda".into(),
            "-hwaccel_output_format".into(),
            "cuda".into(),
        ]);
    }
    args.extend(["-i".into(), input.clone()]);

    match mode {
        "To MP4" => {
            if nvenc {
                args.extend([
                    "-c:v".into(), "h264_nvenc".into(), "-preset".into(), "p6".into(),
                    "-tune".into(), "hq".into(), "-b:v".into(), "5M".into(),
                ]);
            } else {
                args.extend([
                    "-c:v".into(), "libx264".into(), "-preset".into(), "fast".into(),
                    "-crf".into(), "23".into(), "-movflags".into(), "+faststart".into(),
                ]);
            }
            args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into()]);
        }
        "To MKV" => {
            if nvenc {
                args.extend(["-c:v".into(), "h264_nvenc".into(), "-preset".into(), "p6".into()]);
            } else {
                args.extend([
                    "-c:v".into(), "libx264".into(), "-preset".into(), "fast".into(),
                    "-crf".into(), "23".into(),
                ]);
            }
            args.extend(["-c:a".into(), "aac".into()]);
        }
        "To WebM" => {
            if nvenc {
                args.extend([
                    "-c:v".into(), "h264_nvenc".into(), "-f".into(), "matroska".into(),
                ]);
            } else {
                args.extend([
                    "-c:v".into(), "libvpx-vp9".into(), "-crf".into(), "30".into(),
                    "-b:v".into(), "0".into(),
                ]);
            }
            args.extend(["-c:a".into(), "libopus".into()]);
        }
        "To DaVinci" => {
            if cuda {
                args.extend([
                    "-c:v".into(), "dnxhd".into(), "-profile:v".into(), "dnxhr_sq".into(),
                    "-pix_fmt".into(), "yuv422p".into(),
                ]);
            } else {
                args.extend([
                    "-c:v".into(), "prores_ks".into(), "-profile:v".into(), "3".into(),
                    "-vendor".into(), "apl0".into(), "-pix_fmt".into(), "yuv422p10le".into(),
                ]);
            }
            args.extend(["-c:a".into(), "pcm_s16le".into()]);
        }
        "Mute Video" => {
            args.extend(["-c:v".into(), "copy".into(), "-an".into()]);
        }
        "To MP3" => {
            args.extend([
                "-vn".into(), "-c:a".into(), "libmp3lame".into(), "-q:a".into(), "2".into(),
            ]);
        }
        "Extract Audio" => {
            args.extend(["-vn".into(), "-c:a".into(), "copy".into()]);
        }
        "To JPG" => {
            args.extend([
                "-ss".into(), "00:00:03".into(), "-frames:v".into(), "1".into(),
                "-q:v".into(), "2".into(),
            ]);
        }
        "To WebP" => {
            args.extend([
                "-vcodec".into(), "libwebp".into(), "-lossless".into(), "0".into(),
                "-qscale".into(), "75".into(), "-preset".into(), "default".into(),
                "-loop".into(), "0".into(), "-an".into(),
            ]);
        }
        "To GIF" => {
            args.extend([
                "-vf".into(),
                "fps=15,scale=480:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse"
                    .into(),
                "-loop".into(), "0".into(),
            ]);
        }
        _ => {
            args.extend(["-c:v".into(), "libx264".into(), "-c:a".into(), "aac".into()]);
        }
    }

    args.push(output);
    args
}

fn probe_duration(input: &Path) -> Option<f64> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(input)
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .ok()
}

/// Run a conversion. Progress is reported as (0.0..=1.0, status).
pub fn run(
    mode: &str,
    encoder: &str,
    input: &Path,
    cancel: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<std::process::Child>>>,
    mut progress: impl FnMut(f64, String),
) -> Result<PathBuf, String> {
    if !input.exists() {
        return Err("Select an input file first".to_owned());
    }
    let output = output_path(mode, input);
    let duration = probe_duration(input).filter(|d| *d > 0.0);
    let mut args = vec!["-progress".to_owned(), "pipe:1".to_owned(), "-nostats".to_owned()];
    args.extend(build_command(mode, encoder, input, &output));

    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start ffmpeg: {e}"))?;
    let stdout = child.stdout.take();
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }

    let mut last = 0.0;
    if let Some(stdout) = stdout {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if let Some(value) = line.strip_prefix("out_time_us=") {
                if let (Ok(us), Some(duration)) = (value.trim().parse::<f64>(), duration) {
                    let seconds = us / 1_000_000.0;
                    last = (seconds / duration).clamp(0.0, 1.0);
                    progress(
                        last,
                        format!(
                            "{} / {} ({:.0}%)",
                            crate::config::format_time(seconds, false),
                            crate::config::format_time(duration, false),
                            last * 100.0
                        ),
                    );
                }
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
        return Err("Conversion cancelled".to_owned());
    }
    if let Some(status) = status {
        if !status.success() {
            return Err(format!("ffmpeg failed with status {status}"));
        }
    }
    progress(1.0, format!("Saved {}", output.display()));
    Ok(output)
}
