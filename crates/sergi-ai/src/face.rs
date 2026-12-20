//! Face restoration: YuNet (OpenCV's, MIT) finds the faces and their five points (eyes, nose, mouth's corners);
//! each face is turned and scaled onto FFHQ's 512 × 512 template by those points, GFPGAN v1.4 (Apache-2.0) restores
//! it there, and it goes back where it was, its edges blended (a feathered square), the photo's alpha kept.

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::RgbaImage;
use ort::value::Tensor;

/// YuNet's input side (its export's fixed size: the photo letterboxed into it).
const DETECT: u32 = 640;
/// A face is one past this score (YuNet's own default is 0.9; 0.8 finds turned faces too).
const SCORE: f32 = 0.8;
/// At most this many faces restored (the largest).
const MAX_FACES: usize = 12;
/// GFPGAN's side.
const FACE: u32 = 512;
/// FFHQ's 512 template's five points (facexlib's, as GFPGAN aligns): left eye, right eye, nose, mouth's left and
/// right corners (left and right as seen in the picture).
const TEMPLATE: [[f32; 2]; 5] = [
    [192.981_38, 239.947_08],
    [318.902_77, 240.193_6],
    [256.634_16, 314.019_35],
    [201.261_17, 371.410_43],
    [313.089_05, 371.151_18],
];

/// A face found: its box (x, y, w, h), its five points (as TEMPLATE's), its score.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub rect: [f32; 4],
    pub points: [[f32; 2]; 5],
    pub score: f32,
}

/// The faces in `img`, the largest first.
pub fn detect(models: &Models, img: &RgbaImage) -> Result<Vec<Face>, Error> {
    let session = models.session(Model::FaceDetect)?;
    let (w, h) = img.dimensions();
    let scale = DETECT as f32 / w.max(h) as f32;
    let (sw, sh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
    let small = image::imageops::resize(img, sw, sh, image::imageops::FilterType::Triangle);
    // BGR, 0..255, letterboxed at the top left (the rest black)
    let plane = (DETECT * DETECT) as usize;
    let mut input = vec![0f32; 3 * plane];
    for (x, y, p) in small.enumerate_pixels() {
        let i = (y * DETECT + x) as usize;
        input[i] = p[2] as f32;
        input[plane + i] = p[1] as f32;
        input[2 * plane + i] = p[0] as f32;
    }
    let mut sess = session.lock().unwrap();
    let outputs = sess
        .run(ort::inputs!["input" => Tensor::from_array(([1usize, 3, DETECT as usize, DETECT as usize], input)).map_err(ort_err)?])
        .map_err(ort_err)?;
    let mut found = Vec::new();
    for stride in [8u32, 16, 32] {
        let get = |name: &str| outputs[format!("{name}_{stride}").as_str()].try_extract_tensor::<f32>().map(|(_, d)| d.to_vec());
        let (cls, obj, bbox, kps) = (get("cls").map_err(ort_err)?, get("obj").map_err(ort_err)?, get("bbox").map_err(ort_err)?, get("kps").map_err(ort_err)?);
        let cols = DETECT / stride;
        let s = stride as f32;
        for i in 0..cls.len() {
            let score = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
            if score < SCORE {
                continue;
            }
            let (col, row) = ((i as u32 % cols) as f32, (i as u32 / cols) as f32);
            let b = &bbox[i * 4..i * 4 + 4];
            let (cx, cy) = ((col + b[0]) * s, (row + b[1]) * s);
            let (bw, bh) = (b[2].exp() * s, b[3].exp() * s);
            let k = &kps[i * 10..i * 10 + 10];
            let mut points = [[0f32; 2]; 5];
            for (n, p) in points.iter_mut().enumerate() {
                *p = [(k[2 * n] + col) * s / scale, (k[2 * n + 1] + row) * s / scale];
            }
            found.push(Face { rect: [(cx - bw / 2.0) / scale, (cy - bh / 2.0) / scale, bw / scale, bh / scale], points, score });
        }
    }
    drop(outputs);
    drop(sess);
    // the best of overlapping ones
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut faces: Vec<Face> = Vec::new();
    for f in found {
        if faces.iter().all(|g| iou(&f.rect, &g.rect) < 0.3) {
            faces.push(f);
        }
    }
    faces.sort_by(|a, b| (b.rect[2] * b.rect[3]).total_cmp(&(a.rect[2] * a.rect[3])));
    faces.truncate(MAX_FACES);
    Ok(faces)
}

fn iou(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = ((a[0] + a[2]).min(b[0] + b[2]), (a[1] + a[3]).min(b[1] + b[3]));
    let inter = (x1 - x0).max(0.0) * (y1 - y0).max(0.0);
    inter / (a[2] * a[3] + b[2] * b[3] - inter).max(1e-6)
}

/// A similarity transform (scale and turn `a`, `b`; move `tx`, `ty`): (x, y) → (a·x − b·y + tx, b·x + a·y + ty).
#[derive(Clone, Copy, Debug)]
struct Similarity {
    a: f32,
    b: f32,
    tx: f32,
    ty: f32,
}

impl Similarity {
    /// The one that takes `from` closest to `to` (least squares).
    fn fit(from: &[[f32; 2]; 5], to: &[[f32; 2]; 5]) -> Similarity {
        let n = from.len() as f32;
        let mean = |p: &[[f32; 2]; 5]| p.iter().fold([0.0, 0.0], |m, q| [m[0] + q[0] / n, m[1] + q[1] / n]);
        let (mf, mt) = (mean(from), mean(to));
        let (mut sxx, mut sab, mut sba) = (0f32, 0f32, 0f32);
        for (f, t) in from.iter().zip(to) {
            let (fx, fy, tx, ty) = (f[0] - mf[0], f[1] - mf[1], t[0] - mt[0], t[1] - mt[1]);
            sxx += fx * fx + fy * fy;
            sab += fx * tx + fy * ty;
            sba += fx * ty - fy * tx;
        }
        let (a, b) = (sab / sxx.max(1e-6), sba / sxx.max(1e-6));
        Similarity { a, b, tx: mt[0] - (a * mf[0] - b * mf[1]), ty: mt[1] - (b * mf[0] + a * mf[1]) }
    }

    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x - self.b * y + self.tx, self.b * x + self.a * y + self.ty)
    }

    fn inverse(&self) -> Similarity {
        let d = (self.a * self.a + self.b * self.b).max(1e-12);
        let (a, b) = (self.a / d, -self.b / d);
        Similarity { a, b, tx: -(a * self.tx - b * self.ty), ty: -(b * self.tx + a * self.ty) }
    }
}

