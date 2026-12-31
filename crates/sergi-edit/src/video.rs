//! A video's edit (Plan 7, then the multi-track one): up to three video channels one over another, each a row of
//! parts placed in time (a part: a piece of a source at its speed, turned, cropped and coloured as a photo is, the
//! per-pixel tools only: as a 3D table, a LUT, the preview's and the export's alike; a transition it comes in and
//! leaves with; its sound's fades), each channel with its place in the picture and its sound's level; up to three
//! sound channels; texts over the whole. Times are the source's (ms) for a part's ends, the edit's (ms, after
//! speeds) for the timeline.
//!
//! The pane still edits the first channel as one row, the whole of it turned and coloured alike (the shorthands at
//! the end): the channels' own controls come with the timeline of channels.

use crate::{Adjust, Filter, Rect01};

/// The most channels of a kind (video, sound).
pub const MAX_CHANNELS: usize = 3;
/// A transition's shortest and longest (ms).
pub const TRANSITION_MS: (f32, f32) = (200.0, 2_000.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionKind {
    Crossfade,
    ToBlack,
    SlideLeft,
    SlideRight,
}

/// How a part comes in or leaves: against its neighbour in the channel where they overlap, else against the channels
/// under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub kind: TransitionKind,
    /// ms, within [`TRANSITION_MS`].
    pub length: f32,
}

/// How a part looks: turned, cropped, its colours adjusted and filtered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Quarter turns clockwise, 0 to 3.
    pub quarter_turns: i32,
    /// The part of the picture kept, as fractions of the picture as shown (turned); none: all of it.
    pub crop: Option<Rect01>,
    /// The light and colour tools (sharpness and vignette not: they aren't per pixel).
    pub adjust: Adjust,
    pub filter: Option<Filter>,
    pub filter_strength: f32,
}

impl Default for Look {
    fn default() -> Look {
        Look { quarter_turns: 0, crop: None, adjust: Adjust::default(), filter: None, filter_strength: 1.0 }
    }
}

/// A part of a source kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// Where it starts and ends in the source (ms).
    pub source_in: f32,
    pub source_out: f32,
    /// 0.25 to 4.
    pub speed: f32,
    /// Which video it is of: 0 the one edited, else [`VideoEdit::clips`]' one before it.
    pub clip: usize,
    /// Where it starts in the edit (ms).
    pub start: f32,
    pub look: Look,
    /// The transition it comes in with (over the end of the part before it, which it overlaps by its length) and
    /// the one it leaves with (against the channels under it; the next part's `enter` where one follows at once).
    pub enter: Option<Transition>,
    pub leave: Option<Transition>,
    /// Its sound's fade in and out (ms; 0: none).
    pub fade_in: f32,
    pub fade_out: f32,
}

impl Segment {
    /// A piece of video `clip`, plain, at the edit's start.
    pub fn of(clip: usize, source_in: f32, source_out: f32) -> Segment {
        Segment { source_in, source_out, speed: 1.0, clip, start: 0.0, look: Look::default(), enter: None, leave: None, fade_in: 0.0, fade_out: 0.0 }
    }

    /// How long it plays (ms).
    pub fn length(&self) -> f32 {
        (self.source_out - self.source_in).max(0.0) / self.speed
    }

    /// Where it ends in the edit (ms).
    pub fn end(&self) -> f32 {
        self.start + self.length()
    }
}

/// The shortest part (ms of the source).
pub const SHORTEST: f32 = 300.0;
pub const SPEEDS: [f32; 7] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0];

/// Where a channel's picture is in the whole (fractions of it) and how much of it shows through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub rect: Rect01,
    /// 0 (unseen) to 1.
    pub alpha: f32,
}

impl Placement {
    /// All of the picture, opaque.
    pub const FULL: Placement = Placement { rect: Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, alpha: 1.0 };
}

/// A row of video parts: [`VideoEdit::channels`]' first is the bottom one, each later one over it.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoChannel {
    pub segments: Vec<Segment>,
    pub placement: Placement,
    /// Its own sound's level, 0 (silent) to 2.
    pub level: f32,
    pub mute: bool,
}

impl VideoChannel {
    pub fn new(segments: Vec<Segment>) -> VideoChannel {
        VideoChannel { segments, placement: Placement::FULL, level: 1.0, mute: false }
    }
}

