//! With Konrul there and a device paired, the grid's right-click menu sends the photo with it: the item with the
//! file's group, after the favourite and before the folder. Its own process: one UI thread.

use kompoz::prelude::*;
use kompoz::test::KompozTestRule;
use sergi::ui::grid::MediaGrid;
use sergi_index::konrul::{Device, KonrulStatus};
use sergi_index::{GridEntry, MediaItem, MediaKind, Selection};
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
fn a_paired_device_puts_konrul_in_the_menu() {
    let base = std::env::temp_dir().join(format!("sergi-grid-menu-konrul-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // (SAFETY: set before any bridge call, the test's only thread then)
    unsafe {
        std::env::set_var("SERGI_DIR", base.join("root"));
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    let rule = KompozTestRule::empty_with_viewport(IntSize::new(900, 700));
    rule.set_content(kompozable_lambda!(move || {
        let items: Arc<[MediaItem]> = Arc::from(vec![photo(1), photo(2)]);
        let columns = remember(|| mutable_state_of(4u32));
        let selection = remember(|| mutable_state_of(Selection::default()));
        let phone = Device { id: "ph1".into(), name: "Phone".into(), platform: "android".into(), online: true, takes_fling: true };
        let konrul = KonrulStatus { api_version: 4, fling_target: None, devices: vec![phone] };
        MaterialTheme(content = move || {
            MediaGrid(
                items.clone(),
                Rc::new(vec![GridEntry::Item(0), GridEntry::Item(1)]),
                columns.clone(),
                selection.clone(),
                Rc::new(|_| {}),
                konrul = Some(konrul.clone()),
            );
        });
    }));
    rule.wait_for_idle();
    rule.on_root().perform_mouse_input(|m| named_args!(m.right_click(position = Offset::new(330.0, 100.0))));
    rule.wait_for_idle();
    rule.on_node_with_text("Send with Konrul").assert_exists();
    let top = |text: &str| rule.on_node_with_text(text).get_unclipped_bounds_in_root().top;
    assert!(top("Favorite") < top("Send with Konrul") && top("Send with Konrul") < top("Show in folder"));
    let _ = std::fs::remove_dir_all(&base);
}
