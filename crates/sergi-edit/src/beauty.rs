//! Beautifying people in a photo: their skin smoothed (edges kept), lightened and warmed; their faces' features
//! reshaped by soft warps round the five points a face detector gives (slimmer, bigger eyes, a smaller nose, a
//! smile); the body pushed by hand (a brush's moves) and the legs made longer (everything under a line
//! stretched down). Done on the picture the edit starts from, before its crop and colour.

use image::{Rgba, RgbaImage, imageops};

/// A face found in the picture: its box (x, y, w, h) and its five points (eyes, nose, mouth's corners, as seen),
/// fractions of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FacePoints {
    pub rect: [f32; 4],
    pub points: [[f32; 2]; 5],
}

/// A brush's move: what is round `at` moved by `by` (fractions of the picture), fading out to `radius` (a
/// fraction of its shorter side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Push {
    pub at: (f32, f32),
    pub by: (f32, f32),
    pub radius: f32,
}

/// How a photo is beautified: each 0..=1 (none at 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Beauty {
    pub smooth: f32,
    pub brighten: f32,
    pub warm: f32,
    pub slim: f32,
    pub eyes: f32,
    pub nose: f32,
    pub smile: f32,
    /// The faces the face tools work on (found once, kept with the edit).
    pub faces: Vec<FacePoints>,
    pub pushes: Vec<Push>,
    /// How much longer what is under `legs_from` (a fraction of the height) is made.
    pub legs: f32,
    pub legs_from: f32,
}

impl Default for Beauty {
    fn default() -> Beauty {
        Beauty {
            smooth: 0.0,
            brighten: 0.0,
            warm: 0.0,
            slim: 0.0,
            eyes: 0.0,
            nose: 0.0,
            smile: 0.0,
            faces: Vec::new(),
            pushes: Vec::new(),
            legs: 0.0,
            legs_from: 0.55,
        }
    }
}

/// The sliders, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Touch {
    Smooth,
    Brighten,
    Warm,
    Slim,
    Eyes,
    Nose,
    Smile,
    Legs,
}

impl Touch {
    pub const SKIN: [Touch; 3] = [Touch::Smooth, Touch::Brighten, Touch::Warm];
    pub const FACE: [Touch; 4] = [Touch::Slim, Touch::Eyes, Touch::Nose, Touch::Smile];

    /// Whether it works on the faces found.
    pub fn needs_faces(self) -> bool {
        Touch::FACE.contains(&self)
    }
}

impl Beauty {
    pub fn get(&self, t: Touch) -> f32 {
        match t {
            Touch::Smooth => self.smooth,
            Touch::Brighten => self.brighten,
            Touch::Warm => self.warm,
            Touch::Slim => self.slim,
            Touch::Eyes => self.eyes,
            Touch::Nose => self.nose,
            Touch::Smile => self.smile,
            Touch::Legs => self.legs,
        }
    }

    pub fn with(mut self, t: Touch, v: f32) -> Beauty {
        let v = v.clamp(0.0, 1.0);
        match t {
            Touch::Smooth => self.smooth = v,
            Touch::Brighten => self.brighten = v,
            Touch::Warm => self.warm = v,
            Touch::Slim => self.slim = v,
            Touch::Eyes => self.eyes = v,
            Touch::Nose => self.nose = v,
            Touch::Smile => self.smile = v,
            Touch::Legs => self.legs = v,
        }
        self
    }

    pub fn is_identity(&self) -> bool {
        self.smooth == 0.0
            && self.brighten == 0.0
            && self.warm == 0.0
            && !self.reshapes()
            && self.legs == 0.0
    }

    fn reshapes(&self) -> bool {
        (!self.faces.is_empty() && (self.slim > 0.0 || self.eyes > 0.0 || self.nose > 0.0 || self.smile > 0.0)) || !self.pushes.is_empty()
    }

    /// How much taller the legs make the picture (1 for none).
    fn stretch(&self) -> f32 {
        1.0 + self.legs.clamp(0.0, 1.0) * (1.0 - self.legs_from) * 0.35
    }

    /// A height (fraction) of the beautified picture as one of the picture before it (the legs undone).
    pub fn unstretch(&self, y: f32) -> f32 {
        if self.legs <= 0.0 {
            return y;
        }
        let k = self.stretch();
        let at = y * k; // (in the old picture's heights)
        if at <= self.legs_from { at } else { self.legs_from + (at - self.legs_from) / self.leg_scale() }
    }

