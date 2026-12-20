//! The crop tool's arithmetic: a ratio's biggest rectangle in the middle, and a corner handle's drag (inside the
//! picture, not too small, keeping the ratio if one is chosen). Rectangles are fractions of the picture
//! ([`Rect01`]); `w` and `h` are the picture's size, for ratios.

use crate::Rect01;

/// The smallest crop, as a fraction of the picture's side.
const MIN: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The biggest rectangle of `ratio` (width / height) in the middle of a `w` × `h` picture.
pub fn centered_crop(ratio: f32, w: f32, h: f32) -> Rect01 {
    let picture = w / h;
    if ratio > picture {
        let ch = picture / ratio;
        Rect01 { x: 0.0, y: (1.0 - ch) / 2.0, w: 1.0, h: ch }
    } else {
        let cw = ratio / picture;
        Rect01 { x: (1.0 - cw) / 2.0, y: 0.0, w: cw, h: 1.0 }
    }
}

/// `r` moved whole by (`dx`, `dy`) (fractions), inside the picture.
pub fn move_crop(r: Rect01, dx: f32, dy: f32) -> Rect01 {
    Rect01 { x: (r.x + dx).clamp(0.0, (1.0 - r.w).max(0.0)), y: (r.y + dy).clamp(0.0, (1.0 - r.h).max(0.0)), ..r }
}

/// `r` with `corner` moved by (`dx`, `dy`) (fractions); the opposite corner stays.
pub fn move_corner(r: Rect01, corner: Corner, dx: f32, dy: f32, ratio: Option<f32>, w: f32, h: f32) -> Rect01 {
    let (mut l, mut t, mut rr, mut b) = (r.x, r.y, r.x + r.w, r.y + r.h);
    match corner {
        Corner::TopLeft => {
            l = (l + dx).clamp(0.0, rr - MIN);
            t = (t + dy).clamp(0.0, b - MIN);
        }
        Corner::TopRight => {
            rr = (rr + dx).clamp(l + MIN, 1.0);
            t = (t + dy).clamp(0.0, b - MIN);
        }
        Corner::BottomLeft => {
            l = (l + dx).clamp(0.0, rr - MIN);
            b = (b + dy).clamp(t + MIN, 1.0);
        }
        Corner::BottomRight => {
            rr = (rr + dx).clamp(l + MIN, 1.0);
            b = (b + dy).clamp(t + MIN, 1.0);
        }
    }
    if let Some(ratio) = ratio {
        // the ratio in fractions: (cw * w) / (ch * h) = ratio; the smaller of the two sides decides
        let k = ratio * h / w;
        let (cw, ch) = (rr - l, b - t);
        let (cw, ch) = if cw / ch > k { (ch * k, ch) } else { (cw, cw / k) };
        match corner {
            Corner::TopLeft => {
                l = rr - cw;
                t = b - ch;
            }
            Corner::TopRight => {
                rr = l + cw;
                t = b - ch;
            }
            Corner::BottomLeft => {
                l = rr - cw;
                b = t + ch;
            }
            Corner::BottomRight => {
                rr = l + cw;
                b = t + ch;
            }
        }
    }
    Rect01 { x: l, y: t, w: rr - l, h: b - t }
}
