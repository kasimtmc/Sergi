//! A right click on a photo of the grid opens its menu: Sergi's own of frosted glass where the platform has none of
//! its own (as here), the items in their groups, the one picked done and the menu closed. Its own process: one UI
//! thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::ui::grid::MediaGrid;
use sergi_index::{GridEntry, MediaItem, MediaKind, Selection};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

fn photo(id: i64) -> MediaItem {
    MediaItem {
        id,
        path: format!("/p/{id}.jpg"),
        mime: "image/jpeg".into(),
        kind: MediaKind::Image,
        taken_ms: 0,
        modified_ms: 0,
        width: 1,
        height: 1,
        size: 1,
        duration_ms: 0,
        bucket_id: 0,
        bucket_name: String::new(),
        favorite: false,
        trashed: false,
        expires_ms: 0,
        offline: false,
    }
}

#[test]
fn a_right_click_on_a_photo_opens_its_menu() {
    let base = std::env::temp_dir().join(format!("sergi-grid-menu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    let opened = Rc::new(Cell::new(None::<usize>));
    let rule = KompozTestRule::empty_with_viewport(IntSize::new(900, 700));
    let seen = opened.clone();
    rule.set_content(kompozable_lambda!(move || {
        let items: Arc<[MediaItem]> = Arc::from(vec![photo(1), photo(2)]);
        let columns = remember(|| mutable_state_of(4u32));
        let selection = remember(|| mutable_state_of(Selection::default()));
        let seen = seen.clone();
        MaterialTheme(content = move || {
            let seen = seen.clone();
            MediaGrid(items.clone(), Rc::new(vec![GridEntry::Item(0), GridEntry::Item(1)]), columns.clone(), selection.clone(), Rc::new(move |x| seen.set(Some(x))));
        });
    }));
    rule.wait_for_idle();
    rule.on_node_with_text("Open").assert_does_not_exist();
    // (the second photo's cell: four in a line of 900 px)
    rule.on_root().perform_mouse_input(|m| named_args!(m.right_click(position = Offset::new(330.0, 100.0))));
    rule.wait_for_idle();
    for item in ["Open", "Edit", "Favorite", "Show in folder", "Copy path", "Move to trash"] {
        rule.on_node_with_text(item).assert_exists();
    }
    // (no Konrul given to the grid: nothing to send with)
    rule.on_node_with_text("Send with Konrul").assert_does_not_exist();
    // opening comes first, what takes the photo away last
    let top = |text: &str| rule.on_node_with_text(text).get_unclipped_bounds_in_root().top;
    assert!(top("Open") < top("Favorite") && top("Favorite") < top("Copy path") && top("Copy path") < top("Move to trash"));
    rule.on_node_with_text("Open").perform_click();
    rule.wait_for_idle();
    assert_eq!(opened.get(), Some(1), "the photo under the pointer opened");
    rule.on_node_with_text("Copy path").assert_does_not_exist();
    let _ = std::fs::remove_dir_all(&base);
}