    /// How much longer each line under `legs_from` is drawn (what is under it fills the rest of the taller
    /// picture).
    fn leg_scale(&self) -> f32 {
        (self.stretch() - self.legs_from) / (1.0 - self.legs_from).max(1e-3)
    }
}

/// `img` beautified as `b` says.
pub fn apply(img: &RgbaImage, b: &Beauty) -> RgbaImage {
    if b.is_identity() {
        return img.clone();
    }
    let mut out = if b.reshapes() { warp(img, b) } else { img.clone() };
    if b.smooth > 0.0 || b.brighten > 0.0 || b.warm > 0.0 {
        skin(&mut out, b);
    }
    if b.legs > 0.0 { legs(&out, b) } else { out }
}

enum Op {
    /// What is within `r` of `c` scaled by up to `1 + s` (less to its edge; a negative `s` shrinks it).
    Bulge { c: (f32, f32), r: f32, s: f32 },
    /// What is within `r` of `c` moved by up to `v`.
    Shift { c: (f32, f32), r: f32, v: (f32, f32) },
}

impl Op {
    fn bounds(&self) -> (f32, f32, f32, f32) {
        let (c, r) = match self {
            Op::Bulge { c, r, .. } | Op::Shift { c, r, .. } => (*c, *r),
        };
        (c.0 - r, c.1 - r, c.0 + r, c.1 + r)
    }

    /// Where the pixel at `p` takes its colour from, as an offset from `p`.
    fn offset(&self, p: (f32, f32)) -> (f32, f32) {
        match *self {
            Op::Bulge { c, r, s } => {
                let (dx, dy) = (p.0 - c.0, p.1 - c.1);
                let d2 = (dx * dx + dy * dy) / (r * r);
                if d2 >= 1.0 {
                    return (0.0, 0.0);
                }
                let k = 1.0 / (1.0 + s * (1.0 - d2) * (1.0 - d2));
                (dx * (k - 1.0), dy * (k - 1.0))
            }
            Op::Shift { c, r, v } => {
                let (dx, dy) = (p.0 - c.0, p.1 - c.1);
                let d2 = (dx * dx + dy * dy) / (r * r);
                if d2 >= 1.0 {
                    return (0.0, 0.0);
                }
                let f = (1.0 - d2) * (1.0 - d2);
                (-v.0 * f, -v.1 * f)
            }
        }
    }
}

/// The warps the faces' sliders and the brush's moves make, in pixels of a `w` × `h` picture.
fn ops(b: &Beauty, w: f32, h: f32) -> Vec<Op> {
    let mut out = Vec::new();
    for f in &b.faces {
        let p: Vec<(f32, f32)> = f.points.iter().map(|q| (q[0] * w, q[1] * h)).collect();
        let (fx, fy, fw, fh) = (f.rect[0] * w, f.rect[1] * h, f.rect[2] * w, f.rect[3] * h);
        let eyes = (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1).max(4.0);
        if b.eyes > 0.0 {
            for e in [p[0], p[1]] {
                out.push(Op::Bulge { c: e, r: eyes * 0.42, s: b.eyes * 0.35 });
            }
        }
        if b.nose > 0.0 {
            out.push(Op::Bulge { c: (p[2].0, p[2].1 + eyes * 0.05), r: eyes * 0.5, s: -b.nose * 0.3 });
        }
        if b.smile > 0.0 {
            let lift = eyes * 0.07 * b.smile;
            out.push(Op::Shift { c: p[3], r: eyes * 0.5, v: (-lift * 0.5, -lift) });
            out.push(Op::Shift { c: p[4], r: eyes * 0.5, v: (lift * 0.5, -lift) });
        }
        if b.slim > 0.0 {
            // the cheeks and the jaw drawn in towards the middle
            let mouth = (p[3].1 + p[4].1) / 2.0;
            let mid = fx + fw / 2.0;
            let push = fw * 0.07 * b.slim;
            for (y, r, k) in [(mouth - fh * 0.05, fw * 0.42, 1.0), (fy + fh * 0.9, fw * 0.36, 0.8)] {
                out.push(Op::Shift { c: (fx + fw * 0.08, y), r, v: (push * k, 0.0) });
                out.push(Op::Shift { c: (fx + fw * 0.92, y), r, v: (-push * k, 0.0) });
            }
            let _ = mid;
        }
    }
    let short = w.min(h);
    for p in &b.pushes {
        out.push(Op::Shift { c: (p.at.0 * w, p.at.1 * h), r: (p.radius * short).max(2.0), v: (p.by.0 * w, p.by.1 * h) });
    }
    out
}

