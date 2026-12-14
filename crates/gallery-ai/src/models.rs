//! The models the tools use: their files (in a folder of the app's), what each must be, and a session of each made
//! once and kept (loading one takes a while).

use crate::{Error, environment};
use ort::session::Session;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Model {
    /// Background removal (BiRefNet lite at 512 × 512, studioludens/birefnet-lite-512; MIT). The 1024 export peaked
    /// at 7.3 GB (a phone's app is killed past ~6 GB); this one at ~2 GB.
    BiRefNetLite,
    /// Tap to select: the image's encoder (MobileSAM, MIT / Apache-2.0).
    SamEncoder,
    /// Tap to select: the points' decoder.
    SamDecoder,
    /// Object removal (big-lama, smile-forge/big-lama-onnx; Apache-2.0): any size, multiples of 8.
    Lama,
    /// Enhancement ×4 (Real-ESRGAN's realesr-general-x4v3, CoderViking/realesr-general-x4v3-onnx; BSD-3): any size.
    Enhance,
    /// Colorization (DDColor tiny, animateoldphotosai/ddcolor-tiny-onnx; Apache-2.0): 512 × 512.
    Colorize,
    /// Pencil drawing (Informative Drawings' line art, rocca/informative-drawings-line-art-onnx; MIT): any size.
    Sketch,
    /// An art style (the ONNX model zoo's fast neural style, BSD-3; its height and width freed by
    /// scripts/free-onnx-dims.py: they said 224 × 224 only).
    Style(Style),
    /// Faces found (YuNet 2023mar, OpenCV's model zoo; MIT): 640 × 640.
    FaceDetect,
    /// Face restoration (GFPGAN v1.4, neurobytemind/GFPGANv1.4.onnx; Apache-2.0): a face aligned at 512 × 512.
    FaceRestore,
    /// Search: photos' vectors (SigLIP 2 base patch32 256's vision model, onnx-community's int8 export;
    /// Apache-2.0).
    SearchImage,
    /// Search: texts' vectors (its text model, int8).
    SearchText,
    /// Search: the text model's tokenizer (Gemma's, tokenizer.json).
    SearchTokenizer,
    /// The sky found (U²-Net trained for skies, xiongzhu666/Sky-Segmentation-and-Post-processing's, the ONNX export
    /// JianyuanWang/skyseg; MIT): 320 × 320.
    SkySeg,
    /// Text recognition: where the text is (PP-OCRv5 mobile det, DBNet; Apache-2.0).
    TextDetect,
    /// Text recognition: the line read (PP-OCRv5 Latin mobile rec, CTC; Apache-2.0).
    TextRead,
    /// Text recognition: the reader's characters, one a line.
    TextDict,
    /// People: a face's vector (OpenCV zoo's SFace, Apache-2.0): 112 × 112, aligned by its five points.
    FaceEmbed,
}

/// The art styles (fast neural style's five).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Mosaic,
    Candy,
    RainPrincess,
    Udnie,
    Pointilism,
}

impl Style {
    pub const ALL: [Style; 5] = [Style::Mosaic, Style::Candy, Style::RainPrincess, Style::Udnie, Style::Pointilism];
}

impl Model {
    pub const ALL: [Model; 22] = [
        Model::BiRefNetLite,
        Model::SamEncoder,
        Model::SamDecoder,
        Model::Lama,
        Model::Enhance,
        Model::Colorize,
        Model::Sketch,
        Model::Style(Style::Mosaic),
        Model::Style(Style::Candy),
        Model::Style(Style::RainPrincess),
        Model::Style(Style::Udnie),
        Model::Style(Style::Pointilism),
        Model::FaceDetect,
        Model::FaceRestore,
        Model::SearchImage,
        Model::SearchText,
        Model::SearchTokenizer,
        Model::SkySeg,
        Model::TextDetect,
        Model::TextRead,
        Model::TextDict,
        Model::FaceEmbed,
    ];

    /// Big in memory once loaded (hundreds of MB): only one of these is kept at a time.
    fn heavy(self) -> bool {
        matches!(self, Model::BiRefNetLite | Model::Lama | Model::Colorize | Model::FaceRestore)
    }

