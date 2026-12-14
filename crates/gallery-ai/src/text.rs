//! Text recognition (PP-OCRv5): DBNet finds where the text is (a probability map), each box is read by a CTC
//! recognizer at 48 px high. Boxes are upright (turned text isn't read).

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::{RgbaImage, imageops};
use ort::value::Tensor;

/// The detector's longer side at most.
const DETECT: u32 = 960;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];
/// The reader's line height, and its widest line.
const READ_HEIGHT: u32 = 48;
const READ_WIDTH: u32 = 2400;

/// A box of text: left, top, width, height in the picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A line read.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub rect: Rect,
    /// How sure the reader is (0..1).
    pub score: f32,
}

/// The boxes of text in a probability map (`w` × `h`): its pixels over `threshold` joined, kept where their mean is
/// over `box_threshold`, grown by DBNet's unclip (area × 1.5 / perimeter on each side), clamped to the map.
pub fn boxes(prob: &[f32], w: u32, h: u32, threshold: f32, box_threshold: f32) -> Vec<Rect> {
    let (wu, hu) = (w as usize, h as usize);
    let mut seen = vec![false; wu * hu];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..wu * hu {
        if seen[start] || prob[start] <= threshold {
            continue;
        }
        // the component's bounds
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % wu, i / wu);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            let mut near = |j: usize| {
                if !seen[j] && prob[j] > threshold {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 { near(i - 1) }
            if x + 1 < wu { near(i + 1) }
            if y > 0 { near(i - wu) }
            if y + 1 < hu { near(i + wu) }
        }
        let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
        if bw.min(bh) < 3 {
            continue;
        }
        // its score: the map's mean in its box
        let mut sum = 0.0;
        for y in y0..=y1 {
            sum += prob[y * wu + x0..=y * wu + x1].iter().sum::<f32>();
        }
        if sum / ((bw * bh) as f32) < box_threshold {
            continue;
        }
        let d = ((bw * bh) as f32 * 1.5 / (2 * (bw + bh)) as f32).round() as usize;
        let (gx0, gy0) = (x0.saturating_sub(d), y0.saturating_sub(d));
        let (gx1, gy1) = ((x1 + d).min(wu - 1), (y1 + d).min(hu - 1));
        out.push(Rect { x: gx0 as u32, y: gy0 as u32, w: (gx1 - gx0 + 1) as u32, h: (gy1 - gy0 + 1) as u32 });
    }
    out
}

/// CTC greedy decoding of `t` steps of `c` probabilities (0: blank, `i`: `dict[i - 1]`, past the dict: a space):
/// repeats merged, blanks dropped; the score is the mean of the kept steps' probabilities.
pub fn decode(probs: &[f32], t: usize, c: usize, dict: &[String]) -> (String, f32) {
    let mut text = String::new();
    let (mut sum, mut n) = (0.0, 0usize);
    let mut last = 0;
    for step in probs.chunks(c).take(t) {
        let (k, p) = step.iter().enumerate().fold((0, f32::MIN), |b, (i, v)| if *v > b.1 { (i, *v) } else { b });
        if k != 0 && k != last {
            text.push_str(dict.get(k - 1).map_or(" ", |s| s.as_str()));
            sum += p;
            n += 1;
        }
        last = k;
    }
    (text, if n == 0 { 0.0 } else { sum / n as f32 })
}

