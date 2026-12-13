//! Gallery as a desktop (or web) program: one window showing the app.
//!
//! ```text
//! cargo run
//! KOMPOZ_HEADLESS=1 KOMPOZ_SCRIPT="wait 30; shot shot.png; quit" cargo run    (without a display)
//! ```

use kompoz::prelude::*;
use std::process::ExitCode;

fn main() -> ExitCode {
    // `gallery <photo>`: the photo shown alone, as another app's "open with" does on Android.
    // (a video: Gallery's player)
    if let Some(path) = std::env::args().nth(1) {
        let video = [".mp4", ".mkv", ".webm", ".avi", ".mov", ".wmv", ".flv", ".m4v"]
            .iter()
            .any(|e| path.to_lowercase().ends_with(e));
        let request = if video {
            let title = path.rsplit('/').next().unwrap_or_default().to_string();
            gallery::platform::OpenRequest::Video { source: path, title }
        } else {
            gallery::platform::OpenRequest::File { path: path.into(), mime: String::new() }
        };
        gallery::platform::open_requested(request);
    }
    // (its id Cargo.toml's: the one its packages have, so the desktop shows their name and icon for its window)
    App::new(gallery::TITLE).id(kompoz::app_id!()).size(1280.dp(), 800.dp()).run(gallery::App)
}
