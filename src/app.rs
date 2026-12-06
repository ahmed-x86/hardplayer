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
use crate::mpv::{Mpv, MpvEvent, RenderHandle};
use crate::mpris::{self, Command as MprisCommand, Snapshot};
use crate::youtube::{
    self, DownloadRequest, ProbeInfo, SetupReport, SubtitleTrack, UrlKind, YtSettings, YtVideo,
};
use crate::yt_manager::{DownloadManager, QueueEvent};
use crate::{
    App, Convert, Download, HistoryItem, Logic, MainWindow, MenuEntry, ProbeQuality, QueueEntry,
    SearchEntry, Track, YtEngine,
};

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

enum Task {
    Convert(ConvertCanceller),
}

impl Task {
    fn cancel(&self) {
        match self {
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
    ProbeDone(Result<ProbeInfo, String>),
    SetupDone(SetupReport),
    UpdateDone(Result<String, String>),
    ConvertProgress(f64, String),
    ConvertDone(Result<PathBuf, String>),
    Toast(String),
}

pub struct Core {
    ui: MainWindow,
    mpv: Mpv,
    render: RenderHandle,
    settings: Settings,
    yt_settings: YtSettings,
    dl_manager: DownloadManager,
    resume: ResumeStore,
    cli: Cli,

    playlist: Vec<TrackData>,
    current: usize,
    loop_mode: LoopMode,
    /// MPRIS shuffle toggle (affects `next`/EOF advance only).
    shuffle: bool,
    /// Monotonic counter behind the MPRIS track id; bumped in `begin_play`.
    track_seq: u64,
    current_track_id: String,
    source: String,
    subtitles_on: bool,
    subtitle_tracks: Vec<SubtitleTrack>,
    subtitle_status: String,
    quality: String,
    chosen_format: String,
    eof_handled: bool,
    /// Recent messages from mpv's ytdl hook; they explain why a stream failed to load.
    ytdl_errors: Vec<String>,

    pending_hw_local: Option<PathBuf>,
    pending_hw_url: Option<String>,
    pending_quality_url: Option<String>,
    pending_playlist: Option<String>,
    pending_resume: Option<PendingPlay>,
    pending_resume_time: f64,

    search_results: Vec<YtVideo>,
    probed_title: String,
    probed_approx_bytes: u64,
    convert_input: Option<PathBuf>,
    task: Option<Task>,

    tx: mpsc::Sender<AsyncEvent>,
    rx: mpsc::Receiver<AsyncEvent>,
    queue_tx: mpsc::Sender<QueueEvent>,
    queue_rx: mpsc::Receiver<QueueEvent>,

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
        let yt_settings = YtSettings::load();
        let dl_manager = DownloadManager::new();
        let resume = ResumeStore::load();
        let initial_hwdec = cli
            .device
            .as_deref()
            .map(device_to_hwdec)
            .map(str::to_owned)
            .or_else(|| settings.hwdec.clone())
            .unwrap_or_else(|| "no".to_owned());

        let mpv = Mpv::new(&initial_hwdec)?;
        // Probe yt-dlp (version, supported flags, JS runtime) in the background so the
        // first YouTube play does not have to wait for it.
        thread::spawn(|| {
            let _ = youtube::engine_caps();
        });
        let render = crate::mpv::spawn_renderer(&mpv, ui.as_weak());

        let (tx, rx) = mpsc::channel();
        let (queue_tx, queue_rx) = mpsc::channel();
        let (mpris_tx, mpris_rx) = mpsc::channel();
        let mpris_snapshot = Arc::new(Mutex::new(Snapshot {
            loop_status: "None".to_owned(),
            track_id: mpris::NO_TRACK_ID.to_owned(),
            rate: 1.0,
            volume: 1.0,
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
            yt_settings,
            dl_manager,
            resume,
            cli,
            playlist: Vec::new(),
            current: 0,
            loop_mode: LoopMode::None,
            shuffle: false,
            track_seq: 0,
            current_track_id: mpris::NO_TRACK_ID.to_owned(),
            source: String::new(),
            subtitles_on: false,
            subtitle_tracks: Vec::new(),
            subtitle_status: String::new(),
            quality,
            chosen_format,
            eof_handled: false,
            ytdl_errors: Vec::new(),
            pending_hw_local: None,
            pending_hw_url: None,
            pending_quality_url: None,
            pending_playlist: None,
            pending_resume: None,
            pending_resume_time: 0.0,
            search_results: Vec::new(),
            probed_title: String::new(),
            probed_approx_bytes: 0,
            convert_input: None,
            task: None,
            tx,
            rx,
            queue_tx,
            queue_rx,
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
        drop(app);

        self.sync_hw_menu();
        self.sync_quality_menu();
        self.sync_playlist();
        self.sync_yt_engine_ui();
        self.sync_queue_ui();
        self.sync_history_ui();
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
            self.open_url(&path);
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
        self.ui
            .global::<App>()
            .set_hw_options(ModelRc::new(VecModel::from(options)));
    }

    fn sync_quality_menu(&self) {
        let options: Vec<MenuEntry> = [
            ("Best", "best"),
            ("2160p (4K)", "2160p"),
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
        self.ui
            .global::<App>()
            .set_quality_options(ModelRc::new(VecModel::from(options)));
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

    fn sync_yt_engine_ui(&self) {
        let yte = self.ui.global::<YtEngine>();
        yte.set_sub_langs(self.yt_settings.sub_langs.as_str().into());
        yte.set_embed_subs(self.yt_settings.embed_subs);
        yte.set_sponsorblock_cats(self.yt_settings.sponsorblock_cats.as_str().into());
        yte.set_rate_limit(self.yt_settings.rate_limit.as_str().into());
        yte.set_concurrent_fragments(self.yt_settings.concurrent_fragments as i32);
        yte.set_concurrent_jobs(self.yt_settings.concurrent_jobs as i32);
        yte.set_retries(self.yt_settings.retries as i32);
        yte.set_proxy(self.yt_settings.proxy.as_str().into());
        yte.set_cookies_mode(self.yt_settings.cookies_mode.as_str().into());
        yte.set_cookies_browser(self.yt_settings.cookies_browser.as_str().into());
        yte.set_cookies_file(self.yt_settings.cookies_file.as_str().into());
        yte.set_player_client(self.yt_settings.player_client.as_str().into());
        yte.set_js_runtime(self.yt_settings.js_runtime.as_str().into());
        yte.set_remote_ejs(self.yt_settings.remote_ejs);
        yte.set_restrict_filenames(self.yt_settings.restrict_filenames);
        yte.set_use_archive(self.yt_settings.use_archive);
        yte.set_delete_part_on_cancel(self.yt_settings.delete_part_on_cancel);
        yte.set_filename_template(self.yt_settings.filename_template.as_str().into());
        yte.set_update_channel(self.yt_settings.update_channel.as_str().into());
        yte.set_use_aria2(self.yt_settings.use_aria2);
        yte.set_is_managed(youtube::is_managed_ytdlp());
        yte.set_download_dir_display(
            self.settings
                .download_dir()
                .to_string_lossy()
                .into_owned()
                .into(),
        );
        drop(yte);

        let dl = self.ui.global::<Download>();
        dl.set_container(self.settings.extension().into());
        dl.set_compat_h264(self.yt_settings.compat_h264);
        dl.set_audio_format(self.yt_settings.audio_format.as_str().into());
        dl.set_audio_quality(self.yt_settings.audio_quality.as_str().into());
        dl.set_sub_langs(self.yt_settings.sub_langs.as_str().into());
        dl.set_embed_subs(self.yt_settings.embed_subs);
        dl.set_sponsorblock(self.yt_settings.sponsorblock_mode.as_str().into());
    }

    fn sync_queue_ui(&self) {
        let entries: Vec<QueueEntry> = self
            .dl_manager
            .jobs
            .iter()
            .map(|job| QueueEntry {
                id: job.id as i32,
                title: job.title.as_str().into(),
                preset: job.preset_label.as_str().into(),
                status: job.status.as_str().into(),
                status_line: job.status_line.as_str().into(),
                progress: job.progress as f32,
                error_raw: job.error_raw.as_str().into(),
                can_retry_client: job.can_retry_client,
                has_output: job.output_path.as_ref().is_some_and(|p| p.exists()),
            })
            .collect();

        let dl = self.ui.global::<Download>();
        dl.set_active_count(self.dl_manager.active_count() as i32);
        dl.set_queue_items(ModelRc::new(VecModel::from(entries)));

        if let Some(latest) = self.dl_manager.jobs.first() {
            dl.set_progress(latest.progress as f32);
            dl.set_status(latest.status_line.as_str().into());
            if let Some(path) = &latest.output_path {
                dl.set_last_output_path(path.to_string_lossy().into_owned().into());
            }
        }
    }

    fn sync_history_ui(&self) {
        let items: Vec<HistoryItem> = self
            .dl_manager
            .history
            .iter()
            .map(|h| HistoryItem {
                title: h.title.as_str().into(),
                url: h.url.as_str().into(),
                path: h.path.as_str().into(),
                preset: h.preset.as_str().into(),
                size_text: if h.size_bytes > 0 {
                    config::format_bytes(h.size_bytes).into()
                } else {
                    "—".into()
                },
            })
            .collect();
        self.ui
            .global::<Download>()
            .set_history_items(ModelRc::new(VecModel::from(items)));
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast_for(text, 3);
    }

    fn toast_for(&mut self, text: impl Into<String>, seconds: u64) {
        let text = text.into();
        self.ui.global::<App>().set_toast(text.as_str().into());
        self.toast_until = Some(Instant::now() + Duration::from_secs(seconds));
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
        self.drain_queue();
        self.drain_mpris();
        self.drain_mpv_events();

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
            self.update_time_label(position, duration);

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

    fn drain_queue(&mut self) {
        let mut changed = false;
        while let Ok(ev) = self.queue_rx.try_recv() {
            changed = true;
            if let Some((_id, res)) =
                self.dl_manager
                    .handle_event(ev, &self.yt_settings, &self.queue_tx)
            {
                match res {
                    Ok(path) => {
                        self.sync_history_ui();
                        self.toast(format!("Download complete: {}", path.display()));
                    }
                    Err(err) => {
                        self.toast(err);
                    }
                }
            }
        }
        if changed {
            self.sync_queue_ui();
        }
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
                            if video.uploader.is_empty() {
                                "YouTube"
                            } else {
                                &video.uploader
                            },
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
                drop(app);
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
            AsyncEvent::ProbeDone(result) => {
                let dl = self.ui.global::<Download>();
                dl.set_probing(false);
                match result {
                    Ok(info) => {
                        self.probed_title = info.title.clone();
                        self.probed_approx_bytes = info
                            .qualities
                            .iter()
                            .find(|q| q.id == dl.get_quality().as_str())
                            .map(|q| q.approx_bytes)
                            .unwrap_or(0);

                        let mut meta_parts = Vec::new();
                        if !info.uploader.is_empty() {
                            meta_parts.push(info.uploader.clone());
                        }
                        if info.is_live {
                            meta_parts.push("LIVE".to_owned());
                        } else if info.live_status == "is_upcoming" {
                            meta_parts.push("UPCOMING".to_owned());
                        } else if info.duration > 0.0 {
                            meta_parts.push(format_time(info.duration, info.duration >= 3600.0));
                        }
                        if info.is_playlist {
                            meta_parts.push(format!("Playlist ({} items)", info.playlist_count));
                            dl.set_is_playlist(true);
                            dl.set_show_advanced(true);
                        }
                        if info.chapters_count > 0 {
                            meta_parts.push(format!("{} chapters", info.chapters_count));
                        }
                        if !info.subtitle_langs.is_empty() {
                            meta_parts.push(format!("{} subs", info.subtitle_langs.len()));
                        }

                        let pq: Vec<ProbeQuality> = info
                            .qualities
                            .iter()
                            .map(|q| ProbeQuality {
                                id: q.id.as_str().into(),
                                label: q.label.as_str().into(),
                                size_text: if q.approx_bytes > 0 {
                                    format!("~{}", config::format_bytes(q.approx_bytes)).into()
                                } else {
                                    "".into()
                                },
                                has_h264: q.has_h264,
                            })
                            .collect();
                        dl.set_probe_title(info.title.as_str().into());
                        dl.set_probe_meta(meta_parts.join(" · ").as_str().into());
                        dl.set_probe_error("".into());
                        dl.set_probe_qualities(ModelRc::new(VecModel::from(pq)));
                    }
                    Err(err) => {
                        self.probed_title.clear();
                        self.probed_approx_bytes = 0;
                        dl.set_probe_title("".into());
                        dl.set_probe_meta("".into());
                        dl.set_probe_error(err.as_str().into());
                    }
                }
            }
            AsyncEvent::SetupDone(report) => {
                let yte = self.ui.global::<YtEngine>();
                yte.set_checking(false);
                yte.set_is_managed(report.ytdlp_managed);
                yte.set_setup_report(report.format_summary().as_str().into());
                yte.set_setup_status("Diagnostic check complete.".into());
            }
            AsyncEvent::UpdateDone(result) => {
                let yte = self.ui.global::<YtEngine>();
                yte.set_updating(false);
                yte.set_is_managed(youtube::is_managed_ytdlp());
                match result {
                    Ok(msg) => {
                        yte.set_setup_status(msg.as_str().into());
                        drop(yte);
                        self.toast(msg);
                        self.run_setup_check(false);
                    }
                    Err(err) => {
                        yte.set_setup_status(err.as_str().into());
                        drop(yte);
                        self.toast(err);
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
                MprisCommand::Pause => {
                    if self.ui.global::<App>().get_has_media() {
                        self.mpv.set_property("pause", "yes");
                    }
                }
                MprisCommand::Stop => self.stop(),
                MprisCommand::Next => self.next(),
                MprisCommand::Previous => self.previous(),
                MprisCommand::Seek(offset) => {
                    if offset.is_finite() {
                        let position = self.mpv.get_double("time-pos").unwrap_or(0.0);
                        self.seek((position + offset).max(0.0));
                    }
                }
                MprisCommand::SetPosition { track_id, position } => {
                    // Spec: ignore seeks addressed to a stale track.
                    if track_id == self.current_track_id && position.is_finite() {
                        self.seek(position.max(0.0));
                    }
                }
                MprisCommand::SetLoop(status) => {
                    self.loop_mode = match status.as_str() {
                        "Playlist" => LoopMode::Playlist,
                        "Track" => LoopMode::Track,
                        _ => LoopMode::None,
                    };
                    self.apply_loop_mode();
                }
                MprisCommand::SetShuffle(on) => {
                    self.shuffle = on;
                    self.set_status(format!("Shuffle: {}", if on { "ON" } else { "OFF" }));
                }
                MprisCommand::SetRate(rate) => self.set_rate(rate),
                MprisCommand::SetVolume(volume) => {
                    self.set_volume((volume.clamp(0.0, 1.0) * 100.0) as f32)
                }
                MprisCommand::OpenUri(uri) => self.open_mpris_uri(&uri),
                MprisCommand::Raise => {
                    self.ui.show().ok();
                }
                MprisCommand::Quit => {
                    self.save_resume();
                    slint::quit_event_loop().ok();
                }
            }
        }
    }

    /// MPRIS `OpenUri`: local files go through the normal open flow (hwdec
    /// question included when undecided), web URLs through `open_url`.
    fn open_mpris_uri(&mut self, uri: &str) {
        let uri = uri.trim();
        if let Some(rest) = uri.strip_prefix("file://") {
            let raw = if let Some(p) = rest.strip_prefix("localhost/") {
                format!("/{p}")
            } else if rest.starts_with('/') {
                rest.to_owned()
            } else {
                return; // file://host/path with a foreign host: ignore
            };
            self.queue_local(PathBuf::from(percent_decode_path(&raw)));
        } else if uri.starts_with("http://") || uri.starts_with("https://") {
            self.open_url(uri);
        }
    }

    fn update_mpris_snapshot(&self) {
        if let Ok(mut snapshot) = self.mpris_snapshot.lock() {
            let app = self.ui.global::<App>();
            snapshot.has_media = app.get_has_media();
            snapshot.playing = app.get_playing();
            snapshot.paused = app.get_paused();
            snapshot.title = app.get_title().to_string();
            snapshot.track_id = if snapshot.has_media {
                self.current_track_id.clone()
            } else {
                mpris::NO_TRACK_ID.to_owned()
            };
            // MPRIS wire unit is microseconds; App carries f32 seconds.
            let to_us = |s: f32| -> i64 {
                let us = f64::from(s) * 1_000_000.0;
                if us.is_finite() && us > 0.0 {
                    us.round() as i64
                } else {
                    0
                }
            };
            snapshot.duration_us = to_us(app.get_duration());
            snapshot.position_us = to_us(app.get_position());
            snapshot.loop_status = self.loop_mode.as_str().to_owned();
            snapshot.shuffle = self.shuffle;
            snapshot.rate = self
                .mpv
                .get_double("speed")
                .filter(|r| r.is_finite() && *r > 0.0)
                .unwrap_or(1.0);
            snapshot.volume = (f64::from(app.get_volume()) / 100.0).clamp(0.0, 1.0);
            snapshot.can_next = !self.playlist.is_empty();
            snapshot.can_prev = !self.playlist.is_empty();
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
        // Fresh MPRIS track identity per loaded source: clients notice the
        // track change, and SetPosition can reject stale track ids.
        self.track_seq = self.track_seq.saturating_add(1);
        self.current_track_id =
            format!("/org/mpris/MediaPlayer2/Track/{}", self.track_seq);
        self.subtitles_on = false;
        self.subtitle_tracks.clear();
        self.subtitle_status.clear();
        self.sync_subtitle_menu();

        match kind {
            PlayKind::Youtube => {
                self.ytdl_errors.clear();
                self.mpv.set_property("ytdl", "yes");
                self.mpv.set_property("ytdl-format", &self.chosen_format);
                self.apply_ytdl_options();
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

    /// Give mpv's ytdl hook the yt-dlp executable and settings HardPlayer uses.
    ///
    /// The path is always passed explicitly (not only for the managed binary): a
    /// player started from a desktop launcher often lacks `~/.local/bin` in `PATH`.
    /// Rejected values are reported instead of being ignored silently.
    fn apply_ytdl_options(&self) {
        let raw = self.yt_settings.mpv_ytdl_raw_options();
        if let Err(error) = self.mpv.set_property_checked("ytdl-raw-options", &raw) {
            eprintln!("[hardplayer] mpv rejected ytdl-raw-options ({error}); using the minimal set");
            let _ = self.mpv.set_property_checked("ytdl-raw-options", "ignore-config=");
        }
        let path = youtube::ytdlp_bin();
        let script_opts = youtube::mpv_kv("ytdl_hook-ytdl_path", &path.to_string_lossy());
        if let Err(error) = self.mpv.set_property_checked("script-opts", &script_opts) {
            eprintln!("[hardplayer] mpv rejected script-opts ({error})");
        }
    }

    fn drain_mpv_events(&mut self) {
        for event in self.mpv.poll_events() {
            match event {
                MpvEvent::Log { prefix, text } => {
                    if text.is_empty() {
                        continue;
                    }
                    eprintln!("[mpv:{prefix}] {text}");
                    // Only the ytdl hook's own lines explain why a stream failed.
                    if prefix.starts_with("ytdl_hook") {
                        if self.ytdl_errors.len() >= 16 {
                            self.ytdl_errors.remove(0);
                        }
                        self.ytdl_errors.push(text);
                    }
                }
                MpvEvent::EndFile { failed: true, message } => self.playback_failed(&message),
                _ => {}
            }
        }
    }

    /// mpv could not open or play the current source: tell the user why and
    /// return to the start screen instead of hanging on "Loading…".
    fn playback_failed(&mut self, mpv_message: &str) {
        if self.source.is_empty() || !self.ui.global::<App>().get_has_media() {
            return;
        }
        let is_stream = youtube::is_url(&self.source);
        // Prefer the actual yt-dlp "ERROR:" lines; the hook's own summary is generic.
        let mut lines: Vec<&str> = self
            .ytdl_errors
            .iter()
            .map(String::as_str)
            .filter(|line| line.contains("ERROR"))
            .collect();
        if lines.is_empty() {
            lines = self.ytdl_errors.iter().map(String::as_str).collect();
        }
        let raw = lines.join("\n");
        let lower = raw.to_lowercase();

        let message = if is_stream && lower.contains("not found or not enough permissions") {
            "yt-dlp was not found. Install it (pacman -S yt-dlp) or use YouTube > Download Center > Setup & Update > Install Managed Binary.".to_owned()
        } else if is_stream && !raw.is_empty() {
            youtube::classify_error(&raw).0
        } else if is_stream {
            format!("Could not start the stream ({mpv_message}). Update yt-dlp in Setup & Update and try again.")
        } else {
            format!("Could not play this file: {mpv_message}")
        };

        self.ytdl_errors.clear();
        self.stop();
        self.set_status(&message);
        self.toast_for(message, 10);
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
        self.current_track_id = mpris::NO_TRACK_ID.to_owned();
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
        let volume = volume.clamp(0.0, 100.0);
        self.mpv.set_property("volume", &format!("{volume:.0}"));
        // Single write point: UI slider/keys and MPRIS all funnel through
        // here, and the MPRIS snapshot reads this value back.
        self.ui.global::<App>().set_volume(volume);
    }

    /// Playback rate (MPRIS `Rate`), clamped to the advertised bounds.
    fn set_rate(&mut self, rate: f64) {
        let rate = rate.clamp(mpris::MIN_RATE, mpris::MAX_RATE);
        self.mpv.set_property("speed", &format!("{rate:.3}"));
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
        if self.shuffle && self.playlist.len() > 1 {
            self.current = random_index(self.playlist.len(), self.current);
        } else {
            self.current = (self.current + 1) % self.playlist.len();
        }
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
                // With shuffle on there is no "last" track — next() picks
                // another one at random (endless shuffle, like Spotify).
                if last && !self.shuffle {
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
        // Fresh opens go through request_play so a previously saved
        // position offers the resume dialog instead of starting over.
        self.request_play(&target, PlayKind::Local, 0.0);
    }

    // ------------------------------------------------------------------
    // YouTube playback & search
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
        let valid = match youtube::normalize_and_validate_url(raw) {
            Ok(u) => u,
            Err(err) => {
                self.toast(err);
                return;
            }
        };
        let kind = youtube::classify_url(&valid);
        if matches!(kind, UrlKind::Playlist | UrlKind::Channel) {
            let tx = self.tx.clone();
            let playlist = valid;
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
        let playback = if youtube::is_youtube(&valid) {
            youtube::clean_youtube_url(&valid)
        } else {
            valid.clone()
        };
        let playlist = (kind == UrlKind::VideoInPlaylist).then_some(valid);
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

    fn spawn_playlist_if_needed(&mut self, _url: &str) {
        let Some(playlist_url) = self.pending_playlist.clone() else {
            return;
        };
        if !youtube::is_playlist(&playlist_url) {
            return;
        }
        self.pending_playlist = None;
        let tx = self.tx.clone();
        let settings = self.yt_settings.clone();
        thread::spawn(move || {
            if let Ok(videos) = youtube::fetch_playlist_with(&playlist_url, &settings) {
                if !videos.is_empty() {
                    let _ = tx.send(AsyncEvent::Playlist(videos));
                }
            }
        });
    }

    fn start_search(&mut self, query: &str) {
        let app = self.ui.global::<App>();
        let count = app.get_search_count().max(1) as usize;
        let newest = app.get_search_newest();
        drop(app);
        self.start_search_with_options(query, count, newest);
    }

    fn start_search_with_options(&mut self, query: &str, count: usize, newest: bool) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.search_results.clear();
        let app = self.ui.global::<App>();
        app.set_search_query(query.into());
        app.set_search_results(ModelRc::new(VecModel::from(Vec::<SearchEntry>::new())));
        drop(app);
        self.set_dialog("search", "YouTube Search", "Searching…");
        self.set_status(format!("Searching YouTube for “{query}”…"));
        let tx = self.tx.clone();
        let query = query.to_owned();
        let settings = self.yt_settings.clone();
        thread::spawn(move || match youtube::search_with(&query, count, newest, &settings) {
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
            "Select the decoding backend. This choice is saved and won't be asked again.",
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
        // Persist the choice (same settings file as the Hardware menu), so
        // this dialog is only ever asked the very first time.
        if let Err(error) = self.settings.save_hwdec(value) {
            self.toast(format!("Could not save the decoding backend: {error}"));
        }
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
        self.ui.global::<App>().set_quality(value.into());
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
                self.sync_yt_engine_ui();
                self.sync_queue_ui();
                self.sync_history_ui();
                let dl = self.ui.global::<Download>();
                if dl.get_url().is_empty() && !self.source.is_empty() && youtube::is_url(&self.source) {
                    dl.set_url(self.source.as_str().into());
                }
                drop(dl);
                self.set_dialog("download", "YouTube Download Center", "");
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
            "hwdec" => self.show_hw_dialog(),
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
        self.ui.global::<Download>().set_container(ext.into());
        self.toast(format!("Default YouTube extension: {ext}"));
    }

    fn set_download_dir(&mut self) {
        if let Some(dir) = config::pick_folder("Select a download folder") {
            if let Err(error) = self.settings.save_download_dir(&dir) {
                self.toast(format!("Could not save the folder: {error}"));
            } else {
                self.sync_yt_engine_ui();
                self.toast(format!("Download folder: {}", dir.display()));
            }
        }
    }

    fn reset_download_dir(&mut self) {
        if let Err(error) = self.settings.reset_download_dir() {
            self.toast(format!("Could not reset the folder: {error}"));
        } else {
            self.sync_yt_engine_ui();
            self.toast("Download folder reset");
        }
    }

    // ------------------------------------------------------------------
    // Enhanced Download Center: Probe, Queue, History, Settings, Setup
    // ------------------------------------------------------------------

    fn paste_download_url(&mut self) {
        if let Some(text) = config::paste_from_clipboard() {
            let dl = self.ui.global::<Download>();
            dl.set_url(text.as_str().into());
            drop(dl);
            self.probe_download_url();
        } else {
            self.toast("Clipboard is empty or no clipboard tool found");
        }
    }

    fn import_batch_file(&mut self) {
        let Some(path) = config::pick_filtered_file("Select URL list (.txt)", "Text files | *.txt")
        else {
            return;
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            self.toast("Could not read the selected file");
            return;
        };
        let urls = youtube::parse_batch_urls(&content);
        if urls.is_empty() {
            self.toast("No valid http(s) URLs found in that file");
            return;
        }
        let count = urls.len();
        self.enqueue_urls(urls, false);
        self.ui.global::<Download>().set_tab("queue".into());
        self.toast(format!("Queued {count} URL(s) from {}", path.display()));
    }

    fn probe_download_url(&mut self) {
        let raw = self.ui.global::<Download>().get_url().to_string();
        let valid = match youtube::normalize_and_validate_url(&raw) {
            Ok(u) => u,
            Err(err) => {
                let dl = self.ui.global::<Download>();
                dl.set_probe_error(err.as_str().into());
                dl.set_probe_title("".into());
                dl.set_probe_meta("".into());
                return;
            }
        };
        let dl = self.ui.global::<Download>();
        dl.set_url(valid.as_str().into());
        dl.set_probing(true);
        dl.set_probe_error("".into());
        dl.set_probe_title("Fetching metadata…".into());
        dl.set_probe_meta("".into());
        let allow_pl = dl.get_is_playlist()
            || matches!(
                youtube::classify_url(&valid),
                UrlKind::Playlist | UrlKind::Channel
            );
        drop(dl);

        let tx = self.tx.clone();
        let settings = self.yt_settings.clone();
        thread::spawn(move || {
            let res = youtube::probe_url(&valid, &settings, allow_pl);
            let _ = tx.send(AsyncEvent::ProbeDone(res));
        });
    }

    fn build_request_from_ui(&self, url: String) -> DownloadRequest {
        let dl = self.ui.global::<Download>();
        let quality = dl.get_quality().to_string();
        let audio_only = quality == "audio";
        let wait_for_video = if dl.get_wait_for_live() {
            Some(30)
        } else {
            None
        };
        DownloadRequest {
            url,
            quality,
            container: dl.get_container().to_string(),
            compat_h264: dl.get_compat_h264(),
            audio_only,
            audio_format: dl.get_audio_format().to_string(),
            audio_quality: dl.get_audio_quality().to_string(),
            subs: dl.get_subs(),
            sub_langs: dl.get_sub_langs().to_string(),
            embed_subs: dl.get_embed_subs(),
            thumb: dl.get_thumb(),
            chapters: dl.get_chapters(),
            embed_metadata: dl.get_metadata(),
            write_info_json: dl.get_info_json(),
            split_chapters: dl.get_split_chapters(),
            sponsorblock_mode: dl.get_sponsorblock().to_string(),
            sponsorblock_cats: self.yt_settings.sponsorblock_cats.clone(),
            clip_range: dl.get_clip_range().to_string(),
            exact_cuts: dl.get_exact_cuts(),
            download_playlist: dl.get_is_playlist(),
            playlist_items: dl.get_playlist_items().to_string(),
            live_from_start: dl.get_live_from_start(),
            wait_for_video,
            hls_mpegts: dl.get_hls_mpegts(),
            output_dir: self.settings.download_dir(),
            temp_dir: YtSettings::temp_dir(),
        }
    }

    fn enqueue_urls(&mut self, urls: Vec<String>, use_probed_title: bool) -> usize {
        let dir = self.settings.download_dir();
        if let Some(free) = config::available_disk_bytes(&dir) {
            if self.probed_approx_bytes > 0 && self.probed_approx_bytes > free {
                self.toast(format!(
                    "Low disk space: {} free, estimated {}",
                    config::format_bytes(free),
                    config::format_bytes(self.probed_approx_bytes)
                ));
            }
        }

        let dl = self.ui.global::<Download>();
        let q = dl.get_quality().to_string();
        let preset_label = if q == "audio" {
            dl.get_audio_format().to_string()
        } else {
            format!("{q} · {}", dl.get_container())
        };
        drop(dl);

        let mut added = 0;
        for url in urls {
            let title = if use_probed_title && !self.probed_title.is_empty() {
                self.probed_title.clone()
            } else {
                url.clone()
            };
            let req = self.build_request_from_ui(url);
            self.dl_manager.enqueue(title, preset_label.clone(), req);
            added += 1;
        }
        self.dl_manager.pump(&self.yt_settings, &self.queue_tx);
        self.sync_queue_ui();
        added
    }

    fn start_download_impl(&mut self, switch_to_queue: bool) {
        let raw = self.ui.global::<Download>().get_url().to_string();
        let urls = if raw.contains('\n') {
            youtube::parse_batch_urls(&raw)
        } else {
            match youtube::normalize_and_validate_url(&raw) {
                Ok(u) => vec![u],
                Err(err) => {
                    self.ui.global::<Download>().set_status(err.as_str().into());
                    self.toast(err);
                    return;
                }
            }
        };
        if urls.is_empty() {
            self.ui
                .global::<Download>()
                .set_status("Enter a valid YouTube or media URL first".into());
            return;
        }

        if urls.len() == 1 && self.dl_manager.is_in_history_or_queue(&urls[0]) {
            self.toast("Note: URL is already in queue or download history");
        }

        let use_probed = urls.len() == 1;
        let count = self.enqueue_urls(urls, use_probed);
        if switch_to_queue {
            self.ui.global::<Download>().set_tab("queue".into());
        } else {
            self.toast(format!("Added {count} item(s) to queue"));
        }
    }

    fn start_download(&mut self) {
        self.start_download_impl(true);
    }

    fn enqueue_download(&mut self) {
        self.start_download_impl(false);
    }

    fn job_pause(&mut self, id: i32) {
        self.dl_manager.pause(id.max(0) as u64);
        self.sync_queue_ui();
    }

    fn job_resume(&mut self, id: i32) {
        self.dl_manager
            .resume(id.max(0) as u64, &self.yt_settings, &self.queue_tx);
        self.sync_queue_ui();
    }

    fn job_cancel(&mut self, id: i32, delete_parts: bool) {
        self.dl_manager.cancel(id.max(0) as u64, delete_parts);
        self.sync_queue_ui();
    }

    fn job_retry_client(&mut self, id: i32) {
        self.dl_manager
            .retry_next_client(id.max(0) as u64, &self.yt_settings, &self.queue_tx);
        self.sync_queue_ui();
    }

    fn job_open_path(&mut self, id: i32, folder_only: bool) {
        let Some(job) = self.dl_manager.find(id.max(0) as u64) else {
            return;
        };
        let Some(path) = job.output_path.clone() else {
            self.toast("Output path not available");
            return;
        };
        let res = if folder_only {
            config::open_folder_of(&path)
        } else {
            config::open_in_os(&path)
        };
        if let Err(err) = res {
            self.toast(err);
        }
    }

    fn clear_finished_jobs(&mut self) {
        self.dl_manager.clear_finished();
        self.sync_queue_ui();
    }

    fn history_open_path(&mut self, idx: i32, folder_only: bool) {
        let Some(item) = self.dl_manager.history.get(idx.max(0) as usize) else {
            return;
        };
        let path = PathBuf::from(&item.path);
        let res = if folder_only {
            config::open_folder_of(&path)
        } else {
            config::open_in_os(&path)
        };
        if let Err(err) = res {
            self.toast(err);
        }
    }

    fn history_redownload(&mut self, idx: i32) {
        let Some(item) = self.dl_manager.history.get(idx.max(0) as usize).cloned() else {
            return;
        };
        let dl = self.ui.global::<Download>();
        dl.set_url(item.url.as_str().into());
        dl.set_tab("new".into());
        drop(dl);
        self.probe_download_url();
    }

    fn clear_history(&mut self) {
        self.dl_manager.clear_history();
        self.sync_history_ui();
        self.toast("Download history cleared");
    }

    fn open_last_downloaded(&mut self, folder_only: bool) {
        let p = self
            .ui
            .global::<Download>()
            .get_last_output_path()
            .to_string();
        if p.is_empty() {
            return;
        }
        let path = PathBuf::from(p);
        let res = if folder_only {
            config::open_folder_of(&path)
        } else {
            config::open_in_os(&path)
        };
        if let Err(err) = res {
            self.toast(err);
        }
    }

    fn save_yt_settings(&mut self) {
        let yte = self.ui.global::<YtEngine>();
        let tpl = yte.get_filename_template().to_string();
        if let Err(err) = youtube::validate_filename_template(&tpl) {
            drop(yte);
            self.toast(err);
            return;
        }
        let dl = self.ui.global::<Download>();
        self.yt_settings.compat_h264 = dl.get_compat_h264();
        self.yt_settings.audio_format = dl.get_audio_format().to_string();
        self.yt_settings.audio_quality = dl.get_audio_quality().to_string();
        self.yt_settings.sub_langs = dl.get_sub_langs().to_string();
        self.yt_settings.embed_subs = dl.get_embed_subs();
        self.yt_settings.sponsorblock_mode = dl.get_sponsorblock().to_string();
        drop(dl);

        self.yt_settings.sponsorblock_cats = yte.get_sponsorblock_cats().to_string();
        self.yt_settings.rate_limit = yte.get_rate_limit().to_string();
        self.yt_settings.concurrent_fragments = (yte.get_concurrent_fragments().clamp(1, 16)) as u8;
        self.yt_settings.concurrent_jobs = (yte.get_concurrent_jobs().clamp(1, 3)) as u8;
        self.yt_settings.retries = (yte.get_retries().clamp(1, 100)) as u32;
        self.yt_settings.proxy = yte.get_proxy().to_string();
        self.yt_settings.cookies_mode = yte.get_cookies_mode().to_string();
        self.yt_settings.cookies_browser = yte.get_cookies_browser().to_string();
        self.yt_settings.cookies_file = yte.get_cookies_file().to_string();
        self.yt_settings.player_client = yte.get_player_client().to_string();
        self.yt_settings.js_runtime = yte.get_js_runtime().to_string();
        self.yt_settings.remote_ejs = yte.get_remote_ejs();
        self.yt_settings.restrict_filenames = yte.get_restrict_filenames();
        self.yt_settings.use_archive = yte.get_use_archive();
        self.yt_settings.delete_part_on_cancel = yte.get_delete_part_on_cancel();
        self.yt_settings.filename_template = tpl;
        self.yt_settings.update_channel = yte.get_update_channel().to_string();
        self.yt_settings.use_aria2 = yte.get_use_aria2();
        drop(yte);

        if let Err(err) = self.yt_settings.save() {
            self.toast(format!("Could not save settings: {err}"));
        } else {
            self.toast("YouTube engine settings saved");
        }
    }

    fn pick_cookies_file(&mut self) {
        if let Some(path) =
            config::pick_filtered_file("Select Netscape cookies.txt", "Cookie files | *.txt")
        {
            let p = path.to_string_lossy().into_owned();
            self.yt_settings.cookies_file = p.clone();
            self.ui.global::<YtEngine>().set_cookies_file(p.into());
        }
    }

    fn run_setup_check(&mut self, run_smoke: bool) {
        let yte = self.ui.global::<YtEngine>();
        yte.set_checking(true);
        yte.set_setup_status(if run_smoke {
            "Running diagnostics + live YouTube smoke test…"
        } else {
            "Checking yt-dlp, ffmpeg, ffprobe, and JS runtimes…"
        }
        .into());
        drop(yte);

        let tx = self.tx.clone();
        let settings = self.yt_settings.clone();
        thread::spawn(move || {
            let report = youtube::check_setup(run_smoke, &settings);
            let _ = tx.send(AsyncEvent::SetupDone(report));
        });
    }

    fn update_ytdlp(&mut self) {
        let yte = self.ui.global::<YtEngine>();
        let channel = yte.get_update_channel().to_string();
        yte.set_updating(true);
        yte.set_setup_status(format!("Updating yt-dlp ({channel})…").into());
        drop(yte);

        let tx = self.tx.clone();
        let settings = self.yt_settings.clone();
        thread::spawn(move || {
            let res = youtube::update_ytdlp(&channel, &settings);
            let _ = tx.send(AsyncEvent::UpdateDone(res));
        });
    }

    fn install_managed_ytdlp(&mut self) {
        let yte = self.ui.global::<YtEngine>();
        let channel = yte.get_update_channel().to_string();
        yte.set_updating(true);
        yte.set_setup_status("Downloading & SHA256-verifying standalone yt-dlp binary…".into());
        drop(yte);

        let tx = self.tx.clone();
        let settings = self.yt_settings.clone();
        thread::spawn(move || {
            let res = youtube::install_managed_ytdlp(&channel, &settings);
            let _ = tx.send(AsyncEvent::UpdateDone(res));
        });
    }

    fn remove_managed_ytdlp(&mut self) {
        match youtube::remove_managed_ytdlp() {
            Ok(()) => {
                self.ui.global::<YtEngine>().set_is_managed(false);
                self.toast("Switched back to system yt-dlp");
                self.run_setup_check(false);
            }
            Err(err) => self.toast(err),
        }
    }

    // ------------------------------------------------------------------
    // Media Converter
    // ------------------------------------------------------------------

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

/// Random playlist index != `exclude` (shuffle `next`). Tiny xorshift64*
/// seeded once from pid+time — no rand dependency needed for playback order.
fn random_index(len: usize, exclude: usize) -> usize {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut x = STATE.load(Ordering::Relaxed);
    if x == 0 {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        x = nanos ^ ((std::process::id() as u64) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    }
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    STATE.store(x, Ordering::Relaxed);
    let mut idx = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) % len as u64) as usize;
    if idx == exclude {
        idx = (idx + 1) % len;
    }
    idx
}

/// Percent-decode a `file://` path (`%20` → space, …). Invalid sequences
/// pass through verbatim; the result is lossy UTF-8.
fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            };
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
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
    simple!(on_enqueue_download, enqueue_download);
    simple!(on_paste_download_url, paste_download_url);
    simple!(on_import_batch_file, import_batch_file);
    simple!(on_probe_download_url, probe_download_url);
    simple!(on_clear_finished_jobs, clear_finished_jobs);
    simple!(on_clear_history, clear_history);
    simple!(on_save_yt_settings, save_yt_settings);
    simple!(on_pick_cookies_file, pick_cookies_file);
    simple!(on_update_ytdlp, update_ytdlp);
    simple!(on_install_managed_ytdlp, install_managed_ytdlp);
    simple!(on_remove_managed_ytdlp, remove_managed_ytdlp);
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
                let mut core = core.borrow_mut();
                // Dismissing these two dialogs with ✕ still counts as answering:
                // hwdec accepts (and saves) the checked backend and starts the
                // parked playback; resume means "start over". Everything else
                // just closes.
                match core.ui.global::<App>().get_dialog().as_str() {
                    "hwdec" => {
                        let value = core.ui.global::<App>().get_hwdec().to_string();
                        core.confirm_hwdec(&value);
                    }
                    "resume" => core.confirm_resume(false),
                    _ => core.close_dialog(),
                }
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
        ui.global::<Logic>().on_search_download_result(move |index| {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                let Some(result) = core.search_results.get(index.max(0) as usize) else {
                    return;
                };
                let url = result.url.clone();
                let dl = core.ui.global::<Download>();
                dl.set_url(url.as_str().into());
                dl.set_tab("new".into());
                drop(dl);
                core.open_dialog("download");
                core.probe_download_url();
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_search_copy_result(move |index| {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                let Some(result) = core.search_results.get(index.max(0) as usize) else {
                    return;
                };
                let url = result.url.clone();
                match config::copy_to_clipboard(&url) {
                    Ok(()) => core.toast("URL copied to clipboard"),
                    Err(err) => core.toast(err),
                }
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
        ui.global::<Logic>()
            .on_search_with_options(move |query, count, newest| {
                if let Some(core) = weak.upgrade() {
                    core.borrow_mut().start_search_with_options(
                        query.as_str(),
                        count.max(1) as usize,
                        newest,
                    );
                }
            });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_copy_to_clipboard(move |text| {
            if let Some(core) = weak.upgrade() {
                let mut core = core.borrow_mut();
                match config::copy_to_clipboard(text.as_str()) {
                    Ok(()) => core.toast("Copied to clipboard"),
                    Err(err) => core.toast(err),
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_job_pause(move |id| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().job_pause(id);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_job_resume(move |id| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().job_resume(id);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_job_cancel(move |id, delete_parts| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().job_cancel(id, delete_parts);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_job_retry_client(move |id| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().job_retry_client(id);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_job_open_file(move |id| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().job_open_path(id, false);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_job_open_folder(move |id| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().job_open_path(id, true);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_history_open_file(move |idx| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().history_open_path(idx, false);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_history_open_folder(move |idx| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().history_open_path(idx, true);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_history_redownload(move |idx| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().history_redownload(idx);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_run_setup_check(move |smoke| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().run_setup_check(smoke);
            }
        });
    }
    {
        let weak = Rc::downgrade(core);
        ui.global::<Logic>().on_open_last_downloaded(move |folder| {
            if let Some(core) = weak.upgrade() {
                core.borrow_mut().open_last_downloaded(folder);
            }
        });
    }

    Core::install_timer(core);
}
