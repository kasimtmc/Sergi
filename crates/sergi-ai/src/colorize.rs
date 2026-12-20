//! Colorization: DDColor (tiny) finds a black-and-white photo's colours at 512 × 512 (from its lightness, Lab's L,
//! given to it as grey RGB); the colours (Lab's a and b) are brought to the photo's size and put with the photo's
//! own lightness, so no detail is lost. A colour photo is coloured again from its lightness.

use crate::models::{Model, Models};
use crate::planes::{alpha, lab_to_rgb, resize_plane, resized, rgb_to_lab};
use crate::{Error, ort_err};
use image::RgbaImage;
use ort::value::Tensor;

const SIDE: u32 = 512;

/// `img` coloured (see the module); its alpha kept.
pub fn colorize(models: &Models, img: &RgbaImage) -> Result<RgbaImage, Error> {
    let session = models.session(Model::Colorize)?;
    let (w, h) = img.dimensions();
    let small = resized(img, SIDE, SIDE);
    let plane = (SIDE * SIDE) as usize;
    let mut input = vec![0f32; 3 * plane];
    for (i, p) in small.pixels().enumerate() {
        let [l, _, _] = rgb_to_lab(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let grey = lab_to_rgb(l, 0.0, 0.0);
        for c in 0..3 {
            input[c * plane + i] = grey[c];
        }
    }
    let mut sess = session.lock().unwrap();
    let outputs = sess
        .run(ort::inputs!["gray_rgb" => Tensor::from_array(([1usize, 3, SIDE as usize, SIDE as usize], input)).map_err(ort_err)?])
        .map_err(ort_err)?;
    let (_, ab) = outputs["ab"].try_extract_tensor::<f32>().map_err(ort_err)?;
    let a = resize_plane(&ab[..plane], SIDE, SIDE, w, h);
    let b = resize_plane(&ab[plane..2 * plane], SIDE, SIDE, w, h);
    drop(outputs);
    drop(sess);
    let alpha = alpha(img);
    Ok(RgbaImage::from_fn(w, h, |x, y| {
        let p = img.get_pixel(x, y);
        let [l, _, _] = rgb_to_lab(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let i = (y * w + x) as usize;
        let rgb = lab_to_rgb(l, a[i], b[i]);
        let v = |c: f32| (c * 255.0).round().clamp(0.0, 255.0) as u8;
        image::Rgba([v(rgb[0]), v(rgb[1]), v(rgb[2]), alpha.get_pixel(x, y)[0]])
    }))
}
