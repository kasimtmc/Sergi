//! Background removal: BiRefNet lite's matte (the subject's opacity) at the picture's size, and the picture cut
//! out by it.

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::{GrayImage, RgbaImage, imageops};
use ort::value::Tensor;

const SIZE: u32 = 512;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// The subject's opacity (255 subject, 0 background), the picture's size.
pub fn matte(models: &Models, img: &RgbaImage) -> Result<GrayImage, Error> {
    let session = models.session(Model::BiRefNetLite)?;
    let small = imageops::resize(img, SIZE, SIZE, imageops::FilterType::Triangle);
    let plane = (SIZE * SIZE) as usize;
    let mut input = vec![0f32; 3 * plane];
    for (i, p) in small.pixels().enumerate() {
        for c in 0..3 {
            input[c * plane + i] = (p[c] as f32 / 255.0 - MEAN[c]) / STD[c];
        }
    }
    let tensor = Tensor::from_array(([1usize, 3, SIZE as usize, SIZE as usize], input)).map_err(ort_err)?;
    let mut s = session.lock().unwrap();
    let outputs = s.run(ort::inputs!["input_image" => tensor]).map_err(ort_err)?;
    let (_, out) = outputs["output_image"].try_extract_tensor::<f32>().map_err(ort_err)?;
    // logits or probabilities: values outside 0..1 are logits
    let logits = out.iter().any(|v| *v < -0.01 || *v > 1.01);
    let small_matte = GrayImage::from_fn(SIZE, SIZE, |x, y| {
        let v = out[(y * SIZE + x) as usize];
        let p = if logits { 1.0 / (1.0 + (-v).exp()) } else { v };
        image::Luma([(p.clamp(0.0, 1.0) * 255.0).round() as u8])
    });
    Ok(imageops::resize(&small_matte, img.width(), img.height(), imageops::FilterType::Triangle))
}

/// The picture with the matte as its opacity.
pub fn cut_out(img: &RgbaImage, matte: &GrayImage) -> RgbaImage {
    let mut out = img.clone();
    for (p, m) in out.pixels_mut().zip(matte.pixels()) {
        p[3] = ((p[3] as u32 * m[0] as u32) / 255) as u8;
    }
    out
}
