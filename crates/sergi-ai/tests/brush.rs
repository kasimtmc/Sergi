use sergi_ai::brush;

#[test]
fn a_stroke_is_continuous_between_far_points() {
    // two touches far apart in one stroke: the line between them is painted, not just two dots
    let m = brush::mask(&[vec![(0.1, 0.5), (0.9, 0.5)]], 1000, 500, 0.02);
    for x in [100, 300, 500, 700, 900] {
        assert_eq!(m.get_pixel(x, 250)[0], 255, "x {x}");
    }
    assert_eq!(m.get_pixel(500, 10)[0], 0);
}

#[test]
fn separate_strokes_are_not_joined() {
    let m = brush::mask(&[vec![(0.1, 0.2)], vec![(0.9, 0.8)]], 1000, 500, 0.02);
    assert_eq!(m.get_pixel(100, 100)[0], 255);
    assert_eq!(m.get_pixel(900, 400)[0], 255);
    assert_eq!(m.get_pixel(500, 250)[0], 0);
}

#[test]
fn radius_is_a_share_of_the_width() {
    let m = brush::mask(&[vec![(0.5, 0.5)]], 1000, 1000, 0.02);
    assert_eq!(m.get_pixel(500 + 19, 500)[0], 255);
    assert_eq!(m.get_pixel(500 + 22, 500)[0], 0);
}
