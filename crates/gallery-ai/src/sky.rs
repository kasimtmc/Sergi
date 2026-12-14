//! The sky found: U²-Net trained for skies, its probability at 320 × 320, back at the picture's size.

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::{GrayImage, RgbaImage, imageops};
use ort::value::Tensor;

const SIZE: u32 = 320;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// How much of each pixel is sky (255: sky), the picture's size.
pub fn mask(models: &Models, img: &RgbaImage) -> Result<GrayImage, Error> {
    let session = models.session(Model::SkySeg)?;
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
    let outputs = s.run(ort::inputs![tensor]).map_err(ort_err)?;
    // (U²-Net's first output: the fused map, a probability)
    let (_, out) = outputs[0].try_extract_tensor::<f32>().map_err(ort_err)?;
    let logits = out.iter().any(|v| *v < -0.01 || *v > 1.01);
    let small_mask = GrayImage::from_fn(SIZE, SIZE, |x, y| {
        let v = out[(y * SIZE + x) as usize];
        let p = if logits { 1.0 / (1.0 + (-v).exp()) } else { v };
        image::Luma([(p.clamp(0.0, 1.0) * 255.0).round() as u8])
    });
    Ok(imageops::resize(&small_mask, img.width(), img.height(), imageops::FilterType::Triangle))
}
