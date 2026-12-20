//! Art styles (fast neural style) and pencil drawing (Informative Drawings' line art): each runs with the photo's
//! longer side at most 1024 px and comes back at the photo's size; its alpha kept.

use crate::models::{Model, Models, Style};
use crate::planes::{fit, from_rgb_planes, resized, rgb_planes, to_size_with_alpha};
use crate::{Error, ort_err};
use image::RgbaImage;
use ort::value::Tensor;

const WORK_MAX: u32 = 1024;

/// `img` in `style`.
pub fn stylize(models: &Models, img: &RgbaImage, style: Style) -> Result<RgbaImage, Error> {
    let session = models.session(Model::Style(style))?;
    let (w, h) = img.dimensions();
    // (two halvings and two doublings inside: sides of a multiple of 4 come back the same)
    let (sw, sh) = fit(w, h, WORK_MAX, 4);
    let small = resized(img, sw, sh);
    let mut sess = session.lock().unwrap();
    let outputs = sess
        .run(ort::inputs!["input1" => Tensor::from_array(([1usize, 3, sh as usize, sw as usize], rgb_planes(&small, 1.0))).map_err(ort_err)?])
        .map_err(ort_err)?;
    let (shape, result) = outputs["output1"].try_extract_tensor::<f32>().map_err(ort_err)?;
    let (oh, ow) = (shape[2] as u32, shape[3] as u32);
    let styled = from_rgb_planes(result, ow, oh, 1.0, None);
    drop(outputs);
    drop(sess);
    Ok(to_size_with_alpha(&styled, img, w, h))
}

/// `img` as a pencil drawing (grey lines on white).
pub fn sketch(models: &Models, img: &RgbaImage) -> Result<RgbaImage, Error> {
    let session = models.session(Model::Sketch)?;
    let (w, h) = img.dimensions();
    let (sw, sh) = fit(w, h, WORK_MAX, 8);
    let small = resized(img, sw, sh);
    let mut sess = session.lock().unwrap();
    let outputs = sess
        .run(ort::inputs!["input" => Tensor::from_array(([1usize, 3, sh as usize, sw as usize], rgb_planes(&small, 1.0 / 255.0))).map_err(ort_err)?])
        .map_err(ort_err)?;
    let (shape, result) = outputs["output"].try_extract_tensor::<f32>().map_err(ort_err)?;
    let (oh, ow) = (shape[2] as u32, shape[3] as u32);
    let grey: Vec<f32> = result.iter().take((ow * oh) as usize).copied().collect();
    let planes: Vec<f32> = grey.iter().chain(grey.iter()).chain(grey.iter()).copied().collect();
    let drawn = from_rgb_planes(&planes, ow, oh, 255.0, None);
    drop(outputs);
    drop(sess);
    Ok(to_size_with_alpha(&drawn, img, w, h))
}
