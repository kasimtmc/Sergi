//! Object removal: big-lama fills what the mask covers. It runs on the region around the mask (twice its size, at
//! least 256 px, within the picture), its shape kept, scaled so the hole is about HOLE_SIDE px long in the model
//! (the model's longer side within 384 to 1024 px). Only the mask's pixels are put back: the rest is untouched.
//!
//! Why by the hole: LaMa sees the hole's surroundings at the scale it was trained on (holes of a few hundred px).
//! Tried on 2026-12-07 with a toy car covering 40 % of the picture: at 1024 the fill was a grey haze, at 384 it
//! rebuilt the chair and the table's wood behind it. A big hole is so filled at a low size and scaled up, so the
//! fine detail the scaling loses (grain, fibres) is put back from the picture's own detail around the hole.
//! On a plain ground (an illustration, a wall, a sky) the fill's broad tone is taken from the ground around: LaMa's
//! own came out a few shades off in blotches there, a patch the object's shape (2026-12-07, an icon on a cream card).
//!
//! (A second pass, cell by cell at a higher resolution, was tried on 2026-12-07 with the fixed-512 LaMa and made it
//! worse — each cell is redrawn on its own, the cells don't match.)

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::{GrayImage, Luma, RgbaImage, imageops};
use ort::value::Tensor;

/// The model's longer side within these.
const MIN_SIDE: u32 = 384;
const MAX_SIDE: u32 = 1024;
/// The hole's longer side in the model (px).
const HOLE_SIDE: f32 = 200.0;

/// The size the model runs at for a `w` × `h` region whose hole's longer side is `hole` px: its shape, scaled so
/// the hole is HOLE_SIDE long but not scaled up past the region's own size (scaled up, LaMa's fill of a small hole
/// went blotchy) — except a region under MIN_SIDE, brought up to it (LaMa's smallest comfortable size); its longer
/// side within MIN..=MAX, multiples of 8.
fn model_size(w: u32, h: u32, hole: u32) -> (u32, u32) {
    let long = w.max(h) as f32;
    let want = (long * HOLE_SIDE / hole.max(1) as f32).min(long);
    let s = want.clamp(MIN_SIDE as f32, MAX_SIDE as f32) / long;
    let r8 = |v: u32| ((v as f32 * s / 8.0).round() as u32 * 8).max(64);
    (r8(w), r8(h))
}
/// How far the mask grows past the selection (px): a share of the selection's size, so an object's soft edge,
/// its anti-aliasing and the halo of its colour go too (a tight mask leaves them and the fill continues them).
fn grow_by(mask_area: u64) -> u32 {
    ((mask_area as f64).sqrt() * 0.1).clamp(6.0, 60.0) as u32
}

