//! Turning, flipping and cropping (between them the straightening and the other warps, `warp.rs`).

use crate::{EditStack, Rect01};
use image::{RgbaImage, imageops};
use std::borrow::Cow;

/// The scale of the biggest rectangle of a w × h picture's shape inside it turned by `degrees`.
pub fn straighten_scale(w: f32, h: f32, degrees: f32) -> f32 {
    let t = degrees.abs().to_radians();
    let (c, s) = (t.cos(), t.sin());
    (w / (w * c + h * s)).min(h / (w * s + h * c))
}

pub(crate) fn bilinear(src: &RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (src.width() as i32, src.height() as i32);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |xi: i32, yi: i32| src.get_pixel(xi.clamp(0, w - 1) as u32, yi.clamp(0, h - 1) as u32).0;
    let (a, b, c, d) = (at(x0 as i32, y0 as i32), at(x0 as i32 + 1, y0 as i32), at(x0 as i32, y0 as i32 + 1), at(x0 as i32 + 1, y0 as i32 + 1));
    let mut out = [0.0; 4];
    for i in 0..4 {
        let top = a[i] as f32 * (1.0 - fx) + b[i] as f32 * fx;
        let bottom = c[i] as f32 * (1.0 - fx) + d[i] as f32 * fx;
        out[i] = top * (1.0 - fy) + bottom * fy;
    }
    out
}

/// [`bilinear`] for whole pictures: the same to within a step or two, in whole numbers (256ths of a pixel, two channels
/// at a time).
#[inline]
pub(crate) fn sample(src: &[u8], (w, h): (usize, usize), x: f32, y: f32) -> [u8; 4] {
    let x = (x.max(0.0) * 256.0 + 0.5) as usize;
    let y = (y.max(0.0) * 256.0 + 0.5) as usize;
    let (x0, y0) = ((x >> 8).min(w - 1), (y >> 8).min(h - 1));
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = ((x & 255) as u32, (y & 255) as u32);
    let at = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        let p: &[u8; 4] = src[i..i + 4].try_into().unwrap();
        u32::from_le_bytes(*p)
    };
    const TWO: u32 = 0x00FF_00FF;
    let mix = |a: u32, b: u32, f: u32| {
        let low = (((a & TWO) * (256 - f) + (b & TWO) * f + 0x0080_0080) >> 8) & TWO;
        let high = (((a >> 8) & TWO) * (256 - f) + ((b >> 8) & TWO) * f + 0x0080_0080) & !TWO;
        low | high
    };
    mix(mix(at(x0, y0), at(x1, y0), fx), mix(at(x0, y1), at(x1, y1), fx), fy).to_le_bytes()
}

fn crop(src: &RgbaImage, r: Rect01) -> RgbaImage {
    let (w, h) = (src.width() as f32, src.height() as f32);
    let x = (r.x.clamp(0.0, 1.0) * w).round() as u32;
    let y = (r.y.clamp(0.0, 1.0) * h).round() as u32;
    let cw = ((r.w.clamp(0.0, 1.0) * w).round() as u32).clamp(1, src.width() - x.min(src.width() - 1));
    let ch = ((r.h.clamp(0.0, 1.0) * h).round() as u32).clamp(1, src.height() - y.min(src.height() - 1));
    imageops::crop_imm(src, x.min(src.width() - 1), y.min(src.height() - 1), cw, ch).to_image()
}

/// `src` with its quarter turns and flip.
pub(crate) fn upright<'a>(src: &'a RgbaImage, stack: &EditStack) -> Cow<'a, RgbaImage> {
    if stack.quarter_turns % 4 == 0 && !stack.flip_h {
        return Cow::Borrowed(src);
    }
    let mut img = match stack.quarter_turns % 4 {
        1 => imageops::rotate90(src),
        2 => imageops::rotate180(src),
        3 => imageops::rotate270(src),
        _ => src.clone(),
    };
    if stack.flip_h {
        imageops::flip_horizontal_in_place(&mut img);
    }
    Cow::Owned(img)
}

pub fn apply(src: &RgbaImage, stack: &EditStack, same_size: bool) -> RgbaImage {
    let mut img = upright(src, stack);
    if stack.has_warp() {
        img = Cow::Owned(crate::warp::apply(&img, stack, same_size));
    }
    match stack.crop {
        Some(r) => crop(&img, r),
        None => img.into_owned(),
    }
}
