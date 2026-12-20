//! The tools that look round a pixel or at where it is: clarity, noise taken away, sketch, colour fringes, grain and
//! noise. Their sizes are fractions of the picture, so the preview and the saved photo look the same.

use crate::Adjust;
use crate::geometry::bilinear;
use image::{RgbaImage, imageops};
use rayon::prelude::*;

/// A blurred copy, kept small (what is blurred needs few pixels): read at the full picture's points.
struct Soft {
    img: RgbaImage,
    k: (f32, f32),
}

impl Soft {
    /// Blurred by `by` of the longer side, kept `side` pixels long at most.
    fn new(src: &RgbaImage, by: f32, side: u32) -> Soft {
        let (w, h) = src.dimensions();
        let long = w.max(h);
        let small = if long > side {
            let s = side as f32 / long as f32;
            imageops::thumbnail(src, ((w as f32 * s) as u32).max(1), ((h as f32 * s) as u32).max(1))
        } else {
            src.clone()
        };
        let sigma = (by * small.width().max(small.height()) as f32).max(0.5);
        let img = imageops::fast_blur(&small, sigma);
        let k = (img.width() as f32 / w as f32, img.height() as f32 / h as f32);
        Soft { img, k }
    }

    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let p = bilinear(&self.img, (x as f32 + 0.5) * self.k.0 - 0.5, (y as f32 + 0.5) * self.k.1 - 0.5);
        [p[0], p[1], p[2]]
    }
}

fn luma(v: [f32; 3]) -> f32 {
    0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
}

/// Every pixel's colour (0..=255) changed by `f(x, y, colour)`.
fn each(img: &mut RgbaImage, f: impl Fn(usize, usize, [f32; 3]) -> [f32; 3] + Sync) {
    let w = img.width() as usize;
    img.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let v = f(x, y, [p[0] as f32, p[1] as f32, p[2] as f32]);
            for i in 0..3 {
                p[i] = v[i].round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}

/// −1..=1, the same for the same place.
fn random(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// [`random`] flowing from cell to cell.
fn flowing(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |dx: i32, dy: i32| random(x0 as i32 + dx, y0 as i32 + dy, seed);
    (at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy) + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy
}

/// Noise taken away: flat places pulled to their blur, edges kept. (Before the colours: they would make it stronger.)
pub fn denoise(img: &mut RgbaImage, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let soft = Soft::new(img, 0.0011, 1600);
    let reach = 8.0 + 26.0 * amount;
    each(img, |x, y, v| {
        let q = soft.at(x, y);
        let diff = (0..3).map(|i| (v[i] - q[i]).abs()).fold(0.0, f32::max);
        let a = (-(diff / reach).powi(2)).exp() * amount.min(1.0).sqrt();
        [0, 1, 2].map(|i| v[i] + (q[i] - v[i]) * a)
    });
}

/// The rest, in the order they are laid on.
pub fn apply(img: &mut RgbaImage, a: &Adjust) {
    let long = img.width().max(img.height()) as f32;
    if a.clarity != 0.0 {
        let soft = Soft::new(img, 0.02, 600);
        each(img, |x, y, v| {
            let l = luma(v);
            // (most in the middle tones: no grey whites or blacks)
            let mid = 1.0 - (l / 127.5 - 1.0).powi(2);
            let d = (l - luma(soft.at(x, y))) * a.clarity * 0.8 * mid;
            v.map(|c| c + d)
        });
    }
    if a.sketch > 0.0 {
        let soft = Soft::new(img, 0.004, 1600);
        each(img, |x, y, v| {
            let line = ((luma(v) + 4.0) / (luma(soft.at(x, y)) + 4.0)).min(1.0).powi(4) * 255.0;
            v.map(|c| c + (line - c) * a.sketch)
        });
    }
    if a.dispersion > 0.0 {
        let src = img.clone();
        let (cx, cy) = (img.width() as f32 / 2.0, img.height() as f32 / 2.0);
        let k = a.dispersion * 0.015;
        each(img, |x, y, v| {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let at = |s: f32| bilinear(&src, cx + dx * s - 0.5, cy + dy * s - 0.5);
            [at(1.0 - k)[0], v[1], at(1.0 + k)[2]]
        });
    }
    if a.grain > 0.0 {
        let cell = (long / 1100.0).max(1.0);
        each(img, |x, y, v| {
            let l = luma(v) / 255.0;
            let d = flowing(x as f32 / cell, y as f32 / cell, 7) * a.grain * 70.0 * (0.35 + 2.6 * l * (1.0 - l)).min(1.0);
            v.map(|c| c + d)
        });
    }
    if a.noise > 0.0 {
        let cell = (long / 1600.0).max(1.0);
        each(img, |x, y, v| {
            let (cx, cy) = ((x as f32 / cell) as i32, (y as f32 / cell) as i32);
            [0, 1, 2].map(|i| v[i] + random(cx, cy, i as u32 + 1) * a.noise * 70.0)
        });
    }
}
