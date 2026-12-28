//! KompozR's own player as the player screen's engine (on Android its MediaCodec engine: the phone's decoders into
//! KompozR's renderer, AAudio for the sound; no ExoPlayer). What it can't play goes to mpv (`ui/player.rs` decides).

use super::engine::{Engine, Zoom};
use sergi_index::video_format::{Hdr, VideoFormat};
use kompoz::media_engine::{AndroidEngine, DynamicRange, MediaProbe, MediaTrack, TrackType, probe_media, set_default_android_engine};
use kompoz::media_player::{SubtitleTrack, VideoPlayerState};
use kompoz::prelude::*;
use plyg_mpv::player::{PlayerState, Track, Tracks};
use std::cell::RefCell;
use std::rc::Rc;

/// External subtitles' ids start here (the media's own are their places in its track list).
const EXTERNAL: i64 = 100_000;

/// Every player of the app on KompozR's own engine (once).
pub fn use_own_engine() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| set_default_android_engine(AndroidEngine::MediaCodec));
}

/// A descriptor another app gave, in mpv's spellings (`fd://N`, `fdclose://N`).
pub fn descriptor(source: &str) -> Option<i32> {
    source.strip_prefix("fdclose://").or_else(|| source.strip_prefix("fd://"))?.parse().ok()
}

/// A source as KompozR's engine takes it: a path, or `fd:N` for a descriptor.
pub fn uri_of(source: &str) -> String {
    match descriptor(source) {
        Some(n) => format!("fd:{n}"),
        None => source.to_string(),
    }
}

/// A video's dynamic range, size and frame rate, for the viewer's labels (nothing is played).
pub async fn format_of(path: String) -> Option<VideoFormat> {
    let v = probe_media(path).await?.video?;
    let hdr = match v.dynamic_range {
        DynamicRange::Sdr => Hdr::Sdr,
        DynamicRange::Hlg => Hdr::Hlg,
        DynamicRange::Hdr10 => Hdr::Hdr10,
        DynamicRange::Hdr10Plus => Hdr::Hdr10Plus,
        DynamicRange::DolbyVision { .. } => Hdr::DolbyVision,
    };
    Some(VideoFormat { hdr, width: v.width.max(0) as u32, height: v.height.max(0) as u32, fps: v.frame_rate.unwrap_or(0.0) })
}

/// Whether the media has sound KompozR's engine is known not to play yet (its stage 18): told before it opens, so mpv
/// plays it from the start.
pub async fn sound_for_mpv(source: &str) -> bool {
    probe_media(uri_of(source)).await.is_some_and(|m| needs_mpv(&m))
}

/// DTS anywhere (in MP4 Android takes it for AAC and plays silence); AC3 and E-AC3 in Matroska (Android doesn't list
/// them there). One such track is enough: mpv's menu has them all.
fn needs_mpv(media: &MediaProbe) -> bool {
    let matroska = media.mime_type.as_deref().is_some_and(|m| m.contains("matroska"));
    media.audio_tracks.iter().filter_map(|t| t.mime_type.as_deref()).any(|m| {
        m.starts_with("audio/vnd.dts") || (matroska && matches!(m, "audio/ac3" | "audio/eac3"))
    })
}

/// Whether the media is in a container of which Android lists only some sound: Matroska (AC3, E-AC3 and DTS are left
/// out even where the phone decodes them) and MPEG-TS (DTS). On a worker.
pub fn hides_sound(source: &str) -> bool {
    use std::os::unix::fs::FileExt;
    let file = if descriptor(source).is_some() { copy(source) } else { std::fs::File::open(source).ok() };
    let mut head = [0u8; 200];
    // (read at its place: a copy shares the original's position)
    file.and_then(|f| f.read_at(&mut head, 0).ok()).is_some_and(|n| head_hides_sound(&head[..n]))
}

/// A copy of the source's descriptor, none if it isn't one.
pub fn copy(source: &str) -> Option<std::fs::File> {
    let fd = descriptor(source).filter(|fd| *fd >= 0)?;
    // SAFETY: the descriptor stays open while its video plays; it is only borrowed to be copied.
    let borrowed = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
    borrowed.try_clone_to_owned().ok().map(std::fs::File::from)
}

