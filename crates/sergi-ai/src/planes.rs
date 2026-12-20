//! A picture as the models take it: colour planes of f32 (`[c][y][x]`), and back; resizing that keeps the alpha.

use image::{GrayImage, ImageBuffer, Luma, RgbaImage, imageops};

/// The RGB planes of `img`, each value times `scale` (1/255: 0..1; 1: 0..255).
pub fn rgb_planes(img: &RgbaImage, scale: f32) -> Vec<f32> {
    let plane = (img.width() * img.height()) as usize;
    let mut out = vec![0f32; 3 * plane];
    for (i, p) in img.pixels().enumerate() {
        for c in 0..3 {
            out[c * plane + i] = p[c] as f32 * scale;
        }
    }
    out
}

/// A `w` × `h` picture from RGB planes (each value times `scale` to 0..255), its alpha `alpha`'s (or opaque).
pub fn from_rgb_planes(planes: &[f32], w: u32, h: u32, scale: f32, alpha: Option<&GrayImage>) -> RgbaImage {
    let plane = (w * h) as usize;
    RgbaImage::from_fn(w, h, |x, y| {
        let i = (y * w + x) as usize;
        let v = |c: usize| (planes[c * plane + i] * scale).round().clamp(0.0, 255.0) as u8;
        image::Rgba([v(0), v(1), v(2), alpha.map_or(255, |a| a.get_pixel(x, y)[0])])
    })
}

/// The picture's alpha.
pub fn alpha(img: &RgbaImage) -> GrayImage {
    GrayImage::from_fn(img.width(), img.height(), |x, y| Luma([img.get_pixel(x, y)[3]]))
}

/// The size with the longer side at most `max` (never bigger), each side a multiple of `of` (at least `of`).
pub fn fit(w: u32, h: u32, max: u32, of: u32) -> (u32, u32) {
    let s = (max as f32 / w.max(h) as f32).min(1.0);
    let r = |v: u32| (((v as f32 * s) / of as f32).round() as u32).max(1) * of;
    (r(w), r(h))
}

/// `img` at `w` × `h` (a smooth filter: these are photos).
pub fn resized(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    if img.dimensions() == (w, h) { img.clone() } else { imageops::resize(img, w, h, imageops::FilterType::CatmullRom) }
}

/// `img`'s colours brought back to `w` × `h` with `original`'s alpha (resized as needed).
pub fn to_size_with_alpha(img: &RgbaImage, original: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut out = resized(img, w, h);
    let a = alpha(original);
    let a = if a.dimensions() == (w, h) { a } else { imageops::resize(&a, w, h, imageops::FilterType::Triangle) };
    for (p, m) in out.pixels_mut().zip(a.pixels()) {
        p[3] = m[0];
    }
    out
}

/// A plane of f32 at `w` × `h` (bilinear). (The image crate clamps f32 pixels to 0..1 as it resizes: the values are
/// brought into that range and back.)
pub fn resize_plane(plane: &[f32], pw: u32, ph: u32, w: u32, h: u32) -> Vec<f32> {
    let (lo, hi) = plane.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let span = (hi - lo).max(1e-6);
    let unit: Vec<f32> = plane.iter().map(|v| (v - lo) / span).collect();
    let buf: ImageBuffer<Luma<f32>, Vec<f32>> = ImageBuffer::from_raw(pw, ph, unit).expect("plane size");
    imageops::resize(&buf, w, h, imageops::FilterType::Triangle).into_raw().into_iter().map(|v| lo + v * span).collect()
}

// ---- CIE Lab (sRGB, D65) ---------------------------------------------------------------------------------------

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

const WHITE: [f32; 3] = [0.950_47, 1.0, 1.088_83];

/// sRGB (0..1) to Lab.
pub fn rgb_to_lab(r: f32, g: f32, b: f32) -> [f32; 3] {
    let (r, g, b) = (to_linear(r), to_linear(g), to_linear(b));
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / WHITE[0];
    let y = (0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b) / WHITE[1];
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / WHITE[2];
    let f = |t: f32| if t > 0.008_856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Lab to sRGB (0..1, clamped).
pub fn lab_to_rgb(l: f32, a: f32, b: f32) -> [f32; 3] {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let inv = |t: f32| if t > 0.206_893 { t * t * t } else { (t - 16.0 / 116.0) / 7.787 };
    let (x, y, z) = (inv(fx) * WHITE[0], inv(fy) * WHITE[1], inv(fz) * WHITE[2]);
    let r = 3.240_454_2 * x - 1.537_138_5 * y - 0.498_531_4 * z;
    let g = -0.969_266 * x + 1.876_010_8 * y + 0.041_556 * z;
    let bl = 0.055_643_4 * x - 0.204_025_9 * y + 1.057_225_2 * z;
    [to_srgb(r.max(0.0)).clamp(0.0, 1.0), to_srgb(g.max(0.0)).clamp(0.0, 1.0), to_srgb(bl.max(0.0)).clamp(0.0, 1.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lab_round_trip() {
        for (r, g, b) in [(0.2, 0.5, 0.9), (1.0, 1.0, 1.0), (0.0, 0.0, 0.0), (0.8, 0.1, 0.3)] {
            let [l, a, bb] = rgb_to_lab(r, g, b);
            let [r2, g2, b2] = lab_to_rgb(l, a, bb);
            assert!((r - r2).abs() < 0.01 && (g - g2).abs() < 0.01 && (b - b2).abs() < 0.01, "{r} {g} {b}");
        }
        assert!((rgb_to_lab(1.0, 1.0, 1.0)[0] - 100.0).abs() < 0.1);
    }

    #[test]
    fn resize_plane_keeps_values_outside_0_1() {
        let p = resize_plane(&[-50.0, 80.0, -50.0, 80.0], 2, 2, 4, 4);
        assert!(p.iter().any(|v| *v < -40.0) && p.iter().any(|v| *v > 70.0), "{p:?}");
    }

    #[test]
    fn fit_keeps_shape_and_multiples() {
        assert_eq!(fit(4000, 3000, 1024, 8), (1024, 768));
        assert_eq!(fit(300, 200, 1024, 4), (300, 200));
    }
}