/// The colour at (`x`, `y`) between pixels (its nearest edge's beyond them).
fn sample(img: &RgbaImage, x: f32, y: f32) -> Rgba<u8> {
    let (w, h) = img.dimensions();
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    let mut out = [0u8; 4];
    for i in 0..4 {
        let top = a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx;
        let bottom = c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx;
        out[i] = (top * (1.0 - fy) + bottom * fy).round() as u8;
    }
    Rgba(out)
}

fn warp(img: &RgbaImage, b: &Beauty) -> RgbaImage {
    let (w, h) = img.dimensions();
    let ops = ops(b, w as f32, h as f32);
    let mut out = img.clone();
    if ops.is_empty() {
        return out;
    }
    let bounds: Vec<(f32, f32, f32, f32)> = ops.iter().map(Op::bounds).collect();
    let all = bounds.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    let (x0, y0) = (all.0.floor().max(0.0) as u32, all.1.floor().max(0.0) as u32);
    let (x1, y1) = ((all.2.ceil().max(0.0) as u32).min(w), (all.3.ceil().max(0.0) as u32).min(h));
    for y in y0..y1 {
        for x in x0..x1 {
            let p = (x as f32, y as f32);
            let (mut dx, mut dy) = (0.0, 0.0);
            for (op, bx) in ops.iter().zip(&bounds) {
                if p.0 < bx.0 || p.0 > bx.2 || p.1 < bx.1 || p.1 > bx.3 {
                    continue;
                }
                let o = op.offset(p);
                dx += o.0;
                dy += o.1;
            }
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                out.put_pixel(x, y, sample(img, p.0 + dx, p.1 + dy));
            }
        }
    }
    out
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much a colour looks like skin (0..=1): near skin's in YCbCr's colour plane.
pub fn skin_likeness(p: Rgba<u8>) -> f32 {
    let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
    let cr = 128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b;
    let cb = 128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b;
    let d = ((cr - 152.0) / 22.0).powi(2) + ((cb - 106.0) / 24.0).powi(2);
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    (1.0 - smoothstep(0.6, 1.4, d)) * smoothstep(35.0, 70.0, y)
}

/// How near (`x`, `y`) is to a face and its neck (0..=1); everywhere a little where no face was found.
fn near_faces(b: &Beauty, x: f32, y: f32, w: f32, h: f32) -> f32 {
    if b.faces.is_empty() {
        return 0.6;
    }
    b.faces
        .iter()
        .map(|f| {
            let (fx, fy, fw, fh) = (f.rect[0] * w, f.rect[1] * h, f.rect[2] * w, f.rect[3] * h);
            let (cx, cy) = (fx + fw / 2.0, fy + fh * 0.62);
            let (rx, ry) = (fw * 0.85, fh * 1.15);
            let d = ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2);
            1.0 - smoothstep(0.55, 1.0, d)
        })
        .fold(0.0, f32::max)
}

fn skin(img: &mut RgbaImage, b: &Beauty) {
    let (w, h) = img.dimensions();
    let short = w.min(h) as f32;
    let blurred = if b.smooth > 0.0 { Some(imageops::fast_blur(img, (short * 0.006).max(1.5))) } else { None };
    for y in 0..h {
        for x in 0..w {
            let p = *img.get_pixel(x, y);
            let mask = skin_likeness(p) * near_faces(b, x as f32, y as f32, w as f32, h as f32);
            if mask <= 0.01 {
                continue;
            }
            let mut c = [p[0] as f32, p[1] as f32, p[2] as f32];
            if let Some(bl) = &blurred {
                let q = bl.get_pixel(x, y);
                // (an edge, an eye or a brow differs from its blur: kept)
                let diff = (0..3).map(|i| (c[i] - q[i] as f32).abs()).fold(0.0, f32::max);
                let keep = (-(diff / 24.0).powi(2)).exp();
                let a = (b.smooth * mask * keep * 0.95).clamp(0.0, 1.0);
                for i in 0..3 {
                    c[i] += (q[i] as f32 - c[i]) * a;
                }
            }
            if b.brighten > 0.0 {
                let a = b.brighten * mask * 0.35;
                for v in &mut c {
                    *v += (255.0 - *v) * a;
                }
            }
            if b.warm > 0.0 {
                let a = b.warm * mask;
                c[0] += 14.0 * a;
                c[1] += 4.0 * a;
                c[2] -= 8.0 * a;
            }
            img.put_pixel(x, y, Rgba([c[0].clamp(0.0, 255.0) as u8, c[1].clamp(0.0, 255.0) as u8, c[2].clamp(0.0, 255.0) as u8, p[3]]));
        }
    }
}