/// `img`'s pixel at (x, y), bilinear (outside: the nearest edge's).
fn sample(img: &RgbaImage, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |dx: i64, dy: i64| {
        let p = img.get_pixel((x0 as i64 + dx).clamp(0, w - 1) as u32, (y0 as i64 + dy).clamp(0, h - 1) as u32);
        [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]
    };
    let (p00, p10, p01, p11) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    let mut out = [0f32; 4];
    for c in 0..4 {
        out[c] = (p00[c] * (1.0 - fx) + p10[c] * fx) * (1.0 - fy) + (p01[c] * (1.0 - fx) + p11[c] * fx) * fy;
    }
    out
}

/// How much of the restored face is kept at (u, v) of the 512 square: 1 inside, down to 0 over its last part.
fn feather(u: f32, v: f32) -> f32 {
    let edge = u.min(v).min(FACE as f32 - 1.0 - u).min(FACE as f32 - 1.0 - v);
    // (GFPGAN's 512 holds the face with room around it: the outer 12 % fades)
    let fade = FACE as f32 * 0.12;
    (edge / fade).clamp(0.0, 1.0)
}

/// `img` with its faces restored (none found: it as it is).
/// SFace's side, and ArcFace's 112 template's five points (as TEMPLATE's).
const EMBED: u32 = 112;
const ARCFACE: [[f32; 2]; 5] = [[38.2946, 51.6963], [73.5318, 51.5014], [56.0252, 71.7366], [41.5493, 92.3655], [70.7299, 92.2041]];

/// The face's vector (SFace's 128, of length 1): the same person's are close (cosine over about 0.36).
pub fn embed(models: &Models, img: &RgbaImage, face: &Face) -> Result<Vec<f32>, Error> {
    let mut pts = face.points;
    if pts[0][0] > pts[1][0] {
        pts.swap(0, 1);
    }
    if pts[3][0] > pts[4][0] {
        pts.swap(3, 4);
    }
    let to_photo = Similarity::fit(&pts, &ARCFACE).inverse();
    // RGB, 0..255 (OpenCV's own swaps its BGR to this)
    let plane = (EMBED * EMBED) as usize;
    let mut input = vec![0f32; 3 * plane];
    for v in 0..EMBED {
        for u in 0..EMBED {
            let (x, y) = to_photo.apply(u as f32, v as f32);
            let p = sample(img, x, y);
            let i = (v * EMBED + u) as usize;
            for c in 0..3 {
                input[c * plane + i] = p[c];
            }
        }
    }
    let session = models.session(Model::FaceEmbed)?;
    let mut sess = session.lock().unwrap();
    let outputs = sess
        .run(ort::inputs![Tensor::from_array(([1usize, 3, EMBED as usize, EMBED as usize], input)).map_err(ort_err)?])
        .map_err(ort_err)?;
    let (_, out) = outputs[0].try_extract_tensor::<f32>().map_err(ort_err)?;
    let norm = out.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
    Ok(out.iter().map(|v| v / norm).collect())
}

