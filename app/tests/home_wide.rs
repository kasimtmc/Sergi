//! A wide window's home screen is the phone's: the tabs in the pill at the bottom, search and settings at the top
//! right (no sidebar). Its own process: one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::state::Library;
use sergi::ui::shell::Shell;
use std::rc::Rc;

#[test]
fn a_wide_window_keeps_the_phones_pill_and_top_buttons() {
    let base = std::env::temp_dir().join(format!("sergi-home-wide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    let rule = KompozTestRule::empty_with_viewport(IntSize::new(1400, 900));
    rule.set_content(kompozable_lambda!(move || {
        Shell(Library::default(), Rc::new(|_, _| {}));
    }));
    rule.wait_for_idle();
    rule.on_node_with_content_description("Search").assert_exists();
    rule.on_node_with_content_description("Settings").assert_exists();
    // the pill's tabs: icons named by their tab (the sidebar's were written under the icon)
    rule.on_node_with_content_description("Albums").assert_exists();
    let tops = rule.on_node_with_content_description("Search").get_unclipped_bounds_in_root();
    assert!(tops.left > 1400.0 / 2.0 && tops.top < 900.0 / 4.0, "search at the top right: {tops:?}");
    let _ = std::fs::remove_dir_all(&base);
}
