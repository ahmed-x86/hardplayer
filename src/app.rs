//! Application controller: wires libmpv, the Slint UI, yt-dlp, ffmpeg and MPRIS.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::config::{self, ResumeStore, Settings, format_time};
use crate::convert::{self, Canceller as ConvertCanceller};
use crate::mpv::{Mpv, RenderHandle};
use crate::mpris::{self, Command as MprisCommand, Snapshot};
use crate::youtube::{self, Canceller as YtCanceller, DownloadOptions, SubtitleTrack, YtVideo};
use crate::{App, MainWindow, Convert, Download, Logic, MenuEntry, SearchEntry, Track};

#[derive(Clone, Debug, Default)]
pub struct Cli {
    pub path: Option<String>,
    pub device: Option<String>,
    pub quality: Option<String>,
    pub search: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayKind {
    Local,
    Youtube,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoopMode {
    None,
    Playlist,
    Track,
}

impl LoopMode {
    fn as_str(self) -> &'static str {
        match self {
            LoopMode::None => "None",
            LoopMode::Playlist => "Playlist",
            LoopMode::Track => "Track",
        }
    }
}

struct TrackData {
    title: String,
    detail: String,
    url: String,
    is_url: bool,
}

struct PendingPlay {
    source: String,
    kind: PlayKind,
}

fn task_cancel(cancel: Arc<AtomicBool>, child: Arc<Mutex<Option<std::process::Child>>>) -> Task {
    Task::Download(YtCanceller::new(cancel, child))
}

enum Task {
    Download(YtCanceller),
    Convert(ConvertCanceller),
}

impl Task {
    fn cancel(&self) {
        match self {
            Task::Download(canceller) => canceller.cancel(),
            Task::Convert(canceller) => canceller.cancel(),
        }
    }
}

enum AsyncEvent {
    Search(Vec<YtVideo>),
    Playlist(Vec<YtVideo>),
    FirstVideo { url: String, playlist: String },
    Subtitles(Vec<SubtitleTrack>),
    SubtitleFile(PathBuf, String),
    DownloadProgress(f64, String),
    DownloadDone(Result<PathBuf, String>),
    ConvertProgress(f64, String),
    ConvertDone(Result<PathBuf, String>),
    Toast(String),
}

pub struct Core {
    ui: MainWindow,
    mpv: Mpv,
    render: RenderHandle,
    settings: Settings,
    resume: ResumeStore,
    cli: Cli,

    playlist: Vec<TrackData>,
    current: usize,
    loop_mode: LoopMode,
    source: String,
    subtitles_on: bool,
    subtitle_tracks: Vec<SubtitleTrack>,
    subtitle_status: String,
    quality: String,
    chosen_format: String,
    eof_handled: bool,

    pending_hw_local: Option<PathBuf>,
    pending_hw_url: Option<String>,
    pending_quality_url: Option<String>,
    pending_playlist: Option<String>,
    pending_resume: Option<PendingPlay>,
    pending_resume_time: f64,

    search_results: Vec<YtVideo>,
    convert_input: Option<PathBuf>,
    task: Option<Task>,

    tx: mpsc::Sender<AsyncEvent>,
    rx: mpsc::Receiver<AsyncEvent>,

    mpris_tx: mpsc::Sender<MprisCommand>,
    mpris_rx: mpsc::Receiver<MprisCommand>,
    mpris_snapshot: Arc<Mutex<Snapshot>>,
    mpris_stop: Arc<AtomicBool>,

    toast_until: Option<Instant>,
    timer: Option<slint::Timer>,
    title_hint: String,
}

impl Core {
    pub fn new(ui: MainWindow, cli: Cli) -> Result<Self, String> {
        let settings = Settings::load();
        let resume = ResumeStore::load();
        let initial_hwdec = cli
            .device
            .as_deref()
            .map(device_to_hwdec)
            .map(str::to_owned)
            .or_else(|| settings.hwdec.clone())
            .unwrap_or_else(|| "no".to_owned());

        let mpv = Mpv::new(&initial_hwdec)?;
        let render = crate::mpv::spawn_renderer(&mpv, ui.as_weak());

        let (tx, rx) = mpsc::channel();
        let (mpris_tx, mpris_rx) = mpsc::channel();
        let mpris_snapshot = Arc::new(Mutex::new(Snapshot {
            loop_status: "None".to_owned(),
            ..Snapshot::default()
        }));
        let mpris_stop = Arc::new(AtomicBool::new(false));
        mpris::start(
            mpris_snapshot.clone(),
            mpris_tx.clone(),
            mpris_stop.clone(),
        );

        let quality = cli.quality.clone().unwrap_or_else(|| "best".to_owned());
        let chosen_format = youtube::format_for(&quality).to_owned();

        let core = Self {
            ui,
            mpv,
            render,
            settings,
            resume,
            cli,
            playlist: Vec::new(),
            current: 0,
            loop_mode: LoopMode::None,
            source: String::new(),
            subtitles_on: false,
            subtitle_tracks: Vec::new(),
            subtitle_status: String::new(),
            quality,
            chosen_format,
            eof_handled: false,
            pending_hw_local: None,
            pending_hw_url: None,
            pending_quality_url: None,
            pending_playlist: None,
            pending_resume: None,
            pending_resume_time: 0.0,
            search_results: Vec::new(),
            convert_input: None,
            task: None,
            tx,
            rx,
            mpris_tx,
            mpris_rx,
            mpris_snapshot,
            mpris_stop,
            toast_until: None,
            timer: None,
            title_hint: String::new(),
        };
        core.apply_initial_state();
        Ok(core)
    }