    pub fn file(self) -> &'static str {
        match self {
            Model::BiRefNetLite => "birefnet_lite_512_fp32.onnx",
            Model::SamEncoder => "mobile_sam_encoder.onnx",
            Model::SamDecoder => "mobile_sam_decoder.onnx",
            Model::Lama => "big_lama.onnx",
            Model::Enhance => "realesr_general_x4v3.onnx",
            Model::Colorize => "ddcolor_tiny.onnx",
            Model::Sketch => "informative_drawings.onnx",
            Model::Style(Style::Mosaic) => "style_mosaic.onnx",
            Model::Style(Style::Candy) => "style_candy.onnx",
            Model::Style(Style::RainPrincess) => "style_rain-princess.onnx",
            Model::Style(Style::Udnie) => "style_udnie.onnx",
            Model::Style(Style::Pointilism) => "style_pointilism.onnx",
            Model::FaceDetect => "face_detection_yunet_2023mar.onnx",
            Model::FaceRestore => "gfpgan_v1.4.onnx",
            Model::SearchImage => "siglip2_vision_int8.onnx",
            Model::SearchText => "siglip2_text_int8.onnx",
            Model::SearchTokenizer => "siglip2_tokenizer.json",
            Model::SkySeg => "skyseg.onnx",
            Model::TextDetect => "ppocrv5_mobile_det.onnx",
            Model::TextRead => "ppocrv5_latin_rec.onnx",
            Model::TextDict => "ppocrv5_latin_dict.txt",
            Model::FaceEmbed => "face_recognition_sface_2021dec.onnx",
        }
    }

    pub fn size(self) -> u64 {
        match self {
            Model::BiRefNetLite => 191_877_254,
            Model::SamEncoder => 28_157_093,
            Model::SamDecoder => 16_501_323,
            Model::Lama => 208_851_664,
            Model::Enhance => 4_866_417,
            Model::Colorize => 135_602_344,
            Model::Sketch => 17_193_338,
            Model::Style(_) => 6_728_223,
            Model::FaceDetect => 232_589,
            Model::FaceRestore => 340_256_686,
            Model::SearchImage => 95_915_855,
            Model::SearchText => 283_438_275,
            Model::SearchTokenizer => 34_363_039,
            Model::SkySeg => 175_997_079,
            Model::TextDetect => 4_826_518,
            Model::TextRead => 7_862_832,
            Model::TextDict => 1_634,
            Model::FaceEmbed => 38_696_353,
        }
    }

    pub fn sha256(self) -> &'static str {
        match self {
            Model::BiRefNetLite => "1cb0fb360dadd15af77c639085d77a9df67db0c64315560c3de005f676345ac2",
            Model::SamEncoder => "580f5fb648ea1062c0aabc26217aed56921985f03f0cbbd852bba81d760cc749",
            Model::SamDecoder => "93915fc7c993ab9d59ab8c9ccd3bce37f7509c81ab4150a74abd4d2abbd8570d",
            Model::Lama => "ef85edd865769c03c753b5faa066be713a46a9c80c8f77954c67c0bb3a4ba2ff",
            Model::Enhance => "1940a93ee08283a0a7286183186357b1688fe9fa8ede74604b424586aaddf112",
            Model::Colorize => "5ca87ea29b3ee557ee8aaf33cddb75f9c2f924d7ad09a592136ac70a0265d5d7",
            Model::Sketch => "1fef40b8f7126d827e30fbebccf95ae9b0b391795df926bf9366a821bad4f498",
            Model::Style(Style::Mosaic) => "6ec3b22f641c4c1ffad8b34791856be94cd08a24122506a18b1cd2b85240aca5",
            Model::Style(Style::Candy) => "60f715d453368f6139c4665f76384450d571c26f3e253fb8b0b0f358e65c174d",
            Model::Style(Style::RainPrincess) => "e29388db32e9bd55e22b4f6ee1689562cf1c210559e99e4c59d93a8959dc9a07",
            Model::Style(Style::Udnie) => "30b5f0c0dcc7d1ef4710c02fc4940ca14f9cd2c94a20acf0a8adeca5136adebf",
            Model::Style(Style::Pointilism) => "be2a275136e7bcc54e9b2dae1b5900b8b54a88b53143f52a19d299dcb9a8b0ce",
            Model::FaceDetect => "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
            Model::FaceRestore => "cd7311b8d9e13cdb1e208b12363182da58c7bf45e26d1aa67bbeac4751aae92e",
            Model::SearchImage => "2e0aa5748e1a018696f6e088753dbda1c5e596687d9b4193d18e32cb9e08b518",
            Model::SearchText => "a65f51ba64196b88b58566de1ac8dcc09437701c02094606da70fad27723fbb7",
            Model::SearchTokenizer => "cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322",
            Model::SkySeg => "ab9c34c64c3d821220a2886a4a06da4642ffa14d5b30e8d5339056a089aa1d39",
            Model::TextDetect => "1eb7b4f7ab657ebd1c66d5f79bca7497f29768a2e3c15e52daecbba1a8e4a039",
            Model::TextRead => "614ffc2d6d3902d360fad7f1b0dd455ee45e877069d14c4e51a99dc4ef144409",
            Model::TextDict => "3c0a8a79b612653c25f765271714f71281e4e955962c153e272b7b8c1d2b13ff",
            Model::FaceEmbed => "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79",
        }
    }
}