/// A piece of a sound file in a sound channel.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundPart {
    pub path: String,
    /// Where it starts in the file (ms) and ends (none: at the file's end).
    pub source_in: f32,
    pub source_out: Option<f32>,
    /// Where it starts in the edit (ms).
    pub start: f32,
    /// Its fade in and out (ms; 0: none).
    pub fade_in: f32,
    pub fade_out: f32,
}

/// A row of sounds under the video.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundChannel {
    pub parts: Vec<SoundPart>,
    /// 0 (silent) to 2.
    pub level: f32,
    /// Its sound played again and again while the video is longer, cut at the video's end (music).
    pub looped: bool,
}

/// A text over the video, from one time of the edit to another.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoText {
    pub text: String,
    /// Its centre, fractions of the picture as shown (turned and cropped).
    pub x: f32,
    pub y: f32,
    /// Its letters' size, a fraction of the picture's height.
    pub size: f32,
    /// ARGB.
    pub color: u32,
    /// A plate behind it (ARGB), or none.
    pub plate: Option<u32>,
    pub bold: bool,
    /// When it shows and stops (ms of the edit).
    pub from: f32,
    pub to: f32,
}

/// Another video whose parts are in the edit.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub path: String,
    /// ms
    pub length: f32,
}

/// A sound under the whole video (looped while it is shorter), at a volume (0..1): the looped sound channel, as the
/// pane's music tool sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Music {
    pub path: String,
    pub volume: f32,
}

/// How long a text added shows (ms).
pub const TEXT_LENGTH: f32 = 3_000.0;

/// The colour table's side (33³ entries, as `.cube` files often are).
pub const LUT_SIZE: usize = 33;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoEdit {
    /// The video channels, the bottom one first: one to [`MAX_CHANNELS`].
    pub channels: Vec<VideoChannel>,
    /// The sound channels: none to [`MAX_CHANNELS`].
    pub sounds: Vec<SoundChannel>,
    /// The source's length (ms).
    pub source_length: f32,
    pub texts: Vec<VideoText>,
    /// The other videos parts are of (a part's `clip` 1 is the first).
    pub clips: Vec<Clip>,
}

impl Look {
    /// Its colours are changed (the table is needed).
    pub fn has_color(&self) -> bool {
        let plain = self.adjust.per_pixel();
        !plain.is_identity() || self.filter.is_some()
    }

    /// The colour table: LUT_SIZE³ RGB entries, red changing fastest, then green, then blue (`.cube`'s order).
    pub fn color_lut(&self) -> Vec<[u8; 3]> {
        let n = LUT_SIZE;
        let step = |i: usize| ((i as f32 / (n - 1) as f32) * 255.0).round() as u8;
        let mut img = image::RgbaImage::new((n * n) as u32, n as u32);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    img.put_pixel((g * n + r) as u32, b as u32, image::Rgba([step(r), step(g), step(b), 255]));
                }
            }
        }
        crate::apply_color(&mut img, &self.adjust, self.filter.map(|f| (f, self.filter_strength)));
        let mut out = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let p = img.get_pixel((g * n + r) as u32, b as u32);
                    out.push([p[0], p[1], p[2]]);
                }
            }
        }
        out
    }

    /// The colour table as an mpv user shader (the GPU applies it, on the picture as shown): a 3D texture of the
    /// table, looked up for each pixel at the output.
    pub fn color_shader(&self) -> String {
        let n = LUT_SIZE;
        let mut hex = String::with_capacity(n * n * n * 8);
        for c in self.color_lut() {
            hex.push_str(&format!("{:02x}{:02x}{:02x}ff", c[0], c[1], c[2]));
        }
        format!(
            "//!TEXTURE LOOK\n//!SIZE {n} {n} {n}\n//!FORMAT rgba8\n//!FILTER LINEAR\n{hex}\n\n\
             //!HOOK OUTPUT\n//!BIND HOOKED\n//!BIND LOOK\n//!DESC look\n\
             vec4 hook() {{\n    vec4 c = HOOKED_texOff(0);\n    vec3 at = clamp(c.rgb, 0.0, 1.0) * ({m}.0 / {n}.0) + 0.5 / {n}.0;\n    c.rgb = texture(LOOK, at).rgb;\n    return c;\n}}\n",
            m = n - 1
        )
    }

    /// The colour table as a `.cube` file's text (what mpv's lut3d and the exporter read).
    pub fn color_cube(&self) -> String {
        let mut s = format!("LUT_3D_SIZE {LUT_SIZE}\n");
        for c in self.color_lut() {
            s.push_str(&format!("{:.4} {:.4} {:.4}\n", c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0));
        }
        s
    }

    /// A quarter turn clockwise more, the crop turned with the picture (the same part of it kept).
    pub fn turn(&mut self) {
        self.quarter_turns = (self.quarter_turns + 1).rem_euclid(4);
        self.crop = self.crop.map(|Rect01 { x, y, w, h }| Rect01 { x: 1.0 - (y + h), y: x, w: h, h: w });
    }

    /// The crop, if it keeps less than the whole picture.
    pub fn shown_crop(&self) -> Option<Rect01> {
        self.crop.filter(|r| r.x > 1e-4 || r.y > 1e-4 || r.w < 1.0 - 1e-4 || r.h < 1.0 - 1e-4)
    }

    /// The crop as fractions of the picture as stored, before it is turned (what a player crops), if any. `file_turns`:
    /// the quarter turns clockwise the file itself asks for (a phone's portrait video: 1).
    pub fn source_crop(&self, file_turns: i32) -> Option<Rect01> {
        let Rect01 { x: u, y: v, w, h } = self.shown_crop()?;
        Some(match (file_turns + self.quarter_turns).rem_euclid(4) {
            0 => Rect01 { x: u, y: v, w, h },
            // (a quarter clockwise: the source's (x, y) is shown at (1 − y, x))
            1 => Rect01 { x: v, y: 1.0 - (u + w), w: h, h: w },
            2 => Rect01 { x: 1.0 - (u + w), y: 1.0 - (v + h), w, h },
            _ => Rect01 { x: 1.0 - (v + h), y: u, w: h, h: w },
        })
    }

}

