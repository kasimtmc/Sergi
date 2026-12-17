//! Gallery: plyGround's photo and video gallery. Its UI (KompozR), shown by the desktop's program (main.rs) and by
//! Android's activity (`android_app!`: the library Android loads).

#![allow(non_snake_case)]

pub mod downloads;
pub mod duplicates;
pub mod gfonts;
pub mod airlink;
pub mod collage;
pub mod layers;
pub mod lock;
pub mod locked;
pub mod markup;
pub mod moving;
pub mod people;
pub mod perf;
pub mod pins;
pub mod places;
pub mod remote;
pub mod platform;
pub mod player;
pub mod safe;
pub mod search;
pub mod settings;
pub mod state;
pub mod stickers;
pub mod texts;
pub mod thumbs;
pub mod ui;
pub mod video_export;
pub mod vault;
pub mod watermark;

use kompoz::prelude::*;

kompoz_resources!();

/// The app's name: its window's title.
pub const TITLE: &str = "Sergi";

#[kompozable]
pub fn App() {
    // (the engine is the UI thread's; the thumbnails' workers use its frame decoder)
    player::keep_frame_decoder();
    let s = settings::get();
    // (once: libmpv stays as first loaded)
    player::choose_libmpv(s.system_mpv);
    let dark = match s.theme {
        settings::Theme::Auto => is_system_in_dark_theme(),
        settings::Theme::Light => false,
        settings::Theme::Dark => true,
    };
    let scheme = match (s.system_colors, dark) {
        (true, true) => wallpaper_dark_color_scheme(),
        (true, false) => wallpaper_light_color_scheme(),
        (false, true) => dark_color_scheme(),
        (false, false) => light_color_scheme(),
    };
    MaterialTheme(color_scheme = scheme, content = move || {
        Surface(modifier = Modifier.fill_max_size(), content = move || ui::privacy::Private(std::rc::Rc::new(|| ui::root::Root())));
    });
}

kompoz::android_app!(kompoz::platform::App::new(TITLE), App);
