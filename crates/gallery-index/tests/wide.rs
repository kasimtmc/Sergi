use gallery_index::wide::{Key, cells_in_box, columns_for, is_wide, move_focus};
use gallery_index::{GridEntry, Selection};

fn day(d: u32) -> GridEntry {
    GridEntry::Day(chrono::NaiveDate::from_ymd_opt(2024, 5, d).unwrap())
}

/// A header, `n` items, a header, `m` items (item i at entry i+1, then i+2 after the second header).
fn two_sections(n: usize, m: usize) -> Vec<GridEntry> {
    let mut e = vec![day(1)];
    e.extend((0..n).map(GridEntry::Item));
    e.push(day(2));
    e.extend((n..n + m).map(GridEntry::Item));
    e
}

#[test]
fn wide_from_600() {
    assert!(!is_wide(599.0));
    assert!(is_wide(600.0));
}

#[test]
fn columns_follow_width() {
    assert_eq!(columns_for(360.0), 2);
    assert_eq!(columns_for(1280.0), 7);
    assert_eq!(columns_for(1920.0), 11);
    assert_eq!(columns_for(4000.0), 12);
}

#[test]
fn focus_stays_in_range() {
    // rows: [h] [1 2 3 4 5] [6 7] [h] [9 10]   (entry indices)
    let e = two_sections(7, 2);
    assert_eq!(move_focus(1, Key::Left, &e, 5, 3), 1);
    assert_eq!(move_focus(10, Key::Right, &e, 5, 3), 10);
    assert_eq!(move_focus(10, Key::Down, &e, 5, 3), 10);
    assert_eq!(move_focus(5, Key::Right, &e, 5, 3), 6);
    // down from column 4 into a 2-cell row: its last cell
    assert_eq!(move_focus(5, Key::Down, &e, 5, 3), 7);
    // up over a header: the section above, same column
    assert_eq!(move_focus(9, Key::Up, &e, 5, 3), 6);
    assert_eq!(move_focus(10, Key::Home, &e, 5, 3), 1);
    assert_eq!(move_focus(1, Key::End, &e, 5, 3), 10);
    assert_eq!(move_focus(1, Key::PageDown, &e, 5, 2), 9);
    // a focus on a header (nothing focused yet): the first cell
    assert_eq!(move_focus(0, Key::Right, &e, 5, 3), 1);
}

#[test]
fn box_over_headers_selects_cells_only() {
    // grid rows: 0 [h], 1 [1 2 3 4 5], 2 [6 7], 3 [h], 4 [9 10]
    let e = two_sections(7, 2);
    assert_eq!(cells_in_box(&e, 5, (2, 1), (4, 0)), vec![6, 7, 9, 10]);
    // past the grid's edge: what is there
    assert_eq!(cells_in_box(&e, 5, (0, 3), (99, 99)), vec![4, 5]);
}

#[test]
fn range_without_anchor_is_one() {
    let mut s = Selection::default();
    s.select_range(&[1, 2, 3, 4], 3);
    assert_eq!(s.ids(), vec![3]);
}

#[test]
fn range_extends_from_anchor() {
    let order = [1, 2, 3, 4, 5, 6, 7];
    let mut s = Selection::default();
    s.toggle(3);
    s.select_range(&order, 6);
    assert_eq!(s.ids(), vec![3, 4, 5, 6]);
}