    fn apply_initial_state(&self) {
        let app = self.ui.global::<App>();
        app.set_hwdec(self.hwdec().into());
        app.set_extension(self.settings.extension().into());
        app.set_quality(self.quality.as_str().into());
        app.set_loop_mode("None".into());
        app.set_status_line("Ready — open a file or paste a YouTube URL".into());
        self.sync_hw_menu();
        self.sync_quality_menu();
        self.sync_playlist();
    }

    fn hwdec(&self) -> &str {
        self.cli
            .device
            .as_deref()
            .map(device_to_hwdec)
            .or(self.settings.hwdec.as_deref())
            .unwrap_or("no")
    }

    pub fn start_cli(&mut self) {
        let Some(path) = self.cli.path.clone() else {
            return;
        };
        if self.cli.search {
            self.start_search(&path);
            return;
        }
        if youtube::is_url(&path) {
            if self.cli.quality.is_some() {
                self.open_url(&path);
            } else {
                self.open_url(&path);
            }
        } else {
            let path = PathBuf::from(path);
            if self.cli.device.is_some() {
                self.set_hwdec(device_to_hwdec(self.cli.device.as_deref().unwrap_or("cpu")));
                self.load_local(path);
            } else {
                self.queue_local(path);
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.save_resume();
        self.render.stop();
        self.mpris_stop.store(true, Ordering::Relaxed);
        self.mpv.stop();
    }

    // ------------------------------------------------------------------
    // State synchronisation
    // ------------------------------------------------------------------

    fn sync_playlist(&self) {
        let tracks: Vec<Track> = self
            .playlist
            .iter()
            .enumerate()
            .map(|(index, track)| Track {
                index: index as i32,
                title: track.title.as_str().into(),
                detail: track.detail.as_str().into(),
                url: track.url.as_str().into(),
                is_url: track.is_url,
            })
            .collect();
        let app = self.ui.global::<App>();
        app.set_tracks(ModelRc::new(VecModel::from(tracks)));
        app.set_current_track(self.current as i32);
    }

    fn sync_hw_menu(&self) {
        let current = self.hwdec().to_owned();
        let options: Vec<MenuEntry> = config::hardware_options()
            .into_iter()
            .map(|(label, value)| MenuEntry {
                label: label.into(),
                checked: value == current,
                value: value.into(),
            })
            .collect();
        self.ui.global::<App>().set_hw_options(ModelRc::new(VecModel::from(options)));
    }

    fn sync_quality_menu(&self) {
        let options: Vec<MenuEntry> = [
            ("Best", "best"),
            ("1080p", "1080p"),
            ("720p", "720p"),
            ("480p", "480p"),
            ("Audio only", "audio"),
        ]
        .into_iter()
        .map(|(label, value)| MenuEntry {
            label: label.into(),
            value: value.into(),
            checked: value == self.quality,
        })
        .collect();
        self.ui.global::<App>().set_quality_options(ModelRc::new(VecModel::from(options)));
    }

    fn sync_subtitle_menu(&self) {
        let selected = self.subtitles_on;
        let entries: Vec<MenuEntry> = self
            .subtitle_tracks
            .iter()
            .map(|track| MenuEntry {
                label: track.name.as_str().into(),
                value: track.code.as_str().into(),
                checked: selected && self.subtitle_status == track.code,
            })
            .collect();
        let app = self.ui.global::<App>();
        app.set_subtitle_tracks(ModelRc::new(VecModel::from(entries)));
        app.set_subtitles_status(self.subtitle_status.as_str().into());
        app.set_subtitles_on(self.subtitles_on);
    }

    fn toast(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.ui.global::<App>().set_toast(text.as_str().into());
        self.toast_until = Some(Instant::now() + Duration::from_secs(3));
    }

    fn set_status(&self, text: impl AsRef<str>) {
        self.ui
            .global::<App>()
            .set_status_line(text.as_ref().into());
    }

    fn set_dialog(&self, kind: &str, title: &str, message: &str) {
        let app = self.ui.global::<App>();
        app.set_dialog(kind.into());
        app.set_dialog_title(title.into());
        app.set_dialog_message(message.into());
    }

    fn close_dialog(&self) {
        self.ui.global::<App>().set_dialog("".into());
    }

    fn update_time_label(&self, position: f64, duration: f64) {
        let app = self.ui.global::<App>();
        let label = if app.get_show_remaining() && duration > 0.0 {
            format!(
                "-{} / {}",
                format_time((duration - position).max(0.0), duration >= 3600.0),
                format_time(duration, duration >= 3600.0)
            )
        } else if duration > 0.0 {
            format!(
                "{} / {}",
                format_time(position, duration >= 3600.0),
                format_time(duration, duration >= 3600.0)
            )
        } else {
            "--:-- / --:--".to_owned()
        };
        app.set_time_label(label.as_str().into());
    }

    // ------------------------------------------------------------------
    // Main loop
    // ------------------------------------------------------------------

    pub fn install_timer(core: &Rc<RefCell<Core>>) {
        let weak = Rc::downgrade(core);
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(200),
            move || {
                if let Some(core) = weak.upgrade() {
                    if let Ok(mut core) = core.try_borrow_mut() {
                        core.tick();
                    }
                }
            },
        );
        core.borrow_mut().timer = Some(timer);
    }

    fn tick(&mut self) {
        self.drain_async();
        self.drain_mpris();

        let ui = self.ui.clone_strong();
        let app = ui.global::<App>();
        let has_media = app.get_has_media();

        if has_media {
            let position = self.mpv.get_double("time-pos").unwrap_or(0.0);
            let duration = self.mpv.get_double("duration").unwrap_or(0.0);
            let paused = self.mpv.get_flag("pause").unwrap_or(true);

            app.set_position(position as f32);
            app.set_duration(duration as f32);
            app.set_paused(paused);
            app.set_playing(!paused);
            self.update_time_label(position as f64, duration as f64);

            if let Some(title) = self.mpv.get_string("media-title") {
                let title = title.trim().to_owned();
                if !title.is_empty() && title != "no file" && app.get_title() != title {
                    app.set_title(title.as_str().into());
                    if let Some(track) = self.playlist.get_mut(self.current) {
                        if track.title.starts_with("YouTube") || track.title == self.source {
                            track.title = title.clone();
                            self.sync_playlist();
                        }
                    }
                }
            }

            let eof = self.mpv.get_flag("eof-reached").unwrap_or(false);
            if eof {
                if !self.eof_handled {
                    self.eof_handled = true;
                    self.handle_eof();
                }
            } else {
                self.eof_handled = false;
            }
        }

        if let Some(until) = self.toast_until {
            if Instant::now() >= until {
                self.ui.global::<App>().set_toast("".into());
                self.toast_until = None;
            }
        }

        self.update_mpris_snapshot();
    }

    fn drain_async(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            self.handle_async(event);
        }
    }

