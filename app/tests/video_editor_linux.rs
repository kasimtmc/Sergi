//! Linux: the video editor's screen itself, on KompozR's engine and its exports (GStreamer): its preview played by KompozR's
//! composition player, and an edit saved beside its source. An unchanged video too: the phone would cut it without
//! re-encoding, Linux exports it. Skipped where the system has no encoder KompozR can start.

use kompoz::media_transformer::Transformer;
use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::ui::video_editor::VideoEditor;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A clip of a red second, then a blue one (160 × 90, made with ffmpeg's colour source).
const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red-then-blue.mp4");

#[test]
fn the_editor_saves_a_video_beside_it() {
    let base = std::env::temp_dir().join(format!("sergi-editor-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("root").join("trip");
    std::fs::create_dir_all(&dir).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    kompoz::media::linux::player::install_media_engine();
    if !Transformer::is_supported() {
        eprintln!("no encoder KompozR can start here: skipped");
        return;
    }
    let source = dir.join("clip.mp4");
    std::fs::copy(CLIP, &source).unwrap();
    let mut item = sergi_index::probe::item_of(&source, &std::fs::metadata(&source).unwrap(), &dir).unwrap();
    item.duration_ms = 2000;

    let rule = KompozTestRule::empty();
    let closed: Rc<Cell<bool>> = Rc::default();
    let (c, it) = (closed.clone(), item.clone());
    rule.set_content(kompozable_lambda!(move || {
        let c = c.clone();
        VideoEditor(it.clone(), Arc::from(vec![it.clone()]), Rc::new(move || c.set(true)));
    }));
    let until = |what: &str, secs: u64, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(secs), "{what}");
            rule.main_clock().advance_time_by(50);
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    // (its edit is made once the video's size and length are read: two seconds)
    for _ in 0..40 {
        rule.main_clock().advance_time_by(50);
        std::thread::sleep(Duration::from_millis(50));
    }
    // the preview plays the edit: the time moves on from its start, and at the end it is back there, paused
    let shows = |text: &str| !rule.on_all_nodes_with_text(text).fetch_semantics_nodes().is_empty();
    assert!(shows("0:00  |  0:02"), "the edit's length, at its start");
    rule.on_node_with_content_description("Play").perform_click();
    until("the preview plays", 20, &|| shows("0:01  |  0:02"));
    until("back at the start at its end", 20, &|| shows("0:00  |  0:02"));
    until("paused there", 5, &|| !rule.on_all_nodes_with_content_description("Play").fetch_semantics_nodes().is_empty());
    // the main bar has no music and no sound tile any more: they are the editor's sound tools
    assert!(!shows("Music") && !shows("Sound"), "the main bar");
    // the editor's menu: back, video, sound
    rule.on_node_with_text("Editor").perform_click();
    until("the editor's menu", 5, &|| shows("Video") && shows("Sound") && shows("Back"));
    // the video tools, and the row that puts another video over this one
    rule.on_node_with_text("Video").perform_click();
    // (the row scrolls: its first tools are in this narrow window)
    until("the video tools", 5, &|| shows("Split") && shows("Speed") && shows("Earlier"));
    assert!(shows("Add channel") && shows("Video 1"), "the channel and the row that adds one");
    assert!(!shows("Add video"), "videos are added from the channels");
    rule.on_node_with_text("Back").perform_click();
    // the sound tools: the video channel's own sound, its level over them
    rule.on_node_with_text("Sound").perform_click();
    until("the sound tools", 5, &|| shows("Fade in") && shows("Back"));
    assert!(shows("Video 1  100 %"), "the touched channel's level");
    rule.on_node_with_text("Back").perform_click();
    rule.on_node_with_text("Back").perform_click();
    until("the main bar again", 5, &|| shows("Editor"));
    rule.on_node_with_text("Save").perform_click();
    until("saved and closed", 60, &|| closed.get());

    let saved: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p != &source && p.extension().is_some_and(|x| x == "mp4"))
        .collect();
    assert_eq!(saved.len(), 1, "{saved:?}");
    use kompoz::media_engine::probe::{ProbeOutcome, probe_uri};
    let ProbeOutcome::Known(m) = probe_uri(saved[0].to_str().unwrap(), &Default::default()) else { panic!("an MP4") };
    let ms = m.duration_ms.unwrap_or(0);
    assert!((1800..=2200).contains(&ms), "the whole video: {ms} ms");
    let _ = std::fs::remove_dir_all(&base);
}
