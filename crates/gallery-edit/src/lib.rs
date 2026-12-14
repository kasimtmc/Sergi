//! Gallery's photo editing, free of any platform: an edit is an [`EditStack`] (one value per tool), and [`render`]
//! makes the picture of it — the editor's preview (from a smaller source) and the saved photo (full size) go
//! through the same code, so what is saved is what was seen.

pub mod beauty;
mod color;
mod crop;
mod detail;
mod export;
mod geometry;
pub mod grade;
mod history;
pub mod collage;
pub mod dupes;
pub mod layers;
pub mod markup;
pub mod portrait;
pub mod sky;
mod stack;
pub mod video;
pub mod warp;
pub mod watermark;

pub use export::{
    Error, QUALITY, color_profile, export, export_image, has_clear_parts, load_oriented, read_orientation, with_color_profile, without_thumbnail,
    write_image,
};
pub use crop::{Corner, centered_crop, move_corner, move_crop};
pub use geometry::straighten_scale;
pub use history::History;
pub use stack::{Adjust, EditStack, Filter, Rect01, Tool};
pub use color::apply_color;
pub use watermark::Watermark;

use image::{RgbaImage, imageops};

/// `src` edited by `stack`; no bigger than `max_side` on its longer side if given.
pub fn render(src: &RgbaImage, stack: &EditStack, max_side: Option<u32>) -> RgbaImage {
    rendered(src, stack, max_side, false)
}

/// `src` edited by `stack`, to be shown while it is edited: straightening and the other warps don't change its size (a
/// pixel more or less at each of a slider's values would make it tremble).
pub fn preview(src: &RgbaImage, stack: &EditStack) -> RgbaImage {
    rendered(src, stack, None, true)
}

fn rendered(src: &RgbaImage, stack: &EditStack, max_side: Option<u32>, same_size: bool) -> RgbaImage {
    let beautified;
    let src = if stack.beauty.is_identity() {
        src
    } else {
        beautified = beauty::apply(src, &stack.beauty);
        &beautified
    };
    let mut img = if stack.has_geometry() { geometry::apply(src, stack, same_size) } else { src.clone() };
    if let Some(max) = max_side {
        let (w, h) = img.dimensions();
        if w.max(h) > max {
            let s = max as f32 / w.max(h) as f32;
            let (nw, nh) = (((w as f32 * s).round() as u32).max(1), ((h as f32 * s).round() as u32).max(1));
            img = imageops::resize(&img, nw, nh, imageops::FilterType::Triangle);
        }
    }
    let filter = stack.filter.map(|f| (f, stack.filter_strength));
    detail::denoise(&mut img, stack.adjust.denoise);
    color::grade(&mut img, &stack.adjust, &stack.curves, &stack.hsl, filter);
    detail::apply(&mut img, &stack.adjust);
    color::apply_vignette(&mut img, stack.adjust.vignette);
    color::apply_sharpness(&mut img, stack.adjust.sharpness);
    img
}
