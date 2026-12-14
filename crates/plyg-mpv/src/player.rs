//! A player's state as a UI shows it, made from mpv's events; and the arithmetic of a player's gestures.

use crate::{Event, Node, PropValue};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    pub selected: bool,
    /// Added from a file (`sub-add`), not in the media.
    pub external: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracks {
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub position_ms: i64,
    pub duration_ms: i64,
    pub paused: bool,
    /// Waiting for data (a slow file, a network share).
    pub buffering: bool,
    pub speed: f64,
    /// The picture as shown (its display size), before rotation.
    pub video_size: (u32, u32),
    /// Degrees clockwise the picture is turned to be shown upright (a phone's portrait video: 90).
    pub rotation: u32,
    pub tracks: Tracks,
    pub error: Option<String>,
    pub ended: bool,
    pub loaded: bool,
    /// The file being played (mpv's `path`), if any.
    pub path: Option<String>,
}

impl Default for PlayerState {
    fn default() -> PlayerState {
        PlayerState {
            position_ms: 0,
            duration_ms: 0,
            paused: false,
            buffering: false,
            speed: 1.0,
            video_size: (0, 0),
            rotation: 0,
            tracks: Tracks::default(),
            error: None,
            ended: false,
            loaded: false,
            path: None,
        }
    }
}

/// The names [`PlayerState::apply`] reads: observe these.
pub const OBSERVED: &[&str] =
    &["time-pos", "duration", "pause", "paused-for-cache", "speed", "eof-reached", "track-list", "video-params", "path"];

fn ms(v: &PropValue) -> Option<i64> {
    if let PropValue::Double(s) = v { Some((s * 1000.0).round() as i64) } else { None }
}

fn track_of(n: &Node) -> Track {
    let text = |k: &str| n.get(k).and_then(Node::as_str).map(String::from);
    let flag = |k: &str| n.get(k).and_then(Node::as_bool).unwrap_or(false);
    Track {
        id: n.get("id").and_then(Node::as_int).unwrap_or(0),
        title: text("title"),
        lang: text("lang"),
        codec: text("codec"),
        selected: flag("selected"),
        external: flag("external"),
    }
}

impl PlayerState {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::FileLoaded => {
                self.loaded = true;
                self.error = None;
            }
            Event::EndFile { error: Some(e) } => self.error = Some(e.clone()),
            Event::PropertyChanged { name, value } => match name.as_str() {
                "time-pos" => self.position_ms = ms(value).unwrap_or(self.position_ms),
                "path" => {
                    let path = if let PropValue::Str(p) = value { Some(p.clone()) } else { None };
                    // (another file: where it is, not known until it says)
                    if path.is_some() && path != self.path {
                        self.position_ms = -1;
                    }
                    self.path = path;
                }
                "duration" => self.duration_ms = ms(value).unwrap_or(0),
                "pause" => self.paused = matches!(value, PropValue::Flag(true)),
                "paused-for-cache" => self.buffering = matches!(value, PropValue::Flag(true)),
                "eof-reached" => self.ended = matches!(value, PropValue::Flag(true)),
                "speed" => {
                    if let PropValue::Double(s) = value {
                        self.speed = *s
                    }
                }
                "track-list" => {
                    let mut t = Tracks::default();
                    if let PropValue::Node(Node::Array(list)) = value {
                        for n in list {
                            match n.get("type").and_then(Node::as_str) {
                                Some("audio") => t.audio.push(track_of(n)),
                                Some("sub") => t.subtitles.push(track_of(n)),
                                _ => {}
                            }
                        }
                    }
                    self.tracks = t;
                }
                "video-params" => {
                    if let PropValue::Node(n) = value {
                        let int = |k: &str| n.get(k).and_then(Node::as_int).unwrap_or(0).max(0) as u32;
                        self.video_size = (int("dw"), int("dh"));
                        self.rotation = int("rotate") % 360;
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Shown taller than wide (after its rotation).
    pub fn is_portrait(&self) -> bool {
        let (w, h) = self.video_size;
        let (w, h) = if self.rotation % 180 == 90 { (h, w) } else { (w, h) };
        h > w
    }
}

/// How far a horizontal drag of `dx_px` over a view `width_px` wide seeks: the whole width is 90 s, or the whole
/// video if it is shorter.
pub fn seek_from_drag(dx_px: f32, width_px: f32, duration_ms: i64) -> i64 {
    let span = duration_ms.clamp(0, 90_000) as f32;
    (dx_px / width_px.max(1.0) * span).round() as i64
}

/// A level (brightness, volume; 0..=1) after a vertical drag of `dy_px` (down positive) over a view `height_px`
/// tall: the whole height is the whole range, up raises it.
pub fn level_from_drag(current: f32, dy_px: f32, height_px: f32) -> f32 {
    (current - dy_px / height_px.max(1.0)).clamp(0.0, 1.0)
}

pub const SPEEDS: [f32; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0];

/// The speed after `current` (round from the fastest to the slowest).
pub fn next_speed(current: f32) -> f32 {
    SPEEDS.iter().copied().find(|&s| s > current + 1e-3).unwrap_or(SPEEDS[0])
}
