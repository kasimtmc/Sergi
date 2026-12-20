//! Portrait blur: what is behind the subject (where its matte is dark) blurred, the subject kept sharp. The blur is
//! weighted by the background alone (a normalized convolution), so the subject's colours don't bleed into it as a
//! halo; it is made at a quarter of the size, so a large photo stays quick.

use image::{GrayImage, RgbaImage};

/// `img` with what `matte` (the subject: 255, the rest: 0, the image's size) leaves out blurred by `strength`
/// (0..1: a radius up to about 3 % of the picture's longer side).
pub fn blur_behind(img: &RgbaImage, matte: &GrayImage, strength: f32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if strength <= 0.0 || matte.dimensions() != (w, h) || w == 0 || h == 0 {
        return img.clone();
    }
    // the background's colours weighted by how much background each pixel is, and those weights, at a quarter size
    const K: u32 = 4;
    let (sw, sh) = (w.div_ceil(K), h.div_ceil(K));
    let mut planes = vec![[0f32; 4]; (sw * sh) as usize];
    let mut counts = vec![0f32; (sw * sh) as usize];
    for (x, y, p) in img.enumerate_pixels() {
        let b = 1.0 - matte.get_pixel(x, y)[0] as f32 / 255.0;
        let i = ((y / K) * sw + x / K) as usize;
        let c = &mut planes[i];
        c[0] += p[0] as f32 * b;
        c[1] += p[1] as f32 * b;
        c[2] += p[2] as f32 * b;
        c[3] += b;
        counts[i] += 1.0;
    }
    for (c, n) in planes.iter_mut().zip(&counts) {
        for v in c.iter_mut() {
            *v /= n.max(1.0);
        }
    }
    // blurred (a Gaussian, one way then the other)
    let sigma = (strength.clamp(0.0, 1.0) * 0.03 * w.max(h) as f32 / 2.0 / K as f32).max(0.5);
    let r = (sigma * 3.0).ceil() as i32;
    let kernel: Vec<f32> = (-r..=r).map(|d| (-(d * d) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let pass = |src: &[[f32; 4]], horizontal: bool| -> Vec<[f32; 4]> {
        let mut out = vec![[0f32; 4]; src.len()];
        for y in 0..sh as i32 {
            for x in 0..sw as i32 {
                let mut acc = [0f32; 4];
                let mut total = 0.0;
                for (k, wt) in kernel.iter().enumerate() {
                    let d = k as i32 - r;
                    let (xx, yy) = if horizontal { (x + d, y) } else { (x, y + d) };
                    if xx < 0 || yy < 0 || xx >= sw as i32 || yy >= sh as i32 {
                        continue;
                    }
                    let v = src[(yy as u32 * sw + xx as u32) as usize];
                    for c in 0..4 {
                        acc[c] += v[c] * wt;
                    }
                    total += wt;
                }
                for c in acc.iter_mut() {
                    *c /= total;
                }
                out[(y as u32 * sw + x as u32) as usize] = acc;
            }
        }
        out
    };
    let blurred = pass(&pass(&planes, true), false);
    // back at full size: the subject as it was, the background from the blurred colours (divided by their weights)
    let sample = |fx: f32, fy: f32| -> [f32; 4] {
        let (fx, fy) = ((fx - 0.5).clamp(0.0, (sw - 1) as f32), (fy - 0.5).clamp(0.0, (sh - 1) as f32));
        let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let at = |x: u32, y: u32| blurred[(y * sw + x) as usize];
        let mut out = [0f32; 4];
        for c in 0..4 {
            let top = at(x0, y0)[c] * (1.0 - tx) + at(x1, y0)[c] * tx;
            let bottom = at(x0, y1)[c] * (1.0 - tx) + at(x1, y1)[c] * tx;
            out[c] = top * (1.0 - ty) + bottom * ty;
        }
        out
    };
    let mut out = img.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        let a = matte.get_pixel(x, y)[0] as f32 / 255.0;
        if a >= 1.0 {
            continue;
        }
        let v = sample((x as f32 + 0.5) / K as f32, (y as f32 + 0.5) / K as f32);
        if v[3] < 1e-3 {
            continue; // (no background near: as it was)
        }
        for c in 0..3 {
            let bg = v[c] / v[3];
            p[c] = (p[c] as f32 * a + bg * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Luma, Rgba};

    fn checks() -> RgbaImage {
        RgbaImage::from_fn(400, 200, |x, y| if (x / 4 + y / 4) % 2 == 0 { Rgba([250, 250, 250, 255]) } else { Rgba([10, 10, 10, 255]) })
    }

    fn spread(img: &RgbaImage, xs: std::ops::Range<u32>) -> f32 {
        let v: Vec<f32> = img.enumerate_pixels().filter(|(x, y, _)| xs.contains(x) && (40..160).contains(y)).map(|(_, _, p)| p[0] as f32).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn the_subject_stays_sharp_and_the_background_is_blurred() {
        let img = checks();
        // the subject: the left half
        let matte = GrayImage::from_fn(400, 200, |x, _| Luma([if x < 200 { 255 } else { 0 }]));
        let out = blur_behind(&img, &matte, 1.0);
        assert_eq!(out.dimensions(), img.dimensions());
        // (well inside each half)
        for (x, y) in [(20, 20), (150, 100), (199, 199)] {
            assert_eq!(out.get_pixel(x, y), img.get_pixel(x, y));
        }
        assert!(spread(&out, 260..400) < spread(&img, 260..400) * 0.2, "{} {}", spread(&out, 260..400), spread(&img, 260..400));
        // none of it: as it was
        assert_eq!(blur_behind(&img, &matte, 0.0), img);
    }

    #[test]
    fn a_bright_subject_does_not_glow_into_the_background() {
        // a white subject on a black background
        let img = RgbaImage::from_fn(400, 200, |x, _| if x < 200 { Rgba([255, 255, 255, 255]) } else { Rgba([0, 0, 0, 255]) });
        let matte = GrayImage::from_fn(400, 200, |x, _| Luma([if x < 200 { 255 } else { 0 }]));
        let out = blur_behind(&img, &matte, 1.0);
        // just past the subject's edge the background stays dark
        assert!(out.get_pixel(206, 100)[0] < 20, "{:?}", out.get_pixel(206, 100));
    }
}
