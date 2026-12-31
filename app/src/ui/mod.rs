pub mod drop;
pub mod field;
pub mod icons;
pub mod tip;
pub mod actions;
pub mod albums;
pub mod filter;
pub mod flight;
pub mod glass;
pub mod grid;
pub mod hidden;
pub mod info_sheet;
pub mod labels;
pub mod models;
pub mod people;
pub mod photos;
pub mod privacy;
pub mod remote;
pub mod root;
pub mod search;
pub mod send;
pub mod settings;
pub mod shell;
pub mod slider;
pub mod text_sheet;
pub mod collage;
pub mod confirm;
pub mod duplicates;
pub mod filing;
pub mod editor;
pub mod player;
pub mod single_viewer;
pub mod track_sheet;
pub mod transfer_bar;
pub mod video_crop;
pub mod video_editor;
pub mod video_place;
pub mod video_text;
pub mod viewer;

/// The window's width in dp (a wide window's columns, keys and editor).
#[kompoz::prelude::kompozable]
pub fn window_width_dp() -> f32 {
    use kompoz::prelude::*;
    let density = LocalDensity.current();
    let px = LocalWindowInfo.current().container_size().width as f32;
    px / density.density
}