/// Puts a descriptor's reading position back at the start.
pub fn rewind(source: &str) {
    use std::io::Seek;
    if let Some(mut f) = copy(source) {
        let _ = f.rewind();
    }
}

fn head_hides_sound(head: &[u8]) -> bool {
    // (WebM is Matroska too, with sound Android always lists)
    let matroska = head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) && head.windows(8).any(|w| w == b"matroska");
    // packets of 188 bytes, or of 192 (a Blu-ray's, a camera's)
    let ts = |first: usize, size: usize| head.get(first) == Some(&0x47) && head.get(first + size) == Some(&0x47);
    matroska || ts(0, 188) || ts(4, 192)
}

pub struct Kompoz {
    pub player: Rc<dyn VideoPlayerState>,
    pub zoom: MutableState<Zoom>,
    ended: MutableState<bool>,
    external: RefCell<Vec<SubtitleTrack>>,
}

impl Kompoz {
    pub fn new(player: Rc<dyn VideoPlayerState>) -> Kompoz {
        let ended = mutable_state_of(false);
        let e = ended.clone();
        player.set_on_playback_ended(Some(Rc::new(move || e.set(true))));
        Kompoz { player, zoom: mutable_state_of(Zoom::FITTED), ended, external: RefCell::new(Vec::new()) }
    }

    fn duration_ms(&self) -> i64 {
        (self.player.duration() * 1000.0) as i64
    }

    fn track(&self, id: i64) -> Option<MediaTrack> {
        self.player.tracks().into_iter().nth(usize::try_from(id).ok()?)
    }

    /// Whether its sound failed: the media has audio tracks but none plays (a codec the phone doesn't decode: DTS,
    /// AC3 on most phones), or it has none in a container whose tracks Android leaves out (`hides_sound`).
    pub fn sound_missing(&self, hides: bool) -> bool {
        let tracks = self.player.tracks();
        let audio: Vec<&MediaTrack> = tracks.iter().filter(|t| t.r#type == TrackType::AUDIO).collect();
        self.player.has_media() && (hides || !audio.is_empty()) && !audio.iter().any(|t| t.selected)
    }
}

impl Engine for Kompoz {
    fn state(&self) -> PlayerState {
        let p = &self.player;
        let (mut audio, mut subtitles, mut size) = (Vec::new(), Vec::new(), (0u32, 0u32));
        let shows = p.subtitles_enabled();
        for (i, t) in p.tracks().into_iter().enumerate() {
            let track = Track {
                id: i as i64,
                title: t.label.clone(),
                lang: t.language.clone(),
                codec: None,
                selected: t.selected,
                external: false,
            };
            match t.r#type {
                TrackType::AUDIO => audio.push(track),
                TrackType::TEXT => subtitles.push(Track { selected: t.selected && shows, ..track }),
                TrackType::VIDEO => {
                    if t.selected || size == (0, 0) {
                        size = (t.width.max(0) as u32, t.height.max(0) as u32);
                    }
                }
            }
        }
        let current = p.current_subtitle_track();
        for (j, s) in self.external.borrow().iter().enumerate() {
            subtitles.push(Track {
                id: EXTERNAL + j as i64,
                title: Some(s.label.clone()),
                lang: None,
                codec: None,
                selected: shows && current.as_ref() == Some(s),
                external: true,
            });
        }
        if size == (0, 0) {
            // (the shape alone, until the track says its size)
            let r = p.aspect_ratio();
            size = ((r * 1000.0) as u32, 1000);
        } else if (size.0 > size.1) != (p.aspect_ratio() > 1.0) {
            // (a track's size may be the file's, before turning; the player's shape is as shown)
            size = (size.1, size.0);
        }
        PlayerState {
            position_ms: (p.current_time() * 1000.0) as i64,
            duration_ms: self.duration_ms(),
            paused: !p.is_playing(),
            buffering: p.is_loading(),
            speed: p.playback_speed() as f64,
            video_size: size,
            rotation: 0,
            tracks: Tracks { audio, subtitles },
            error: p.error().map(|e| e.message()),
            ended: self.ended.get(),
            loaded: p.has_media(),
            path: None,
        }
    }

