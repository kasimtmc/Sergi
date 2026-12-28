//! What the player's screen asks of an engine: KompozR's own (MediaCodec on Android: `kompoz.rs`) first, mpv for
//! what that can't play (`mod.rs`). Both give the screen the same state (plyg-mpv's `PlayerState`) and take the same
//! commands.

use plyg_mpv::player::PlayerState;

pub trait Engine {
    /// The state now (a KompozR state read: the screen recomposes as it changes).
    fn state(&self) -> PlayerState;
    /// Stops playing and lets the media go (the screen closing).
    fn stop(&self);
    fn pause(&self);
    fn toggle_pause(&self);
    fn seek_to(&self, ms: i64);
    fn seek_by(&self, ms: i64);
    /// The picture zoomed and moved, `picture` its fitted size in px.
    fn set_zoom(&self, zoom: Zoom, picture: (f32, f32));
    fn set_speed(&self, speed: f32);
    fn set_looping(&self, looping: bool);
    /// An audio track, by its id in the state's tracks.
    fn set_audio(&self, id: i64);
    /// A subtitle track by its id in the state's tracks, or none.
    fn set_subtitle(&self, id: Option<i64>);
    /// A subtitle file added and shown.
    fn add_subtitle(&self, path: &str);
    /// 0..=1 of the media's own level.
    fn set_volume(&self, level: f32);
}

impl Engine for super::Player {
    fn state(&self) -> PlayerState {
        self.state.get()
    }
    fn stop(&self) {
        super::Player::stop(self)
    }
    fn pause(&self) {
        super::Player::pause(self)
    }
    fn toggle_pause(&self) {
        super::Player::toggle_pause(self)
    }
    fn seek_to(&self, ms: i64) {
        super::Player::seek_to(self, ms)
    }
    fn seek_by(&self, ms: i64) {
        super::Player::seek_by(self, ms)
    }
    fn set_zoom(&self, zoom: Zoom, picture: (f32, f32)) {
        // (mpv moves by parts of the zoomed picture)
        let part = |by: f32, side: f32| by / (side * zoom.factor).max(1.0);
        super::Player::set_zoom(self, zoom.factor, (part(zoom.x, picture.0), part(zoom.y, picture.1)))
    }
    fn set_speed(&self, speed: f32) {
        super::Player::set_speed(self, speed)
    }
    fn set_looping(&self, looping: bool) {
        super::Player::set_looping(self, looping)
    }
    fn set_audio(&self, id: i64) {
        super::Player::set_audio(self, id)
    }
    fn set_subtitle(&self, id: Option<i64>) {
        super::Player::set_subtitle(self, id)
    }
    fn add_subtitle(&self, path: &str) {
        super::Player::add_subtitle(self, path)
    }
    fn set_volume(&self, level: f32) {
        super::Player::set_volume(self, level)
    }
}

/// How long a lighter copy may stay paused and go on: Konrul stops making one unread for 2 minutes.
const LIVE_PAUSE_LIMIT: std::time::Duration = std::time::Duration::from_secs(90);

/// Another device's video as its lighter copy plays (`remote::Live`): shown as the whole video (its position from
/// where the copy starts, the list's length), and seeking in it opens the copy again from there (`reopen`), as the
/// copy itself can't seek.
pub struct LiveEngine {
    pub inner: std::rc::Rc<dyn Engine>,
    pub live: crate::remote::Live,
    pub reopen: std::rc::Rc<dyn Fn(i64)>,
    /// Since when it is paused (kept by the screen across its recompositions).
    pub paused_at: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
}

