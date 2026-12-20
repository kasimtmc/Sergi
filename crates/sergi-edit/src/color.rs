//! Light and color, per pixel (sRGB values as 0..=1); the filters are made of the same tools; then the vignette and
//! the sharpness, which look at the picture around a pixel.

use crate::grade::{Curves, Hsl};
use crate::{Adjust, Filter};
use image::RgbaImage;
use rayon::prelude::*;

fn luma(v: [f32; 3]) -> f32 {
    0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
}

/// What a filter does: tools, blacks lifted, sepia toned.
struct Look {
    adjust: Adjust,
    lift: f32,
    sepia: bool,
}

fn look(f: Filter) -> Look {
    let a = |exposure: f32, contrast: f32, saturation: f32, temperature: f32, highlights: f32, shadows: f32| Adjust {
        exposure,
        contrast,
        saturation,
        temperature,
        highlights,
        shadows,
        ..Adjust::default()
    };
    match f {
        Filter::Vivid => Look { adjust: a(0.0, 0.15, 0.35, 0.0, 0.0, 0.0), lift: 0.0, sepia: false },
        Filter::Warm => Look { adjust: a(0.0, 0.05, 0.1, 0.5, 0.0, 0.0), lift: 0.0, sepia: false },
        Filter::Cool => Look { adjust: a(0.0, 0.05, 0.0, -0.5, 0.0, 0.0), lift: 0.0, sepia: false },
        Filter::Mono => Look { adjust: a(0.0, 0.1, -1.0, 0.0, 0.0, 0.0), lift: 0.0, sepia: false },
        Filter::Sepia => Look { adjust: a(0.0, 0.0, -1.0, 0.0, 0.0, 0.0), lift: 0.03, sepia: true },
        Filter::Faded => Look { adjust: a(0.05, -0.3, -0.2, 0.0, 0.0, 0.0), lift: 0.1, sepia: false },
        Filter::Drama => Look { adjust: a(-0.05, 0.4, -0.2, 0.0, -0.3, 0.2), lift: 0.0, sepia: false },
        Filter::Film => Look { adjust: a(0.0, -0.05, -0.1, 0.15, -0.2, 0.2), lift: 0.05, sepia: false },
    }
}

fn tools(mut v: [f32; 3], a: &Adjust) -> [f32; 3] {
    if a.exposure != 0.0 {
        let k = 2f32.powf(a.exposure * 1.5);
        v = v.map(|c| c * k);
    }
    if a.brightness != 0.0 {
        let k = 2f32.powf(-a.brightness);
        v = v.map(|c| if c > 0.0 && c < 1.0 { c.powf(k) } else { c });
    }
    if a.lightness != 0.0 {
        let k = a.lightness * 0.5;
        v = v.map(|c| if k > 0.0 { c + (1.0 - c) * k } else { c * (1.0 + k) });
    }
    if a.whites != 0.0 || a.blacks != 0.0 {
        // (the ends of the range moved in or out, the other end staying)
        let (lo, hi) = (-a.blacks * 0.2, 1.0 - a.whites * 0.25);
        v = v.map(|c| (c - lo) / (hi - lo));
    }
    if a.temperature != 0.0 || a.tint != 0.0 {
        v[0] *= 1.0 + a.temperature * 0.15;
        v[2] *= 1.0 - a.temperature * 0.15;
        v[1] *= 1.0 - a.tint * 0.1;
    }
    if a.shadows != 0.0 || a.highlights != 0.0 {
        let l = luma(v).clamp(0.0, 1.0);
        let d = a.shadows * 0.4 * (1.0 - l).powi(2) + a.highlights * 0.4 * l.powi(2);
        v = v.map(|c| c + d);
    }
    if a.contrast != 0.0 {
        v = v.map(|c| (c - 0.5) * (1.0 + a.contrast) + 0.5);
    }
    if a.saturation != 0.0 {
        let l = luma(v);
        v = v.map(|c| l + (c - l) * (1.0 + a.saturation));
    }
    if a.vibrance != 0.0 {
        let l = luma(v);
        let spread = (v[0].max(v[1]).max(v[2]) - v[0].min(v[1]).min(v[2])).clamp(0.0, 1.0);
        let k = 1.0 + a.vibrance * (1.0 - spread);
        v = v.map(|c| l + (c - l) * k);
    }
    v
}