/// The bounding box of the mask's pixels (> 127): x, y, w, h.
fn bounds(mask: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in mask.enumerate_pixels() {
        if p[0] > 127 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    (x0 != u32::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// The mask grown by `r` px (a square's max, row then column: linear in the picture).
fn grow(mask: &GrayImage, r: u32) -> GrayImage {
    let (w, h) = (mask.width() as usize, mask.height() as usize);
    let r = r as usize;
    let on: Vec<bool> = mask.pixels().map(|p| p[0] > 127).collect();
    // along the rows: a pixel is on if any within r is (a running count of the window)
    let mut rows = vec![false; w * h];
    for y in 0..h {
        let line = &on[y * w..(y + 1) * w];
        let mut count = line[..r.min(w)].iter().filter(|v| **v).count();
        for x in 0..w {
            if x + r < w && line[x + r] {
                count += 1;
            }
            if x > r && line[x - r - 1] {
                count -= 1;
            }
            rows[y * w + x] = count > 0;
        }
    }
    let mut out = GrayImage::new(w as u32, h as u32);
    for x in 0..w {
        let mut count = (0..r.min(h)).filter(|y| rows[y * w + x]).count();
        for y in 0..h {
            if y + r < h && rows[(y + r) * w + x] {
                count += 1;
            }
            if y > r && rows[(y - r - 1) * w + x] {
                count -= 1;
            }
            if count > 0 {
                out.put_pixel(x as u32, y as u32, Luma([255]));
            }
        }
    }
    out
}

/// The square region (x, y, side) around the box, twice its size (at least 256), inside a `w` × `h` picture.
fn region(b: (u32, u32, u32, u32), w: u32, h: u32) -> (u32, u32, u32, u32) {
    let (bx, by, bw, bh) = b;
    let side = (bw.max(bh) * 2).max(256).min(w.max(h));
    let (rw, rh) = (side.min(w), side.min(h));
    let cx = (bx + bw / 2) as i64;
    let cy = (by + bh / 2) as i64;
    let rx = (cx - rw as i64 / 2).clamp(0, (w - rw) as i64) as u32;
    let ry = (cy - rh as i64 / 2).clamp(0, (h - rh) as i64) as u32;
    (rx, ry, rw, rh)
}

/// LaMa on the square window (x, y, side) of `img` (full size), its hole `hole` (the window's size): the window's
/// filled pixels, the window's size.
fn fill_window(
    session: &std::sync::Mutex<ort::session::Session>,
    img: &RgbaImage,
    hole: &GrayImage,
    (wx, wy, ww, wh): (u32, u32, u32, u32),
    hole_side: u32,
) -> Result<RgbaImage, Error> {
    let window = imageops::crop_imm(img, wx, wy, ww, wh).to_image();
    let (sw, sh) = model_size(ww, wh, hole_side);
    let small = imageops::resize(&window, sw, sh, imageops::FilterType::Triangle);
    let small_mask = imageops::resize(hole, sw, sh, imageops::FilterType::Nearest);
    let plane = (sw * sh) as usize;
    let mut image_in = vec![0f32; 3 * plane];
    for (i, p) in small.pixels().enumerate() {
        for c in 0..3 {
            image_in[c * plane + i] = p[c] as f32 / 255.0;
        }
    }
    let mask_in: Vec<f32> = small_mask.pixels().map(|p| if p[0] > 127 { 1.0 } else { 0.0 }).collect();
    let inputs = ort::inputs![
        "rgb" => Tensor::from_array(([1usize, 3, sh as usize, sw as usize], image_in.clone())).map_err(ort_err)?,
        "mask" => Tensor::from_array(([1usize, 1, sh as usize, sw as usize], mask_in.clone())).map_err(ort_err)?,
    ];
    let mut sess = session.lock().unwrap();
    let outputs = sess.run(inputs).map_err(ort_err)?;
    let (_, result) = outputs["inpainted"].try_extract_tensor::<f32>().map_err(ort_err)?;
    // 0..1
    let mut out_small: Vec<f32> = result.iter().take(3 * plane).map(|v| v * 255.0).collect();
    drop(outputs);
    drop(sess);
    let hole_small = (hole_side as f32 * sw as f32 / ww as f32).round() as u32;
    match_tone(&mut out_small, &image_in, &mask_in, sw, sh, hole_small);
    let filled_small = RgbaImage::from_fn(sw, sh, |x, y| {
        let i = (y * sw + x) as usize;
        let v = |c: usize| out_small[c * plane + i].round().clamp(0.0, 255.0) as u8;
        image::Rgba([v(0), v(1), v(2), 255])
    });
    let mut filled = imageops::resize(&filled_small, ww, wh, imageops::FilterType::CatmullRom);
    if sw < ww {
        let blurred = imageops::resize(&small, ww, wh, imageops::FilterType::CatmullRom);
        add_detail(&mut filled, &window, &blurred, hole);
    }
    Ok(filled)
}

/// Evens out the fill's tone on a plain background: LaMa's fill of a flat area (a graphic's ground, a wall, a sky)
/// comes out a few shades off in blotches, which show as a patch the hole's shape. Where the band around the hole
/// is plain, the fill's broad tone (a blur of it) is swapped for the surroundings' (their colours spread into the
/// hole: a normalised blur), its fine detail (a pattern's dots) kept. Where the surroundings vary (a scene, the
/// things behind an object), the fill is LaMa's own.
/// `out`: the model's output (0..255 planes), `image_in`: the picture (0..1 planes), `mask`: 1 in the hole.
fn match_tone(out: &mut [f32], image_in: &[f32], mask: &[f32], w: u32, h: u32, hole_side: u32) {
    let (w, h) = (w as usize, h as usize);
    let plane = w * h;
    let fine = (hole_side / 8).max(2) as usize;
    let broad = (hole_side / 2).max(8) as usize;
    let band = (hole_side / 16).clamp(3, 12);
    let mut hole = GrayImage::new(w as u32, h as u32);
    for (i, m) in mask.iter().enumerate() {
        if *m > 0.5 {
            hole.put_pixel((i % w) as u32, (i / w) as u32, Luma([255]));
        }
    }
    let near = grow(&hole, band);
    // how plain the band is: the spread of its colours (a pattern's dots and a neighbour's edge are a minority, the
    // median's deviation doesn't count them)
    let median = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let mut spread = 0f32;
    let mut ground = [0f32; 3];
    let pictures: Vec<Vec<f32>> =
        (0..3).map(|c| image_in[c * plane..(c + 1) * plane].iter().map(|v| v * 255.0).collect()).collect();
    for c in 0..3 {
        let band_values: Vec<f32> =
            (0..plane).filter(|&i| mask[i] <= 0.5 && near.as_raw()[i] > 127).map(|i| pictures[c][i]).collect();
        if band_values.is_empty() {
            return;
        }
        let mid = median(band_values.clone());
        spread = spread.max(median(band_values.iter().map(|v| (v - mid).abs()).collect()) * 1.4826);
        ground[c] = mid;
    }
    // plain: spread up to 4 (fully), varied: from 12 (not at all)
    let plain = ((12.0 - spread) / 8.0).clamp(0.0, 1.0);
    if plain == 0.0 {
        return;
    }
    // the ground's pixels (near its colour: not the dots, lines and edges on it), of the picture and of the fill
    let tolerance = (spread * 3.0).max(8.0);
    let is_ground = |planes: &dyn Fn(usize, usize) -> f32, i: usize| (0..3).all(|c| (planes(c, i) - ground[c]).abs() <= tolerance);
    let picture_ground: Vec<f32> =
        (0..plane).map(|i| (mask[i] <= 0.5 && is_ground(&|c, i| pictures[c][i], i)) as u8 as f32).collect();
    let fill_ground: Vec<f32> = (0..plane).map(|i| is_ground(&|c, i| out[c * plane + i], i) as u8 as f32).collect();
    let (mut picture_weight, mut fill_weight) = (picture_ground.clone(), fill_ground.clone());
    box_blur(&mut picture_weight, w, h, broad);
    box_blur(&mut fill_weight, w, h, fine);
    for c in 0..3 {
        // the ground's tone around (spread into the hole) and the fill's own (its blotches)
        let mut around: Vec<f32> = pictures[c].iter().zip(&picture_ground).map(|(p, k)| p * k).collect();
        box_blur(&mut around, w, h, broad);
        let o = &mut out[c * plane..(c + 1) * plane];
        let mut fill_low: Vec<f32> = o.iter().zip(&fill_ground).map(|(p, k)| p * k).collect();
        box_blur(&mut fill_low, w, h, fine);
        for i in 0..plane {
            if mask[i] > 0.5 && picture_weight[i] > 1e-3 && fill_weight[i] > 1e-3 {
                let shift = around[i] / picture_weight[i] - fill_low[i] / fill_weight[i];
                o[i] += shift * plain;
            }
        }
    }
}

/// Three passes of a box blur of `radius` (rows then columns; at the edges the mean of the pixels there, so an
/// edge pixel doesn't count more than another): close to a Gaussian.
fn box_blur(v: &mut [f32], w: usize, h: usize, radius: usize) {
    let mut tmp = vec![0f32; v.len()];
    let line = |src: &[f32], dst: &mut [f32], n: usize, at: &dyn Fn(usize) -> usize| {
        let r = radius as isize;
        let n = n as isize;
        let get = |k: isize| if (0..n).contains(&k) { src[at(k as usize)] } else { 0.0 };
        let mut sum: f32 = (0..=r.min(n - 1)).map(get).sum();
        for k in 0..n {
            let count = (k + r).min(n - 1) - (k - r).max(0) + 1;
            dst[at(k as usize)] = sum / count as f32;
            sum += get(k + r + 1) - get(k - r);
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            line(v, &mut tmp, w, &|x| y * w + x);
        }
        for x in 0..w {
            line(&tmp, v, h, &|y| y * w + x);
        }
    }
}

/// The detail tile's side (px).
const TILE: u32 = 32;

/// Puts back into the hole the fine detail the model's scaling lost: tiles of the window's own detail (the picture
/// minus its scaled down and up copy `blurred`) from around the hole, each hole tile one picked at random among the
/// tiles clear of the hole. Edges are clipped so an outline isn't copied in, only grain and texture.
fn add_detail(filled: &mut RgbaImage, window: &RgbaImage, blurred: &RgbaImage, hole: &GrayImage) {
    let (w, h) = window.dimensions();
    if w < TILE || h < TILE {
        return;
    }
    // the hole's summed-area table: a tile is clear if it holds none of it
    let (iw, ih) = (w as usize + 1, h as usize + 1);
    let mut sum = vec![0u32; iw * ih];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let v = (hole.get_pixel(x as u32, y as u32)[0] > 127) as u32;
            sum[(y + 1) * iw + x + 1] = v + sum[y * iw + x + 1] + sum[(y + 1) * iw + x] - sum[y * iw + x];
        }
    }
    // the hole's pixels in the rectangle (x, y, rw, rh)
    let count = |x: u32, y: u32, rw: u32, rh: u32| {
        let (x0, y0, x1, y1) = (x as usize, y as usize, (x + rw) as usize, (y + rh) as usize);
        sum[y1 * iw + x1] + sum[y0 * iw + x0] - sum[y0 * iw + x1] - sum[y1 * iw + x0]
    };
    let step = TILE / 2;
    let clear: Vec<(u32, u32)> = (0..=(h - TILE) / step)
        .flat_map(|j| (0..=(w - TILE) / step).map(move |i| (i * step, j * step)))
        .filter(|&(x, y)| count(x, y, TILE, TILE) == 0)
        .collect();
    if clear.is_empty() {
        return;
    }
    // the detail's typical size (mean absolute), for the clip
    let detail = |x: u32, y: u32, c: usize| window.get_pixel(x, y)[c] as f32 - blurred.get_pixel(x, y)[c] as f32;
    // the detail's typical size (its median, over a few tiles' pixels): none (a flat graphic, a smooth sky) — nothing
    // to put back, only the odd edge, which would show
    let mut seen: Vec<f32> = Vec::new();
    for &(x, y) in clear.iter().step_by((clear.len() / 64).max(1)) {
        for (dx, dy) in [(3, 5), (11, 17), (19, 7), (27, 23), (7, 29), (23, 13)] {
            seen.push(detail(x + dx, y + dy, 1).abs());
        }
    }
    seen.sort_by(f32::total_cmp);
    let typical = seen[seen.len() / 2];
    if typical < 1.0 {
        return;
    }
    let clip = typical * 3.0;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for ty in (0..h).step_by(TILE as usize) {
        for tx in (0..w).step_by(TILE as usize) {
            let (tw, th) = (TILE.min(w - tx), TILE.min(h - ty));
            if count(tx, ty, tw, th) == 0 {
                continue;
            }
            let (sx, sy) = clear[(next() % clear.len() as u64) as usize];
            for y in 0..th {
                for x in 0..tw {
                    if hole.get_pixel(tx + x, ty + y)[0] <= 127 {
                        continue;
                    }
                    let p = filled.get_pixel_mut(tx + x, ty + y);
                    for c in 0..3 {
                        let d = detail(sx + x, sy + y, c).clamp(-clip, clip);
                        p[c] = (p[c] as f32 + d).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
}

/// Puts `filled` (the window's) into `out` where `hole` (the window's) is, keeping `out`'s alpha.
fn paste(out: &mut RgbaImage, filled: &RgbaImage, hole: &GrayImage, wx: u32, wy: u32) {
    for (x, y, h) in hole.enumerate_pixels() {
        if h[0] > 127 {
            let mut p = *filled.get_pixel(x, y);
            p[3] = out.get_pixel(wx + x, wy + y)[3];
            out.put_pixel(wx + x, wy + y, p);
        }
    }
}

/// `img` with what `mask` covers (255) removed and filled.
pub fn erase(models: &Models, img: &RgbaImage, mask: &GrayImage) -> Result<RgbaImage, Error> {
    if mask.dimensions() != img.dimensions() {
        return Err("the mask's size isn't the picture's".into());
    }
    let Some(b0) = bounds(mask) else { return Ok(img.clone()) };
    let session = models.session(Model::Lama)?;
    let (w, h) = img.dimensions();
    let area = mask.pixels().filter(|p| p[0] > 127).count() as u64;
    let g = grow_by(area);
    // the box grown as the mask will be
    let b = (b0.0.saturating_sub(g), b0.1.saturating_sub(g), (b0.2 + 2 * g).min(w), (b0.3 + 2 * g).min(h));
    let (rx, ry, rw, rh) = region(b, w, h);
    let region_hole = grow(&imageops::crop_imm(mask, rx, ry, rw, rh).to_image(), g);
    let mut out = img.clone();
    let filled = fill_window(&session, img, &region_hole, (rx, ry, rw, rh), b.2.max(b.3))?;
    paste(&mut out, &filled, &region_hole, rx, ry);

    Ok(out)
}