    fn stop(&self) {
        self.player.pause();
        self.player.stop();
        // (let go at once: a stream read as it arrives, another device's lighter copy, keeps its connection through
        // stop(), and Konrul goes on making it; the state isn't used after this, and disposing again is nothing)
        self.player.dispose();
    }

    fn pause(&self) {
        self.player.pause();
    }

    fn toggle_pause(&self) {
        if self.ended.get() {
            self.ended.set(false);
            self.player.restart();
        } else if self.player.is_playing() {
            self.player.pause();
        } else {
            self.player.play();
        }
    }

    fn seek_to(&self, ms: i64) {
        let d = self.duration_ms();
        if d > 0 {
            self.ended.set(false);
            self.player.seek_to((ms.clamp(0, d) as f64 / d as f64 * 1000.0) as f32);
        }
    }

    fn seek_by(&self, ms: i64) {
        self.seek_to((self.player.current_time() * 1000.0) as i64 + ms);
    }

    fn set_zoom(&self, zoom: Zoom, _picture: (f32, f32)) {
        self.zoom.set(zoom);
    }

    fn set_speed(&self, speed: f32) {
        self.player.set_playback_speed(speed);
    }

    fn set_looping(&self, looping: bool) {
        self.player.set_loop(looping);
    }

    fn set_audio(&self, id: i64) {
        if let Some(t) = self.track(id) {
            self.player.select_track(&t);
        }
    }

    fn set_subtitle(&self, id: Option<i64>) {
        match id {
            None => {
                self.player.clear_track_selection(TrackType::TEXT);
                self.player.disable_subtitles();
            }
            Some(i) if i >= EXTERNAL => {
                let track = self.external.borrow().get((i - EXTERNAL) as usize).cloned();
                if let Some(t) = track {
                    self.player.clear_track_selection(TrackType::TEXT);
                    self.player.select_subtitle_track(Some(t));
                }
            }
            Some(i) => {
                if let Some(t) = self.track(i) {
                    self.player.disable_subtitles();
                    self.player.select_track(&t);
                    self.player.set_subtitles_enabled(true);
                }
            }
        }
    }

    fn add_subtitle(&self, path: &str) {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let track = SubtitleTrack { label: name, language: String::new(), src: path.to_string() };
        self.player.available_subtitle_tracks().add(track.clone());
        self.external.borrow_mut().push(track.clone());
        self.player.clear_track_selection(TrackType::TEXT);
        self.player.select_subtitle_track(Some(track));
    }

    fn set_volume(&self, level: f32) {
        self.player.set_volume(level.clamp(0.0, 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_android_misses_goes_to_mpv() {
        let media = |container: &str, sounds: &[&str]| MediaProbe {
            mime_type: Some(container.into()),
            audio_tracks: sounds
                .iter()
                .map(|s| kompoz::media_engine::ProbedAudioTrack { mime_type: Some(s.to_string()), ..Default::default() })
                .collect(),
            ..Default::default()
        };
        assert!(needs_mpv(&media("video/x-matroska", &["audio/mp4a-latm", "audio/ac3"])));
        assert!(needs_mpv(&media("video/mp4", &["audio/vnd.dts"])));
        assert!(!needs_mpv(&media("video/mp4", &["audio/ac3"])));
        assert!(!needs_mpv(&media("video/x-matroska", &["audio/opus"])));
        assert!(!needs_mpv(&media("video/mp4", &[])));
    }

    #[test]
    fn matroska_and_ts_may_hide_their_sound() {
        let ebml = |kind: &[u8]| [&[0x1a, 0x45, 0xdf, 0xa3, 0x9f, 0x42, 0x82, 0x88][..], kind, &[0; 100]].concat();
        assert!(head_hides_sound(&ebml(b"matroska")));
        assert!(!head_hides_sound(&ebml(b"webm")));
        let mut ts = [0u8; 200];
        (ts[0], ts[188]) = (0x47, 0x47);
        assert!(head_hides_sound(&ts));
        let mut m2ts = [0u8; 200];
        (m2ts[4], m2ts[196]) = (0x47, 0x47);
        assert!(head_hides_sound(&m2ts));
        assert!(!head_hides_sound(b"\0\0\0\x20ftypisom"));
        assert!(!head_hides_sound(b""));
    }
}
