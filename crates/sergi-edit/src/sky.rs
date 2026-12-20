//! Sky replacement: skies painted here (no picture files: gradients, a sun's glow, clouds of noise, stars), and a
//! photo's sky (by its mask) replaced with one, the rest of the photo taking a little of the new sky's light.

use image::{GrayImage, Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sky {
    Clear,
    Clouds,
    Golden,
    Sunset,
    Dusk,
    Night,
}

impl Sky {
    pub const ALL: [Sky; 6] = [Sky::Clear, Sky::Clouds, Sky::Golden, Sky::Sunset, Sky::Dusk, Sky::Night];
}

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut k = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    k ^= k >> 13;
    k = k.wrapping_mul(0x5bd1_e995);
    k ^= k >> 15;
    (k & 0xFFFF) as f32 / 65535.0
}

/// Smooth value noise (0..1) of a few octaves.
fn fbm(x: f32, y: f32) -> f32 {
    let (mut sum, mut amp, mut f, mut total) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..5 {
        let (px, py) = (x * f, y * f);
        let (x0, y0) = (px.floor() as i32, py.floor() as i32);
        let (tx, ty) = (px - x0 as f32, py - y0 as f32);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let v = |dx: i32, dy: i32| hash(x0 + dx, y0 + dy, o);
        let top = v(0, 0) + (v(1, 0) - v(0, 0)) * sx;
        let bottom = v(0, 1) + (v(1, 1) - v(0, 1)) * sx;
        sum += (top + (bottom - top) * sy) * amp;
        total += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / total
}

/// The sky painted at `w` × `h`.
pub fn paint(sky: Sky, w: u32, h: u32) -> RgbaImage {
    // (its colours from the top to the horizon, and a sun's glow low in the middle)
    let (top, middle, horizon, glow): (Rgb, Rgb, Rgb, Rgb) = match sky {
        Sky::Clear | Sky::Clouds => ([40.0, 100.0, 200.0], [90.0, 150.0, 225.0], [175.0, 208.0, 238.0], [0.0; 3]),
        Sky::Golden => ([70.0, 110.0, 180.0], [190.0, 170.0, 160.0], [250.0, 200.0, 130.0], [60.0, 40.0, 0.0]),
        Sky::Sunset => ([55.0, 55.0, 125.0], [200.0, 95.0, 100.0], [250.0, 150.0, 70.0], [50.0, 30.0, 0.0]),
        Sky::Dusk => ([18.0, 24.0, 68.0], [80.0, 60.0, 120.0], [185.0, 110.0, 140.0], [20.0, 10.0, 10.0]),
        Sky::Night => ([4.0, 7.0, 24.0], [10.0, 16.0, 45.0], [26.0, 36.0, 72.0], [0.0; 3]),
    };
    let (fw, fh) = (w.max(1) as f32, h.max(1) as f32);
    RgbaImage::from_fn(w, h, |x, y| {
        let (u, t) = (x as f32 / fw, y as f32 / fh);
        let mut c = if t < 0.55 { mix(top, middle, (t / 0.55).powf(0.9)) } else { mix(middle, horizon, (t - 0.55) / 0.45) };
        // the glow, round a point just under the horizon's middle
        let d = ((u - 0.5) * fw / fh).hypot(t - 1.05);
        let g = (1.0 - d / 0.6).max(0.0).powi(2);
        for k in 0..3 {
            c[k] += glow[k] * g;
        }
        match sky {
            Sky::Clouds => {
                let n = fbm(u * 4.0 * fw / fh, t * 6.0);
                // (flatter near the horizon, as clouds seen from below)
                let cover = ((n - 0.45) / 0.25).clamp(0.0, 1.0) * (1.0 - 0.4 * t);
                c = mix(c, [246.0, 247.0, 250.0], cover * 0.9);
            }
            Sky::Night => {
                let s = hash(x as i32, y as i32, 99);
                if s > 0.9975 {
                    let b = 120.0 + 135.0 * (s - 0.9975) / 0.0025;
                    c = [b, b, b.min(255.0)];
                }
            }
            _ => {}
        }
        Rgba([c[0].round().clamp(0.0, 255.0) as u8, c[1].round().clamp(0.0, 255.0) as u8, c[2].round().clamp(0.0, 255.0) as u8, 255])
    })
}

/// `img` with its sky (`mask`: 255 sky, the image's size) replaced by `sky` (fitted to cover the sky's part of the
/// picture: from the top to its lowest sky), the rest lit a little like it. No sky in the mask: as it was.
pub fn replace(img: &RgbaImage, mask: &GrayImage, sky: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let lowest = mask.enumerate_pixels().filter(|(_, _, p)| p[0] > 128).map(|(_, y, _)| y).max();
    let (Some(lowest), true) = (lowest, mask.dimensions() == (w, h) && sky.width() > 0 && sky.height() > 0) else {
        return img.clone();
    };
    // the sky covering the top of the picture down to its lowest sky, its horizon there
    let hs = lowest + 1;
    let fitted = if sky.dimensions() == (w, hs) {
        sky.clone()
    } else {
        let k = (w as f32 / sky.width() as f32).max(hs as f32 / sky.height() as f32);
        let (rw, rh) = (((sky.width() as f32 * k).ceil() as u32).max(w), ((sky.height() as f32 * k).ceil() as u32).max(hs));
        let big = image::imageops::resize(sky, rw, rh, image::imageops::FilterType::Triangle);
        image::imageops::crop_imm(&big, (rw - w) / 2, rh - hs, w, hs).to_image()
    };
    // the light: the new sky's near the horizon against the old sky's, a quarter of the way
    let mut old = [0f32; 3];
    let mut n = 0f32;
    for (p, m) in img.pixels().zip(mask.pixels()) {
        if m[0] > 128 {
            for c in 0..3 {
                old[c] += p[c] as f32;
            }
            n += 1.0;
        }
    }
    let mut new = [0f32; 3];
    let mut k = 0f32;
    for (_, y, p) in fitted.enumerate_pixels() {
        if y >= hs * 2 / 3 {
            for c in 0..3 {
                new[c] += p[c] as f32;
            }
            k += 1.0;
        }
    }
    let light: Rgb = std::array::from_fn(|c| {
        let ratio = (new[c] / k.max(1.0) + 1.0) / (old[c] / n.max(1.0) + 1.0);
        1.0 + (ratio.clamp(0.6, 1.6) - 1.0) * 0.25
    });
    let mut out = img.clone();
    for (x, y, p) in out.enumerate_pixels_mut() {
        let a = mask.get_pixel(x, y)[0] as f32 / 255.0;
        let s = if y < hs { *fitted.get_pixel(x, y) } else { *p };
        for c in 0..3 {
            let lit = p[c] as f32 * light[c];
            p[c] = (s[c] as f32 * a + lit * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn mean(img: &RgbaImage, rows: std::ops::Range<u32>) -> [f32; 3] {
        let mut s = [0f32; 3];
        let mut n = 0.0;
        for (_, y, p) in img.enumerate_pixels() {
            if rows.contains(&y) {
                for c in 0..3 {
                    s[c] += p[c] as f32;
                }
                n += 1.0;
            }
        }
        s.map(|v| v / n)
    }

    #[test]
    fn the_painted_skies_look_as_they_are_named() {
        let clear = paint(Sky::Clear, 200, 100);
        assert_eq!(clear.dimensions(), (200, 100));
        let top = mean(&clear, 0..20);
        assert!(top[2] > top[0] + 60.0, "{top:?}");
        // lighter at the horizon
        assert!(mean(&clear, 80..100).iter().sum::<f32>() > top.iter().sum::<f32>());
        let sunset = paint(Sky::Sunset, 200, 100);
        let low = mean(&sunset, 80..100);
        assert!(low[0] > low[2] + 40.0, "{low:?}");
        let night = paint(Sky::Night, 200, 100);
        assert!(mean(&night, 0..100).iter().sum::<f32>() / 3.0 < 60.0);
        // clouds: not one smooth gradient (rows vary along themselves)
        let clouds = paint(Sky::Clouds, 200, 100);
        let row: Vec<u8> = (0..200).map(|x| clouds.get_pixel(x, 30)[0]).collect();
        assert!(row.iter().max().unwrap() - row.iter().min().unwrap() > 30);
    }

    #[test]
    fn the_sky_is_replaced_and_the_ground_takes_its_light() {
        let img = RgbaImage::from_fn(200, 200, |_, y| if y < 100 { Rgba([200, 210, 220, 255]) } else { Rgba([100, 110, 90, 255]) });
        let mask = GrayImage::from_fn(200, 200, |_, y| Luma([if y < 100 { 255 } else { 0 }]));
        // a sky the size of the sky's part: put there as it is
        let sunset = paint(Sky::Sunset, 200, 100);
        let out = replace(&img, &mask, &sunset);
        for (x, y) in [(0, 0), (120, 50), (199, 99)] {
            assert_eq!(out.get_pixel(x, y), sunset.get_pixel(x, y));
        }
        // the ground warmer under a sunset than under a clear sky
        let clear = replace(&img, &mask, &paint(Sky::Clear, 200, 100));
        let (warm, cool) = (mean(&out, 120..200), mean(&clear, 120..200));
        assert!(warm[0] - warm[2] > cool[0] - cool[2] + 5.0, "{warm:?} {cool:?}");
        // and still the ground (only a little of the light)
        assert!((warm[1] - 110.0).abs() < 25.0, "{warm:?}");
        // no sky: as it was
        let none = GrayImage::new(200, 200);
        assert_eq!(replace(&img, &none, &sunset), img);
    }
}
