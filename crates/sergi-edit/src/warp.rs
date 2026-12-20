//! The crop tab's bending of the picture: tilted (perspective), its corners pulled freely, turned a little, and bent as
//! a lens does. All but the bend are one projection of the picture's rectangle onto four corners; the result is cut to
//! the biggest rectangle of the picture's shape inside it, so no empty edge shows.

use crate::EditStack;
use crate::geometry::{sample, straighten_scale};
use image::RgbaImage;
use rayon::prelude::*;

type P = (f32, f32);

/// What a full tilt turns the picture by.
const TILT: f32 = 30.0;
/// What a full bend does at the picture's corners.
const BEND: f32 = 0.25;
/// How hard the kept rectangle is drawn to the picture's middle.
const HOME: f64 = 2.0;
/// How much bigger than the picture [`whole`] is, so corners pulled out still show.
pub const ROOM: f32 = 1.6;

/// Top left, top right, bottom right, bottom left of a picture `w` × `h` round its centre.
fn corners(w: f32, h: f32) -> [P; 4] {
    [(-w / 2.0, -h / 2.0), (w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0)]
}

/// Whether the four corners still make a picture: none folded in, none flat.
fn sound(q: &[P; 4], w: f32, h: f32) -> bool {
    (0..4).all(|i| {
        let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
        (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0) > w * h * 0.05
    })
}

/// Where the picture's corners go, in pixels from the middle.
fn quad(s: &EditStack, w: f32, h: f32) -> [P; 4] {
    let tilt = (s.tilt.0.hypot(s.tilt.1) * TILT).to_radians();
    let dir = if tilt > 0.0 { (s.tilt.0 / s.tilt.0.hypot(s.tilt.1), s.tilt.1 / s.tilt.0.hypot(s.tilt.1)) } else { (0.0, 0.0) };
    let eye = w.hypot(h) * 1.2;
    let (sn, cs) = s.straighten.clamp(-45.0, 45.0).to_radians().sin_cos();
    let turned = corners(w, h).map(|(x, y)| {
        // (turned in depth round the line through the middle across `dir`, then seen from `eye` away)
        let along = x * dir.0 + y * dir.1;
        let near = eye / (eye + along * tilt.sin());
        let back = along * (tilt.cos() - 1.0);
        let (x, y) = ((x + dir.0 * back) * near, (y + dir.1 * back) * near);
        (x * cs - y * sn, x * sn + y * cs)
    });
    // corners pulled too far for the turn they got later are let back, only as far as it takes
    let pulled = |k: f32| [0, 1, 2, 3].map(|i| (turned[i].0 + s.free[i].0 * w * k, turned[i].1 + s.free[i].1 * h * k));
    if sound(&pulled(1.0), w, h) {
        return pulled(1.0);
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if sound(&pulled(mid), w, h) { lo = mid } else { hi = mid }
    }
    pulled(lo)
}

type M = [f32; 9];

/// The projection of the unit square (0,0 1,0 1,1 0,1) onto `q`.
fn from_square(q: &[P; 4]) -> M {
    let [(x0, y0), (x1, y1), (x2, y2), (x3, y3)] = *q;
    let (dx1, dx2, sx) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, sy) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let d = dx1 * dy2 - dx2 * dy1;
    let (g, h) = ((sx * dy2 - dx2 * sy) / d, (dx1 * sy - sx * dy1) / d);
    [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h, 1.0]
}

fn inverse(m: &M) -> M {
    let [a, b, c, d, e, f, g, h, i] = *m;
    [e * i - f * h, c * h - b * i, b * f - c * e, f * g - d * i, a * i - c * g, c * d - a * f, d * h - e * g, b * g - a * h, a * e - b * d]
}

fn project(m: &M, p: P) -> Option<P> {
    let z = m[6] * p.0 + m[7] * p.1 + m[8];
    (z.abs() > 1e-9).then(|| ((m[0] * p.0 + m[1] * p.1 + m[2]) / z, (m[3] * p.0 + m[4] * p.1 + m[5]) / z))
}