pub fn restore_faces(models: &Models, img: &RgbaImage) -> Result<RgbaImage, Error> {
    let faces = detect(models, img)?;
    if faces.is_empty() {
        return Err("no face found".into());
    }
    let session = models.session(Model::FaceRestore)?;
    let mut out = img.clone();
    let plane = (FACE * FACE) as usize;
    for face in faces {
        // the eyes and the mouth's corners in the template's order: left, right as seen
        let mut pts = face.points;
        if pts[0][0] > pts[1][0] {
            pts.swap(0, 1);
        }
        if pts[3][0] > pts[4][0] {
            pts.swap(3, 4);
        }
        let to_face = Similarity::fit(&pts, &TEMPLATE);
        let to_photo = to_face.inverse();
        let mut input = vec![0f32; 3 * plane];
        for v in 0..FACE {
            for u in 0..FACE {
                let (x, y) = to_photo.apply(u as f32, v as f32);
                let p = sample(img, x, y);
                let i = (v * FACE + u) as usize;
                for c in 0..3 {
                    input[c * plane + i] = p[c] / 127.5 - 1.0;
                }
            }
        }
        let mut sess = session.lock().unwrap();
        let outputs = sess
            .run(ort::inputs![Tensor::from_array(([1usize, 3, FACE as usize, FACE as usize], input)).map_err(ort_err)?])
            .map_err(ort_err)?;
        let (_, restored) = outputs[0].try_extract_tensor::<f32>().map_err(ort_err)?;
        let restored: Vec<f32> = restored.to_vec();
        drop(outputs);
        drop(sess);
        let restored_img = RgbaImage::from_fn(FACE, FACE, |u, v| {
            let i = (v * FACE + u) as usize;
            let c = |k: usize| ((restored[k * plane + i].clamp(-1.0, 1.0) + 1.0) * 127.5).round() as u8;
            image::Rgba([c(0), c(1), c(2), 255])
        });
        // back into the photo: over the face's square's bounds there
        let corners = [(0.0, 0.0), (FACE as f32, 0.0), (0.0, FACE as f32), (FACE as f32, FACE as f32)].map(|(u, v)| to_photo.apply(u, v));
        let (w, h) = (img.width() as f32, img.height() as f32);
        let x0 = corners.iter().map(|c| c.0).fold(f32::MAX, f32::min).floor().clamp(0.0, w - 1.0) as u32;
        let x1 = corners.iter().map(|c| c.0).fold(f32::MIN, f32::max).ceil().clamp(0.0, w - 1.0) as u32;
        let y0 = corners.iter().map(|c| c.1).fold(f32::MAX, f32::min).floor().clamp(0.0, h - 1.0) as u32;
        let y1 = corners.iter().map(|c| c.1).fold(f32::MIN, f32::max).ceil().clamp(0.0, h - 1.0) as u32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (u, v) = to_face.apply(x as f32, y as f32);
                if u < 0.0 || v < 0.0 || u > FACE as f32 - 1.0 || v > FACE as f32 - 1.0 {
                    continue;
                }
                let k = feather(u, v);
                if k <= 0.0 {
                    continue;
                }
                let r = sample(&restored_img, u, v);
                let p = out.get_pixel_mut(x, y);
                for c in 0..3 {
                    p[c] = (p[c] as f32 * (1.0 - k) + r[c] * k).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similarity_fits_and_inverts() {
        let t = Similarity { a: 1.5 * 0.3f32.cos(), b: 1.5 * 0.3f32.sin(), tx: 40.0, ty: -12.0 };
        let from = TEMPLATE;
        let to = from.map(|p| {
            let (x, y) = t.apply(p[0], p[1]);
            [x, y]
        });
        let fit = Similarity::fit(&from, &to);
        for p in from {
            let (x, y) = fit.apply(p[0], p[1]);
            let (bx, by) = fit.inverse().apply(x, y);
            assert!((bx - p[0]).abs() < 0.01 && (by - p[1]).abs() < 0.01);
        }
        assert!((fit.a - t.a).abs() < 1e-3 && (fit.tx - t.tx).abs() < 0.05);
    }
}