/// The picture's text, lines top to bottom (and left to right on a row).
pub fn read(models: &Models, img: &RgbaImage) -> Result<Vec<Line>, Error> {
    let dict: Vec<String> = std::fs::read_to_string(models.path(Model::TextDict))?.lines().map(str::to_string).collect();
    let (w, h) = img.dimensions();
    if w < 8 || h < 8 {
        return Ok(Vec::new());
    }
    // where: at most 960 on the longer side, both sides a multiple of 32
    let k = (DETECT as f32 / w.max(h) as f32).min(1.0);
    let side = |v: u32| (((v as f32 * k) / 32.0).round() as u32).max(1) * 32;
    let (dw, dh) = (side(w), side(h));
    let small = imageops::resize(img, dw, dh, imageops::FilterType::Triangle);
    let plane = (dw * dh) as usize;
    let mut input = vec![0f32; 3 * plane];
    for (i, p) in small.pixels().enumerate() {
        // (BGR, as the models were trained)
        for c in 0..3 {
            input[c * plane + i] = (p[2 - c] as f32 / 255.0 - MEAN[c]) / STD[c];
        }
    }
    let prob: Vec<f32> = {
        let session = models.session(Model::TextDetect)?;
        let mut s = session.lock().unwrap();
        let outputs = s
            .run(ort::inputs![Tensor::from_array(([1usize, 3, dh as usize, dw as usize], input)).map_err(ort_err)?])
            .map_err(ort_err)?;
        let (_, out) = outputs[0].try_extract_tensor::<f32>().map_err(ort_err)?;
        out.to_vec()
    };
    let (sx, sy) = (w as f32 / dw as f32, h as f32 / dh as f32);
    let found: Vec<Rect> = boxes(&prob, dw, dh, 0.3, 0.6)
        .into_iter()
        .map(|r| {
            let x = ((r.x as f32 * sx) as u32).min(w - 1);
            let y = ((r.y as f32 * sy) as u32).min(h - 1);
            Rect { x, y, w: ((r.w as f32 * sx).ceil() as u32).clamp(1, w - x), h: ((r.h as f32 * sy).ceil() as u32).clamp(1, h - y) }
        })
        .collect();
    // each box read
    let session = models.session(Model::TextRead)?;
    let mut lines = Vec::new();
    for r in found {
        let crop = imageops::crop_imm(img, r.x, r.y, r.w, r.h).to_image();
        let rw = ((READ_HEIGHT as f32 * r.w as f32 / r.h as f32).ceil() as u32).clamp(READ_HEIGHT / 2, READ_WIDTH);
        let line = imageops::resize(&crop, rw, READ_HEIGHT, imageops::FilterType::Triangle);
        let plane = (rw * READ_HEIGHT) as usize;
        let mut input = vec![0f32; 3 * plane];
        for (i, p) in line.pixels().enumerate() {
            for c in 0..3 {
                input[c * plane + i] = p[2 - c] as f32 / 127.5 - 1.0;
            }
        }
        let mut s = session.lock().unwrap();
        let outputs = s
            .run(ort::inputs![Tensor::from_array(([1usize, 3, READ_HEIGHT as usize, rw as usize], input)).map_err(ort_err)?])
            .map_err(ort_err)?;
        let (shape, out) = outputs[0].try_extract_tensor::<f32>().map_err(ort_err)?;
        let (t, c) = (shape[1] as usize, shape[2] as usize);
        let (text, score) = decode(out, t, c, &dict);
        if score >= 0.5 && !text.trim().is_empty() {
            lines.push(Line { text, rect: r, score });
        }
    }
    // reading order: rows (centres within half a line of each other), then left to right
    lines.sort_by(|a, b| {
        let (ca, cb) = (a.rect.y as f32 + a.rect.h as f32 / 2.0, b.rect.y as f32 + b.rect.h as f32 / 2.0);
        if (ca - cb).abs() < a.rect.h.min(b.rect.h) as f32 / 2.0 { a.rect.x.cmp(&b.rect.x) } else { ca.total_cmp(&cb) }
    });
    Ok(lines)
}

/// The lines as text: one a line.
pub fn joined(lines: &[Line]) -> String {
    lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_are_found_grown_and_weak_ones_dropped() {
        let (w, h) = (100u32, 60u32);
        let mut prob = vec![0f32; (w * h) as usize];
        // a strong block (x 10..50, y 10..20) and a weak one (x 60..90, y 40..50)
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if (10..50).contains(&x) && (10..20).contains(&y) {
                    prob[i] = 0.9;
                }
                if (60..90).contains(&x) && (40..50).contains(&y) {
                    prob[i] = 0.4;
                }
            }
        }
        let b = boxes(&prob, w, h, 0.3, 0.5);
        assert_eq!(b.len(), 1, "{b:?}");
        // 40 × 10: grown by 400 × 1.5 / 100 = 6 on each side
        assert_eq!(b[0], Rect { x: 4, y: 4, w: 52, h: 22 });
        // grown boxes stay in the map
        let edge = boxes(&prob.iter().enumerate().map(|(i, _)| if i % w as usize <= 30 && i / (w as usize) < 8 { 0.9 } else { 0.0 }).collect::<Vec<_>>(), w, h, 0.3, 0.5);
        assert_eq!((edge[0].x, edge[0].y), (0, 0));
    }

    #[test]
    fn ctc_merges_repeats_and_drops_blanks() {
        let dict: Vec<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
        // c = 4: blank, a, b, space; steps: a a blank a b space b
        let steps = [1usize, 1, 0, 1, 2, 3, 2];
        let c = 4;
        let mut probs = vec![0.05f32; steps.len() * c];
        for (t, k) in steps.iter().enumerate() {
            probs[t * c + k] = 0.85;
        }
        let (text, score) = decode(&probs, steps.len(), c, &dict);
        assert_eq!(text, "aab b");
        assert!((score - 0.85).abs() < 1e-4, "{score}");
    }
}