impl VideoEdit {
    /// The whole video, unchanged.
    pub fn new(source_length: f32) -> VideoEdit {
        VideoEdit {
            channels: vec![VideoChannel::new(vec![Segment::of(0, 0.0, source_length)])],
            sounds: Vec::new(),
            source_length,
            texts: Vec::new(),
            clips: Vec::new(),
        }
    }

    /// How long the edit plays (ms): up to its last video part's end.
    pub fn length(&self) -> f32 {
        self.channels.iter().flat_map(|c| c.segments.iter()).map(Segment::end).fold(0.0, f32::max)
    }

    /// Channel `channel`'s parts laid one after another in their order, from the edit's start, each over the end of
    /// the one before it by its `enter` transition (no longer than either).
    pub fn pack(&mut self, channel: usize) {
        let Some(c) = self.channels.get_mut(channel) else { return };
        let mut at = 0.0f32;
        let mut before: Option<f32> = None;
        for s in &mut c.segments {
            let over = match (s.enter, before) {
                (Some(t), Some(len)) => t.length.min(len).min(s.length()),
                _ => 0.0,
            };
            s.start = (at - over).max(0.0);
            at = s.end();
            before = Some(s.length());
        }
    }

    /// Another video channel over the others, empty: its index (none: there are [`MAX_CHANNELS`]).
    pub fn add_channel(&mut self) -> Option<usize> {
        if self.channels.len() >= MAX_CHANNELS {
            return None;
        }
        self.channels.push(VideoChannel::new(Vec::new()));
        Some(self.channels.len() - 1)
    }

    /// Another sound channel, empty: its index (none: there are [`MAX_CHANNELS`]).
    pub fn add_sound_channel(&mut self) -> Option<usize> {
        if self.sounds.len() >= MAX_CHANNELS {
            return None;
        }
        self.sounds.push(SoundChannel { parts: Vec::new(), level: 1.0, looped: false });
        Some(self.sounds.len() - 1)
    }

    /// The transition part `part` of `channel` comes in with (none: a cut), its length kept within
    /// [`TRANSITION_MS`] and no longer than the part or the one before it; the channel packed again.
    pub fn set_transition(&mut self, channel: usize, part: usize, enter: Option<Transition>) {
        let Some(c) = self.channels.get_mut(channel) else { return };
        if part >= c.segments.len() {
            return;
        }
        let room = match part.checked_sub(1) {
            Some(b) => c.segments[b].length().min(c.segments[part].length()),
            None => c.segments[part].length(),
        };
        c.segments[part].enter = enter.map(|t| Transition { length: t.length.clamp(TRANSITION_MS.0, TRANSITION_MS.1).min(room), ..t });
        self.pack(channel);
    }

    /// The looped sound under the whole, as the pane's music tool has it.
    pub fn music(&self) -> Option<Music> {
        let c = self.sounds.iter().find(|c| c.looped)?;
        Some(Music { path: c.parts.first()?.path.clone(), volume: c.level })
    }

