//! A video's frames as JPEG files (the grid's thumbnails, the video editor's timeline), made by KompozR's engine:
//! GStreamer on Linux, MediaCodec on Android.

use gallery::player::{keep_frame_decoder, kompoz_frame};
use std::path::Path;

/// A clip of a red second, then a blue one (160 × 90, made with ffmpeg's colour source).
const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red-then-blue.mp4");

/// The picture's size and its middle pixel.
fn look(jpeg: &Path) -> ((u32, u32), [u8; 3]) {
    let img = image::open(jpeg).unwrap().to_rgb8();
    let (w, h) = img.dimensions();
    ((w, h), img.get_pixel(w / 2, h / 2).0)
}

#[test]
fn a_frame_is_the_one_at_its_time_fitted_to_its_size() {
    let dir = std::env::temp_dir().join(format!("gallery-frames-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (red, blue) = (dir.join("red.jpg"), dir.join("blue.jpg"));
    // (on the UI thread as the platform starts: Linux's engine, then the app keeps its frame decoder)
    kompoz::platform::linux::media_player::install_media_engine();
    keep_frame_decoder();

    // on a worker, as the thumbnails are made
    let r = red.clone();
    assert!(std::thread::spawn(move || kompoz_frame(CLIP, 500, 64, &r)).join().unwrap());
    let (size, [r, g, b]) = look(&red);
    assert_eq!(size, (64, 36));
    assert!(r > 200 && g < 60 && b < 60, "red: {r} {g} {b}");

    assert!(kompoz_frame(CLIP, 1_500, 64, &blue));
    let (_, [r, g, b]) = look(&blue);
    assert!(b > 200 && r < 60 && g < 60, "blue: {r} {g} {b}");

    // not a video: no file, and nothing left behind
    let not = dir.join("not.mp4");
    std::fs::write(&not, b"not a video at all").unwrap();
    assert!(!kompoz_frame(not.to_str().unwrap(), 0, 64, &dir.join("none.jpg")));
    assert!(!dir.join("none.jpg").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