/// The folder the models are in.
#[derive(Clone, Debug)]
pub struct Models {
    dir: PathBuf,
}

type Sessions = Mutex<HashMap<Model, Arc<Mutex<Session>>>>;

/// The sessions made (kept: loading one takes a while).
static SESSIONS: OnceLock<Sessions> = OnceLock::new();

impl Models {
    pub fn at(dir: PathBuf) -> Models {
        Models { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, m: Model) -> PathBuf {
        self.dir.join(m.file())
    }

    /// There, of the right size (its hash is checked when it is downloaded).
    pub fn present(&self, m: Model) -> bool {
        std::fs::metadata(self.path(m)).is_ok_and(|md| md.len() == m.size())
    }

    pub fn all_present(&self) -> bool {
        Model::ALL.iter().all(|m| self.present(*m))
    }

    /// The model's session (made the first time).
    pub fn session(&self, m: Model) -> Result<Arc<Mutex<Session>>, Error> {
        if !self.present(m) {
            return Err(format!("model missing: {}", m.file()).into());
        }
        let path = self.path(m);
        let mut all = SESSIONS.get_or_init(Default::default).lock().unwrap();
        if let Some(s) = all.get(&m) {
            return Ok(s.clone());
        }
        // one big model kept at a time (one in use stays until its run ends: its Arc)
        if m.heavy() {
            all.retain(|k, _| !k.heavy());
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        let session = Session::builder(environment()?)
            .map_err(|e| e.to_string())?
            .with_intra_threads(threads)
            .map_err(|e| e.to_string())?
            // Memory back to the system after each run (a phone's app is killed past ~6 GB): no CPU arena keeping
            // what a run used, no memory pattern reserving it ahead.
            .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
            .map_err(|e| e.to_string())?
            .with_memory_pattern(false)
            .map_err(|e| e.to_string())?
            .commit_from_file(&path)
            .map_err(|e| e.to_string())?;
        let s = Arc::new(Mutex::new(session));
        all.insert(m, s.clone());
        Ok(s)
    }
}

/// What the user downloads at once: a tool's models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    Background,
    Select,
    Erase,
    Enhance,
    Colorize,
    Styles,
    Sketch,
    Faces,
    /// Finding faces only (the beautifying tools').
    Beauty,
    Search,
    /// Sky replacement.
    Sky,
    /// Text recognition.
    Text,
    /// People albums (faces found and told apart).
    People,
}

impl Feature {
    pub const ALL: [Feature; 13] = [
        Feature::Background,
        Feature::Select,
        Feature::Erase,
        Feature::Enhance,
        Feature::Colorize,
        Feature::Styles,
        Feature::Sketch,
        Feature::Faces,
        Feature::Beauty,
        Feature::Search,
        Feature::Sky,
        Feature::Text,
        Feature::People,
    ];

    pub fn models(self) -> &'static [Model] {
        match self {
            Feature::Background => &[Model::BiRefNetLite],
            Feature::Select => &[Model::SamEncoder, Model::SamDecoder],
            Feature::Erase => &[Model::Lama],
            Feature::Enhance => &[Model::Enhance],
            Feature::Colorize => &[Model::Colorize],
            Feature::Styles => &[
                Model::Style(Style::Mosaic),
                Model::Style(Style::Candy),
                Model::Style(Style::RainPrincess),
                Model::Style(Style::Udnie),
                Model::Style(Style::Pointilism),
            ],
            Feature::Sketch => &[Model::Sketch],
            Feature::Faces => &[Model::FaceDetect, Model::FaceRestore],
            Feature::Beauty => &[Model::FaceDetect],
            Feature::Search => &[Model::SearchImage, Model::SearchText, Model::SearchTokenizer],
            Feature::Sky => &[Model::SkySeg],
            Feature::Text => &[Model::TextDetect, Model::TextRead, Model::TextDict],
            Feature::People => &[Model::FaceDetect, Model::FaceEmbed],
        }
    }

    /// Its download's size (bytes).
    pub fn size(self) -> u64 {
        self.models().iter().map(|m| m.size()).sum()
    }
}

impl Models {
    /// Whether all of the feature's models are here.
    pub fn has(&self, f: Feature) -> bool {
        f.models().iter().all(|m| self.present(*m))
    }

    /// Forgets the model's session (its file is about to go).
    pub fn forget(&self, m: Model) {
        if let Some(all) = SESSIONS.get() {
            all.lock().unwrap().remove(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_is_in_a_feature() {
        // A model may serve several features (the face finder serves three); none may serve none.
        for m in Model::ALL {
            assert!(Feature::ALL.iter().any(|f| f.models().contains(&m)), "{m:?}");
        }
    }
}
