//! Saving an edit with layers or a watermark: the edit rendered at full size, its layers and watermark drawn over it
//! with KompozR off screen (in tiles where it is bigger than the GPU's textures), written by KompozR as a JPEG with
//! the photo's EXIF (marked upright: its pixels were turned as it said) and its colour profile.

use super::watermark::Ctx;
use crate::platform::log;
use crate::watermark::draw::{Scene, frame_of, picture};
use ::image::RgbaImage;
use sergi_edit::Watermark;
use sergi_edit::layers::Layer;
use kompoz::graphics::{ExifOrientation, JpegOptions, exif_with_orientation, read_exif};
use kompoz::prelude::*;
use kompoz::ui::draw::{Canvas as DrawCanvas, DrawScope};

/// The longest side a layer's picture is read at for saving.
pub const LAYER_SIDE: u32 = 3600;
/// Reads the layers' pictures for saving (in the background, before [`draw_over`]).
pub fn read_layers(layers: &[Layer]) {
    for l in layers {
        if let sergi_edit::layers::Content::Photo { path, .. } | sergi_edit::layers::Content::Cutout { path } = &l.content
            && let Some(img) = crate::layers::read(path, LAYER_SIDE)
        {
            crate::layers::keep(path, LAYER_SIDE, img);
        }
    }
}

/// `img` with its layers and watermark drawn on it (the frame around it), its pixels read back; none if it couldn't
/// be drawn. On the UI thread, the layers' pictures read first.
pub fn draw_over(img: &RgbaImage, wm: Option<&Watermark>, layers: &[Layer], strokes: &[sergi_edit::markup::Stroke], ctx: &Ctx) -> Option<ImageBitmap> {
    let Some(scene) = Scene::of(img) else {
        log("saving: the picture couldn't be made a bitmap");
        return None;
    };
    let f = frame_of(wm, img.width() as f32, img.height() as f32);
    let (w, h) = (f.width.floor() as i32, f.height.floor() as i32);
    let Some(bitmap) = ImageBitmap::try_new(w, h, ImageBitmapConfig::Argb8888, true, &kompoz::graphics::colorspace::ColorSpaces::Srgb) else {
        log(&format!("saving: no bitmap of {w}x{h}"));
        return None;
    };
    let lines = wm.map(|w| ctx.lines(&w.settings)).unwrap_or_default();
    {
        let mut canvas = DrawCanvas::from_image(&bitmap);
        let mut scope = DrawScope::over_canvas(&mut canvas, Size::new(w as f32, h as f32), LayoutDirection::Ltr, Density { density: 1.0, font_scale: 1.0 });
        let images = |p: &str| crate::layers::bitmap(p, LAYER_SIDE);
        picture(&mut scope, &ctx.measurer, &ctx.fonts, &scene, &lines, wm, layers, strokes, &images);
    }
    // (read back here, where the renderer is: writing it can go elsewhere then)
    let pixels = bitmap.pixels();
    log(&format!("saving: drew {w}x{h}, {} bytes", pixels.len()));
    Some(bitmap)
}

/// Writes a drawn picture to `out`: a JPEG of `quality` with `exif_from`'s EXIF (upright), or a PNG where it has see-through
/// parts (a cut-out's); `profile`: the colour profile its pixels are in.
pub fn write(bitmap: &ImageBitmap, exif_from: &std::path::Path, profile: Option<Vec<u8>>, out: &std::path::Path, quality: u8) -> bool {
    let pixels = bitmap.pixels();
    if pixels.as_chunks::<4>().0.iter().any(|p| p[3] < 255) {
        let Some(img) = RgbaImage::from_raw(bitmap.width() as u32, bitmap.height() as u32, pixels.as_ref().clone()) else { return false };
        return sergi_edit::write_image(img, exif_from, profile, out, quality).is_ok();
    }
    let exif = std::fs::read(exif_from).ok().and_then(|b| read_exif(&b)).map(sergi_edit::without_thumbnail);
    let exif = exif.and_then(|e| exif_with_orientation(&e, ExifOrientation::NORMAL));
    let Some(jpeg) = bitmap.encode_jpeg(&JpegOptions::new(quality as i32).with_exif(exif)) else {
        log("saving: the JPEG couldn't be made");
        return false;
    };
    let jpeg = match profile {
        Some(p) => match sergi_edit::with_color_profile(jpeg, p) {
            Ok(j) => j,
            Err(e) => {
                log(&format!("saving: the colour profile couldn't be put in: {e}"));
                return false;
            }
        },
        None => jpeg,
    };
    let tmp = out.with_extension("part");
    std::fs::write(&tmp, jpeg).is_ok() && std::fs::rename(&tmp, out).is_ok()
}