struct Warp {
    w: f32,
    h: f32,
    quad: [P; 4],
    to: M,
    back: M,
    bend: f32,
}

impl Warp {
    fn new(s: &EditStack, w: f32, h: f32) -> Warp {
        let quad = quad(s, w, h);
        let to = from_square(&quad);
        let mut back = inverse(&to);
        // (the side the picture is on is positive, so what lies behind the eye can be told)
        let mid = project(&to, (0.5, 0.5)).unwrap_or_default();
        if back[6] * mid.0 + back[7] * mid.1 + back[8] < 0.0 {
            back = back.map(|v| -v);
        }
        Warp { w, h, quad, to, back, bend: s.bend.clamp(-1.0, 1.0) * BEND }
    }

    /// The picture's point shown at `p` (pixels from the middle), as fractions of the picture.
    fn source(&self, p: P) -> Option<P> {
        if self.back[6] * p.0 + self.back[7] * p.1 + self.back[8] <= 0.0 {
            return None;
        }
        let (u, v) = project(&self.back, p)?;
        if self.bend == 0.0 {
            return Some((u, v));
        }
        let (x, y) = ((u - 0.5) * self.w, (v - 0.5) * self.h);
        let r2 = (x * x + y * y) * 4.0 / (self.w * self.w + self.h * self.h);
        let k = 1.0 + self.bend * r2;
        Some((x * k / self.w + 0.5, y * k / self.h + 0.5))
    }

    /// The biggest scale of the picture's shape round `c` that is all picture.
    fn scale_at(&self, c: P) -> f32 {
        let inside = |s: f32| {
            const N: i32 = 12;
            (-N..=N).all(|i| {
                let t = i as f32 / N as f32 / 2.0;
                [(t, -0.5), (t, 0.5), (-0.5, t), (0.5, t)].iter().all(|(x, y)| {
                    self.source((c.0 + x * self.w * s, c.1 + y * self.h * s))
                        .is_some_and(|(u, v)| (-1e-4..=1.0001).contains(&u) && (-1e-4..=1.0001).contains(&v))
                })
            })
        };
        let (mut lo, mut hi) = (0.0, 3.0);
        for _ in 0..22 {
            let mid = (lo + hi) / 2.0;
            if inside(mid) { lo = mid } else { hi = mid }
        }
        lo
    }

    /// The middle of the rectangle kept: where the biggest one is, but drawn to the picture's own middle the harder the
    /// farther it is. (The biggest one alone jumps from side to side as a slider moves: where two edges lie nearly along
    /// each other, many places are nearly as good. This way there is one best place, and it moves evenly.)
    fn middle(&self) -> P {
        let home = project(&self.to, (0.5, 0.5)).unwrap_or_default();
        let (w, h) = (self.w as f64, self.h as f64);
        let home = (home.0 as f64, home.1 as f64);
        // each edge of the picture: how big a rectangle round a point may be before it gets there
        let edges = [0, 1, 2, 3].map(|i| {
            let (a, b) = (self.quad[i], self.quad[(i + 1) % 4]);
            let n = (-(b.1 as f64 - a.1 as f64), b.0 as f64 - a.0 as f64); // (inwards)
            let reach = ((n.0 * w).abs() + (n.1 * h).abs()) / 2.0;
            (n.0 / reach, n.1 / reach, -(n.0 * a.0 as f64 + n.1 * a.1 as f64) / reach)
        });
        let far = w * w + h * h;
        let good = |x: f64, y: f64| {
            let size = edges.iter().map(|e| e.0 * x + e.1 * y + e.2).fold(f64::MAX, f64::min);
            size - HOME * ((x - home.0).powi(2) + (y - home.1).powi(2)) / far
        };
        // (one hill: closed in on from both sides, along each row and over the rows)
        let top = |from: f64, half: f64, f: &dyn Fn(f64) -> f64| {
            let (mut lo, mut hi) = (from - half, from + half);
            for _ in 0..44 {
                let third = (hi - lo) / 3.0;
                if f(lo + third) < f(hi - third) { lo += third } else { hi -= third }
            }
            (lo + hi) / 2.0
        };
        let row = |y: f64| top(home.0, w, &|x| good(x, y));
        let y = top(home.1, h, &|y| good(row(y), y));
        (row(y) as f32, y as f32)
    }