    /// Sets, changes or takes away the looped sound under the whole (the first sound channel when there is one).
    pub fn set_music(&mut self, music: Option<Music>) {
        self.sounds.retain(|c| !c.looped);
        if let Some(m) = music {
            let part = SoundPart { path: m.path, source_in: 0.0, source_out: None, start: 0.0, fade_in: 0.0, fade_out: 0.0 };
            self.sounds.insert(0, SoundChannel { parts: vec![part], level: m.volume, looped: true });
            self.sounds.truncate(MAX_CHANNELS);
        }
    }

    // ---- the first channel as one row (what the pane edits) ----

    fn row(&self) -> &[Segment] {
        &self.channels[0].segments
    }

    /// Where each part of the first channel starts in the edit (ms).
    pub fn starts(&self) -> Vec<f32> {
        self.row().iter().map(|s| s.start).collect()
    }

    /// The first channel's part at edit time `t` (the last one that has started; the first before any) and the
    /// source time there.
    pub fn locate(&self, t: f32) -> (usize, f32) {
        let row = self.row();
        let i = row.iter().rposition(|s| t >= s.start).unwrap_or(0);
        match row.get(i) {
            Some(s) => (i, s.source_in + (t - s.start).clamp(0.0, s.length()) * s.speed),
            None => (0, 0.0),
        }
    }

    /// The edit time of source time `source` within part `i`.
    pub fn edit_time(&self, i: usize, source: f32) -> f32 {
        let s = self.row()[i];
        s.start + (source.clamp(s.source_in, s.source_out) - s.source_in) / s.speed
    }

    /// Splits the part under edit time `t` in two there (not within SHORTEST of its ends): the second part's index.
    /// The cut is plain: the second part comes in with no transition, the first leaves with none.
    pub fn split_at(&mut self, t: f32) -> Option<usize> {
        let (i, source) = self.locate(t);
        let s = self.row()[i];
        if source - s.source_in < SHORTEST || s.source_out - source < SHORTEST {
            return None;
        }
        let row = &mut self.channels[0].segments;
        row[i].source_out = source;
        row[i].leave = None;
        row[i].fade_out = 0.0;
        row.insert(i + 1, Segment { source_in: source, enter: None, fade_in: 0.0, ..s });
        self.pack(0);
        Some(i + 1)
    }

    /// Removes part `i` (not the last one left).
    pub fn delete(&mut self, i: usize) -> bool {
        let row = &mut self.channels[0].segments;
        if row.len() < 2 || i >= row.len() {
            return false;
        }
        row.remove(i);
        self.pack(0);
        true
    }

    /// Moves part `i`'s start (source ms), within the source and its end.
    pub fn set_in(&mut self, i: usize, source: f32) {
        let s = &mut self.channels[0].segments[i];
        s.source_in = source.clamp(0.0, s.source_out - SHORTEST);
        self.pack(0);
    }

    /// Moves part `i`'s end (source ms), within its video and its start.
    pub fn set_out(&mut self, i: usize, source: f32) {
        let max = self.clip_length(self.row()[i].clip);
        let s = &mut self.channels[0].segments[i];
        s.source_out = source.clamp(s.source_in + SHORTEST, max);
        self.pack(0);
    }

    /// How long video `clip` is (ms): 0 the one edited.
    pub fn clip_length(&self, clip: usize) -> f32 {
        if clip == 0 { self.source_length } else { self.clips.get(clip - 1).map_or(0.0, |c| c.length) }
    }

    /// Another video (`length` ms) added whole at the end of the first channel, looking as its parts do: its part's
    /// index.
    pub fn add_clip(&mut self, path: String, length: f32) -> usize {
        self.clips.push(Clip { path, length });
        let look = self.look();
        self.channels[0].segments.push(Segment { look, ..Segment::of(self.clips.len(), 0.0, length) });
        self.pack(0);
        self.row().len() - 1
    }

    /// Part `i` moved `by` places (−1: before the one before it); whether it could be.
    pub fn move_part(&mut self, i: usize, by: isize) -> bool {
        let row = &mut self.channels[0].segments;
        let j = i as isize + by;
        if i >= row.len() || j < 0 || j as usize >= row.len() {
            return false;
        }
        let s = row.remove(i);
        row.insert(j as usize, s);
        self.pack(0);
        true
    }