    fn handle_async(&mut self, event: AsyncEvent) {
        match event {
            AsyncEvent::Search(videos) => {
                self.search_results = videos;
                let entries: Vec<SearchEntry> = self
                    .search_results
                    .iter()
                    .map(|video| SearchEntry {
                        title: video.title.as_str().into(),
                        detail: format!(
                            "{} · {}",
                            if video.uploader.is_empty() { "YouTube" } else { &video.uploader },
                            format_time(video.duration, video.duration >= 3600.0)
                        )
                        .into(),
                        url: video.url.as_str().into(),
                    })
                    .collect();
                let app = self.ui.global::<App>();
                app.set_search_results(ModelRc::new(VecModel::from(entries)));
                app.set_status_line(
                    format!("Found {} YouTube result(s)", self.search_results.len()).into(),
                );
                self.set_dialog("search", "YouTube Search", "");
            }
            AsyncEvent::Playlist(videos) => {
                if videos.is_empty() {
                    return;
                }
                let current_url = self
                    .playlist
                    .get(self.current)
                    .map(|track| track.url.clone())
                    .unwrap_or_else(|| self.source.clone());
                self.playlist = videos
                    .iter()
                    .map(|video| TrackData {
                        title: video.title.clone(),
                        detail: if video.uploader.is_empty() {
                            "YouTube".to_owned()
                        } else {
                            video.uploader.clone()
                        },
                        url: video.url.clone(),
                        is_url: true,
                    })
                    .collect();
                let clean = youtube::clean_youtube_url(&current_url);
                self.current = self
                    .playlist
                    .iter()
                    .position(|track| youtube::clean_youtube_url(&track.url) == clean)
                    .unwrap_or(0);
                self.sync_playlist();
                self.set_status(format!(
                    "Playlist loaded — {} video(s)",
                    self.playlist.len()
                ));
            }
            AsyncEvent::FirstVideo { url, playlist } => {
                self.handle_youtube_url(url, Some(playlist));
            }
            AsyncEvent::Subtitles(tracks) => {
                self.subtitle_tracks = tracks;
                self.subtitle_status = if self.subtitle_tracks.is_empty() {
                    "No subtitle tracks found".to_owned()
                } else {
                    format!("{} subtitle track(s)", self.subtitle_tracks.len())
                };
                self.sync_subtitle_menu();
            }
            AsyncEvent::SubtitleFile(path, code) => {
                self.mpv
                    .command(&["sub-add", path.to_string_lossy().as_ref()]);
                self.mpv.set_property("sub-visibility", "yes");
                self.subtitles_on = true;
                self.subtitle_status = code;
                self.sync_subtitle_menu();
                self.toast("Subtitle track loaded");
            }
            AsyncEvent::DownloadProgress(progress, status) => {
                let dl = self.ui.global::<Download>();
                dl.set_progress(progress as f32);
                dl.set_status(status.as_str().into());
            }
            AsyncEvent::DownloadDone(result) => {
                self.ui.global::<App>().set_busy(false);
                self.task = None;
                let dl = self.ui.global::<Download>();
                match result {
                    Ok(path) => {
                        dl.set_progress(1.0);
                        dl.set_status(format!("Saved: {}", path.display()).as_str().into());
                        self.toast(format!("Download complete: {}", path.display()));
                    }
                    Err(error) => {
                        dl.set_status(error.as_str().into());
                        self.toast(error);
                    }
                }
            }
            AsyncEvent::ConvertProgress(progress, status) => {
                let cv = self.ui.global::<Convert>();
                cv.set_progress(progress as f32);
                cv.set_status(status.as_str().into());
            }
            AsyncEvent::ConvertDone(result) => {
                self.ui.global::<App>().set_busy(false);
                self.task = None;
                let cv = self.ui.global::<Convert>();
                match result {
                    Ok(path) => {
                        cv.set_progress(1.0);
                        cv.set_status(format!("Saved: {}", path.display()).as_str().into());
                        self.toast(format!("Conversion complete: {}", path.display()));
                    }
                    Err(error) => {
                        cv.set_status(error.as_str().into());
                        self.toast(error);
                    }
                }
            }
            AsyncEvent::Toast(message) => self.toast(message),
        }
    }

