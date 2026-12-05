//! Multi-job download queue, pause/resume, fallback retries, and persistent history.

use std::fs;
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use serde_json::{Value, json};

use crate::config;
use crate::youtube::{
    self, CONTROL_CANCEL_DELETE, CONTROL_CANCEL_KEEP, CONTROL_NONE, CONTROL_PAUSE,
    DownloadFailure, DownloadOutcome, DownloadRequest, YtSettings,
};

const FALLBACK_CLIENTS: &[&str] = &["mweb", "tv", "web_safari", "android_vr"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Downloading,
    PostProcessing,
    Paused,
    Completed,
    Failed,
    Canceled,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Queued => "queued",
            JobStatus::Downloading => "downloading",
            JobStatus::PostProcessing => "postprocessing",
            JobStatus::Paused => "paused",
            JobStatus::Completed => "completed",
            JobStatus::Failed => "failed",
            JobStatus::Canceled => "canceled",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, JobStatus::Downloading | JobStatus::PostProcessing)
    }
}

#[derive(Debug, Clone)]
pub struct DownloadJob {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub preset_label: String,
    pub request: DownloadRequest,
    pub status: JobStatus,
    pub progress: f64,
    pub status_line: String,
    pub output_path: Option<PathBuf>,
    pub error_friendly: String,
    pub error_raw: String,
    pub can_retry_client: bool,
    pub client_idx: Option<usize>,
    pub control: Arc<AtomicU8>,
    pub child: Arc<Mutex<Option<Child>>>,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub path: String,
    pub preset: String,
    pub size_bytes: u64,
    pub timestamp: u64,
}

#[derive(Debug)]
pub enum QueueEvent {
    Progress {
        id: u64,
        progress: f64,
        status_line: String,
        is_postprocess: bool,
    },
    Finished {
        id: u64,
        outcome: Result<DownloadOutcome, DownloadFailure>,
    },
}