/// What goes on last: faded, then fewer tones.
fn finish(mut v: [f32; 3], a: &Adjust) -> [f32; 3] {
    if a.fade > 0.0 {
        let l = luma(v);
        v = v.map(|c| (c + (l - c) * a.fade * 0.3) * (1.0 - a.fade * 0.25) + a.fade * 0.2);
    }
    if a.posterize > 0.0 {
        // (24 steps down to 3)
        let n = (24.0 * (1.0f32 / 8.0).powf(a.posterize)).round() - 1.0;
        v = v.map(|c| (c.clamp(0.0, 1.0) * n).round() / n);
    }
    v
}

fn filtered(v: [f32; 3], look: &Look) -> [f32; 3] {
    let mut o = tools(v, &look.adjust);
    if look.sepia {
        let l = luma(o);
        o = [l * 1.07 + 0.05, l * 0.95 + 0.02, l * 0.75];
    }
    if look.lift != 0.0 {
        o = o.map(|c| c * (1.0 - look.lift) + look.lift);
    }
    o
}

/// The per-pixel tools and the filter (blended by `strength`).
pub fn apply_color(img: &mut RgbaImage, a: &Adjust, filter: Option<(Filter, f32)>) {
    grade(img, a, &Curves::default(), &Hsl::default(), filter)
}

/// [`apply_color`] with the colours' own changes and the curves between the tools and the filter.
pub(crate) fn grade(img: &mut RgbaImage, a: &Adjust, curves: &Curves, hsl: &Hsl, filter: Option<(Filter, f32)>) {
    let (tables, hsl) = (curves.tables(), (!hsl.is_identity()).then_some(hsl));
    let look = filter.map(|(f, s)| (look(f), s.clamp(0.0, 1.0)));
    let plain = a.per_pixel();
    if plain.is_identity() && look.is_none() && tables.is_none() && hsl.is_none() {
        return;
    }
    img.par_chunks_mut(4).for_each(|p| {
        let mut v = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
        v = tools(v, &plain);
        if let Some(h) = hsl {
            v = h.apply(v);
        }
        if let Some(t) = &tables {
            v = t.apply(v);
        }
        if let Some((look, s)) = &look {
            let f = filtered(v.map(|c| c.clamp(0.0, 1.0)), look);
            v = [0, 1, 2].map(|i| v[i] * (1.0 - s) + f[i] * s);
        }
        v = finish(v, &plain);
        for i in 0..3 {
            p[i] = (v[i] * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    });
}

pub fn apply_vignette(img: &mut RgbaImage, amount: f32) {
    if amount == 0.0 {
        return;
    }
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let corner = (cx * cx + cy * cy).sqrt();
    let width = img.width() as usize;
    img.par_chunks_mut(width * 4).enumerate().for_each(|(y, row)| {
        for x in 0..width {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let d = ((dx * dx + dy * dy).sqrt() / corner).clamp(0.0, 1.0);
            let t = ((d - 0.3) / 0.7).clamp(0.0, 1.0);
            let edge = t * t * (3.0 - 2.0 * t);
            let k = if amount > 0.0 { 1.0 - amount * 0.6 * edge } else { 1.0 - amount * 0.4 * edge };
            for i in 0..3 {
                let p = &mut row[x * 4 + i];
                *p = (*p as f32 * k).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}

/// Unsharp mask over a 3 × 3 box (negative: a soft blur).
pub fn apply_sharpness(img: &mut RgbaImage, amount: f32) {
    if amount == 0.0 {
        return;
    }
    let src = img.clone();
    let (w, h) = (img.width() as i32, img.height() as i32);
    let k = if amount > 0.0 { amount * 1.5 } else { amount };
    img.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        let y = y as i32;
        for x in 0..w {
            for i in 0..3 {
                let mut sum = 0.0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        sum += src.get_pixel((x + dx).clamp(0, w - 1) as u32, (y + dy).clamp(0, h - 1) as u32)[i] as f32;
                    }
                }
                let blur = sum / 9.0;
                let v = src.get_pixel(x as u32, y as u32)[i] as f32;
                row[x as usize * 4 + i] = (v + k * (v - blur)).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}