    fn drain_mpris(&mut self) {
        while let Ok(command) = self.mpris_rx.try_recv() {
            match command {
                MprisCommand::Toggle => self.toggle_play(),
                MprisCommand::Play => {
                    if self.ui.global::<App>().get_has_media() {
                        self.mpv.set_property("pause", "no");
                    }
                }
                MprisCommand::Pause => self.mpv.set_property("pause", "yes"),
                MprisCommand::Stop => self.stop(),
                MprisCommand::Next => self.next(),
                MprisCommand::Previous => self.previous(),
                MprisCommand::Seek(offset) => {
                    let position = self.mpv.get_double("time-pos").unwrap_or(0.0);
                    self.seek((position + offset).max(0.0));
                }
                MprisCommand::SetPosition(position) => self.seek(position.max(0.0)),
                MprisCommand::SetLoop(status) => {
                    self.loop_mode = match status.as_str() {
                        "Playlist" => LoopMode::Playlist,
                        "Track" => LoopMode::Track,
                        _ => LoopMode::None,
                    };
                    self.apply_loop_mode();
                }
                MprisCommand::Quit => {
                    self.save_resume();
                    slint::quit_event_loop().ok();
                }
            }
        }
    }

    fn update_mpris_snapshot(&self) {
        if let Ok(mut snapshot) = self.mpris_snapshot.lock() {
            let app = self.ui.global::<App>();
            snapshot.has_media = app.get_has_media();
            snapshot.playing = app.get_playing();
            snapshot.paused = app.get_paused();
            snapshot.title = app.get_title().to_string();
            snapshot.duration = app.get_duration() as f64;
            snapshot.position = app.get_position() as f64;
            snapshot.loop_status = self.loop_mode.as_str().to_owned();
        }
    }

    // ------------------------------------------------------------------
    // Playback
    // ------------------------------------------------------------------

    fn request_play(&mut self, source: &str, kind: PlayKind, force_start: f64) {
        let saved = if force_start > 0.0 {
            force_start
        } else {
            self.resume.get(source)
        };
        if force_start <= 0.0 && saved > 5.0 {
            self.pending_resume = Some(PendingPlay {
                source: source.to_owned(),
                kind,
            });
            self.pending_resume_time = saved;
            let app = self.ui.global::<App>();
            app.set_resume_time(format_time(saved, false).as_str().into());
            drop(app);
            self.set_dialog(
                "resume",
                "Resume Playback",
                "This video was closed previously. Where do you want to start?",
            );
            return;
        }
        self.begin_play(source, kind, saved.max(0.0));
    }

    fn begin_play(&mut self, source: &str, kind: PlayKind, start: f64) {
        self.close_dialog();
        self.eof_handled = false;
        self.source = source.to_owned();
        self.subtitles_on = false;
        self.subtitle_tracks.clear();
        self.subtitle_status.clear();
        self.sync_subtitle_menu();

        match kind {
            PlayKind::Youtube => {
                self.mpv.set_property("ytdl", "yes");
                self.mpv.set_property("ytdl-format", &self.chosen_format);
                if self.quality == "audio" {
                    self.mpv.set_property("vid", "no");
                } else {
                    self.mpv.set_property("vid", "auto");
                }
            }
            PlayKind::Local => {
                self.mpv.set_property("ytdl", "no");
                self.mpv.set_property("vid", "auto");
            }
        }
        self.mpv.set_property("start", &format!("{start:.3}"));
        self.mpv.set_property("sub-visibility", "no");
        self.mpv.set_property("hwdec", self.hwdec());
        self.mpv.load(source);

        let hint = self
            .playlist
            .get(self.current)
            .map(|track| track.title.clone())
            .filter(|title| !title.starts_with("YouTube"))
            .unwrap_or_else(|| {
                PathBuf::from(source)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(source)
                    .to_owned()
            });
        self.title_hint = hint.clone();

        let app = self.ui.global::<App>();
        app.set_has_media(true);
        app.set_playing(true);
        app.set_paused(false);
        app.set_position(start as f32);
        app.set_duration(0.0);
        app.set_title(hint.as_str().into());
        app.set_time_label("--:-- / --:--".into());
        drop(app);

        if kind == PlayKind::Youtube {
            self.spawn_subtitles(source);
            self.set_status(format!("Loading YouTube stream: {source}"));
        } else {
            self.set_status(format!("Playing: {source}"));
        }
        self.sync_playlist();
    }

    fn toggle_play(&mut self) {
        if !self.ui.global::<App>().get_has_media() {
            return;
        }
        let paused = self.mpv.get_flag("pause").unwrap_or(true);
        self.mpv
            .set_property("pause", if paused { "no" } else { "yes" });
    }

    fn stop(&mut self) {
        self.save_resume();
        self.mpv.set_property("pause", "yes");
        self.mpv.stop();
        self.source.clear();
        self.subtitles_on = false;
        self.subtitle_tracks.clear();
        self.subtitle_status.clear();
        let app = self.ui.global::<App>();
        app.set_has_media(false);
        app.set_playing(false);
        app.set_paused(false);
        app.set_position(0.0);
        app.set_duration(0.0);
        app.set_title("HardPlayer".into());
        app.set_time_label("--:-- / --:--".into());
        app.set_subtitles_on(false);
        drop(app);
        self.set_status("Playback stopped");
        self.sync_subtitle_menu();
    }

