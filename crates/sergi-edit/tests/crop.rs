use sergi_edit::{Corner, Rect01, centered_crop, move_corner};

fn close(a: Rect01, b: Rect01) -> bool {
    (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4 && (a.w - b.w).abs() < 1e-4 && (a.h - b.h).abs() < 1e-4
}

#[test]
fn square_from_landscape_is_centered() {
    // 200 × 100 picture, 1:1 → a 100 × 100 square in the middle
    let r = centered_crop(1.0, 200.0, 100.0);
    assert!(close(r, Rect01 { x: 0.25, y: 0.0, w: 0.5, h: 1.0 }), "{r:?}");
}

#[test]
fn wide_from_square() {
    let r = centered_crop(16.0 / 9.0, 100.0, 100.0);
    assert!((r.w - 1.0).abs() < 1e-4 && (r.h - 0.5625).abs() < 1e-4 && (r.y - 0.21875).abs() < 1e-4, "{r:?}");
}

#[test]
fn free_corner_moves_alone() {
    let r = Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    let m = move_corner(r, Corner::TopLeft, 0.1, 0.2, None, 1.0, 1.0);
    assert!(close(m, Rect01 { x: 0.1, y: 0.2, w: 0.9, h: 0.8 }), "{m:?}");
}

#[test]
fn corner_stays_inside_the_picture() {
    let r = Rect01 { x: 0.1, y: 0.1, w: 0.5, h: 0.5 };
    let m = move_corner(r, Corner::BottomRight, 0.9, 0.9, None, 1.0, 1.0);
    assert!((m.x + m.w - 1.0).abs() < 1e-4 && (m.y + m.h - 1.0).abs() < 1e-4, "{m:?}");
}

#[test]
fn crop_keeps_a_minimum_size() {
    let r = Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    let m = move_corner(r, Corner::TopLeft, 0.99, 0.99, None, 1.0, 1.0);
    assert!(m.w >= 0.1 - 1e-4 && m.h >= 0.1 - 1e-4, "{m:?}");
}

#[test]
fn ratio_is_kept_while_dragging() {
    // square picture, 1:1 crop of the whole; drag the bottom-right corner in
    let r = Rect01 { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    let m = move_corner(r, Corner::BottomRight, -0.3, -0.1, Some(1.0), 100.0, 100.0);
    assert!((m.w - m.h).abs() < 1e-4, "{m:?}");
    assert!(m.x == 0.0 && m.y == 0.0);
}
