//! Minimal, dependency-free libmpv binding.
//!
//! Video is decoded by libmpv and rendered through its software render API into
//! RGBA frames which are handed to Slint as `image` properties.  This avoids
//! native child windows entirely, so the player works on both X11 and Wayland
//! and the Slint UI can draw controls and overlays on top of the video.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use slint::ComponentHandle;

#[repr(C)]
struct MpvHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderContext {
    _private: [u8; 0],
}

#[repr(C)]
struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

const MPV_RENDER_UPDATE_FRAME: u64 = 1;

unsafe extern "C" {
    fn mpv_create() -> *mut MpvHandle;
    fn mpv_initialize(ctx: *mut MpvHandle) -> c_int;
    fn mpv_terminate_destroy(ctx: *mut MpvHandle);
    fn mpv_set_option_string(ctx: *mut MpvHandle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_set_property_string(ctx: *mut MpvHandle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_get_property_string(ctx: *mut MpvHandle, name: *const c_char) -> *mut c_char;
    fn mpv_get_property(ctx: *mut MpvHandle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    fn mpv_command(ctx: *mut MpvHandle, args: *const *const c_char) -> c_int;
    fn mpv_free(data: *mut c_void);

    fn mpv_render_context_create(
        res: *mut *mut MpvRenderContext,
        mpv: *mut MpvHandle,
        params: *mut MpvRenderParam,
    ) -> c_int;
    fn mpv_render_context_render(ctx: *mut MpvRenderContext, params: *mut MpvRenderParam) -> c_int;
    fn mpv_render_context_update(ctx: *mut MpvRenderContext) -> u64;
    fn mpv_render_context_free(ctx: *mut MpvRenderContext);
}

fn cstring(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_default()
}

/// Safe-ish wrapper around an `mpv_handle`.  libmpv's client API is thread-safe.
pub struct Mpv {
    handle: *mut MpvHandle,
}

// libmpv explicitly allows calls from multiple threads (except render context
// ownership rules, which this program respects).
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

impl Mpv {
    pub fn new(hwdec: &str) -> Result<Self, String> {
        let handle = unsafe { mpv_create() };
        if handle.is_null() {
            return Err("Could not create an mpv instance".to_owned());
        }
        let mpv = Self { handle };
        mpv.configure_before_init(hwdec);
        if let Err(error) = mpv.initialize() {
            drop(mpv);
            return Err(error);
        }
        mpv.set_property("pause", "yes");
        Ok(mpv)
    }

    /// Configure options that must be applied before `mpv_initialize`.
    pub fn configure_before_init(&self, hwdec: &str) {
        let options: &[(&str, &str)] = &[
            ("vo", "libmpv"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-terminal", "no"),
            ("terminal", "no"),
            ("config", "no"),
            ("force-window", "yes"),
            ("hwdec", hwdec),
            ("cache", "yes"),
            ("demuxer-max-bytes", "150M"),
            ("demuxer-readahead-secs", "20"),
            ("framedrop", "vo"),
            ("video-sync", "audio"),
            ("sub-auto", "fuzzy"),
            ("sub-color", "#c4a6f1"),
            ("sub-back-color", "#B31d1d2c"),
            ("sub-border-style", "opaque-box"),
            ("sub-border-size", "3"),
            ("sub-shadow-offset", "0"),
            ("sub-margin-y", "40"),
            ("sub-ass-override", "strip"),
            ("sub-fix-timing", "no"),
            ("sub-ass-force-margins", "yes"),
            ("sub-use-margins", "yes"),
            ("sub-align-y", "bottom"),
            ("ytdl", "yes"),
            ("ytdl-raw-options", "write-sub=,write-auto-sub=,sub-langs=all"),
            ("slang", "ar,en"),
        ];
        for (name, value) in options {
            self.set_option(name, value);
        }
    }

    pub fn initialize(&self) -> Result<(), String> {
        let rc = unsafe { mpv_initialize(self.handle) };
        if rc < 0 {
            Err(format!("mpv_initialize failed ({rc})"))
        } else {
            Ok(())
        }
    }

    pub fn set_option(&self, name: &str, value: &str) {
        let name = cstring(name);
        let value = cstring(value);
        unsafe {
            mpv_set_option_string(self.handle, name.as_ptr(), value.as_ptr());
        }
    }

    pub fn set_property(&self, name: &str, value: &str) {
        let name = cstring(name);
        let value = cstring(value);
        unsafe {
            mpv_set_property_string(self.handle, name.as_ptr(), value.as_ptr());
        }
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        let name = cstring(name);
        let raw = unsafe { mpv_get_property_string(self.handle, name.as_ptr()) };
        if raw.is_null() {
            return None;
        }
        let value = unsafe { CStr::from_ptr(raw) }
            .to_string_lossy()
            .into_owned();
        unsafe { mpv_free(raw.cast()) };
        Some(value)
    }

    pub fn get_double(&self, name: &str) -> Option<f64> {
        let name = cstring(name);
        let mut value: f64 = 0.0;
        let rc = unsafe {
            mpv_get_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut value as *mut f64).cast(),
            )
        };
        (rc >= 0).then_some(value)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let name = cstring(name);
        let mut value: c_int = 0;
        let rc = unsafe {
            mpv_get_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut value as *mut c_int).cast(),
            )
        };
        (rc >= 0).then_some(value != 0)
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let name = cstring(name);
        let mut value: i64 = 0;
        let rc = unsafe {
            mpv_get_property(
                self.handle,
                name.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut value as *mut i64).cast(),
            )
        };
        (rc >= 0).then_some(value)
    }

    pub fn command(&self, args: &[&str]) {
        let c_args: Vec<CString> = args.iter().map(|arg| cstring(arg)).collect();
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|arg| arg.as_ptr()).collect();
        ptrs.push(ptr::null());
        unsafe {
            mpv_command(self.handle, ptrs.as_ptr());
        }
    }

    pub fn load(&self, source: &str) {
        self.command(&["loadfile", source]);
    }

    pub fn stop(&self) {
        self.command(&["stop"]);
    }

    pub fn raw(&self) -> *mut MpvHandle {
        self.handle
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        unsafe { mpv_terminate_destroy(self.handle) };
    }
}