/// Everything under `legs_from` stretched down: the picture taller.
fn legs(img: &RgbaImage, b: &Beauty) -> RgbaImage {
    let (w, h) = img.dimensions();
    let from = (b.legs_from.clamp(0.0, 1.0) * h as f32).round() as u32;
    let nh = (h as f32 * b.stretch()).round() as u32;
    let scale = (nh - from) as f32 / (h - from).max(1) as f32;
    let mut out = RgbaImage::new(w, nh);
    for y in 0..nh {
        let sy = if y < from { y as f32 } else { from as f32 + (y - from) as f32 / scale };
        for x in 0..w {
            out.put_pixel(x, y, if y < from { *img.get_pixel(x, y) } else { sample(img, x as f32, sy) });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face() -> FacePoints {
        // a face in the middle of a 200 × 200 picture
        FacePoints {
            rect: [0.3, 0.25, 0.4, 0.5],
            points: [[0.42, 0.42], [0.58, 0.42], [0.5, 0.52], [0.44, 0.62], [0.56, 0.62]],
        }
    }

    #[test]
    fn nothing_changes_nothing() {
        let img = RgbaImage::from_pixel(20, 20, Rgba([10, 20, 30, 255]));
        assert_eq!(apply(&img, &Beauty::default()), img);
        // face sliders without faces found: nothing
        assert!(Beauty { eyes: 1.0, ..Beauty::default() }.is_identity());
    }

    #[test]
    fn bigger_eyes_spread_what_is_round_them() {
        let mut img = RgbaImage::from_pixel(200, 200, Rgba([200, 200, 200, 255]));
        // a dark ring 6 px from the left eye
        for a in 0..360 {
            let t = (a as f32).to_radians();
            let (x, y) = (84.0 + 6.0 * t.cos(), 84.0 + 6.0 * t.sin());
            img.put_pixel(x.round() as u32, y.round() as u32, Rgba([0, 0, 0, 255]));
        }
        let b = Beauty { eyes: 1.0, faces: vec![face()], ..Beauty::default() };
        let out = apply(&img, &b);
        // the ring is further out now: 6 px off the eye is lighter, further out darker than it was
        let dark = |im: &RgbaImage, d: u32| im.get_pixel(84 + d, 84)[0];
        assert!(dark(&out, 6) > dark(&img, 6));
        assert!((7..=9).any(|d| dark(&out, d) < 150));
    }

    #[test]
    fn a_push_moves_what_is_under_it() {
        let mut img = RgbaImage::from_pixel(100, 100, Rgba([255, 255, 255, 255]));
        img.put_pixel(50, 50, Rgba([0, 0, 0, 255]));
        let b = Beauty { pushes: vec![Push { at: (0.5, 0.5), by: (0.05, 0.0), radius: 0.3 }], ..Beauty::default() };
        let out = apply(&img, &b);
        assert!(out.get_pixel(55, 50)[0] < 128, "moved right");
        assert_eq!(out.get_pixel(50, 50)[0], 255);
    }

    #[test]
    fn longer_legs_make_it_taller_and_go_back() {
        let img = RgbaImage::from_pixel(10, 100, Rgba([1, 2, 3, 255]));
        let b = Beauty { legs: 1.0, legs_from: 0.5, ..Beauty::default() };
        let out = apply(&img, &b);
        assert_eq!(out.height(), (100.0 * b.stretch()).round() as u32);
        assert!(out.height() > 100);
        // above the line, the same place; the bottom, the bottom
        assert!((b.unstretch(0.25 / b.stretch()) - 0.25).abs() < 1e-4);
        assert!((b.unstretch(1.0) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn skin_is_told_from_sky() {
        assert!(skin_likeness(Rgba([224, 172, 140, 255])) > 0.7);
        assert!(skin_likeness(Rgba([90, 140, 220, 255])) < 0.05);
    }

    #[test]
    fn smoothing_evens_out_skin_on_a_face() {
        let mut img = RgbaImage::from_pixel(200, 200, Rgba([220, 170, 140, 255]));
        for y in (60..140).step_by(4) {
            for x in (70..130).step_by(4) {
                img.put_pixel(x, y, Rgba([205, 160, 132, 255]));
            }
        }
        let b = Beauty { smooth: 1.0, faces: vec![face()], ..Beauty::default() };
        let out = apply(&img, &b);
        let spread = |im: &RgbaImage| (60..140).map(|y| im.get_pixel(102, y)[0]).max().unwrap() - (60..140).map(|y| im.get_pixel(102, y)[0]).min().unwrap();
        assert!(spread(&out) < spread(&img));
    }
}
