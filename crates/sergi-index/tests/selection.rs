use sergi_index::Selection;

const ORDER: [i64; 6] = [10, 11, 12, 13, 14, 15];

#[test]
fn long_press_starts_selection() {
    let mut s = Selection::default();
    assert!(!s.is_active());
    s.start(12);
    assert!(s.is_active());
    assert_eq!(s.ids(), vec![12]);
}

#[test]
fn tap_toggles_while_active() {
    let mut s = Selection::default();
    s.start(12);
    s.toggle(14);
    s.toggle(12);
    assert_eq!(s.ids(), vec![14]);
}

#[test]
fn drag_selects_range_both_directions() {
    let mut s = Selection::default();
    s.start(12);
    s.range_to(14, &ORDER);
    assert_eq!(s.ids(), vec![12, 13, 14]);
    // dragging back past the anchor: the range is anchor..=here, what the drag left is let go
    s.range_to(10, &ORDER);
    assert_eq!(s.ids(), vec![10, 11, 12]);
}

#[test]
fn range_keeps_what_was_selected_before_the_drag() {
    let mut s = Selection::default();
    s.start(15);
    s.toggle(10);
    s.start_drag(12);
    s.range_to(13, &ORDER);
    assert_eq!(s.ids(), vec![10, 12, 13, 15]);
}

#[test]
fn section_header_toggles_whole_day() {
    let mut s = Selection::default();
    s.toggle_all(&[11, 12]);
    assert_eq!(s.ids(), vec![11, 12]);
    s.toggle(12);
    s.toggle_all(&[11, 12]); // not all selected: selects all
    assert_eq!(s.ids(), vec![11, 12]);
    s.toggle_all(&[11, 12]); // all selected: lets all go
    assert!(!s.is_active());
}

#[test]
fn selection_drops_ids_that_disappear() {
    let mut s = Selection::default();
    s.toggle_all(&[10, 11, 12]);
    s.retain(&[10, 12, 13]);
    assert_eq!(s.ids(), vec![10, 12]);
}

#[test]
fn clear_ends_selection() {
    let mut s = Selection::default();
    s.start(10);
    s.clear();
    assert!(!s.is_active());
    assert!(!s.contains(10));
}
