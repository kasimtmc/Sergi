//! Gallery's AI photo tools, on the device: ONNX Runtime (`ort`) models. Nothing leaves the device; the models
//! themselves are downloaded once, never the photos.

pub mod background;
pub mod brush;
pub mod colorize;
pub mod enhance;
pub mod erase;
pub mod face;
mod models;
mod planes;
pub mod search;
pub mod select;
pub mod sky;
pub mod text;
pub mod style;

pub use models::{Feature, Model, Models, Style};
pub use ort;
pub use select::Point;

use ort::environment::Environment;
use std::sync::OnceLock;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn ort_err(e: impl std::fmt::Display) -> Error {
    e.to_string().into()
}

/// ONNX Runtime's environment, made once: telemetry off; on Android the app's libonnxruntime.so (the
/// onnxruntime-android AAR's), loaded at run time.
pub fn environment() -> Result<&'static Environment, Error> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| {
        #[cfg(target_os = "android")]
        let builder = ort::init_from("libonnxruntime.so").map_err(|e| e.to_string())?;
        #[cfg(not(target_os = "android"))]
        let builder = ort::init();
        builder.with_name("gallery").with_telemetry(false).build().map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| e.clone().into())
}
