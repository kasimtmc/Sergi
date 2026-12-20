//! Content search: SigLIP 2 (base, patch 32, 256 px; Apache-2.0; onnx-community's int8 export) puts a photo and a
//! text in the same space (768 numbers, length 1): a photo is found by the texts close to it, in any of its
//! languages (Turkish too). A photo's vector is made once (`Indexer`) and kept; a query's when it is typed (`Query`).

use crate::models::{Model, Models};
use crate::{Error, ort_err};
use image::{RgbaImage, imageops};
use ort::value::Tensor;
use std::path::Path;
use tokenizers::Tokenizer;

/// A vector's length.
pub const DIM: usize = 768;
/// The image side the model takes.
const SIDE: u32 = 256;
/// The text's tokens: padded to exactly this (as SigLIP was trained), its end token included.
const TOKENS: usize = 64;

/// A vector made length 1.
fn normalized(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    v.iter_mut().for_each(|x| *x /= n);
    v
}

/// How close two vectors (length 1) are: their dot product, -1..1.
pub fn similarity(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// A photo's vector (`img`: any size; squashed to 256 × 256 as SigLIP's preprocessing does, no crop).
pub fn embed_image(models: &Models, img: &RgbaImage) -> Result<Vec<f32>, Error> {
    let session = models.session(Model::SearchImage)?;
    let small = imageops::resize(img, SIDE, SIDE, imageops::FilterType::Triangle);
    let plane = (SIDE * SIDE) as usize;
    let mut input = vec![0f32; 3 * plane];
    for (i, p) in small.pixels().enumerate() {
        for c in 0..3 {
            // mean 0.5, std 0.5: -1..1 (a clear pixel as white, like a picture shown on white)
            let v = if p[3] == 255 { p[c] as f32 } else { (p[c] as f32 * p[3] as f32 + 255.0 * (255 - p[3]) as f32) / 255.0 };
            input[c * plane + i] = v / 127.5 - 1.0;
        }
    }
    let mut sess = session.lock().unwrap();
    let outputs = sess
        .run(ort::inputs!["pixel_values" => Tensor::from_array(([1usize, 3, SIDE as usize, SIDE as usize], input)).map_err(ort_err)?])
        .map_err(ort_err)?;
    let (_, v) = outputs["pooler_output"].try_extract_tensor::<f32>().map_err(ort_err)?;
    Ok(normalized(v[..DIM].to_vec()))
}

/// A text's tokens as SigLIP 2 takes them: lowercased (Turkish's dotted and dotless i kept apart), the end token
/// added, cut and padded to TOKENS.
fn tokens(tokenizer: &Tokenizer, text: &str) -> Result<Vec<i64>, Error> {
    let lower: String = text
        .trim()
        .chars()
        .flat_map(|c| match c {
            'I' => vec!['ı'],
            'İ' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect();
    let enc = tokenizer.encode(lower, true).map_err(|e| e.to_string())?;
    let pad = tokenizer.token_to_id("<pad>").ok_or("no <pad> token")? as i64;
    let eos = tokenizer.token_to_id("<eos>").ok_or("no <eos> token")? as i64;
    let mut ids: Vec<i64> = enc.get_ids().iter().map(|&i| i as i64).collect();
    if ids.len() > TOKENS {
        ids.truncate(TOKENS - 1);
        ids.push(eos);
    }
    ids.resize(TOKENS, pad);
    Ok(ids)
}

/// What turns texts into vectors: the tokenizer (read once) and the text model.
pub struct Query {
    tokenizer: Tokenizer,
}

impl Query {
    pub fn new(models: &Models) -> Result<Query, Error> {
        let path = models.path(Model::SearchTokenizer);
        if !models.present(Model::SearchTokenizer) {
            return Err(format!("model missing: {}", Model::SearchTokenizer.file()).into());
        }
        Ok(Query { tokenizer: Tokenizer::from_file(&path).map_err(|e| e.to_string())? })
    }

    /// The text's vector.
    pub fn embed(&self, models: &Models, text: &str) -> Result<Vec<f32>, Error> {
        let ids = tokens(&self.tokenizer, text)?;
        let session = models.session(Model::SearchText)?;
        let mut sess = session.lock().unwrap();
        let outputs = sess
            .run(ort::inputs!["input_ids" => Tensor::from_array(([1usize, TOKENS], ids)).map_err(ort_err)?])
            .map_err(ort_err)?;
        let (_, v) = outputs["pooler_output"].try_extract_tensor::<f32>().map_err(ort_err)?;
        Ok(normalized(v[..DIM].to_vec()))
    }
}

/// Whether the search's three files are there.
pub fn ready(models: &Models) -> bool {
    [Model::SearchImage, Model::SearchText, Model::SearchTokenizer].iter().all(|m| models.present(*m))
}

/// A path's file read as vectors' bytes (little-endian f32), for an index kept on disk.
pub fn read_vector(path: &Path) -> Option<Vec<f32>> {
    let b = std::fs::read(path).ok()?;
    (b.len() == DIM * 4).then(|| b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect())
}

/// A vector's bytes (little-endian f32).
pub fn vector_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