impl Engine for LiveEngine {
    fn state(&self) -> PlayerState {
        let s = self.inner.state();
        // (a length the list doesn't know, 0: shown as unknown, the position as it goes)
        let length = self.live.length_ms.max(0);
        let at = self.live.offset_ms + s.position_ms.max(0);
        PlayerState { position_ms: if length > 0 { at.min(length) } else { at }, duration_ms: length, ..s }
    }
    fn stop(&self) {
        self.inner.stop()
    }
    fn pause(&self) {
        if self.paused_at.get().is_none() {
            self.paused_at.set(Some(std::time::Instant::now()));
        }
        self.inner.pause()
    }
    fn toggle_pause(&self) {
        if !self.inner.state().paused {
            return self.pause();
        }
        // (paused long, Konrul has stopped making the copy (after 2 minutes unread): opened again from here)
        let long = self.paused_at.take().is_some_and(|at| at.elapsed() >= LIVE_PAUSE_LIMIT);
        if long {
            self.seek_to(self.state().position_ms);
        } else {
            self.inner.toggle_pause()
        }
    }
    fn seek_to(&self, ms: i64) {
        let end = if self.live.length_ms > 0 { self.live.length_ms } else { i64::MAX };
        (self.reopen)(ms.clamp(0, end))
    }
    fn seek_by(&self, ms: i64) {
        self.seek_to(self.state().position_ms + ms)
    }
    fn set_zoom(&self, zoom: Zoom, picture: (f32, f32)) {
        self.inner.set_zoom(zoom, picture)
    }
    fn set_speed(&self, speed: f32) {
        self.inner.set_speed(speed)
    }
    fn set_looping(&self, looping: bool) {
        self.inner.set_looping(looping)
    }
    fn set_audio(&self, id: i64) {
        self.inner.set_audio(id)
    }
    fn set_subtitle(&self, id: Option<i64>) {
        self.inner.set_subtitle(id)
    }
    fn add_subtitle(&self, path: &str) {
        self.inner.add_subtitle(path)
    }
    fn set_volume(&self, level: f32) {
        self.inner.set_volume(level)
    }
}

/// A video's picture zoomed (1: fitted, to 4) and moved from the middle of the window (px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub factor: f32,
    pub x: f32,
    pub y: f32,
}

impl Zoom {
    pub const FITTED: Zoom = Zoom { factor: 1.0, x: 0.0, y: 0.0 };

    /// Two fingers on it: their middle was at `from` (from the window's middle) and moved by `pan`, they spread by
    /// `spread`. What was between them stays between them, as far as the picture's edges allow.
    pub fn pinched(self, from: (f32, f32), pan: (f32, f32), spread: f32, picture: (f32, f32), window: (f32, f32)) -> Zoom {
        let factor = (self.factor * spread).clamp(1.0, 4.0);
        let k = factor / self.factor;
        Zoom { factor, x: from.0 + pan.0 - (from.0 - self.x) * k, y: from.1 + pan.1 - (from.1 - self.y) * k }.kept(picture, window)
    }

    /// Moved back so that no edge of the picture comes inside the window (in the middle where it is smaller).
    pub fn kept(self, picture: (f32, f32), window: (f32, f32)) -> Zoom {
        let keep = |by: f32, side: f32, room: f32| {
            let most = ((side * self.factor - room) / 2.0).max(0.0);
            by.clamp(-most, most)
        };
        Zoom { x: keep(self.x, picture.0, window.0), y: keep(self.y, picture.1, window.1), ..self }
    }
}

/// Which engine plays a video: KompozR's, mpv, or none here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    Own,
    Mpv,
    /// Only mpv could, and its picture can't be shown in this window (Linux, until KompozR gives it a surface).
    NotHere,
}

/// Whether a container's missing sound counts as sound Android left out of its list (`own::hides_sound`): only on
/// Android, where mpv can take over; GStreamer lists every track (mpv's picture in the window there too).
pub fn counts_hidden_sound(hides: bool, android: bool) -> bool {
    hides && android
}

/// The engine for `source`: mpv for what KompozR's doesn't read (its containers, a failure to open, a sound it can't
/// decode) or when the settings say so — where mpv's picture can be shown (`mpv_picture`). Else what only mpv could
/// play isn't played here, and a sound KompozR's can't decode is left out (the picture plays, a note says so).
pub fn choose(source: &str, always_mpv: bool, own_failed: bool, sound_for_mpv: bool, mpv_picture: bool) -> Play {
    let needs_mpv = mpv_only(source) || own_failed;
    match (mpv_picture, needs_mpv) {
        (true, true) => Play::Mpv,
        (true, false) if always_mpv || sound_for_mpv => Play::Mpv,
        (false, true) => Play::NotHere,
        _ => Play::Own,
    }
}