    fn save_resume(&mut self) {
        if self.source.is_empty() {
            return;
        }
        let position = self.mpv.get_double("time-pos").unwrap_or(0.0);
        let duration = self.mpv.get_double("duration");
        if position > 0.0 {
            self.resume.save(&self.source, position, duration);
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.mpv
            .set_property("volume", &format!("{:.0}", volume.clamp(0.0, 100.0)));
    }

    fn seek(&mut self, position: f64) {
        if !self.ui.global::<App>().get_has_media() {
            return;
        }
        self.mpv.set_property("time-pos", &format!("{position:.3}"));
        self.ui.global::<App>().set_position(position as f32);
        self.update_time_label(position, self.ui.global::<App>().get_duration() as f64);
    }

    fn next(&mut self) {
        if self.playlist.is_empty() {
            return;
        }
        self.save_resume();
        self.current = (self.current + 1) % self.playlist.len();
        self.play_index(self.current);
    }

    fn previous(&mut self) {
        if self.playlist.is_empty() {
            return;
        }
        self.save_resume();
        self.current = (self.current + self.playlist.len() - 1) % self.playlist.len();
        self.play_index(self.current);
    }

    fn play_index(&mut self, index: usize) {
        let Some(track) = self.playlist.get(index) else {
            return;
        };
        self.current = index;
        let source = track.url.clone();
        let kind = if track.is_url {
            PlayKind::Youtube
        } else {
            PlayKind::Local
        };
        if kind == PlayKind::Youtube {
            self.chosen_format = youtube::format_for(&self.quality).to_owned();
            self.spawn_playlist_if_needed(&source);
        }
        self.sync_playlist();
        self.begin_play(&source, kind, 0.0);
    }

    fn handle_eof(&mut self) {
        if self.playlist.is_empty() || self.loop_mode == LoopMode::Track {
            return;
        }
        let last = self.current >= self.playlist.len() - 1;
        match self.loop_mode {
            LoopMode::Playlist => self.next(),
            LoopMode::None => {
                if last {
                    self.stop();
                } else {
                    self.next();
                }
            }
            LoopMode::Track => {}
        }
    }

    fn toggle_repeat(&mut self) {
        self.loop_mode = match self.loop_mode {
            LoopMode::None => LoopMode::Playlist,
            LoopMode::Playlist => LoopMode::Track,
            LoopMode::Track => LoopMode::None,
        };
        self.apply_loop_mode();
    }

    fn apply_loop_mode(&mut self) {
        self.mpv.set_property(
            "loop-file",
            if self.loop_mode == LoopMode::Track {
                "inf"
            } else {
                "no"
            },
        );
        self.ui
            .global::<App>()
            .set_loop_mode(self.loop_mode.as_str().into());
        self.set_status(format!("Loop mode: {}", self.loop_mode.as_str()));
    }

    fn toggle_subtitles(&mut self) {
        self.subtitles_on = !self.subtitles_on;
        self.mpv.set_property(
            "sub-visibility",
            if self.subtitles_on { "yes" } else { "no" },
        );
        self.ui
            .global::<App>()
            .set_subtitles_on(self.subtitles_on);
        self.sync_subtitle_menu();
        self.set_status(if self.subtitles_on {
            "Subtitles: ON"
        } else {
            "Subtitles: OFF"
        });
    }

    fn toggle_time_display(&mut self) {
        let app = self.ui.global::<App>();
        let next = !app.get_show_remaining();
        app.set_show_remaining(next);
        let position = app.get_position();
        let duration = app.get_duration();
        drop(app);
        self.update_time_label(position as f64, duration as f64);
    }

    // ------------------------------------------------------------------
    // Local files and playlists
    // ------------------------------------------------------------------

    fn open_file(&mut self) {
        if let Some(path) = config::pick_file("Select a media file", true) {
            self.queue_local(path);
        }
    }

    fn queue_local(&mut self, path: PathBuf) {
        self.pending_hw_local = Some(path.clone());
        if self.settings.hwdec.is_some() || self.cli.device.is_some() {
            self.load_local(path);
        } else {
            self.show_hw_dialog();
        }
    }

    fn load_local(&mut self, path: PathBuf) {
        let files = config::scan_folder(&path);
        self.playlist = files
            .iter()
            .map(|file| TrackData {
                title: file
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Video")
                    .to_owned(),
                detail: file
                    .parent()
                    .and_then(|p| p.to_str())
                    .unwrap_or("")
                    .to_owned(),
                url: file.to_string_lossy().into_owned(),
                is_url: false,
            })
            .collect();
        let target = path.to_string_lossy().into_owned();
        self.current = self
            .playlist
            .iter()
            .position(|track| track.url == target)
            .unwrap_or(0);
        self.chosen_format = youtube::format_for(&self.quality).to_owned();
        self.sync_playlist();
        self.begin_play(&target, PlayKind::Local, 0.0);
    }

    // ------------------------------------------------------------------
    // YouTube
    // ------------------------------------------------------------------

    fn open_url(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.is_empty() {
            return;
        }
        if !youtube::is_url(raw) {
            self.start_search(raw);
            return;
        }
        if youtube::is_youtube(raw) && youtube::is_playlist(raw) && !youtube::has_video_id(raw) {
            let tx = self.tx.clone();
            let playlist = raw.to_owned();
            self.set_status("Resolving playlist…");
            thread::spawn(move || {
                if let Some(url) = youtube::fetch_first_video(&playlist) {
                    let _ = tx.send(AsyncEvent::FirstVideo { url, playlist });
                } else {
                    let _ = tx.send(AsyncEvent::Toast(
                        "Could not resolve the YouTube playlist".to_owned(),
                    ));
                }
            });
            return;
        }
        let playback = if youtube::is_youtube(raw) {
            youtube::clean_youtube_url(raw)
        } else {
            raw.to_owned()
        };
        let playlist = youtube::is_playlist(raw).then(|| raw.to_owned());
        self.handle_youtube_url(playback, playlist);
    }

    fn handle_youtube_url(&mut self, playback: String, playlist: Option<String>) {
        self.pending_playlist = playlist;
        self.pending_quality_url = Some(playback.clone());
        if self.cli.quality.is_some() {
            self.pending_quality_url = None;
            self.prepare_youtube(playback);
            return;
        }
        self.sync_quality_menu();
        self.set_dialog(
            "quality",
            "YouTube Quality",
            "Choose the stream quality for this video.",
        );
    }

    fn prepare_youtube(&mut self, url: String) {
        self.chosen_format = youtube::format_for(&self.quality).to_owned();
        self.sync_quality_menu();

        // Set up the visible playlist entry right away.
        self.playlist = vec![TrackData {
            title: "YouTube video".to_owned(),
            detail: "YouTube".to_owned(),
            url: url.clone(),
            is_url: true,
        }];
        self.current = 0;
        self.sync_playlist();
        self.spawn_playlist_if_needed(&url);

        if self.cli.device.is_some() || self.settings.hwdec.is_some() {
            self.mpv.set_property("hwdec", self.hwdec());
            self.request_play(&url, PlayKind::Youtube, 0.0);
        } else {
            self.pending_hw_url = Some(url);
            self.show_hw_dialog();
        }
    }

    fn spawn_playlist_if_needed(&mut self, url: &str) {
        let Some(playlist_url) = self.pending_playlist.clone() else {
            return;
        };
        if !youtube::is_playlist(&playlist_url) {
            return;
        }
        self.pending_playlist = None;
        let tx = self.tx.clone();
        let source = url.to_owned();
        let _ = source;
        thread::spawn(move || {
            let videos = youtube::fetch_playlist(&playlist_url);
            if !videos.is_empty() {
                let _ = tx.send(AsyncEvent::Playlist(videos));
            }
        });
    }

    fn start_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.search_results.clear();
        self.ui
            .global::<App>()
            .set_search_results(ModelRc::new(VecModel::from(Vec::<SearchEntry>::new())));
        self.set_dialog("search", "YouTube Search", "Searching…");
        self.set_status(format!("Searching YouTube for “{query}”…"));
        let tx = self.tx.clone();
        let query = query.to_owned();
        thread::spawn(move || match youtube::search(&query) {
            Ok(videos) => {
                let _ = tx.send(AsyncEvent::Search(videos));
            }
            Err(error) => {
                let _ = tx.send(AsyncEvent::Toast(format!("Search failed: {error}")));
            }
        });
    }