pub struct DownloadManager {
    pub jobs: Vec<DownloadJob>,
    pub history: Vec<HistoryEntry>,
    next_id: u64,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            jobs: Vec::new(),
            history: load_history(),
            next_id: 1,
        }
    }

    pub fn enqueue(
        &mut self,
        title: String,
        preset_label: String,
        request: DownloadRequest,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let url = request.url.clone();
        let display_title = if title.trim().is_empty() {
            url.clone()
        } else {
            title
        };
        self.jobs.insert(
            0,
            DownloadJob {
                id,
                url,
                title: display_title,
                preset_label,
                request,
                status: JobStatus::Queued,
                progress: 0.0,
                status_line: "Waiting in queue…".to_owned(),
                output_path: None,
                error_friendly: String::new(),
                error_raw: String::new(),
                can_retry_client: false,
                client_idx: None,
                control: Arc::new(AtomicU8::new(CONTROL_NONE)),
                child: Arc::new(Mutex::new(None)),
            },
        );
        id
    }

    pub fn active_count(&self) -> usize {
        self.jobs.iter().filter(|j| j.status.is_active()).count()
    }

    pub fn is_in_history_or_queue(&self, url: &str) -> bool {
        let clean = youtube::clean_youtube_url(url);
        self.jobs.iter().any(|j| {
            j.status != JobStatus::Canceled
                && (j.url == url || youtube::clean_youtube_url(&j.url) == clean)
        }) || self
            .history
            .iter()
            .any(|h| h.url == url || youtube::clean_youtube_url(&h.url) == clean)
    }

    pub fn pump(&mut self, settings: &YtSettings, tx: &mpsc::Sender<QueueEvent>) {
        let max_active = settings.concurrent_jobs.clamp(1, 3) as usize;
        let mut active = self.active_count();
        if active >= max_active {
            return;
        }

        // Start oldest queued jobs first (queued entries sit towards the back because new jobs insert at 0).
        let indices: Vec<usize> = self
            .jobs
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, j)| j.status == JobStatus::Queued)
            .map(|(idx, _)| idx)
            .collect();

        for idx in indices {
            if active >= max_active {
                break;
            }
            let job = &mut self.jobs[idx];
            job.status = JobStatus::Downloading;
            job.status_line = "Starting…".to_owned();
            job.error_friendly.clear();
            job.error_raw.clear();
            job.control.store(CONTROL_NONE, Ordering::Relaxed);

            let id = job.id;
            let req = job.request.clone();
            let control = job.control.clone();
            let child_slot = job.child.clone();
            let client_force = job
                .client_idx
                .and_then(|ci| FALLBACK_CLIENTS.get(ci).copied());
            let settings_clone = settings.clone();
            let tx_clone = tx.clone();

            thread::spawn(move || {
                let progress_tx = tx_clone.clone();
                let outcome = youtube::run_download(
                    &req,
                    &settings_clone,
                    control,
                    child_slot,
                    client_force,
                    move |ev| {
                        let is_pp = ev.status_line.contains("Merging")
                            || ev.status_line.contains("Converting")
                            || ev.status_line.contains("Embedding")
                            || ev.status_line.contains("Moving")
                            || ev.status_line.contains("SponsorBlock")
                            || ev.status_line.contains("Post-processing");
                        let _ = progress_tx.send(QueueEvent::Progress {
                            id,
                            progress: ev.progress,
                            status_line: ev.status_line,
                            is_postprocess: is_pp,
                        });
                    },
                );
                let _ = tx_clone.send(QueueEvent::Finished { id, outcome });
            });

            active += 1;
        }
    }

    pub fn handle_event(
        &mut self,
        event: QueueEvent,
        settings: &YtSettings,
        tx: &mpsc::Sender<QueueEvent>,
    ) -> Option<(u64, Result<PathBuf, String>)> {
        match event {
            QueueEvent::Progress {
                id,
                progress,
                status_line,
                is_postprocess,
            } => {
                if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
                    if job.status.is_active() {
                        job.progress = progress;
                        job.status_line = status_line;
                        job.status = if is_postprocess {
                            JobStatus::PostProcessing
                        } else {
                            JobStatus::Downloading
                        };
                    }
                }
                None
            }
            QueueEvent::Finished { id, outcome } => {
                let mut notify: Option<(u64, Result<PathBuf, String>)> = None;
                if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
                    match outcome {
                        Ok(done) => {
                            job.status = JobStatus::Completed;
                            job.progress = 1.0;
                            job.status_line = format!("Saved: {}", done.final_path.display());
                            job.output_path = Some(done.final_path.clone());
                            let size_bytes = fs::metadata(&done.final_path)
                                .map(|m| m.len())
                                .unwrap_or(0);
                            let entry = HistoryEntry {
                                url: job.url.clone(),
                                title: job.title.clone(),
                                path: done.final_path.to_string_lossy().into_owned(),
                                preset: job.preset_label.clone(),
                                size_bytes,
                                timestamp: config::unix_timestamp(),
                            };
                            self.history.insert(0, entry);
                            self.history.truncate(200);
                            save_history(&self.history);
                            notify = Some((id, Ok(done.final_path)));
                        }
                        Err(DownloadFailure::Paused { .. }) => {
                            job.status = JobStatus::Paused;
                            job.status_line = "Paused (partial file kept for resume)".to_owned();
                        }
                        Err(DownloadFailure::Canceled { .. }) => {
                            job.status = JobStatus::Canceled;
                            job.status_line = "Canceled".to_owned();
                        }
                        Err(DownloadFailure::Error {
                            friendly,
                            raw,
                            client_dependent,
                        }) => {
                            job.status = JobStatus::Failed;
                            job.status_line = friendly.clone();
                            job.error_friendly = friendly.clone();
                            job.error_raw = raw;
                            job.can_retry_client = client_dependent;
                            notify = Some((id, Err(friendly)));
                        }
                    }
                }
                self.pump(settings, tx);
                notify
            }
        }
    }

    pub fn pause(&mut self, id: u64) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            if job.status.is_active() {
                job.control.store(CONTROL_PAUSE, Ordering::Relaxed);
                job.status_line = "Pausing…".to_owned();
                let child = job.child.clone();
                thread::spawn(move || youtube::stop_child_gracefully(&child));
            }
        }
    }

    pub fn resume(&mut self, id: u64, settings: &YtSettings, tx: &mpsc::Sender<QueueEvent>) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            if matches!(job.status, JobStatus::Paused | JobStatus::Failed | JobStatus::Canceled) {
                job.control.store(CONTROL_NONE, Ordering::Relaxed);
                job.status = JobStatus::Queued;
                job.status_line = "Resuming in queue…".to_owned();
                job.error_friendly.clear();
            }
        }
        self.pump(settings, tx);
    }

    pub fn retry_next_client(
        &mut self,
        id: u64,
        settings: &YtSettings,
        tx: &mpsc::Sender<QueueEvent>,
    ) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            let next_idx = match job.client_idx {
                Some(i) => (i + 1) % FALLBACK_CLIENTS.len(),
                None => 0,
            };
            job.client_idx = Some(next_idx);
            job.control.store(CONTROL_NONE, Ordering::Relaxed);
            job.status = JobStatus::Queued;
            job.status_line = format!("Queued with client '{}'…", FALLBACK_CLIENTS[next_idx]);
            job.error_friendly.clear();
        }
        self.pump(settings, tx);
    }

    pub fn cancel(&mut self, id: u64, delete_parts: bool) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            let code = if delete_parts {
                CONTROL_CANCEL_DELETE
            } else {
                CONTROL_CANCEL_KEEP
            };
            job.control.store(code, Ordering::Relaxed);
            if job.status.is_active() {
                job.status_line = "Cancelling…".to_owned();
                let child = job.child.clone();
                thread::spawn(move || youtube::stop_child_gracefully(&child));
            } else {
                job.status = JobStatus::Canceled;
                job.status_line = "Canceled".to_owned();
            }
        }
    }

    pub fn clear_finished(&mut self) {
        self.jobs
            .retain(|j| !matches!(j.status, JobStatus::Completed | JobStatus::Canceled));
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        save_history(&self.history);
    }

    pub fn find(&self, id: u64) -> Option<&DownloadJob> {
        self.jobs.iter().find(|j| j.id == id)
    }
}

fn history_path() -> PathBuf {
    config::data_dir().join("yt_history.json")
}

fn load_history() -> Vec<HistoryEntry> {
    let Ok(text) = fs::read_to_string(history_path()) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|v| {
            Some(HistoryEntry {
                url: v.get("url")?.as_str()?.to_owned(),
                title: v.get("title")?.as_str()?.to_owned(),
                path: v.get("path")?.as_str()?.to_owned(),
                preset: v
                    .get("preset")
                    .and_then(Value::as_str)
                    .unwrap_or("best")
                    .to_owned(),
                size_bytes: v.get("size_bytes").and_then(Value::as_u64).unwrap_or(0),
                timestamp: v.get("timestamp").and_then(Value::as_u64).unwrap_or(0),
            })
        })
        .collect()
}

fn save_history(entries: &[HistoryEntry]) {
    let path = history_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let arr: Vec<Value> = entries
        .iter()
        .map(|e| {
            json!({
                "url": e.url,
                "title": e.title,
                "path": e.path,
                "preset": e.preset,
                "size_bytes": e.size_bytes,
                "timestamp": e.timestamp,
            })
        })
        .collect();
    if let Ok(text) = serde_json::to_string_pretty(&arr) {
        let _ = fs::write(path, text);
    }
}
