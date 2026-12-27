//! A photo another app opens in Sergi that has to be copied first: while it comes, its screen shows that it comes,
//! not the photo opened before; if it can't be read, it says so. One test, since a process has one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

#[test]
fn a_photo_still_coming_from_another_app_shows_that_it_comes_then_that_it_failed() {
    let rule = KompozTestRule::empty_with_viewport(IntSize::new(800, 600));
    let failed = mutable_state_of(false);
    let f = failed.clone();
    rule.set_content(kompozable_lambda!(move || {
        let paths: Arc<[PathBuf]> = Arc::from(Vec::<PathBuf>::new());
        sergi::ui::single_viewer::SingleViewer(paths, f.get(), Rc::new(|| {}));
    }));
    let says = |t: &str| !rule.on_all_nodes_with_text(t).fetch_semantics_nodes().is_empty();
    rule.wait_for_idle();
    assert!(!says("This file can't be shown"), "coming: not failed yet");
    failed.set(true);
    rule.wait_for_idle();
    assert!(says("This file can't be shown"), "unreadable: said so");
}
