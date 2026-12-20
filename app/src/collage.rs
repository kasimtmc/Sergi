//! Drawing a collage with KompozR: its ground (a colour, or a photo blurred by drawing it smaller and stretching it
//! back), its cells' photos (each covering its cell, in its corners) or its photos laid freely as layers.

use crate::layers::draw::{Look, draw_layers};
use crate::platform::log;
use sergi_edit::collage::{Background, Collage, Layout, Shot};
use kompoz::prelude::*;
use kompoz::ui::draw::{Canvas as DrawCanvas, DrawScope};
use kompoz::ui::graphics_context::ClipOp;
use std::cell::RefCell;
use std::collections::HashMap;

/// A blurred photo's size: drawn this small, stretched back smoothly.
const BLUR_SIDE: i32 = 40;

thread_local! {
    static BLURS: RefCell<HashMap<(String, u32), ImageBitmap>> = RefCell::new(HashMap::new());
}

fn new_bitmap(w: i32, h: i32) -> Option<ImageBitmap> {
    ImageBitmap::try_new(w.max(1), h.max(1), ImageBitmapConfig::Argb8888, true, &kompoz::graphics::colorspace::ColorSpaces::Srgb)
}

fn density() -> Density {
    Density { density: 1.0, font_scale: 1.0 }
}

/// `src` halved again and again (each step averaging its pixels) until it is no more than `side` across.
pub fn shrunk(src: &ImageBitmap, side: i32) -> Option<ImageBitmap> {
    let mut now = src.clone();
    while now.width().max(now.height()) > side {
        let (w, h) = ((now.width() / 2).max(1), (now.height() / 2).max(1));
        let next = new_bitmap(w, h)?;
        {
            let mut canvas = DrawCanvas::from_image(&next);
            let mut s = DrawScope::over_canvas(&mut canvas, Size::new(w as f32, h as f32), LayoutDirection::Ltr, density());
            named_args!(s.draw_image_rect(&now, dst_size = IntSize::new(w, h), filter_quality = FilterQuality::Medium));
        }
        now = next;
    }
    Some(now)
}

/// The photo at `path` (read at `max`) made small for a blurred ground; none while it loads.
pub fn blurred(path: &str, max: u32) -> Option<ImageBitmap> {
    let key = (path.to_string(), max);
    if let Some(b) = BLURS.with(|m| m.borrow().get(&key).cloned()) {
        return Some(b);
    }
    let b = shrunk(&crate::layers::bitmap(path, max)?, BLUR_SIDE)?;
    BLURS.with(|m| m.borrow_mut().insert(key, b.clone()));
    Some(b)
}

/// Where the collage goes in a space of `size`: its left, top, width, height (as big as fits, in the middle).
pub fn frame(c: &Collage, size: Size) -> (f32, f32, f32, f32) {
    let (cw, ch) = c.size(1.0);
    let k = (size.width / cw).min(size.height / ch).max(0.0);
    let (w, h) = (cw * k, ch * k);
    ((size.width - w) / 2.0, (size.height - h) / 2.0, w, h)
}

/// The cells of a grid in a collage drawn at (`x`, `y`, `w`, `h`): left, top, right, bottom each.
pub fn cells(c: &Collage, x: f32, y: f32, w: f32, h: f32) -> Vec<(f32, f32, f32, f32)> {
    let Some(t) = c.template() else { return Vec::new() };
    t.cells()
        .into_iter()
        .map(|cell| {
            let (l, tp, r, b) = c.cell_rect(cell, w, h);
            (x + l, y + tp, x + r, y + b)
        })
        .collect()
}