    fn spawn_subtitles(&mut self, url: &str) {
        if !youtube::is_youtube(url) {
            return;
        }
        self.subtitle_status = "Fetching subtitle tracks…".to_owned();
        self.sync_subtitle_menu();
        let tx = self.tx.clone();
        let url = url.to_owned();
        thread::spawn(move || {
            let tracks = youtube::fetch_subtitles(&url);
            let _ = tx.send(AsyncEvent::Subtitles(tracks));
        });
    }

    fn subtitle_selected(&mut self, code: &str) {
        if code == "off" {
            self.subtitles_on = false;
            self.subtitle_status.clear();
            self.mpv.set_property("sub-visibility", "no");
            self.mpv.set_property("sid", "no");
            self.sync_subtitle_menu();
            return;
        }
        let code = code.to_owned();
        self.subtitle_status = format!("Loading {code}…");
        self.sync_subtitle_menu();
        let source = self.source.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            if let Some(path) = youtube::download_subtitle(&source, &code) {
                let _ = tx.send(AsyncEvent::SubtitleFile(path, code));
            } else {
                let _ = tx.send(AsyncEvent::Toast(
                    "Could not download that subtitle track".to_owned(),
                ));
            }
        });
    }

    // ------------------------------------------------------------------
    // Settings & dialogs
    // ------------------------------------------------------------------

    fn show_hw_dialog(&mut self) {
        self.sync_hw_menu();
        self.set_dialog(
            "hwdec",
            "Hardware Decoding",
            "Select the decoding backend for this session.",
        );
    }

    fn set_hwdec(&mut self, value: &str) {
        self.mpv.set_property("hwdec", value);
        if let Err(error) = self.settings.save_hwdec(value) {
            self.toast(format!("Could not save the decoding backend: {error}"));
        }
        self.ui.global::<App>().set_hwdec(value.into());
        self.sync_hw_menu();
        self.set_status(format!("Hardware decoding: {value}"));
    }

    fn reset_hwdec(&mut self) {
        self.mpv.set_property("hwdec", "no");
        if let Err(error) = self.settings.reset_hwdec() {
            self.toast(format!("Could not reset the decoding backend: {error}"));
        }
        self.ui.global::<App>().set_hwdec("no".into());
        self.sync_hw_menu();
        self.toast("Default decoding reset");
    }

    fn confirm_hwdec(&mut self, value: &str) {
        self.mpv.set_property("hwdec", value);
        self.ui.global::<App>().set_hwdec(value.into());
        self.sync_hw_menu();
        self.close_dialog();
        if let Some(url) = self.pending_hw_url.take() {
            self.request_play(&url, PlayKind::Youtube, 0.0);
        } else if let Some(path) = self.pending_hw_local.take() {
            self.load_local(path);
        }
    }

    fn confirm_quality(&mut self, value: &str) {
        self.quality = value.to_owned();
        self.chosen_format = youtube::format_for(value).to_owned();
        self.ui
            .global::<App>()
            .set_quality(value.into());
        self.sync_quality_menu();
        self.close_dialog();
        if let Some(url) = self.pending_quality_url.take() {
            self.prepare_youtube(url);
        }
    }

    fn confirm_resume(&mut self, continue_playback: bool) {
        let Some(pending) = self.pending_resume.take() else {
            return;
        };
        let start = if continue_playback {
            self.pending_resume_time
        } else {
            self.resume.clear(&pending.source);
            0.0
        };
        self.close_dialog();
        self.begin_play(&pending.source, pending.kind, start);
    }

    fn open_dialog(&mut self, kind: &str) {
        match kind {
            "url" => {
                let app = self.ui.global::<App>();
                app.set_dialog_value("".into());
                drop(app);
                self.set_dialog("url", "Open URL / Search", "");
            }
            "download" => {
                self.sync_quality_menu();
                self.set_dialog("download", "Download from YouTube", "");
            }
            "convert" => {
                let cv = self.ui.global::<Convert>();
                if let Some(path) = self.convert_input.as_ref() {
                    cv.set_input(path.to_string_lossy().into_owned().into());
                }
                drop(cv);
                self.set_dialog("convert", "Media Converter", "");
            }
            "info" => {
                let text = config::ffmpeg_version();
                self.ui.global::<App>().set_info_text(text.as_str().into());
                self.set_dialog("info", "System Information", "");
            }
            "subtitle" => {
                self.sync_subtitle_menu();
                self.set_dialog(
                    "subtitle",
                    "Subtitles",
                    "Choose a subtitle track (YouTube tracks are downloaded first).",
                );
            }
            _ => {}
        }
    }

    fn set_extension(&mut self, ext: &str) {
        if let Err(error) = self.settings.save_extension(ext) {
            self.toast(format!("Could not save the extension: {error}"));
        }
        self.ui.global::<App>().set_extension(ext.into());
        self.toast(format!("Default YouTube extension: {ext}"));
    }

    fn set_download_dir(&mut self) {
        if let Some(dir) = config::pick_folder("Select a download folder") {
            if let Err(error) = self.settings.save_download_dir(&dir) {
                self.toast(format!("Could not save the folder: {error}"));
            } else {
                self.toast(format!("Download folder: {}", dir.display()));
            }
        }
    }

    fn reset_download_dir(&mut self) {
        if let Err(error) = self.settings.reset_download_dir() {
            self.toast(format!("Could not reset the folder: {error}"));
        } else {
            self.toast("Download folder reset");
        }
    }

    // ------------------------------------------------------------------
    // Downloads & conversions
    // ------------------------------------------------------------------

    fn start_download(&mut self) {
        let dl = self.ui.global::<Download>();
        let url = dl.get_url().to_string().trim().to_owned();
        let quality = dl.get_quality().to_string();
        let options = DownloadOptions {
            subs: dl.get_subs(),
            thumb: dl.get_thumb(),
            chapters: dl.get_chapters(),
            metadata: dl.get_metadata(),
        };
        drop(dl);
        if url.is_empty() {
            self.ui
                .global::<Download>()
                .set_status("Enter a YouTube URL first".into());
            return;
        }
        let dir = self.settings.download_dir();
        let cancel = Arc::new(AtomicBool::new(false));
        let slot = Arc::new(Mutex::new(None));
        self.task = Some(task_cancel(cancel.clone(), slot.clone()));
        self.ui.global::<App>().set_busy(true);
        let dl = self.ui.global::<Download>();
        dl.set_progress(0.0);
        dl.set_status("Starting download…".into());
        drop(dl);

        let tx = self.tx.clone();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let result = youtube::download(
                &url,
                &quality,
                &options,
                dir,
                cancel,
                slot,
                move |progress, status| {
                    let _ = progress_tx.send(AsyncEvent::DownloadProgress(progress, status));
                },
            );
            let _ = tx.send(AsyncEvent::DownloadDone(result));
        });
    }

    fn choose_convert_input(&mut self) {
        if let Some(path) = config::pick_file("Select a media file to convert", false) {
            self.convert_input = Some(path.clone());
            self.ui
                .global::<Convert>()
                .set_input(path.to_string_lossy().into_owned().into());
        }
    }

    fn start_convert(&mut self, encoder: &str) {
        let mode = self.ui.global::<Convert>().get_mode().to_string();
        let input = self
            .convert_input
            .clone()
            .or_else(|| config::pick_file("Select a media file to convert", false));
        let Some(input) = input else {
            self.ui
                .global::<Convert>()
                .set_status("Select an input file first".into());
            return;
        };
        self.convert_input = Some(input.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        let slot = Arc::new(Mutex::new(None));
        self.task = Some(Task::Convert(ConvertCanceller {
            cancel: cancel.clone(),
            child: slot.clone(),
        }));
        self.ui.global::<App>().set_busy(true);
        let cv = self.ui.global::<Convert>();
        cv.set_input(input.to_string_lossy().into_owned().into());
        cv.set_progress(0.0);
        cv.set_status("Starting conversion…".into());
        drop(cv);

        let tx = self.tx.clone();
        let encoder = encoder.to_owned();
        thread::spawn(move || {
            let progress_tx = tx.clone();
            let result = convert::run(
                &mode,
                &encoder,
                &input,
                cancel,
                slot,
                move |progress, status| {
                    let _ = progress_tx.send(AsyncEvent::ConvertProgress(progress, status));
                },
            );
            let _ = tx.send(AsyncEvent::ConvertDone(result));
        });
    }

    fn cancel_task(&mut self) {
        if let Some(task) = self.task.take() {
            task.cancel();
            self.set_status("Cancelling…");
        }
    }
}

