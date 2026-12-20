use sergi_edit::{Adjust, EditStack, Tool, render};
use image::{Rgba, RgbaImage};

#[test]
fn every_tool_reads_back_what_was_set() {
    for (n, t) in Tool::all().enumerate() {
        let v = 0.04 * (n as f32 + 1.0);
        let a = Adjust::default().with(t, v);
        assert_eq!(a.get(t), v, "{t:?}");
        // and only that tool changed
        assert!(Tool::all().filter(|x| *x != t).all(|x| a.get(x) == 0.0), "{t:?}");
        assert_eq!(Adjust::default().with(t, -0.5).get(t), if t.one_way() { 0.0 } else { -0.5 }, "{t:?}");
    }
}

#[test]
fn every_tool_changes_the_picture() {
    let src = RgbaImage::from_fn(160, 120, |x, y| {
        let edge = if (x / 20 + y / 20) % 2 == 0 { 60 } else { 0 };
        Rgba([(40 + x + edge) as u8, (60 + y) as u8, (90 + (x * 7 + y * 13) % 23) as u8, 255])
    });
    for t in Tool::all() {
        for v in [1.0, -1.0] {
            if v < 0.0 && t.one_way() {
                continue;
            }
            let s = EditStack { adjust: Adjust::default().with(t, v), ..EditStack::default() };
            let out = render(&src, &s, None);
            assert_eq!(out.dimensions(), src.dimensions());
            assert_ne!(out, src, "{t:?} {v}");
        }
    }
}
