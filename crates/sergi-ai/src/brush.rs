//! The eraser's brush: strokes (each a run of points, as fractions of the picture) turned into a mask, the line
//! between a stroke's points painted too (a finger's samples are far apart when it moves fast).

use image::{GrayImage, Luma};

/// The strokes' mask on a `w` × `h` picture, the brush's radius `radius` × `w`.
pub fn mask(strokes: &[Vec<(f32, f32)>], w: u32, h: u32, radius: f32) -> GrayImage {
    let r = (radius * w as f32).max(1.0);
    let mut m = GrayImage::new(w, h);
    let mut dab = |cx: f32, cy: f32| {
        let (x0, x1) = ((cx - r).floor().max(0.0) as u32, ((cx + r).ceil() as u32).min(w.saturating_sub(1)));
        let (y0, y1) = ((cy - r).floor().max(0.0) as u32, ((cy + r).ceil() as u32).min(h.saturating_sub(1)));
        for y in y0..=y1 {
            for x in x0..=x1 {
                if (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) <= r * r {
                    m.put_pixel(x, y, Luma([255]));
                }
            }
        }
    };
    for stroke in strokes {
        let points: Vec<(f32, f32)> = stroke.iter().map(|(fx, fy)| (fx * w as f32, fy * h as f32)).collect();
        if let Some(&(x, y)) = points.first() {
            dab(x, y);
        }
        for pair in points.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            // a dab every quarter radius along the segment
            let steps = (((bx - ax).hypot(by - ay)) / (r / 4.0)).ceil().max(1.0) as u32;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                dab(ax + (bx - ax) * t, ay + (by - ay) * t);
            }
        }
    }
    m
}
