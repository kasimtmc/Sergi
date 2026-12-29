//! Sergi: plyGround's photo and video gallery. Its UI (KompozR), shown by the desktop's program (main.rs) and by
//! Android's activity (`android_app!`: the library Android loads).

#![allow(non_snake_case)]

pub mod downloads;
pub mod dragging;
pub mod duplicates;
pub mod gfonts;
pub mod konrul;
pub mod json_fields;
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
pub mod updates;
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
    platform::warm_up();
    // (once: Sergi's updates checked by themselves while the setting is on)
    updates::start_checks();
    let dark = match s.theme {
        settings::Theme::Auto => is_system_in_dark_theme(),
        settings::Theme::Light => false,
        settings::Theme::Dark => true,
    };
    let scheme = match (s.system_colors, dark) {
        (true, dark) => settings::system_scheme(dark),
        (false, true) => dark_color_scheme(),
        (false, false) => light_color_scheme(),
    };
    let themed = move || {
        MaterialTheme(color_scheme = scheme.clone(), content = move || {
            // (a veil over the desktop's frosted glass while the system blurs behind the window; opaque elsewhere)
            let ground = ui::glass::window_veil(MaterialTheme::color_scheme().background, LocalWindowBackdrop.current().is_blurred());
            // (the window's own title bar, in Yurt, at the top of the veil: the bar on the same ground as the screens,
            // its own shade over it; nothing where the window has the desktop's frame)
            Surface(modifier = Modifier.fill_max_size(), color = ground, content_color = Some(MaterialTheme::color_scheme().on_background), content = move || {
                Column(modifier = Modifier.fill_max_size(), content = || {
                    kompoz::window_frame::WindowTitleBar();
                    Box(modifier = Modifier.weight(1.0).fill_max_width(), content = || ui::privacy::Private(std::rc::Rc::new(|| ui::root::Root())));
                });
            });
        });
    };
    // The language chosen in the settings: KompozR's texts in it, and Sergi's own resources with them (they follow
    // its locale); the system's as the platform gave them otherwise.
    match s.language.strings() {
        Some(strings) => KompozitionLocalProvider(&[kompoz::ui::strings::LocalStrings.provides(strings)], themed),
        None => themed(),
    }
}

kompoz::android_app!(kompoz::platform::App::new(TITLE), App);