/// Whether a source goes straight to mpv: containers Android's MediaExtractor doesn't read (by the file's name; a
/// descriptor another app gave is tried with KompozR first).
pub fn mpv_only(source: &str) -> bool {
    const MPV: [&str; 14] = ["avi", "wmv", "asf", "flv", "f4v", "rm", "rmvb", "vob", "mpg", "mpeg", "divx", "ogm", "dv", "m2v"];
    let name = source.rsplit('/').next().unwrap_or(source);
    name.rsplit_once('.').is_some_and(|(_, ext)| MPV.contains(&ext.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An engine that only tells where it is and writes down the seeks asked of it.
    #[derive(Default)]
    struct Still {
        at_ms: i64,
        seeks: std::cell::RefCell<Vec<i64>>,
        paused: std::cell::Cell<bool>,
    }

    impl Engine for Still {
        fn state(&self) -> PlayerState {
            PlayerState { position_ms: self.at_ms, duration_ms: 0, paused: self.paused.get(), ..Default::default() }
        }
        fn stop(&self) {}
        fn pause(&self) {
            self.paused.set(true);
        }
        fn toggle_pause(&self) {
            self.paused.set(!self.paused.get());
        }
        fn seek_to(&self, ms: i64) {
            self.seeks.borrow_mut().push(ms);
        }
        fn seek_by(&self, ms: i64) {
            self.seeks.borrow_mut().push(ms);
        }
        fn set_zoom(&self, _: Zoom, _: (f32, f32)) {}
        fn set_speed(&self, _: f32) {}
        fn set_looping(&self, _: bool) {}
        fn set_audio(&self, _: i64) {}
        fn set_subtitle(&self, _: Option<i64>) {}
        fn add_subtitle(&self, _: &str) {}
        fn set_volume(&self, _: f32) {}
    }

    #[test]
    fn a_lighter_copy_shows_the_whole_video_and_seeks_by_opening_again() {
        let inner = std::rc::Rc::new(Still { at_ms: 2_000, ..Default::default() });
        let reopened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let r = reopened.clone();
        let live = LiveEngine {
            inner: inner.clone(),
            live: crate::remote::Live { offset_ms: 30_000, length_ms: 90_000 },
            reopen: std::rc::Rc::new(move |at| r.borrow_mut().push(at)),
            paused_at: Default::default(),
        };
        // (2 s into a copy that starts at 30 s: 32 s of a 90 s video)
        assert_eq!(live.state().position_ms, 32_000);
        assert_eq!(live.state().duration_ms, 90_000);
        live.seek_to(60_000);
        live.seek_by(-10_000);
        assert_eq!(*reopened.borrow(), vec![60_000, 22_000]);
        assert!(inner.seeks.borrow().is_empty());
    }

    #[test]
    fn a_lighter_copy_of_unknown_length_still_shows_where_it_is() {
        let reopened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let r = reopened.clone();
        let live = LiveEngine {
            inner: std::rc::Rc::new(Still { at_ms: 2_000, ..Default::default() }),
            live: crate::remote::Live { offset_ms: 30_000, length_ms: 0 },
            reopen: std::rc::Rc::new(move |at| r.borrow_mut().push(at)),
            paused_at: Default::default(),
        };
        assert_eq!(live.state().position_ms, 32_000);
        assert_eq!(live.state().duration_ms, 0);
        live.seek_by(10_000);
        assert_eq!(*reopened.borrow(), vec![42_000]);
    }

    #[test]
    fn a_lighter_copy_paused_long_is_opened_again_as_it_goes_on() {
        let inner = std::rc::Rc::new(Still { at_ms: 2_000, ..Default::default() });
        let reopened = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let r = reopened.clone();
        let live = LiveEngine {
            inner: inner.clone(),
            live: crate::remote::Live { offset_ms: 30_000, length_ms: 90_000 },
            reopen: std::rc::Rc::new(move |at| r.borrow_mut().push(at)),
            paused_at: Default::default(),
        };
        // (paused a moment: it goes on itself)
        live.toggle_pause();
        live.toggle_pause();
        assert!(!inner.paused.get());
        assert!(reopened.borrow().is_empty());
        // (paused past Konrul's 2 minutes, by the app leaving: its copy stopped, opened again from where it was)
        live.pause();
        live.paused_at.set(Some(std::time::Instant::now() - std::time::Duration::from_secs(200)));
        live.toggle_pause();
        assert_eq!(*reopened.borrow(), vec![32_000]);
    }

    #[test]
    fn only_android_guesses_at_hidden_sound() {
        // (Android lists only some of a Matroska's or MPEG-TS's sound; GStreamer lists it all)
        assert!(counts_hidden_sound(true, true));
        assert!(!counts_hidden_sound(true, false));
        assert!(!counts_hidden_sound(false, true));
    }

    #[test]
    fn linux_never_hands_a_picture_to_mpv() {
        let linux = |source, always, failed, sound| choose(source, always, failed, sound, false);
        assert_eq!(linux("/v/a.avi", false, false, false), Play::NotHere);
        assert_eq!(linux("/v/a.mp4", false, true, false), Play::NotHere);
        // (played without its sound, with a note)
        assert_eq!(linux("/v/a.mkv", false, false, true), Play::Own);
        assert_eq!(linux("/v/a.mp4", true, false, false), Play::Own);
        assert_eq!(linux("/v/a.mp4", false, false, false), Play::Own);
    }

    #[test]
    fn android_keeps_its_choice() {
        let android = |source, always, failed, sound| choose(source, always, failed, sound, true);
        assert_eq!(android("/v/a.avi", false, false, false), Play::Mpv);
        assert_eq!(android("/v/a.mp4", false, true, false), Play::Mpv);
        assert_eq!(android("/v/a.mkv", false, false, true), Play::Mpv);
        assert_eq!(android("/v/a.mp4", true, false, false), Play::Mpv);
        assert_eq!(android("/v/a.mp4", false, false, false), Play::Own);
    }

    #[test]
    fn what_is_between_the_fingers_stays_there() {
        let (picture, window) = ((1000.0, 1000.0), (1000.0, 1000.0));
        let z = Zoom::FITTED.pinched((200.0, -100.0), (0.0, 0.0), 2.0, picture, window);
        assert_eq!(z, Zoom { factor: 2.0, x: -200.0, y: 100.0 });
        // two fingers moved together move it, up to its edge
        assert_eq!(z.pinched((0.0, 0.0), (50.0, 0.0), 1.0, picture, window).x, -150.0);
        assert_eq!(z.pinched((0.0, 0.0), (-900.0, 0.0), 1.0, picture, window).x, -500.0);
        // back to fitted: in the middle again
        assert_eq!(z.pinched((300.0, 300.0), (0.0, 0.0), 0.1, picture, window), Zoom::FITTED);
    }

    #[test]
    fn a_wide_picture_stays_in_the_middle_until_it_is_higher_than_the_window() {
        let z = Zoom::FITTED.pinched((100.0, 100.0), (0.0, 80.0), 2.0, (1000.0, 500.0), (1000.0, 2000.0));
        assert_eq!(z, Zoom { factor: 2.0, x: -100.0, y: 0.0 });
    }

    #[test]
    fn old_containers_go_to_mpv() {
        assert!(mpv_only("/sdcard/Movies/a.AVI"));
        assert!(mpv_only("/x/b.wmv"));
        assert!(!mpv_only("/x/c.mp4"));
        assert!(!mpv_only("/x/d.mkv"));
        assert!(!mpv_only("fd://42"));
    }
}