    /// The rectangle kept: its middle and its scale.
    fn frame(&self) -> (P, f32) {
        let c = self.middle();
        (c, self.scale_at(c).max(0.02))
    }

    /// `ow` × `oh` pixels round `c`, `zoom` of the picture's pixels each; what is off the picture see-through if
    /// `clear`, else its edge.
    fn draw(&self, src: &RgbaImage, (ow, oh): (u32, u32), c: P, zoom: f32, clear: bool) -> RgbaImage {
        let mut out = RgbaImage::new(ow, oh);
        let size = (src.width() as usize, src.height() as usize);
        out.par_chunks_mut(ow as usize * 4).enumerate().for_each(|(y, row)| {
            for x in 0..ow as usize {
                let p = (c.0 + (x as f32 + 0.5 - ow as f32 / 2.0) * zoom, c.1 + (y as f32 + 0.5 - oh as f32 / 2.0) * zoom);
                let Some((u, v)) = self.source(p) else { continue };
                if clear && !((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)) {
                    continue;
                }
                row[x * 4..x * 4 + 4].copy_from_slice(&sample(src, size, u * self.w - 0.5, v * self.h - 0.5));
            }
        });
        out
    }
}

/// `src` (turned and flipped already) warped as `s` says, cut to what is all picture; `same_size`: in as many pixels as
/// `src`, however much is cut (a preview that keeps its size as a slider moves).
pub(crate) fn apply(src: &RgbaImage, s: &EditStack, same_size: bool) -> RgbaImage {
    let (w, h) = (src.width() as f32, src.height() as f32);
    let warp = Warp::new(s, w, h);
    let only_turned = s.tilt == (0.0, 0.0) && s.bend == 0.0 && s.free == [(0.0, 0.0); 4];
    let (c, scale) = if only_turned { ((0.0, 0.0), straighten_scale(w, h, s.straighten.clamp(-45.0, 45.0))) } else { warp.frame() };
    // (corners pulled out would make a picture of more pixels than there are)
    let out = if same_size { 1.0 } else { scale.min(1.0) };
    let size = (((w * out).floor() as u32).max(1), ((h * out).floor() as u32).max(1));
    warp.draw(src, size, c, scale / out, false)
}

/// The warped picture with everything round it, `ROOM` times as big as the picture, for pulling its corners: what is
/// off the picture is see-through.
pub fn whole(src: &RgbaImage, s: &EditStack) -> RgbaImage {
    let img = crate::geometry::upright(src, s);
    let (w, h) = (img.width() as f32, img.height() as f32);
    Warp::new(s, w, h).draw(&img, (img.width(), img.height()), (0.0, 0.0), ROOM, true)
}

/// Where the four corners and the kept rectangle (left, top, right, bottom) are in [`whole`]'s picture of a `w` × `h`
/// photo (turned already), as fractions of it.
pub fn in_whole(s: &EditStack, w: f32, h: f32) -> ([P; 4], (f32, f32, f32, f32)) {
    let warp = Warp::new(s, w, h);
    let at = |(x, y): P| (x / w / ROOM + 0.5, y / h / ROOM + 0.5);
    let (c, k) = warp.frame();
    let (a, b) = (at((c.0 - w * k / 2.0, c.1 - h * k / 2.0)), at((c.0 + w * k / 2.0, c.1 + h * k / 2.0)));
    (warp.quad.map(at), (a.0, a.1, b.0, b.1))
}

