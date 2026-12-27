//! The player's full-screen button takes the window full screen (not only the player's bars away), and closing the
//! player brings the window back. One test, since a process has one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::ui::player::PlayerScreen;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/red-then-blue.mp4");

#[test]
fn the_full_screen_button_takes_the_window_full_screen_and_closing_brings_it_back() {
    let base = std::env::temp_dir().join(format!("sergi-fullscreen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    kompoz::media::linux::player::install_media_engine();

    let rule = KompozTestRule::empty();
    let window: Rc<RefCell<Option<WindowFullscreen>>> = Rc::default();
    let shown = rule.run_on_idle(|| mutable_state_of(true));
    let (w, s) = (window.clone(), shown.clone());
    rule.set_content(kompozable_lambda!(move || {
        *w.borrow_mut() = Some(LocalWindowFullscreen.current());
        if s.get() {
            PlayerScreen(CLIP.to_string(), "clip".to_string(), Rc::new(|| {}));
        }
    }));
    let full = || window.borrow().as_ref().map(|f| f.is_fullscreen()).unwrap();
    let until = |what: &str, f: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(20), "{what}");
            rule.main_clock().advance_time_by(50);
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    rule.wait_for_idle();
    assert!(!full());
    rule.on_node_with_content_description("Full screen").perform_click();
    until("the window full screen", &|| full());
    rule.on_node_with_content_description("Exit full screen").perform_click();
    until("the window back", &|| !full());

    rule.on_node_with_content_description("Full screen").perform_click();
    until("full screen again", &|| full());
    rule.run_on_idle(|| shown.set(false));
    until("closing the player leaves full screen", &|| !full());
    let _ = std::fs::remove_dir_all(&base);
}
