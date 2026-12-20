use sergi_index::viewer_index_after_removal;

#[test]
fn stays_on_the_same_item_when_others_go() {
    assert_eq!(viewer_index_after_removal(&[1, 2, 3, 4], &[1, 3, 4], 2), Some(1)); // on 3
}

#[test]
fn removed_in_the_middle_goes_to_the_next() {
    assert_eq!(viewer_index_after_removal(&[1, 2, 3], &[1, 3], 1), Some(1)); // 2 gone: on 3
}

#[test]
fn removed_last_goes_to_the_one_before() {
    assert_eq!(viewer_index_after_removal(&[1, 2, 3], &[1, 2], 2), Some(1));
}

#[test]
fn removed_only_closes_the_viewer() {
    assert_eq!(viewer_index_after_removal(&[7], &[], 0), None);
}