/// The cell under (`px`, `py`), if any.
pub fn cell_at(c: &Collage, x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> Option<usize> {
    cells(c, x, y, w, h).iter().position(|&(l, t, r, b)| px >= l && px <= r && py >= t && py <= b)
}

fn rounded(l: f32, t: f32, r: f32, b: f32, radius: f32) -> Path {
    let mut p = Path::new();
    p.add_round_rect(&RoundRect(l, t, r, b, CornerRadius::new(radius, radius)), PathDirection::Clockwise);
    p
}

/// `img` covering (`l`, `t`, `r`, `b`) as `shot` places it.
#[allow(clippy::too_many_arguments)]
fn shot_in(s: &mut DrawScope, img: &ImageBitmap, shot: &Shot, l: f32, t: f32, r: f32, b: f32, quality: FilterQuality) {
    let (ox, oy, iw, ih) = shot.place(img.width() as f32, img.height() as f32, r - l, b - t);
    named_args!(s.draw_image_rect(
        img,
        dst_offset = IntOffset::new((l + ox).round() as i32, (t + oy).round() as i32),
        dst_size = IntSize::new(iw.round() as i32, ih.round() as i32),
        filter_quality = quality,
    ));
}

/// The collage drawn at (`x`, `y`, `w`, `h`), its photos read at `max`.
#[allow(clippy::too_many_arguments)]
pub fn draw(s: &mut DrawScope, look: &Look, c: &Collage, max: u32, x: f32, y: f32, w: f32, h: f32) {
    s.clip_rect_with(x, y, x + w, y + h, ClipOp::Intersect, |s| {
        match c.background {
            Background::Color(argb) => {
                named_args!(s.draw_rect(Color::from_argb(argb), top_left = Offset::new(x, y), size = Size::new(w, h)));
            }
            Background::Blur(i) => {
                named_args!(s.draw_rect(Color::from_argb(0xFF202020), top_left = Offset::new(x, y), size = Size::new(w, h)));
                if let Some(b) = c.photos.get(i).and_then(|p| blurred(p, max)) {
                    shot_in(s, &b, &Shot::of(0), x, y, x + w, y + h, FilterQuality::High);
                    // (a little darker, so the photos stand out)
                    named_args!(s.draw_rect(Color::new(0.0, 0.0, 0.0, 0.15), top_left = Offset::new(x, y), size = Size::new(w, h)));
                }
            }
        }
        match c.layout {
            Layout::Free => draw_layers(s, look, &c.free, x, y, w, h),
            Layout::Grid(_) => {
                for ((l, t, r, b), shot) in cells(c, x, y, w, h).into_iter().zip(&c.shots) {
                    if r - l < 1.0 || b - t < 1.0 {
                        continue;
                    }
                    let radius = c.corner(r - l, b - t, w, h);
                    let image = c.photos.get(shot.photo).and_then(|p| (look.images)(p));
                    let paint = |s: &mut DrawScope| match &image {
                        Some(img) => shot_in(s, img, shot, l, t, r, b, FilterQuality::Medium),
                        None => named_args!(s.draw_rect(Color::from_argb(0xFF3A3A3A), top_left = Offset::new(l, t), size = Size::new(r - l, b - t))),
                    };
                    if radius > 0.5 {
                        s.clip_path_with(&rounded(l, t, r, b, radius), ClipOp::Intersect, paint);
                    } else {
                        s.clip_rect_with(l, t, r, b, ClipOp::Intersect, paint);
                    }
                }
            }
        }
    });
}

/// The longest side the photos are read at for a saved collage of `n` (smaller the more there are).
pub fn read_side(n: usize) -> u32 {
    ((3600.0 / (n.max(1) as f32).sqrt()) * 1.4).clamp(1400.0, 3000.0) as u32
}

/// The collage drawn `long` pixels on its longer side, its photos (read at `max` first) in it; on the UI thread.
pub fn render(c: &Collage, look: &Look, long: f32, max: u32) -> Option<ImageBitmap> {
    let (w, h) = c.size(long);
    let (w, h) = (w.round() as i32, h.round() as i32);
    let Some(bitmap) = new_bitmap(w, h) else {
        log(&format!("collage: no bitmap of {w}x{h}"));
        return None;
    };
    {
        let mut canvas = DrawCanvas::from_image(&bitmap);
        let mut s = DrawScope::over_canvas(&mut canvas, Size::new(w as f32, h as f32), LayoutDirection::Ltr, density());
        draw(&mut s, look, c, max, 0.0, 0.0, w as f32, h as f32);
    }
    // (read back here, where the renderer is: writing it can go elsewhere then)
    let _ = bitmap.pixels();
    BLURS.with(|m| m.borrow_mut().retain(|k, _| k.1 != max));
    Some(bitmap)
}
