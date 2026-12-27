//! The video player's engine: one mpv and its state as a KompozR state. On the phone it is plyg-mpv's, its state set
//! from mpv's event thread and its picture on a surface the UI gives it (KompozR's AndroidExternalSurface, `wid`);
//! on the desktop KompozR's (kompoz-mpv, `window.rs`), its picture drawn inside the window.

pub mod engine;
pub mod own;
#[cfg(not(target_os = "android"))]
pub mod window;

use kompoz::prelude::*;
use plyg_mpv::player::{OBSERVED, PlayerState};
use plyg_mpv::{Mpv, MpvError};
use std::sync::{Arc, Mutex};

/// mpv's options for Sergi (Plan 2's Global Constraints).
fn options() -> Vec<(&'static str, String)> {
    let mut o: Vec<(&'static str, &'static str)> = vec![
        ("keep-open", "yes"),
        ("idle", "once"),
        ("input-default-bindings", "no"),
        ("osc", "no"),
        ("sub-auto", "fuzzy"),
        ("hr-seek", "yes"),
    ];
    if cfg!(target_os = "android") {
        o.extend([
            // (no picture until a surface comes: attach_surface switches to vo=gpu; a vo that fails at start would
            // leave the video track off)
            ("vo", "null"),
            ("gpu-context", "android"),
            ("opengl-es", "yes"),
            ("hwdec", "mediacodec,mediacodec-copy"),
            ("ao", "audiotrack,opensles"),
            ("force-window", "no"),
        ]);
    }
    // (the desktop's picture: KompozR's mpv sets its own video output as it draws in the window)
    let mut o: Vec<(&'static str, String)> = o.into_iter().map(|(k, v)| (k, v.to_string())).collect();
    // Subtitles' fonts: the files' own, else Roboto (a style's font that isn't there falls back to it: without
    // this, Android's mpv drew Turkish letters from another font).
    if let Some(dir) = crate::platform::subtitle_fonts() {
        let dir = dir.to_string_lossy().to_string();
        o.extend([
            ("sub-font-provider", "none".to_string()),
            ("sub-fonts-dir", dir.clone()),
            ("osd-fonts-dir", dir),
            ("sub-font", "Roboto".to_string()),
            ("osd-font", "Roboto".to_string()),
        ]);
    }
    o
}

/// The mpv the player talks to.
enum Backend {
    /// plyg-mpv's (the phone's).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Own(Mpv),
    /// KompozR's (the desktop's), and the coroutines that read its events.
    #[cfg(not(target_os = "android"))]
    Window(kompoz::mpv::MpvPlayerState, kompoz::coroutines::CoroutineScope),
}

impl Backend {
    fn command(&self, args: &[&str]) {
        match self {
            Backend::Own(mpv) => {
                let _ = mpv.command(args);
            }
            #[cfg(not(target_os = "android"))]
            Backend::Window(state, _) => {
                state.command(args.to_vec());
            }
        }
    }

    fn set_property(&self, name: &str, value: &str) {
        match self {
            Backend::Own(mpv) => {
                let _ = mpv.set_property(name, value);
            }
            #[cfg(not(target_os = "android"))]
            Backend::Window(state, _) => {
                state.set_property_string(name, value);
            }
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        #[cfg(not(target_os = "android"))]
        if let Backend::Window(state, scope) = self {
            scope.cancel();
            state.dispose();
        }
    }
}

pub struct Player {
    mpv: Backend,
    pub state: MutableState<PlayerState>,
    /// The file last asked for (it may not be playing yet).
    opened: std::cell::RefCell<Option<String>>,
}

impl Player {
    pub fn new() -> Result<Player, MpvError> {
        crate::platform::prepare_video();
        let state = mutable_state_of(PlayerState::default());
        #[cfg(not(target_os = "android"))]
        let mpv = {
            let (window, scope) = window::start(&options(), state.clone())?;
            Backend::Window(window, scope)
        };
        #[cfg(target_os = "android")]
        let mpv = Backend::Own(own_mpv(state.clone())?);
        Ok(Player { mpv, state, opened: Default::default() })
    }

    /// The desktop's mpv, whose picture `MpvPlayer` draws in the window.
    #[cfg(not(target_os = "android"))]
    pub fn window(&self) -> Option<kompoz::mpv::MpvPlayerState> {
        match &self.mpv {
            Backend::Window(state, _) => Some(state.clone()),
            Backend::Own(_) => None,
        }
    }



    /// A file path, or `fd://N` (a file another app gave).
    pub fn open(&self, source: &str) {
        *self.opened.borrow_mut() = Some(source.to_string());
        self.mpv.command(&["loadfile", source]);
    }

    /// The file last asked for, and whether it is the one playing now (its position is its own).
    pub fn opened(&self) -> (Option<String>, bool) {
        let asked = self.opened.borrow().clone();
        let playing = asked.is_some() && self.state.get().path == asked;
        (asked, playing)
    }

    /// `source` at `ms` in: a seek when it is the file asked for last, else that file opened there.
    pub fn go_to(&self, source: &str, ms: i64) {
        if self.opened.borrow().as_deref() == Some(source) {
            self.seek_to(ms);
        } else {
            self.open_at(source, ms);
        }
    }

    /// A file path or `fd://N`, from `ms` in.
    pub fn open_at(&self, source: &str, ms: i64) {
        // (set every time: mpv keeps it for the files after)
        self.mpv.set_property("start", &format!("{:.3}", ms.max(0) as f64 / 1000.0));
        self.open(source);
    }

    /// Only the sound: no picture, not even a song's cover.
    pub fn sound_only(&self) {
        self.mpv.set_property("vid", "no");
    }

    /// Stops playing and unloads the file (the screen closing: nothing plays on, whoever still holds the player).
    pub fn stop(&self) {
        self.mpv.command(&["stop"]);
    }

    pub fn pause(&self) {
        self.mpv.set_property("pause", "yes");
    }

    pub fn toggle_pause(&self) {
        let s = self.state.get();
        if s.ended {
            self.mpv.command(&["seek", "0", "absolute"]);
            self.mpv.set_property("pause", "no");
        } else {
            self.mpv.command(&["cycle", "pause"]);
        }
    }

    pub fn seek_to(&self, ms: i64) {
        self.mpv.command(&["seek", &format!("{:.3}", ms.max(0) as f64 / 1000.0), "absolute"]);
    }

    pub fn seek_by(&self, ms: i64) {
        self.mpv.command(&["seek", &format!("{:.3}", ms as f64 / 1000.0), "relative"]);
    }

    /// The picture zoomed by `factor` (1: fitted; mpv's `video-zoom` is its log2) and moved by parts of its zoomed size.
    pub fn set_zoom(&self, factor: f32, by: (f32, f32)) {
        self.mpv.set_property("video-zoom", &format!("{:.4}", factor.max(1.0).log2()));
        self.mpv.set_property("video-pan-x", &format!("{:.4}", by.0));
        self.mpv.set_property("video-pan-y", &format!("{:.4}", by.1));
    }

    /// The picture turned `degrees` more (as shown; the file is untouched).
    pub fn set_rotation(&self, degrees: i32) {
        self.mpv.set_property("video-rotate", &degrees.rem_euclid(360).to_string());
    }

    /// Only `part` of the picture shown (fractions of the picture as stored, before any turn), or all of it.
    pub fn set_crop(&self, part: Option<sergi_edit::Rect01>) {
        let (w, h) = self.state.get().video_size;
        let crop = match part {
            Some(r) if w > 0 && h > 0 => {
                let (w, h) = (w as f32, h as f32);
                format!("{}x{}+{}+{}", (r.w * w).round(), (r.h * h).round(), (r.x * w).round(), (r.y * h).round())
            }
            _ => String::new(),
        };
        self.mpv.set_property("video-crop", &crop);
    }

    /// A colour table (`.cube` file) over the picture, or none.
    /// A look (an mpv user shader: the colour table on the GPU) over the picture, or none. (Shaders don't reach
    /// frames decoded straight to the screen: with one the decoder hands its frames to mpv's renderer.)
    pub fn set_look(&self, shader: Option<&str>) {
        if cfg!(target_os = "android") {
            self.mpv.set_property("hwdec", if shader.is_some() { "mediacodec-copy" } else { "mediacodec,mediacodec-copy" });
        }
        self.mpv.set_property("glsl-shaders", shader.unwrap_or(""));
    }

    pub fn set_mute(&self, mute: bool) {
        self.mpv.set_property("mute", if mute { "yes" } else { "no" });
    }

    pub fn play(&self) {
        self.mpv.set_property("pause", "no");
    }

    pub fn set_speed(&self, speed: f32) {
        self.mpv.set_property("speed", &speed.to_string());
    }

    pub fn set_looping(&self, looping: bool) {
        self.mpv.set_property("loop-file", if looping { "inf" } else { "no" });
    }

    pub fn set_audio(&self, id: i64) {
        self.mpv.set_property("aid", &id.to_string());
    }

    /// A subtitle track, or none.
    pub fn set_subtitle(&self, id: Option<i64>) {
        self.mpv.set_property("sid", &id.map_or("no".to_string(), |i| i.to_string()));
    }

    /// The subtitles' size (1: mpv's own).
    pub fn set_subtitle_scale(&self, scale: f32) {
        self.mpv.set_property("sub-scale", &format!("{scale:.2}"));
    }

    pub fn add_subtitle(&self, path: &str) {
        self.mpv.command(&["sub-add", path, "select"]);
    }

    /// 0..=1 of mpv's volume (100 is the source's level).
    pub fn set_volume(&self, level: f32) {
        self.mpv.set_property("volume", &format!("{:.0}", level.clamp(0.0, 1.0) * 100.0));
    }

    /// Android: the surface to draw on (an `android.view.Surface` global reference, as an integer), or none.
    pub fn attach_surface(&self, surface: Option<i64>, size: (i32, i32)) {
        match surface {
            Some(wid) => {
                self.mpv.set_property("wid", &wid.to_string());
                self.mpv.set_property("android-surface-size", &format!("{}x{}", size.0, size.1));
                self.mpv.set_property("force-window", "yes");
                self.mpv.set_property("vo", "gpu");
            }
            None => {
                self.mpv.set_property("vo", "null");
                self.mpv.set_property("force-window", "no");
                self.mpv.set_property("wid", "0");
            }
        }
    }

    pub fn surface_resized(&self, size: (i32, i32)) {
        self.mpv.set_property("android-surface-size", &format!("{}x{}", size.0, size.1));
    }
}

/// The phone's mpv, its state set into `out` from its event thread.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn own_mpv(out: MutableState<PlayerState>) -> Result<Mpv, MpvError> {
    let shared = Arc::new(Mutex::new(PlayerState::default()));
    let options = options();
    let options: Vec<(&str, &str)> = options.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mpv = Mpv::new(&options, move |event| {
        if let plyg_mpv::Event::Log { prefix, level, text } = &event {
            crate::platform::log(&format!("mpv [{prefix}] {level}: {text}"));
            return;
        }
        let mut s = shared.lock().unwrap();
        s.apply(&event);
        out.set(s.clone());
    })?;
    mpv.request_log_messages("warn");
    for name in OBSERVED {
        mpv.observe(name);
    }
    Ok(mpv)
}

/// A video's frame as a JPEG thumbnail (its longer side `size` px) at `out`, by an mpv of its own (`vo=image`): for
/// the videos the system's thumbnailer can't read (AVI, WMV…). A frame a tenth in (a title's black first frame
/// skipped); false if it couldn't (no video track, not readable, 15 s gone).
pub fn video_thumbnail(path: &str, size: u32, out: &std::path::Path) -> bool {
    video_frame(path, "10%", size, out)
}

/// A video's frame at `at` (mpv's `start`: seconds, or a share like "10%") as a JPEG, its longer side `size` px.
pub fn video_frame(path: &str, at: &str, size: u32, out: &std::path::Path) -> bool {
    let Some(parent) = out.parent() else { return false };
    let dir = parent.join(format!(".frame-{}-{}", std::process::id(), next_number()));
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let dir_text = dir.to_string_lossy().to_string();
    let scale = format!("scale=w={size}:h={size}:force_original_aspect_ratio=decrease");
    let options = [
        ("vo", "image"),
        ("vo-image-format", "jpg"),
        ("vo-image-jpeg-quality", "85"),
        ("vo-image-outdir", dir_text.as_str()),
        ("frames", "1"),
        ("start", at),
        ("hr-seek", "no"),
        ("audio", "no"),
        ("sub", "no"),
        ("vf", scale.as_str()),
        ("idle", "no"),
        ("input-default-bindings", "no"),
        ("osc", "no"),
        ("ytdl", "no"),
    ];
    let options: Vec<(&str, &str)> = options.into_iter().chain(frame_decoding(cfg!(target_os = "android"))).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    let Ok(mpv) = Mpv::new(&options, move |event| {
        if matches!(event, plyg_mpv::Event::EndFile { .. } | plyg_mpv::Event::Shutdown) {
            let _ = tx.send(());
        }
    }) else {
        let _ = std::fs::remove_dir_all(&dir);
        return false;
    };
    let _ = mpv.command(&["loadfile", path]);
    let _ = rx.recv_timeout(std::time::Duration::from_secs(15));
    drop(mpv);
    let frame = std::fs::read_dir(&dir)
        .ok()
        .and_then(|mut d| d.find_map(|e| e.ok().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jpg"))));
    let ok = frame.is_some_and(|f| std::fs::rename(&f, out).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

/// How [`video_frame`]'s mpv decodes: in software, but HEVC on Android by the phone's decoder (MediaCodec, copied
/// back for `vo=image`), as Sergi's FFmpeg has no HEVC decoder of its own.
fn frame_decoding(android: bool) -> [(&'static str, &'static str); 2] {
    if android { [("hwdec", "mediacodec-copy"), ("hwdec-codecs", "hevc")] } else { [("hwdec", "no"), ("hwdec-codecs", "all")] }
}

/// Linux: which libmpv the players load, the system's first if `system_first` (the setting), else Sergi's own copy
/// (beside the program, `../lib/sergi/libmpv.so.2`, when it has one). Before the first player; a later change takes
/// effect at the next start.
pub fn choose_libmpv(system_first: bool) {
    if cfg!(target_os = "android") {
        return;
    }
    let own = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("../lib/sergi/libmpv.so.2")))
        .filter(|p| p.exists());
    plyg_mpv::set_library_order(plyg_mpv::library_order(system_first, own.as_deref()));
}

/// KompozR's frame decoder, taken on the UI thread (its engine is the UI thread's) for the workers.
static FRAME_DECODER: std::sync::OnceLock<Option<kompoz::media_engine::FrameDecoder>> = std::sync::OnceLock::new();

/// On the UI thread, once the platform has started: keeps KompozR's frame decoder for [`kompoz_frame`].
pub fn keep_frame_decoder() {
    FRAME_DECODER.get_or_init(|| {
        own::use_own_engine();
        kompoz::media_engine::make_playback_engine(&Default::default()).frame_decoder()
    });
}

/// A video's frame at `at_ms` as a JPEG, fitted within `size` × `size` px (never enlarged, as it is shown: wide pixels
/// drawn wide), decoded by KompozR's engine (GStreamer on Linux, MediaCodec on Android) on the caller's thread.
/// Written whole or not at all.
pub fn kompoz_frame(path: &str, at_ms: i64, size: u32, out: &std::path::Path) -> bool {
    let Some(Some(decode)) = FRAME_DECODER.get() else { return false };
    let Some(frame) = decode(&own::uri_of(path), at_ms.max(0), kompoz::media_engine::SeekMode::EXACT, &Default::default()) else { return false };
    let (w, h) = (frame.width.max(0) as u32, frame.height.max(0) as u32);
    let shown_w = frame.display_width().max(1) as f64;
    let Some(img) = ::image::RgbaImage::from_raw(w, h, frame.rgba) else { return false };
    let scale = (size as f64 / shown_w.max(h as f64)).min(1.0);
    let (tw, th) = (((shown_w * scale).round() as u32).max(1), ((h as f64 * scale).round() as u32).max(1));
    let small = ::image::imageops::resize(&img, tw, th, ::image::imageops::FilterType::Triangle);
    let rgb = ::image::DynamicImage::ImageRgba8(small).to_rgb8();
    let part = out.with_extension(format!("part-{}", next_number()));
    let write = || -> Option<()> {
        let file = std::fs::File::create(&part).ok()?;
        ::image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 85).encode_image(&rgb).ok()?;
        std::fs::rename(&part, out).ok()
    };
    let ok = write().is_some();
    if !ok {
        let _ = std::fs::remove_file(&part);
    }
    ok
}

/// A number different on each call (a folder's name per thumbnail).
fn next_number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}


#[cfg(test)]
mod frame_tests {
    use super::frame_decoding;

    #[test]
    fn hevc_frames_come_from_the_phones_decoder_on_android() {
        assert_eq!(frame_decoding(true), [("hwdec", "mediacodec-copy"), ("hwdec-codecs", "hevc")]);
        assert_eq!(frame_decoding(false)[0], ("hwdec", "no"));
    }
}