    /// A text added in the middle of the picture, white and bold, shown from `at` (ms of the edit) for
    /// [`TEXT_LENGTH`] or up to the end. Its index.
    pub fn add_text(&mut self, text: String, at: f32) -> usize {
        let end = self.length();
        let from = at.clamp(0.0, end);
        let to = (from + TEXT_LENGTH).min(end);
        self.texts.push(VideoText { text, x: 0.5, y: 0.5, size: 0.08, color: 0xFFFF_FFFF, plate: None, bold: true, from, to });
        self.texts.len() - 1
    }

    /// The texts showing at `t` (ms of the edit), with their indices.
    pub fn texts_at(&self, t: f32) -> impl Iterator<Item = (usize, &VideoText)> {
        self.texts.iter().enumerate().filter(move |(_, x)| t >= x.from && t < x.to)
    }

    /// The texts as they show in the edit as it is now: those that start before its end, ended by it.
    pub fn shown_texts(&self) -> impl Iterator<Item = VideoText> + '_ {
        let end = self.length();
        self.texts.iter().filter(move |t| t.from < end && t.to > t.from && !t.text.trim().is_empty()).map(move |t| VideoText { to: t.to.min(end), ..t.clone() })
    }

    // ---- the whole video's look (the pane turns, crops and colours every part alike) ----

    /// How the video looks: its first part's look.
    pub fn look(&self) -> Look {
        self.channels.iter().flat_map(|c| c.segments.first()).next().map(|s| s.look).unwrap_or_default()
    }

    /// Changes every part's look alike.
    pub fn set_look(&mut self, change: impl Fn(&mut Look)) {
        for s in self.channels.iter_mut().flat_map(|c| c.segments.iter_mut()) {
            change(&mut s.look);
        }
    }

    pub fn has_color(&self) -> bool {
        self.look().has_color()
    }

    pub fn color_lut(&self) -> Vec<[u8; 3]> {
        self.look().color_lut()
    }

    pub fn color_shader(&self) -> String {
        self.look().color_shader()
    }

    pub fn color_cube(&self) -> String {
        self.look().color_cube()
    }

    /// A quarter turn clockwise more for every part, each crop turned with its picture.
    pub fn turn(&mut self) {
        self.set_look(Look::turn);
    }

    pub fn shown_crop(&self) -> Option<Rect01> {
        self.look().shown_crop()
    }

    pub fn source_crop(&self, file_turns: i32) -> Option<Rect01> {
        self.look().source_crop(file_turns)
    }

    /// Nothing but cutting, turning and muting of one part: written without re-encoding.
    pub fn is_lossless(&self) -> bool {
        let [c] = self.channels.as_slice() else { return false };
        let [s] = c.segments.as_slice() else { return false };
        s.clip == 0
            && s.speed == 1.0
            && s.enter.is_none()
            && s.leave.is_none()
            && s.fade_in == 0.0
            && s.fade_out == 0.0
            && c.level == 1.0
            && c.placement == Placement::FULL
            && self.sounds.is_empty()
            && !s.look.has_color()
            && s.look.shown_crop().is_none()
            && self.shown_texts().next().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Rect01, b: Rect01) -> bool {
        [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)].iter().all(|(p, q)| (p - q).abs() < 1e-6)
    }

    #[test]
    fn the_crop_is_the_shown_pictures_and_mapped_back_to_the_source() {
        let mut e = VideoEdit::new(10_000.0);
        assert_eq!(e.source_crop(0), None);
        // the left half's top quarter, as shown
        e.set_look(|l| l.crop = Some(Rect01 { x: 0.0, y: 0.0, w: 0.5, h: 0.25 }));
        assert!(near(e.source_crop(0).unwrap(), Rect01 { x: 0.0, y: 0.0, w: 0.5, h: 0.25 }));
        // turned a quarter clockwise: the shown top left is the source's bottom left
        e.set_look(|l| l.quarter_turns = 1);
        assert!(near(e.source_crop(0).unwrap(), Rect01 { x: 0.0, y: 0.5, w: 0.25, h: 0.5 }));
        // half a turn: the shown top left is the source's bottom right
        e.set_look(|l| l.quarter_turns = 2);
        assert!(near(e.source_crop(0).unwrap(), Rect01 { x: 0.5, y: 0.75, w: 0.5, h: 0.25 }));
        // three quarters: the shown top left is the source's top right
        e.set_look(|l| l.quarter_turns = 3);
        assert!(near(e.source_crop(0).unwrap(), Rect01 { x: 0.75, y: 0.0, w: 0.25, h: 0.5 }));
        // a file stored on its side counts as a turn too
        e.set_look(|l| l.quarter_turns = 0);
        assert!(near(e.source_crop(1).unwrap(), Rect01 { x: 0.0, y: 0.5, w: 0.25, h: 0.5 }));
    }

    #[test]
    fn a_turn_takes_the_crop_along() {
        let mut e = VideoEdit::new(10_000.0);
        // the shown picture's top left quarter-by-half
        e.set_look(|l| l.crop = Some(Rect01 { x: 0.0, y: 0.0, w: 0.25, h: 0.5 }));
        e.turn();
        assert_eq!(e.look().quarter_turns, 1);
        // turned a quarter clockwise, the top left goes to the top right
        assert!(near(e.look().crop.unwrap(), Rect01 { x: 0.5, y: 0.0, w: 0.5, h: 0.25 }));
        // the same part of the stored picture either way
        let mut before = e.clone();
        before.set_look(|l| *l = Look { quarter_turns: 0, crop: Some(Rect01 { x: 0.0, y: 0.0, w: 0.25, h: 0.5 }), ..*l });
        assert!(near(e.source_crop(0).unwrap(), before.source_crop(0).unwrap()));
        for _ in 0..3 {
            e.turn();
        }
        assert_eq!(e.look().quarter_turns, 0);
        assert!(near(e.look().crop.unwrap(), Rect01 { x: 0.0, y: 0.0, w: 0.25, h: 0.5 }));
    }

    #[test]
    fn a_text_is_added_in_the_middle_for_a_few_seconds_from_the_playhead() {
        let mut e = VideoEdit::new(10_000.0);
        let i = e.add_text("Merhaba".into(), 2_000.0);
        let t = &e.texts[i];
        assert_eq!((t.text.as_str(), t.x, t.y), ("Merhaba", 0.5, 0.5));
        assert_eq!((t.from, t.to), (2_000.0, 5_000.0));
        assert_eq!(e.texts_at(1_999.0).count(), 0);
        assert_eq!(e.texts_at(2_000.0).count(), 1);
        assert_eq!(e.texts_at(5_000.0).count(), 0);
        // near the end: up to the end
        let j = e.add_text("Son".into(), 9_000.0);
        assert_eq!((e.texts[j].from, e.texts[j].to), (9_000.0, 10_000.0));
        assert!(!e.is_lossless());
    }

    #[test]
    fn the_texts_shown_are_those_within_the_edit() {
        let mut e = VideoEdit::new(10_000.0);
        e.add_text("a".into(), 1_000.0);
        e.add_text("b".into(), 8_000.0);
        // the end cut away: the second text past it, the first as it was
        e.set_out(0, 6_000.0);
        let shown: Vec<_> = e.shown_texts().map(|t| (t.text.clone(), t.from, t.to)).collect();
        assert_eq!(shown, vec![("a".to_string(), 1_000.0, 4_000.0)]);
        e.set_out(0, 2_000.0);
        let shown: Vec<_> = e.shown_texts().map(|t| (t.from, t.to)).collect();
        assert_eq!(shown, vec![(1_000.0, 2_000.0)]);
    }

    #[test]
    fn another_clip_is_added_whole_at_the_end_and_trimmed_within_itself() {
        let mut e = VideoEdit::new(10_000.0);
        let i = e.add_clip("/b.mp4".into(), 4_000.0);
        assert_eq!(i, 1);
        assert_eq!(e.clips, vec![Clip { path: "/b.mp4".into(), length: 4_000.0 }]);
        assert_eq!((e.channels[0].segments[1].clip, e.channels[0].segments[1].source_in, e.channels[0].segments[1].source_out), (1, 0.0, 4_000.0));
        assert_eq!(e.length(), 14_000.0);
        assert_eq!(e.clip_length(0), 10_000.0);
        assert_eq!(e.clip_length(1), 4_000.0);
        // (its end can't go past its own length, the source's longer)
        e.set_out(1, 9_000.0);
        assert_eq!(e.channels[0].segments[1].source_out, 4_000.0);
        // a split keeps the clip
        let j = e.split_at(12_000.0).unwrap();
        assert_eq!(e.channels[0].segments[j].clip, 1);
        assert!(!e.is_lossless());
    }

    #[test]
    fn a_part_moves_before_or_after_its_neighbour() {
        let mut e = VideoEdit::new(10_000.0);
        e.add_clip("/b.mp4".into(), 4_000.0);
        assert!(e.move_part(1, -1));
        assert_eq!((e.channels[0].segments[0].clip, e.channels[0].segments[1].clip), (1, 0));
        assert!(!e.move_part(0, -1));
        assert!(!e.move_part(1, 1));
        // a lone part of another clip is not lossless either
        let mut f = VideoEdit::new(10_000.0);
        f.add_clip("/b.mp4".into(), 4_000.0);
        f.delete(0);
        assert!(!f.is_lossless());
    }

    #[test]
    fn music_plays_under_the_video() {
        let mut e = VideoEdit::new(10_000.0);
        e.set_music(Some(Music { path: "/song.m4a".into(), volume: 0.8 }));
        assert_eq!(e.music(), Some(Music { path: "/song.m4a".into(), volume: 0.8 }));
        assert!(e.sounds[0].looped);
        assert!(!e.is_lossless());
    }

    #[test]
    fn a_crop_is_re_encoded() {
        let mut e = VideoEdit::new(10_000.0);
        assert!(e.is_lossless());
        e.set_look(|l| l.crop = Some(Rect01 { x: 0.1, y: 0.1, w: 0.8, h: 0.8 }));
        assert!(!e.is_lossless());
        // (the whole picture is no crop)
        e.set_look(|l| l.crop = Some(Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }));
        assert!(e.is_lossless() && e.source_crop(0).is_none());
    }

    #[test]
    fn split_and_delete() {
        let mut e = VideoEdit::new(10_000.0);
        assert_eq!(e.split_at(4_000.0), Some(1));
        assert_eq!(e.channels[0].segments.len(), 2);
        assert_eq!((e.channels[0].segments[0].source_out, e.channels[0].segments[1].source_in), (4_000.0, 4_000.0));
        assert!(e.delete(0));
        assert_eq!(e.length(), 6_000.0);
        assert!(!e.delete(0), "the last part stays");
    }

    #[test]
    fn speed_changes_length_and_mapping() {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(4_000.0);
        e.channels[0].segments[1].speed = 2.0;
        e.pack(0);
        assert_eq!(e.length(), 4_000.0 + 3_000.0);
        // 5 s into the edit: 1 s into the fast part = 2 s of its source
        assert_eq!(e.locate(5_000.0), (1, 6_000.0));
        assert_eq!(e.edit_time(1, 6_000.0), 5_000.0);
    }

    #[test]
    fn no_split_near_an_end() {
        let mut e = VideoEdit::new(10_000.0);
        assert_eq!(e.split_at(100.0), None);
        assert_eq!(e.split_at(9_900.0), None);
    }

    #[test]
    fn trims_stay_in_bounds() {
        let mut e = VideoEdit::new(10_000.0);
        e.set_in(0, 9_990.0);
        assert!(e.channels[0].segments[0].source_in <= 10_000.0 - SHORTEST);
        e.set_out(0, 99_999.0);
        assert_eq!(e.channels[0].segments[0].source_out, 10_000.0);
        assert!(e.is_lossless());
        e.channels[0].level = 0.5;
        assert!(!e.is_lossless());
    }

    #[test]
    fn the_identity_table_is_the_identity() {
        let e = VideoEdit::new(1_000.0);
        assert!(!e.has_color());
        let lut = e.color_lut();
        assert_eq!(lut.len(), LUT_SIZE * LUT_SIZE * LUT_SIZE);
        // red fastest: entry 1 is (step 1, 0, 0)
        assert_eq!(lut[1], [8, 0, 0]);
        assert_eq!(lut[LUT_SIZE], [0, 8, 0]);
        assert_eq!(*lut.last().unwrap(), [255, 255, 255]);
    }

    #[test]
    fn a_filter_changes_the_table() {
        let mut e = VideoEdit::new(1_000.0);
        e.set_look(|l| l.filter = Some(Filter::Mono));
        assert!(e.has_color() && !e.is_lossless());
        let red = e.color_lut()[LUT_SIZE - 1]; // pure red
        assert!(red[0] == red[1] && red[1] == red[2], "mono: {red:?}");
        assert!(e.color_cube().starts_with("LUT_3D_SIZE 33\n"));
    }

    fn two_parts() -> VideoEdit {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(5_000.0);
        e
    }

    #[test]
    fn a_new_edit_is_one_channel_with_the_whole_video_at_zero() {
        let e = VideoEdit::new(10_000.0);
        assert_eq!((e.channels.len(), e.sounds.len()), (1, 0));
        let c = &e.channels[0];
        assert_eq!((c.placement, c.level, c.mute), (Placement::FULL, 1.0, false));
        assert_eq!(c.segments, vec![Segment::of(0, 0.0, 10_000.0)]);
        assert_eq!(c.segments[0].start, 0.0);
    }

    #[test]
    fn parts_of_a_channel_pack_back_to_back_after_a_split_a_trim_and_a_delete() {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(4_000.0);
        e.split_at(7_000.0);
        assert_eq!(e.starts(), vec![0.0, 4_000.0, 7_000.0]);
        e.set_out(0, 3_000.0);
        assert_eq!(e.starts(), vec![0.0, 3_000.0, 6_000.0]);
        e.delete(1);
        assert_eq!(e.starts(), vec![0.0, 3_000.0]);
        assert_eq!(e.length(), 6_000.0);
    }

    #[test]
    fn a_transition_overlaps_its_neighbour_by_its_length() {
        let mut e = two_parts();
        e.set_transition(0, 1, Some(Transition { kind: TransitionKind::Crossfade, length: 500.0 }));
        assert_eq!(e.channels[0].segments[1].start, 4_500.0);
        assert_eq!(e.length(), 9_500.0);
        // taken away: back to back again
        e.set_transition(0, 1, None);
        assert_eq!((e.channels[0].segments[1].start, e.length()), (5_000.0, 10_000.0));
    }

    #[test]
    fn a_transition_is_no_longer_than_its_parts_and_within_its_limits() {
        let mut e = two_parts();
        let fade = |length| Some(Transition { kind: TransitionKind::ToBlack, length });
        e.set_transition(0, 1, fade(5_000.0));
        assert_eq!(e.channels[0].segments[1].enter.unwrap().length, 2_000.0);
        e.set_transition(0, 1, fade(10.0));
        assert_eq!(e.channels[0].segments[1].enter.unwrap().length, 200.0);
        // a part of 300 ms: no longer than it
        e.set_out(1, 5_300.0);
        e.set_transition(0, 1, fade(1_000.0));
        assert_eq!(e.channels[0].segments[1].enter.unwrap().length, 300.0);
        // a split is a plain cut
        let mut f = two_parts();
        f.set_transition(0, 1, fade(500.0));
        let j = f.split_at(7_000.0).unwrap();
        assert_eq!(f.channels[0].segments[j].enter, None);
    }

    #[test]
    fn no_fourth_channel() {
        let mut e = VideoEdit::new(10_000.0);
        assert_eq!((e.add_channel(), e.add_channel(), e.add_channel()), (Some(1), Some(2), None));
        assert_eq!((e.add_sound_channel(), e.add_sound_channel(), e.add_sound_channel(), e.add_sound_channel()), (Some(0), Some(1), Some(2), None));
    }

    #[test]
    fn the_edits_length_is_its_latest_end() {
        let mut e = VideoEdit::new(10_000.0);
        let c = e.add_channel().unwrap();
        e.channels[c].segments.push(Segment { start: 8_000.0, ..Segment::of(0, 0.0, 4_000.0) });
        assert_eq!(e.length(), 12_000.0);
        // (the first channel's row is still its own)
        assert_eq!(e.locate(11_000.0), (0, 10_000.0));
    }

    #[test]
    fn only_a_plain_single_part_is_lossless() {
        let plain = VideoEdit::new(10_000.0);
        assert!(plain.is_lossless());
        let mut e = plain.clone();
        e.add_channel();
        assert!(!e.is_lossless(), "a second channel");
        let mut e = plain.clone();
        e.channels[0].segments[0].leave = Some(Transition { kind: TransitionKind::ToBlack, length: 500.0 });
        assert!(!e.is_lossless(), "a transition");
        let mut e = plain.clone();
        e.channels[0].segments[0].fade_in = 400.0;
        assert!(!e.is_lossless(), "a fade");
        let mut e = plain.clone();
        e.channels[0].level = 0.5;
        assert!(!e.is_lossless(), "a level");
        let mut e = plain.clone();
        e.channels[0].placement.alpha = 0.5;
        assert!(!e.is_lossless(), "a placement");
        let mut e = plain.clone();
        e.channels[0].mute = true;
        e.turn();
        assert!(e.is_lossless(), "muted and turned: still a copy");
    }

    #[test]
    fn every_part_takes_the_whole_videos_look() {
        let mut e = two_parts();
        e.set_look(|l| l.filter = Some(Filter::Mono));
        e.turn();
        assert!(e.channels[0].segments.iter().all(|s| s.look.filter == Some(Filter::Mono) && s.look.quarter_turns == 1));
        // a clip added looks as the others do
        let i = e.add_clip("/b.mp4".into(), 4_000.0);
        assert_eq!(e.channels[0].segments[i].look, e.look());
    }
}