/// `s` with the corners in `which` pulled by (`dx`, `dy`), fractions of [`whole`]'s picture; unchanged if that would
/// fold it or take a corner out of sight.
pub fn pull(s: &EditStack, which: &[usize], dx: f32, dy: f32, w: f32, h: f32) -> EditStack {
    let mut n = s.clone();
    for &i in which {
        n.free[i].0 += dx * ROOM;
        n.free[i].1 += dy * ROOM;
    }
    let (plain, old) = (quad(&EditStack { free: [(0.0, 0.0); 4], ..s.clone() }, w, h), quad(s, w, h));
    let q = [0, 1, 2, 3].map(|i| (plain[i].0 + n.free[i].0 * w, plain[i].1 + n.free[i].1 * h));
    // (a corner that is out of sight already, by a turn, may still come back)
    let out = |p: P| (p.0.abs() / w).max(p.1.abs() / h);
    let seen = which.iter().all(|&i| out(q[i]) <= ROOM / 2.0 || out(q[i]) <= out(old[i]));
    if sound(&q, w, h) && seen { n } else { s.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;
    use image::Rgba;

    #[test]
    fn whole_number_sampling_is_the_same() {
        let src = RgbaImage::from_fn(9, 7, |x, y| Rgba([(x * 31 % 256) as u8, (y * 41 % 256) as u8, ((x * 67 + y * 91) % 256) as u8, (255 - x * y) as u8]));
        for i in 0..4000 {
            let (x, y) = ((i % 83) as f32 * 0.137 - 1.0, (i / 83) as f32 * 0.183 - 1.0);
            let (a, b) = (crate::geometry::bilinear(&src, x, y), sample(&src, (9, 7), x, y));
            assert!((0..4).all(|c| (a[c] - b[c] as f32).abs() <= 2.0), "{x} {y}: {a:?} {b:?}");
        }
    }

    fn all_picture(img: &RgbaImage) -> bool {
        img.pixels().all(|p| p[3] == 255)
    }

    /// What `apply` keeps, with what is off the picture see-through.
    fn kept(src: &RgbaImage, s: &EditStack) -> RgbaImage {
        let warp = Warp::new(s, src.width() as f32, src.height() as f32);
        let (c, k) = warp.frame();
        // (a hair inside: the edge itself is the picture's edge)
        warp.draw(src, (90, 60), c, k * src.width() as f32 / 90.0 * 0.995, true)
    }

    #[test]
    fn tilts_bends_and_pulls_leave_no_empty_edge() {
        let src = RgbaImage::from_pixel(300, 200, Rgba([200, 100, 50, 255]));
        for tilt in [(0.0, 0.0), (1.0, 0.0), (0.0, -1.0), (1.0, 1.0), (-0.6, 0.8)] {
            for bend in [-1.0, 0.0, 1.0] {
                for straighten in [0.0, -20.0, 45.0] {
                    for free in [[(0.0, 0.0); 4], [(0.1, 0.2), (0.1, 0.0), (-0.2, -0.1), (0.0, 0.0)]] {
                        let s = EditStack { tilt, bend, straighten, free, ..EditStack::default() };
                        assert!(all_picture(&kept(&src, &s)), "{tilt:?} {bend} {straighten} {free:?}");
                        let out = render(&src, &s, None);
                        assert!(out.width() > 40, "{tilt:?} {bend} {straighten} {free:?}: {}", out.width());
                        assert!((out.width() as f32 / out.height() as f32 - 1.5).abs() < 0.05);
                    }
                }
            }
        }
    }

    /// How unevenly the kept rectangle moves as a tool's slider goes through its values (pixels of a 1600 × 1200
    /// picture: the middle's, then the half width's), and the smallest scale kept on the way.
    fn unsteady(at: impl Fn(f32) -> EditStack) -> (f32, f32, f32) {
        let (w, h) = (1600.0, 1200.0);
        let f: Vec<_> = (-80..=80).map(|i| Warp::new(&at(i as f32 / 100.0), w, h).frame()).collect();
        let mut off = (0.0f32, 0.0f32);
        for v in f.windows(3) {
            let bend = |a: f32, b: f32, c: f32| (a - 2.0 * b + c).abs();
            off.0 = off.0.max(bend(v[0].0.0, v[1].0.0, v[2].0.0)).max(bend(v[0].0.1, v[1].0.1, v[2].0.1));
            off.1 = off.1.max(bend(v[0].1, v[1].1, v[2].1) * w / 2.0);
        }
        (off.0, off.1, f.iter().map(|f| f.1).fold(9.0, f32::min))
    }

    #[test]
    fn two_tools_together_move_the_picture_steadily() {
        let d = EditStack::default;
        let turned = EditStack { straighten: 10.0, ..d() };
        let tilted = EditStack { tilt: (0.4, 0.0), ..d() };
        let pulled = EditStack { free: [(0.1, 0.05), (0.0, 0.0), (0.0, -0.1), (0.0, 0.0)], ..d() };
        let bent = EditStack { bend: 0.5, ..d() };
        for (name, s) in [("plain", d()), ("turned", turned), ("tilted", tilted), ("pulled", pulled), ("bent", bent)] {
            for (tool, u) in [
                ("turn", unsteady(|v| EditStack { straighten: v * 45.0, ..s.clone() })),
                ("across", unsteady(|v| EditStack { tilt: (v, s.tilt.1), ..s.clone() })),
                ("down", unsteady(|v| EditStack { tilt: (s.tilt.0, v), ..s.clone() })),
                ("bend", unsteady(|v| EditStack { bend: v, ..s.clone() })),
                ("corner", unsteady(|v| EditStack { free: [s.free[0], (v * 0.3, v * 0.2), s.free[2], s.free[3]], ..s.clone() })),
            ] {
                // (a change of direction is a few pixels, once; a jump to another place was up to 290)
                assert!(u.0 < 16.0 && u.1 < 20.0, "{name} {tool}: {u:?}");
                assert!(u.2 > 0.54, "{name} {tool}: {u:?}");
            }
        }
    }

    #[test]
    fn turning_and_mirroring_take_the_warp_along() {
        let src = RgbaImage::from_fn(120, 80, |x, y| Rgba([(x * 2) as u8, (y * 3) as u8, 90, 255]));
        let s = EditStack {
            tilt: (0.5, -0.3),
            bend: 0.4,
            straighten: 8.0,
            free: [(0.05, 0.0), (0.0, 0.08), (0.0, 0.0), (-0.04, 0.02)],
            ..EditStack::default()
        };
        let off = |a: &RgbaImage, b: &RgbaImage| {
            assert!(a.width().abs_diff(b.width()) <= 1 && a.height().abs_diff(b.height()) <= 1, "{:?} {:?}", a.dimensions(), b.dimensions());
            let (x, y) = (a.width() / 4, a.height() / 3);
            (0..3).map(|i| (a.get_pixel(x, y)[i] as i32 - b.get_pixel(x, y)[i] as i32).abs()).max().unwrap()
        };
        let shown = render(&src, &s, None);
        let mut t = s.clone();
        t.turn();
        assert!(off(&image::imageops::rotate90(&shown), &render(&src, &t, None)) <= 8);
        let mut f = s.clone();
        f.mirror();
        assert!(off(&image::imageops::flip_horizontal(&shown), &render(&src, &f, None)) <= 8);
        let mut d = s.clone();
        d.mirror_down();
        assert!(off(&image::imageops::flip_vertical(&shown), &render(&src, &d, None)) <= 8);
        // a turned and cropped one too
        let mut d = t.clone();
        d.crop = Some(crate::Rect01 { x: 0.1, y: 0.2, w: 0.5, h: 0.4 });
        let cropped = render(&src, &d, None);
        d.mirror_down();
        assert!(off(&image::imageops::flip_vertical(&cropped), &render(&src, &d, None)) <= 8);
        // a mirrored picture turns the same way as any other
        let mirrored = render(&src, &f, None);
        f.turn();
        assert!(off(&image::imageops::rotate90(&mirrored), &render(&src, &f, None)) <= 8);
    }

    #[test]
    fn a_corner_cannot_fold_the_picture() {
        let s = EditStack::default();
        let pulled = pull(&s, &[0], 0.1, 0.1, 300.0, 200.0);
        assert!(pulled.free[0].0 > 0.1);
        assert_eq!(pull(&s, &[0], 0.6, 0.6, 300.0, 200.0), s);
    }
}
