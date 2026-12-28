//! A button that is only an icon tells what it does in a tooltip: the mouse over it shows its description, leaving
//! hides it. One test, since a process has one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;

#[test]
fn an_icon_buttons_description_shows_in_a_tooltip_while_the_mouse_is_over_it() {
    let rule = KompozTestRule::empty_with_viewport(IntSize::new(400, 400));
    rule.set_content(kompozable_lambda!(move || {
        Box(modifier = Modifier.fill_max_size().padding(150.dp()), content = || {
            IconButton(on_click = || {}, content = || sergi::ui::tip::TipIcon(sergi::ui::icons::Search(), Some("Ara".to_string())));
        });
    }));
    let shown = || !rule.on_all_nodes_with_text("Ara").fetch_semantics_nodes().is_empty();
    let host = rule.host();
    // (the description's node is the button's whole 40 px; 5 px in from its left edge: inside the round button,
    // outside the 24 px icon in its middle)
    let button = rule.on_node_with_content_description("Ara").get_unclipped_bounds_in_root();
    assert!(button.width() >= 40.0, "{button:?}");
    let beside_icon = Offset::new(button.left + 5.0, button.center().y);
    assert!(!shown(), "no tooltip before the mouse comes");

    host.pointer_move(beside_icon, -1, 0);
    rule.advance_frame();
    rule.wait_for_idle();
    assert!(shown(), "the description over the button while the mouse is on it");
    let tip = rule.on_node_with_text("Ara").get_unclipped_bounds_in_root();
    assert!(tip.bottom <= button.top, "above the button: {tip:?} {button:?}");

    host.pointer_move(Offset::new(10.0, 10.0), -1, 0);
    rule.advance_frame();
    rule.wait_for_idle();
    assert!(!shown(), "gone once the mouse leaves");
}
