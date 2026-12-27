//! Files dragged from another app over a screen with a drop zone: "Drop here" shows while they are over it; dropped,
//! the photos and videos are copied into its folder and the rest left out; Sergi's own drag dropped back copies
//! nothing. One test, since a process has one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use kompoz::ui::clipboard::ClipEntry;
use kompoz::ui::draganddrop::DragAndDropTransferData;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
fn photos_and_videos_dropped_from_another_app_are_copied_into_the_folder() {
    let base = std::env::temp_dir().join(format!("sergi-drop-zone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (from, into) = (base.join("from"), base.join("Pictures").join("Sergi"));
    std::fs::create_dir_all(&from).unwrap();
    for (n, b) in [("a.jpg", b"jpg".as_slice()), ("b.mp4", b"mp4"), ("c.txt", b"txt")] {
        std::fs::write(from.join(n), b).unwrap();
    }
    let files: Vec<String> = ["a.jpg", "b.mp4", "c.txt"].iter().map(|n| from.join(n).to_string_lossy().to_string()).collect();
    let data = || DragAndDropTransferData { clip_entry: ClipEntry::with_files(files.clone()), ..Default::default() };

    let rule = KompozTestRule::empty_with_viewport(IntSize::new(800, 600));
    let to = into.clone();
    rule.set_content(kompozable_lambda!(move || {
        Box(modifier = Modifier.fill_max_size(), content = {
            let to = to.clone();
            move || sergi::ui::drop::DropZone(to.clone())
        });
    }));
    let shown = || !rule.on_all_nodes_with_text("Drop here").fetch_semantics_nodes().is_empty();
    let middle = Offset::new(400.0, 300.0);
    let host = rule.host();
    assert!(!shown());

    // over the window: the zone wants files and says so
    assert!(host.external_drag_entered(vec!["text/uri-list".into()]));
    assert!(host.external_drag_moved(middle));
    rule.wait_for_idle();
    assert!(shown(), "\"Drop here\" while files are over it");

    // dropped: the photo and the video copied in, the text file left out
    assert!(host.external_drop(data(), middle));
    rule.wait_for_idle();
    assert!(!shown(), "the frame goes once dropped");
    let t = Instant::now();
    while !(into.join("a.jpg").exists() && into.join("b.mp4").exists()) {
        assert!(t.elapsed() < Duration::from_secs(10), "the copies are made");
        rule.main_clock().advance_time_by(50);
        std::thread::sleep(Duration::from_millis(20));
        rule.wait_for_idle();
    }
    assert_eq!(std::fs::read(into.join("a.jpg")).unwrap(), b"jpg");
    assert!(!into.join("c.txt").exists());
    assert!(from.join("a.jpg").exists(), "copies: the dropped files stay");

    // Sergi's own drag dropped back: nothing copied
    sergi::dragging::set_own_drag(true);
    host.external_drag_entered(vec!["text/uri-list".into()]);
    host.external_drag_moved(middle);
    assert!(!host.external_drop(data(), middle), "Sergi's own drag isn't taken");
    sergi::dragging::set_own_drag(false);
    std::thread::sleep(Duration::from_millis(300));
    rule.wait_for_idle();
    assert!(!into.join("a (2).jpg").exists());

    let _ = std::fs::remove_dir_all(&base);
    let _: PathBuf = base;
}
