//! Settings has Sergi's updates as Konrul has them: its version, the Check button, and the switch for the checks by
//! themselves, which the setting follows. Its own process: one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::settings::{self, Language};
use std::rc::Rc;

#[test]
fn settings_show_the_version_check_and_the_switch_for_checks_by_themselves() {
    let home = std::env::temp_dir().join(format!("sergi-updates-card-{}", std::process::id()));
    std::fs::create_dir_all(home.join("pics")).unwrap();
    unsafe {
        std::env::set_var("SERGI_DIR", home.join("pics"));
        std::env::set_var("XDG_DATA_HOME", home.join("data"));
        std::env::set_var("XDG_CACHE_HOME", home.join("cache"));
    }
    settings::change(|s| {
        s.language = Language::English;
        s.update_check = true;
    });
    let rule = KompozTestRule::empty();
    rule.set_content(kompozable_lambda!(|| sergi::ui::settings::SettingsScreen(Rc::new(|| {}))));
    rule.wait_for_idle();
    rule.on_node_with_text(&format!("Sergi {}", env!("CARGO_PKG_VERSION"))).assert_exists();
    rule.on_node_with_text("Check").assert_exists();
    rule.on_node_with_text("Check for updates automatically").perform_scroll_to().perform_click();
    rule.wait_for_idle();
    assert!(!settings::get().update_check, "the switch turned the checks by themselves off");
    rule.on_node_with_text("Check for updates automatically").perform_scroll_to().perform_click();
    rule.wait_for_idle();
    assert!(settings::get().update_check, "and on again");
    let _ = std::fs::remove_dir_all(&home);
}
