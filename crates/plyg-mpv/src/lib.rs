//! libmpv for plyGround's apps (Gallery's video player; Player's later): mpv's client API loaded at run time, a
//! safe handle, and its events on a thread of their own, handed to a callback.
//!
//! Properties are observed in the format that fits them: `time-pos`, `duration` and the like as doubles, flags as
//! flags, `track-list` and other structures as nodes, the rest as text.

mod ffi;
mod node;
pub mod player;

pub use node::{Node, PropValue};

use ffi::Api;
use std::ffi::{CStr, CString, c_int};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MpvError(pub String);

impl std::fmt::Display for MpvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MpvError {}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    PropertyChanged { name: String, value: PropValue },
    FileLoaded,
    /// The file ended or couldn't be opened (`error` says why).
    EndFile { error: Option<String> },
    /// The picture's size or format changed.
    VideoReconfig,
    /// A seek is done and playback goes on.
    PlaybackRestart,
    /// One of mpv's log lines ([`Mpv::request_log_messages`]).
    Log { prefix: String, level: String, text: String },
    Shutdown,
}

/// The libmpv files tried, in order, set by the app before its first player ([`set_library_order`]).
static ORDER: OnceLock<Vec<String>> = OnceLock::new();
static API: OnceLock<Result<Api, String>> = OnceLock::new();

fn api() -> Result<&'static Api, MpvError> {
    API.get_or_init(|| match ORDER.get() {
        Some(order) => Api::load(order),
        None => Api::load(&library_order(false, None)),
    })
    .as_ref()
    .map_err(|e| MpvError(format!("libmpv: {e}")))
}

/// The libmpv files to try, in order: the app's own copy (`own`, if it has one) and the system's (its names, for the
/// loader to find), the system's first when `system_first`.
pub fn library_order(system_first: bool, own: Option<&std::path::Path>) -> Vec<String> {
    let system = ffi::SYSTEM.iter().map(|n| n.to_string());
    let own = own.map(|p| p.to_string_lossy().into_owned());
    if system_first { system.chain(own).collect() } else { own.into_iter().chain(system).collect() }
}

/// Sets which libmpv files are tried, and in what order ([`library_order`]). Only before the first player: false
/// once one is set or libmpv is loaded (it stays loaded until the program ends).
pub fn set_library_order(order: Vec<String>) -> bool {
    API.get().is_none() && ORDER.set(order).is_ok()
}

/// The libmpv in use (the name or path it was loaded by), once a player has loaded it.
pub fn loaded_library() -> Option<&'static str> {
    API.get()?.as_ref().ok().map(|a| a.from.as_str())
}

fn error_text(api: &Api, code: c_int) -> String {
    // SAFETY: mpv_error_string returns a static string for any code.
    unsafe { CStr::from_ptr((api.error_string)(code)) }.to_string_lossy().into_owned()
}

