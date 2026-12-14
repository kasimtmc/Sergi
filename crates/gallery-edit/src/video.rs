//! A video's edit (Plan 7): the parts of the source kept, in order, each with its speed and volume; the whole turned,
//! muted, and its colours adjusted and filtered as a photo's are (the per-pixel tools only: as a 3D table, a LUT,
//! the preview's and the export's alike). Times are the source's (ms) for a part's ends, the edit's (ms, after speeds) for the timeline.

/// A part of the source kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// Where it starts and ends in the source (ms).
    pub source_in: f32,
    pub source_out: f32,
    /// 0.25 to 4.
    pub speed: f32,
    /// 0 (silent) to 2.
    pub volume: f32,
}

impl Segment {
    /// How long it plays (ms).
    pub fn length(&self) -> f32 {
        (self.source_out - self.source_in).max(0.0) / self.speed
    }
}

/// The shortest part (ms of the source).
pub const SHORTEST: f32 = 300.0;
pub const SPEEDS: [f32; 7] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 4.0];

use crate::{Adjust, Filter};

/// The colour table's side (33³ entries, as `.cube` files often are).
pub const LUT_SIZE: usize = 33;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoEdit {
    pub segments: Vec<Segment>,
    /// Quarter turns clockwise, 0 to 3.
    pub quarter_turns: i32,
    pub mute: bool,
    /// The source's length (ms).
    pub source_length: f32,
    /// The light and colour tools (sharpness and vignette not: they aren't per pixel).
    pub adjust: Adjust,
    pub filter: Option<Filter>,
    pub filter_strength: f32,
}

impl VideoEdit {
    /// The whole video, unchanged.
    pub fn new(source_length: f32) -> VideoEdit {
        VideoEdit {
            segments: vec![Segment { source_in: 0.0, source_out: source_length, speed: 1.0, volume: 1.0 }],
            quarter_turns: 0,
            mute: false,
            source_length,
            adjust: Adjust::default(),
            filter: None,
            filter_strength: 1.0,
        }
    }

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

    /// How long the edit plays (ms).
    pub fn length(&self) -> f32 {
        self.segments.iter().map(Segment::length).sum()
    }

    /// Where each part starts in the edit (ms).
    pub fn starts(&self) -> Vec<f32> {
        let mut at = 0.0;
        self.segments
            .iter()
            .map(|s| {
                let here = at;
                at += s.length();
                here
            })
            .collect()
    }

    /// The part at edit time `t` and the source time there.
    pub fn locate(&self, t: f32) -> (usize, f32) {
        let mut at = 0.0;
        for (i, s) in self.segments.iter().enumerate() {
            let len = s.length();
            if t < at + len || i == self.segments.len() - 1 {
                let into = (t - at).clamp(0.0, len);
                return (i, s.source_in + into * s.speed);
            }
            at += len;
        }
        (0, 0.0)
    }

    /// The edit time of source time `source` within part `i`.
    pub fn edit_time(&self, i: usize, source: f32) -> f32 {
        let start = self.starts().get(i).copied().unwrap_or(0.0);
        let s = self.segments[i];
        start + (source.clamp(s.source_in, s.source_out) - s.source_in) / s.speed
    }

    /// Splits the part under edit time `t` in two there (not within SHORTEST of its ends): the second part's index.
    pub fn split_at(&mut self, t: f32) -> Option<usize> {
        let (i, source) = self.locate(t);
        let s = self.segments[i];
        if source - s.source_in < SHORTEST || s.source_out - source < SHORTEST {
            return None;
        }
        self.segments[i].source_out = source;
        self.segments.insert(i + 1, Segment { source_in: source, ..s });
        Some(i + 1)
    }

    /// Removes part `i` (not the last one left).
    pub fn delete(&mut self, i: usize) -> bool {
        if self.segments.len() < 2 || i >= self.segments.len() {
            return false;
        }
        self.segments.remove(i);
        true
    }

    /// Moves part `i`'s start (source ms), within the source and its end.
    pub fn set_in(&mut self, i: usize, source: f32) {
        let s = &mut self.segments[i];
        s.source_in = source.clamp(0.0, s.source_out - SHORTEST);
    }

    /// Moves part `i`'s end (source ms), within the source and its start.
    pub fn set_out(&mut self, i: usize, source: f32) {
        let max = self.source_length;
        let s = &mut self.segments[i];
        s.source_out = source.clamp(s.source_in + SHORTEST, max);
    }

    /// Nothing but cutting, turning and muting of one part: written without re-encoding.
    pub fn is_lossless(&self) -> bool {
        self.segments.len() == 1 && self.segments[0].speed == 1.0 && self.segments[0].volume == 1.0 && !self.has_color()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_delete() {
        let mut e = VideoEdit::new(10_000.0);
        assert_eq!(e.split_at(4_000.0), Some(1));
        assert_eq!(e.segments.len(), 2);
        assert_eq!((e.segments[0].source_out, e.segments[1].source_in), (4_000.0, 4_000.0));
        assert!(e.delete(0));
        assert_eq!(e.length(), 6_000.0);
        assert!(!e.delete(0), "the last part stays");
    }

    #[test]
    fn speed_changes_length_and_mapping() {
        let mut e = VideoEdit::new(10_000.0);
        e.split_at(4_000.0);
        e.segments[1].speed = 2.0;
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
        assert!(e.segments[0].source_in <= 10_000.0 - SHORTEST);
        e.set_out(0, 99_999.0);
        assert_eq!(e.segments[0].source_out, 10_000.0);
        assert!(e.is_lossless());
        e.segments[0].volume = 0.5;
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
        e.filter = Some(Filter::Mono);
        assert!(e.has_color() && !e.is_lossless());
        let red = e.color_lut()[LUT_SIZE - 1]; // pure red
        assert!(red[0] == red[1] && red[1] == red[2], "mono: {red:?}");
        assert!(e.color_cube().starts_with("LUT_3D_SIZE 33\n"));
    }
}
