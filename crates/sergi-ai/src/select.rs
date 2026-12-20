//! Tap to select: MobileSAM. The picture is encoded once (the slow part); each tap's mask is the fast decoder's.

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::{GrayImage, RgbaImage, imageops};
use ort::value::Tensor;

/// The encoder's side (SAM's img_size).
const SIDE: u32 = 1024;

/// A tap: on the picture's pixels; `positive` adds what is under it, else takes it away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub positive: bool,
}

pub struct Segmenter {
    models: Models,
    embeddings: Vec<f32>,
    /// The picture's size, and its scale to the encoder's side.
    size: (u32, u32),
    scale: f32,
}

impl Segmenter {
    pub fn new(models: &Models, img: &RgbaImage) -> Result<Segmenter, Error> {
        let session = models.session(Model::SamEncoder)?;
        let (w, h) = img.dimensions();
        let scale = SIDE as f32 / w.max(h) as f32;
        let (sw, sh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
        let small = imageops::resize(img, sw, sh, imageops::FilterType::Triangle);
        let input: Vec<f32> = small.pixels().flat_map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
        let tensor = Tensor::from_array(([sh as usize, sw as usize, 3], input)).map_err(ort_err)?;
        let mut s = session.lock().unwrap();
        let outputs = s.run(ort::inputs!["input_image" => tensor]).map_err(ort_err)?;
        let (_, emb) = outputs["image_embeddings"].try_extract_tensor::<f32>().map_err(ort_err)?;
        Ok(Segmenter { models: models.clone(), embeddings: emb.to_vec(), size: (w, h), scale })
    }

    /// The selection the taps make, the picture's size (255 selected).
    pub fn mask(&self, points: &[Point]) -> Result<GrayImage, Error> {
        let session = self.models.session(Model::SamDecoder)?;
        // SAM: the points in the encoder's frame, and a padding point (label −1) when there is no box
        let mut coords: Vec<f32> = points.iter().flat_map(|p| [p.x * self.scale, p.y * self.scale]).collect();
        let mut labels: Vec<f32> = points.iter().map(|p| if p.positive { 1.0 } else { 0.0 }).collect();
        coords.extend([0.0, 0.0]);
        labels.push(-1.0);
        let n = labels.len();
        let (w, h) = self.size;
        let inputs = ort::inputs![
            "image_embeddings" => Tensor::from_array(([1usize, 256, 64, 64], self.embeddings.clone())).map_err(ort_err)?,
            "point_coords" => Tensor::from_array(([1usize, n, 2], coords)).map_err(ort_err)?,
            "point_labels" => Tensor::from_array(([1usize, n], labels)).map_err(ort_err)?,
            "mask_input" => Tensor::from_array(([1usize, 1, 256, 256], vec![0f32; 256 * 256])).map_err(ort_err)?,
            "has_mask_input" => Tensor::from_array(([1usize], vec![0f32])).map_err(ort_err)?,
            "orig_im_size" => Tensor::from_array(([2usize], vec![h as f32, w as f32])).map_err(ort_err)?,
        ];
        let mut s = session.lock().unwrap();
        let outputs = s.run(inputs).map_err(ort_err)?;
        let (shape, masks) = outputs["masks"].try_extract_tensor::<f32>().map_err(ort_err)?;
        let (mh, mw) = (shape[2] as u32, shape[3] as u32);
        let mask = GrayImage::from_fn(mw, mh, |x, y| image::Luma([if masks[(y * mw + x) as usize] > 0.0 { 255 } else { 0 }]));
        Ok(if (mw, mh) == (w, h) { mask } else { imageops::resize(&mask, w, h, imageops::FilterType::Nearest) })
    }
}
