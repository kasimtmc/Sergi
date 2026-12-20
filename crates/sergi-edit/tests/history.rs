use sergi_edit::{EditStack, History};

fn with_exposure(v: f32) -> EditStack {
    let mut s = EditStack::default();
    s.adjust.exposure = v;
    s
}

#[test]
fn starts_at_the_original() {
    let h = History::new();
    assert_eq!(*h.current(), EditStack::default());
    assert!(!h.can_undo() && !h.can_redo() && !h.changed());
}

#[test]
fn undo_and_redo() {
    let mut h = History::new();
    h.push(with_exposure(0.1));
    h.push(with_exposure(0.2));
    assert!(h.undo());
    assert_eq!(h.current().adjust.exposure, 0.1);
    assert!(h.redo());
    assert_eq!(h.current().adjust.exposure, 0.2);
    assert!(!h.redo());
}

#[test]
fn push_after_undo_drops_the_redo() {
    let mut h = History::new();
    h.push(with_exposure(0.1));
    h.push(with_exposure(0.2));
    h.undo();
    h.push(with_exposure(0.5));
    assert!(!h.can_redo());
    h.undo();
    assert_eq!(h.current().adjust.exposure, 0.1);
}

#[test]
fn same_as_current_is_not_a_step() {
    let mut h = History::new();
    h.push(EditStack::default());
    assert!(!h.can_undo());
}

#[test]
fn changed_means_not_the_original() {
    let mut h = History::new();
    h.push(with_exposure(0.1));
    assert!(h.changed());
    h.push(EditStack::default());
    assert!(!h.changed()); // back to the original by hand
}

#[test]
fn live_value_is_shown_but_not_a_step() {
    // a slider drags: the preview follows `live`; letting go pushes once
    let mut h = History::new();
    h.set_live(with_exposure(0.3));
    assert_eq!(h.shown().adjust.exposure, 0.3);
    assert!(!h.can_undo());
    h.commit_live();
    assert!(h.can_undo());
    assert_eq!(h.current().adjust.exposure, 0.3);
}