fn check(api: &Api, code: c_int) -> Result<(), MpvError> {
    if code < 0 { Err(MpvError(error_text(api, code))) } else { Ok(()) }
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

struct Handle(*mut ffi::mpv_handle);
// SAFETY: libmpv's client functions may be called from any thread on one handle.
unsafe impl Send for Handle {}
// SAFETY: as above.
unsafe impl Sync for Handle {}

/// One mpv player. Dropping it stops its event thread and destroys the player.
pub struct Mpv {
    api: &'static Api,
    handle: Arc<Handle>,
    stop: Arc<AtomicBool>,
    events: Option<JoinHandle<()>>,
}

/// The format a property is observed in.
fn format_of(name: &str) -> c_int {
    match name {
        "time-pos" | "duration" | "speed" | "volume" | "demuxer-cache-time" | "video-zoom" | "percent-pos" => {
            ffi::FORMAT_DOUBLE
        }
        "pause" | "eof-reached" | "paused-for-cache" | "seeking" | "idle-active" | "core-idle" | "mute" => {
            ffi::FORMAT_FLAG
        }
        "track-list" | "video-params" | "metadata" | "chapter-list" => ffi::FORMAT_NODE,
        "aid" | "sid" | "vid" | "loop-file" | "video-rotate" => ffi::FORMAT_STRING,
        _ => ffi::FORMAT_STRING,
    }
}

impl Mpv {
    /// A player with `options` (set before it starts: `vo`, `hwdec`, `wid`…), its events given to `on_event` on
    /// a thread of its own.
    pub fn new(options: &[(&str, &str)], on_event: impl Fn(Event) + Send + 'static) -> Result<Mpv, MpvError> {
        let api = api()?;
        // SAFETY: mpv_create has no preconditions.
        let raw = unsafe { (api.create)() };
        if raw.is_null() {
            return Err(MpvError("mpv_create failed".into()));
        }
        let handle = Arc::new(Handle(raw));
        for (name, value) in options {
            // SAFETY: a live handle, NUL-terminated strings.
            let code = unsafe { (api.set_option_string)(raw, c(name).as_ptr(), c(value).as_ptr()) };
            if code < 0 {
                // SAFETY: the handle is ours and no thread uses it.
                unsafe { (api.terminate_destroy)(raw) };
                return Err(MpvError(format!("{name}={value}: {}", error_text(api, code))));
            }
        }
        // SAFETY: a live handle, not yet initialized.
        if let Err(e) = check(api, unsafe { (api.initialize)(raw) }) {
            // SAFETY: as above.
            unsafe { (api.terminate_destroy)(raw) };
            return Err(e);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (h, s) = (handle.clone(), stop.clone());
        let events = std::thread::Builder::new()
            .name("mpv-events".into())
            .spawn(move || event_loop(api, &h, &s, on_event))
            .map_err(|e| MpvError(e.to_string()))?;
        Ok(Mpv { api, handle, stop, events: Some(events) })
    }

    pub fn command(&self, args: &[&str]) -> Result<(), MpvError> {
        let owned: Vec<CString> = args.iter().map(|a| c(a)).collect();
        let mut ptrs: Vec<*const std::ffi::c_char> = owned.iter().map(|a| a.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: a live handle, a NULL-terminated array of strings that outlive the call.
        check(self.api, unsafe { (self.api.command)(self.handle.0, ptrs.as_mut_ptr()) })
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<(), MpvError> {
        // SAFETY: a live handle, NUL-terminated strings.
        check(self.api, unsafe { (self.api.set_property_string)(self.handle.0, c(name).as_ptr(), c(value).as_ptr()) })
    }

    pub fn get_property_string(&self, name: &str) -> Option<String> {
        // SAFETY: a live handle; the result is libmpv's, freed with mpv_free.
        unsafe {
            let p = (self.api.get_property_string)(self.handle.0, c(name).as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p.cast());
            Some(s)
        }
    }

    /// mpv's log lines at `level` and above ("error", "warn", "info", "v", …) as [`Event::Log`].
    pub fn request_log_messages(&self, level: &str) {
        // SAFETY: a live handle, a NUL-terminated level.
        unsafe { (self.api.request_log_messages)(self.handle.0, c(level).as_ptr()) };
    }

    /// Reports `name`'s value now and on every change ([`Event::PropertyChanged`]).
    pub fn observe(&self, name: &str) {
        // SAFETY: a live handle, a NUL-terminated name.
        unsafe { (self.api.observe_property)(self.handle.0, 0, c(name).as_ptr(), format_of(name)) };
    }
}

fn event_loop(api: &Api, handle: &Handle, stop: &AtomicBool, on_event: impl Fn(Event)) {
    while !stop.load(Ordering::Acquire) {
        // SAFETY: a live handle (destroyed only after this thread is joined); the event is valid until the next call.
        let event = unsafe { &*(api.wait_event)(handle.0, -1.0) };
        let e = match event.event_id {
            ffi::EVENT_NONE => continue,
            ffi::EVENT_SHUTDOWN => {
                on_event(Event::Shutdown);
                break;
            }
            ffi::EVENT_FILE_LOADED => Event::FileLoaded,
            ffi::EVENT_LOG_MESSAGE => {
                // SAFETY: LOG_MESSAGE's data is an mpv_event_log_message, its strings valid until the next wait.
                let m = unsafe { &*(event.data as *const ffi::mpv_event_log_message) };
                let s = |p: *const std::ffi::c_char| unsafe { CStr::from_ptr(p) }.to_string_lossy().trim_end().to_string();
                Event::Log { prefix: s(m.prefix), level: s(m.level), text: s(m.text) }
            }
            ffi::EVENT_VIDEO_RECONFIG => Event::VideoReconfig,
            ffi::EVENT_PLAYBACK_RESTART => Event::PlaybackRestart,
            ffi::EVENT_END_FILE => {
                // SAFETY: END_FILE's data is an mpv_event_end_file.
                let end = unsafe { &*(event.data as *const ffi::mpv_event_end_file) };
                let error = (end.reason == ffi::END_FILE_REASON_ERROR).then(|| error_text(api, end.error));
                Event::EndFile { error }
            }
            ffi::EVENT_PROPERTY_CHANGE => {
                // SAFETY: PROPERTY_CHANGE's data is an mpv_event_property, valid until the next wait.
                let p = unsafe { &*(event.data as *const ffi::mpv_event_property) };
                let name = unsafe { CStr::from_ptr(p.name) }.to_string_lossy().into_owned();
                // SAFETY: data points at a value of p.format.
                let value = unsafe { node::prop_from(p.format, p.data) };
                Event::PropertyChanged { name, value }
            }
            _ => continue,
        };
        on_event(e);
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // SAFETY: a live handle; wakes the event thread out of its wait.
        unsafe { (self.api.wakeup)(self.handle.0) };
        if let Some(t) = self.events.take() {
            let _ = t.join();
        }
        // SAFETY: no thread uses the handle any more.
        unsafe { (self.api.terminate_destroy)(self.handle.0) };
    }
}

/// Android: gives FFmpeg (and so mpv's MediaCodec decoding and its Android video output) the Java VM, once, before
/// the first player. `vm` is JNI's `JavaVM *`. False if libavcodec.so or its function isn't there.
#[cfg(target_os = "android")]
pub fn set_java_vm(vm: *mut std::ffi::c_void) -> bool {
    // SAFETY: libavcodec is the app's own; av_jni_set_java_vm(void *vm, void *log_ctx) is FFmpeg's.
    unsafe {
        let Ok(lib) = libloading::Library::new("libavcodec.so") else { return false };
        let Ok(f) = lib.get::<unsafe extern "C" fn(*mut std::ffi::c_void, *mut std::ffi::c_void) -> c_int>(
            b"av_jni_set_java_vm\0",
        ) else {
            return false;
        };
        let ok = f(vm, std::ptr::null_mut()) >= 0;
        std::mem::forget(lib); // (kept loaded: mpv uses it)
        ok
    }
}