fn device_to_hwdec(device: &str) -> &'static str {
    match device {
        "cpu" => "no",
        "intel" | "amd" => "vaapi",
        "nvidia" => "nvdec",
        "old_nvidia" => "cuda-copy",
        _ => "no",
    }
}

/// Register every Slint callback. Callbacks use `Weak` references so the UI and
/// controller can be dropped normally when the window closes.
pub fn install(core: &Rc<RefCell<Core>>) {
    let ui = core.borrow().ui.clone_strong();

    macro_rules! simple {
        ($setter:ident, $method:ident) => {{
            let weak = Rc::downgrade(core);
            ui.global::<Logic>().$setter(move || {
                if let Some(core) = weak.upgrade() {
                    core.borrow_mut().$method();
                }
            });
        }};
    }

    simple!(on_toggle_play, toggle_play);
    simple!(on_stop, stop);
    simple!(on_next, next);
    simple!(on_previous, previous);
    simple!(on_toggle_repeat, toggle_repeat);
    simple!(on_toggle_subtitles, toggle_subtitles);
    simple!(on_open_file, open_file);
    simple!(on_toggle_time_display, toggle_time_display);
    simple!(on_start_download, start_download);
    simple!(on_cancel_task, cancel_task);
    simple!(on_choose_convert_input, choose_convert_input);

    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_seek(move |position| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().seek(position as f64);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_volume(move |volume| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().set_volume(volume);
            }
        });
    }
    ui.global::<Logic>().on_format_time(|seconds| {
        config::format_time(seconds as f64, seconds >= 3600.0).into()
    });
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_toggle_playlist(move || {
            if let Some(core) = weak.upgrade() {
                let core = core.borrow();
                let app = core.ui.global::<App>();
                app.set_playlist_open(!app.get_playlist_open());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_track_selected(move |index| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().play_index(index.max(0) as usize);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_subtitle_selected(move |code| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().subtitle_selected(code.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_set_hwdec(move |value| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().set_hwdec(value.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_reset_hwdec(move || {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().reset_hwdec();
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_set_extension(move |ext| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().set_extension(ext.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_set_download_dir(move || {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().set_download_dir();
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_reset_download_dir(move || {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().reset_download_dir();
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_open_dialog(move |kind| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().open_dialog(kind.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_open_info(move || {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().open_dialog("info");
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_close_dialog(move || {
            if let Some(core) = weak.upgrade() {
                core.borrow().close_dialog();
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_dialog_confirm(move |action, value| {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                match action.as_str() {
                    "hwdec" => core.confirm_hwdec(value.as_str()),
                    "quality" => core.confirm_quality(value.as_str()),
                    "resume" => core.confirm_resume(value.as_str() == "continue"),
                    "url" => {
                        core.close_dialog();
                        core.open_url(value.as_str());
                    }
                    _ => {}
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_start_convert(move |encoder| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().start_convert(encoder.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_key_action(move |action, shift, _ctrl| {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                let offset = if shift { 60.0 } else { 5.0 };
                let position = core.mpv.get_double("time-pos").unwrap_or(0.0);
                match action.as_str() {
                    "seek-back" => core.seek((position - offset).max(0.0)),
                    "seek-forward" => core.seek(position + offset),
                    _ => {}
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_open_subtitle_menu(move || {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                if core.subtitle_tracks.is_empty() {
                    let source = core.source.clone();
                    core.spawn_subtitles(&source);
                }
                core.sync_subtitle_menu();
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        let ui_weak = ui.as_weak();
        let render = core.borrow().render.clone();
        ui.global::<Logic>().on_video_size_changed(move |width, height| {
            let _ = &weak;
            let scale = ui_weak
                .upgrade()
                .map(|ui| ui.window().scale_factor())
                .unwrap_or(1.0);
            render.set_size(width * scale, height * scale);
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_startup_submit(move |text| {
            if let Some(core) = weak.upgrade() {
                let text = text.to_string();
                if youtube::is_url(&text) {
                    core.borrow_mut().open_url(&text);
                } else {
                    core.borrow_mut().start_search(&text);
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_search_result_selected(move |index| {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                let Some(result) = core.search_results.get(index.max(0) as usize) else {
                    return;
                };
                let url = result.url.clone();
                core.close_dialog();
                core.open_url(&url);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_open_url(move |url| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().open_url(url.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_search(move |query| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().start_search(query.as_str());
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_copy_to_clipboard(move |_text| {
            let _ = &weak;
        });
    }
    Core::install_timer(core);
}