/// Shared control block between the UI and the render thread.
#[derive(Clone)]
pub struct RenderHandle {
    quit: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
    size: Arc<Mutex<(u32, u32)>>,
    pending: Arc<AtomicBool>,
}

impl RenderHandle {
    pub fn set_size(&self, width: f32, height: f32) {
        let width = width.max(2.0).min(1920.0) as u32;
        let height = height.max(2.0).min(1080.0) as u32;
        if let Ok(mut size) = self.size.lock() {
            if *size != (width, height) {
                *size = (width, height);
                self.force.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn stop(&self) {
        self.quit.store(true, Ordering::Relaxed);
    }
}

/// Spawn the software-rendering thread. Must be called before playback starts.
pub fn spawn_renderer(mpv: &Mpv, ui: slint::Weak<crate::MainWindow>) -> RenderHandle {
    let handle = RenderHandle {
        quit: Arc::new(AtomicBool::new(false)),
        force: Arc::new(AtomicBool::new(true)),
        size: Arc::new(Mutex::new((1280, 720))),
        pending: Arc::new(AtomicBool::new(false)),
    };

    let quit = handle.quit.clone();
    let force = handle.force.clone();
    let size = handle.size.clone();
    let pending = handle.pending.clone();
    let mpv_raw = mpv.raw() as usize;

    thread::Builder::new()
        .name("mpv-render".to_owned())
        .spawn(move || render_loop(mpv_raw, ui, quit, force, size, pending))
        .expect("failed to spawn the mpv render thread");

    handle
}

fn render_loop(
    mpv_raw: usize,
    ui: slint::Weak<crate::MainWindow>,
    quit: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
    size: Arc<Mutex<(u32, u32)>>,
    pending: Arc<AtomicBool>,
) {
    let mpv = mpv_raw as *mut MpvHandle;
    let api = b"sw\0";
    let mut params = [
        MpvRenderParam {
            kind: MPV_RENDER_PARAM_API_TYPE,
            data: api.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            kind: MPV_RENDER_PARAM_INVALID,
            data: ptr::null_mut(),
        },
    ];

    let mut ctx: *mut MpvRenderContext = ptr::null_mut();
    let rc = unsafe { mpv_render_context_create(&mut ctx, mpv, params.as_mut_ptr()) };
    if rc < 0 || ctx.is_null() {
        eprintln!("[hardplayer] could not create the mpv software render context ({rc})");
        return;
    }

    let mut buffer: Vec<u8> = Vec::new();
    let mut last_size = (0_u32, 0_u32);

    while !quit.load(Ordering::Relaxed) {
        let update = unsafe { mpv_render_context_update(ctx) };
        let (width, height) = size.lock().map(|s| *s).unwrap_or((1280, 720));
        let size_changed = (width, height) != last_size;
        let forced = force.swap(false, Ordering::Relaxed);

        if update & MPV_RENDER_UPDATE_FRAME == 0 && !forced && !size_changed {
            thread::sleep(Duration::from_millis(6));
            continue;
        }

        last_size = (width, height);
        let stride = width as usize * 4;
        buffer.resize(stride * height as usize, 0);

        let mut sw_size = [width as c_int, height as c_int];
        let format = b"rgb0\0";
        let mut stride_value = stride;
        let mut render_params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_SIZE,
                data: sw_size.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_FORMAT,
                data: format.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride_value as *mut usize).cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_POINTER,
                data: buffer.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];

        let rc = unsafe { mpv_render_context_render(ctx, render_params.as_mut_ptr()) };
        if rc < 0 {
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        // "rgb0" leaves the alpha byte untouched. Mark every pixel fully opaque.
        for pixel in buffer.chunks_exact_mut(4) {
            pixel[3] = 255;
        }

        // Drop frames if the UI thread has not consumed the previous one yet.
        if pending.swap(true, Ordering::AcqRel) {
            continue;
        }

        let frame = buffer.clone();

        let weak = ui.clone();
        let pending_done = pending.clone();
        if slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                let mut pixels =
                    slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width, height);
                pixels.make_mut_bytes().copy_from_slice(&frame);
                ui.global::<crate::App>()
                    .set_frame(slint::Image::from_rgba8(pixels));
            }
            pending_done.store(false, Ordering::Release);
        })
        .is_err()
        {
            pending.store(false, Ordering::Release);
            break;
        }
    }

    unsafe { mpv_render_context_free(ctx) };
}
