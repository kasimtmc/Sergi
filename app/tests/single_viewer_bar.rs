//! A photo another app opened in Sergi: a tap on it hides the bar over it (back, its name, share), the next one
//! shows it again. One test, since a process has one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

#[test]
fn a_tap_on_a_photo_from_another_app_hides_its_bar_and_the_next_shows_it() {
    let rule = KompozTestRule::empty_with_viewport(IntSize::new(800, 600));
    rule.set_content(kompozable_lambda!(move || {
        let paths: Arc<[PathBuf]> = Arc::from(vec![PathBuf::from("/nowhere/from-elsewhere.jpg")]);
        let paths = remember(move || paths);
        sergi::ui::single_viewer::SingleViewer(paths, false, Rc::new(|| {}));
    }));
    let bar = || !rule.on_all_nodes_with_text("from-elsewhere.jpg").fetch_semantics_nodes().is_empty();
    let tap = || {
        rule.on_root().perform_mouse_input(|m| named_args!(m.click(position = Offset::new(400.0, 300.0))));
        // (a tap is one once no second one made it a double tap)
        for _ in 0..12 {
            rule.main_clock().advance_time_by(50);
        }
        rule.wait_for_idle();
    };
    rule.wait_for_idle();
    assert!(bar(), "opened: the bar is there");
    tap();
    assert!(!bar(), "a tap: the bar is gone, the photo is whole");
    tap();
    assert!(bar(), "the next tap: the bar is back");
}
