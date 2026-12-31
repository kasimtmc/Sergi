//! Linux: the video editor's edit exported by KompozR's transformer (GStreamer's decoders and encoders) and put
//! beside its source. Skipped where the system has no encoder KompozR can start.

use kompoz::media_transformer::Transformer;
use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::platform::{Feature, bridge};
use sergi_edit::video::{Placement, Segment, Transition, TransitionKind, VideoEdit};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A clip of a red second, then a blue one (160 × 90, made with ffmpeg's colour source).
const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red-then-blue.mp4");

#[test]
fn an_edit_is_exported_beside_its_source() {
    let base = std::env::temp_dir().join(format!("sergi-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("root").join("trip");
    std::fs::create_dir_all(&dir).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    // (on the UI thread as the platform starts: Linux's engine, its exports with it)
    kompoz::media::linux::player::install_media_engine();
    if !Transformer::is_supported() {
        eprintln!("no encoder KompozR can start here: skipped");
        return;
    }
    assert!(bridge().has(Feature::VideoEditing), "the editor shown where KompozR exports");

    let source_path = dir.join("clip.mp4");
    std::fs::copy(CLIP, &source_path).unwrap();
    let item = sergi_index::probe::item_of(&source_path, &std::fs::metadata(&source_path).unwrap(), &dir).unwrap();
    // its red second, turned a quarter
    let mut edit = VideoEdit::new(2000.0);
    edit.channels[0].segments[0].source_out = 1000.0;
    edit.set_look(|l| l.quarter_turns = 1);

    let rule = KompozTestRule::empty();
    let export = |edit: VideoEdit, name: &'static str| -> Option<i64> {
        let done: Rc<Cell<Option<Option<i64>>>> = Rc::default();
        let progress = rule.run_on_idle(|| mutable_state_of(0.0f32));
        let (d, p, it) = (done.clone(), progress.clone(), item.clone());
        rule.run_on_idle(move || {
            let scope = CoroutineScope::new_supervisor(&Dispatcher::try_main().unwrap(), CoroutineContext::new());
            scope.launch(async move {
                d.set(Some(sergi::video_export::export(&edit, &it, (160.0, 90.0), name, p).await));
            });
            std::mem::forget(scope);
        });
        let t = Instant::now();
        while done.get().is_none() {
            assert!(t.elapsed() < Duration::from_secs(60), "exported in a minute");
            // (the export looks at its progress every 250 ms of the test's clock)
            rule.main_clock().advance_time_by(50);
            std::thread::sleep(Duration::from_millis(50));
        }
        done.get().unwrap()
    };
    // two channels: the red second under, the blue one over it in the picture's right half, coming in with a fade
    let mut layers = VideoEdit::new(2000.0);
    layers.channels[0].segments[0].source_out = 1000.0;
    let over = layers.add_channel().unwrap();
    layers.channels[over].segments.push(Segment {
        enter: Some(Transition { kind: TransitionKind::Crossfade, length: 200.0 }),
        ..Segment::of(0, 1000.0, 2000.0)
    });
    layers.channels[over].placement = Placement { rect: sergi_edit::Rect01 { x: 0.5, y: 0.0, w: 0.5, h: 1.0 }, alpha: 1.0 };

    let id = export(edit, "clip_edit.mp4");
    let id = id.expect("exported");
    let out = dir.join("clip_edit.mp4");
    assert!(out.exists());
    assert_eq!(id, sergi_index::probe::item_of(&out, &std::fs::metadata(&out).unwrap(), &dir).unwrap().id);

    // a second long, upright now (90 × 160), red
    let frame = base.join("frame.jpg");
    sergi::player::keep_frame_decoder();
    assert!(sergi::player::kompoz_frame(out.to_str().unwrap(), 500, 160, &frame));
    let img = ::image::open(&frame).unwrap().to_rgb8();
    let (w, h) = img.dimensions();
    assert!(h > w, "turned: {w} × {h}");
    let [r, g, b] = img.get_pixel(w / 2, h / 2).0;
    assert!(r > 200 && g < 60 && b < 60, "red: {r} {g} {b}");
    use kompoz::media_engine::probe::{ProbeOutcome, probe_uri};
    let ProbeOutcome::Known(m) = probe_uri(out.to_str().unwrap(), &Default::default()) else { panic!("an MP4 KompozR reads") };
    let ms = m.duration_ms.unwrap_or(0);
    assert!((900..=1100).contains(&ms), "a second: {ms} ms");
    // the two channels: a second long, as wide as the source, red on the left and blue in the middle of the right half
    export(layers, "clip_layers.mp4").expect("two channels exported");
    let out = dir.join("clip_layers.mp4");
    let frame = base.join("layers.jpg");
    assert!(sergi::player::kompoz_frame(out.to_str().unwrap(), 700, 160, &frame));
    let img = ::image::open(&frame).unwrap().to_rgb8();
    let (w, h) = img.dimensions();
    assert!(w > h, "the bottom channel's picture: {w} × {h}");
    let [r, g, b] = img.get_pixel(w / 4, h / 2).0;
    assert!(r > 200 && g < 60 && b < 60, "red on the left: {r} {g} {b}");
    let [r, g, b] = img.get_pixel(3 * w / 4, h / 2).0;
    assert!(b > 200 && r < 60 && g < 60, "blue on the right: {r} {g} {b}");
    let ProbeOutcome::Known(m) = probe_uri(out.to_str().unwrap(), &Default::default()) else { panic!("an MP4 KompozR reads") };
    let ms = m.duration_ms.unwrap_or(0);
    assert!((900..=1100).contains(&ms), "a second: {ms} ms");
    let _ = std::fs::remove_dir_all(&base);
}
