//! A desktop mouse over the playing video: the controls hide after it rests for 3 s, come back as it moves, and its
//! moving keeps them up. One test, since a process has one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::ui::player::PlayerScreen;
use std::rc::Rc;
use std::time::{Duration, Instant};

const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red-then-blue.mp4");

#[test]
fn the_mouse_resting_hides_the_controls_and_moving_brings_them_back() {
    let base = std::env::temp_dir().join(format!("sergi-player-mouse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    kompoz::media::linux::player::install_media_engine();

    let rule = KompozTestRule::empty_with_viewport(IntSize::new(1200, 800));
    rule.set_content(kompozable_lambda!(move || {
        PlayerScreen(CLIP.to_string(), "clip".to_string(), Rc::new(|| {}));
    }));
    let shown = || !rule.on_all_nodes_with_content_description("Full screen").fetch_semantics_nodes().is_empty();
    let advance = |ms: i64| {
        for _ in 0..(ms / 50) {
            rule.main_clock().advance_time_by(50);
            std::thread::sleep(Duration::from_millis(5));
        }
        rule.wait_for_idle();
    };
    // (the clip repeats: its 2 s would otherwise end on a busy machine, and an ended video keeps its controls)
    rule.on_node_with_content_description("Loop").perform_click();
    rule.wait_for_idle();
    // playing: the controls hide by themselves
    let t = Instant::now();
    while shown() {
        assert!(t.elapsed() < Duration::from_secs(20), "the controls hide as it plays");
        advance(500);
    }
    // the mouse moved over the picture: back (away from the buttons in the middle, whose tooltips would open)
    rule.on_root().perform_mouse_input(|m| m.move_to(Offset::new(300.0, 250.0)));
    rule.wait_for_idle();
    assert!(shown(), "the mouse moving shows the controls");
    // moving now and then keeps them up
    for x in [320.0, 340.0, 360.0] {
        advance(2000);
        rule.on_root().perform_mouse_input(|m| m.move_to(Offset::new(x, 250.0)));
        rule.wait_for_idle();
        assert!(shown(), "still moving: the controls stay");
    }
    // resting: gone again
    advance(3500);
    assert!(!shown(), "the mouse resting hides the controls");
    let _ = std::fs::remove_dir_all(&base);
}
