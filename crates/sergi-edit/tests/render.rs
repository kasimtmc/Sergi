#![allow(clippy::field_reassign_with_default)] // (a test sets the one tool it is about)

use sergi_edit::*;
use image::{Rgba, RgbaImage};

fn solid(w: u32, h: u32, c: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(w, h, Rgba([c[0], c[1], c[2], 255]))
}

/// Left half dark, right half bright: for contrast and geometry.
fn halves(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, _| if x < w / 2 { Rgba([60, 60, 60, 255]) } else { Rgba([200, 200, 200, 255]) })
}

fn luma(p: &Rgba<u8>) -> f32 {
    0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
}

#[test]
fn identity_leaves_pixels() {
    let src = halves(40, 20);
    let s = EditStack::default();
    assert!(s.is_identity());
    assert_eq!(render(&src, &s, None), src);
}

#[test]
fn exposure_brightens() {
    let src = solid(4, 4, [100, 100, 100]);
    let mut s = EditStack::default();
    s.adjust.exposure = 0.5;
    assert!(luma(render(&src, &s, None).get_pixel(0, 0)) > 120.0);
}

#[test]
fn contrast_spreads() {
    let src = halves(40, 20);
    let mut s = EditStack::default();
    s.adjust.contrast = 0.5;
    let out = render(&src, &s, None);
    assert!(luma(out.get_pixel(0, 0)) < 60.0);
    assert!(luma(out.get_pixel(39, 0)) > 200.0);
}

#[test]
fn saturation_minus_one_is_gray() {
    let src = solid(4, 4, [200, 50, 50]);
    let mut s = EditStack::default();
    s.adjust.saturation = -1.0;
    let p = *render(&src, &s, None).get_pixel(1, 1);
    assert!((p[0] as i32 - p[1] as i32).abs() <= 1 && (p[1] as i32 - p[2] as i32).abs() <= 1, "{p:?}");
}

#[test]
fn temperature_warms_red_over_blue() {
    let src = solid(4, 4, [128, 128, 128]);
    let mut s = EditStack::default();
    s.adjust.temperature = 1.0;
    let p = *render(&src, &s, None).get_pixel(0, 0);
    assert!(p[0] > p[2] + 20, "{p:?}");
}

#[test]
fn crop_size() {
    let src = halves(100, 50);
    let mut s = EditStack::default();
    s.crop = Some(Rect01 { x: 0.5, y: 0.0, w: 0.5, h: 0.5 });
    let out = render(&src, &s, None);
    assert_eq!(out.dimensions(), (50, 25));
    assert!(luma(out.get_pixel(0, 0)) > 150.0); // the bright half
}

#[test]
fn quarter_turn_swaps_dims() {
    let src = halves(40, 20);
    let mut s = EditStack::default();
    s.quarter_turns = 1; // clockwise
    let out = render(&src, &s, None);
    assert_eq!(out.dimensions(), (20, 40));
    // the left (dark) half is on top after a clockwise turn
    assert!(luma(out.get_pixel(10, 5)) < 100.0);
    assert!(luma(out.get_pixel(10, 35)) > 150.0);
}

#[test]
fn flip_mirrors() {
    let src = halves(40, 20);
    let mut s = EditStack::default();
    s.flip_h = true;
    let out = render(&src, &s, None);
    assert!(luma(out.get_pixel(0, 0)) > 150.0);
}

#[test]
fn straighten_has_no_empty_corners() {
    let src = solid(200, 100, [255, 0, 0]);
    let mut s = EditStack::default();
    s.straighten = 10.0;
    let out = render(&src, &s, None);
    assert!(out.width() < 200 && out.height() < 100);
    let (w, h) = out.dimensions();
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        let p = out.get_pixel(x, y);
        assert!(p[0] > 240 && p[3] == 255, "corner {x},{y}: {p:?}");
    }
    // the same shape as before
    assert!(((w as f32 / h as f32) - 2.0).abs() < 0.05);
}

#[test]
fn render_downscales_to_max_side() {
    let src = halves(400, 200);
    let out = render(&src, &EditStack::default(), Some(100));
    assert_eq!(out.dimensions(), (100, 50));
    // smaller already: as it is
    assert_eq!(render(&src, &EditStack::default(), Some(1000)).dimensions(), (400, 200));
}

#[test]
fn filters_differ_from_original() {
    let src = RgbaImage::from_fn(16, 16, |x, y| Rgba([(x * 15) as u8, (y * 15) as u8, 120, 255]));
    for f in Filter::ALL {
        let mut s = EditStack::default();
        s.filter = Some(f);
        assert_ne!(render(&src, &s, None), src, "{f:?}");
    }
}

#[test]
fn vignette_darkens_corners() {
    let src = solid(100, 100, [180, 180, 180]);
    let mut s = EditStack::default();
    s.adjust.vignette = 1.0;
    let out = render(&src, &s, None);
    assert!(luma(out.get_pixel(0, 0)) < luma(out.get_pixel(50, 50)) - 30.0);
}

#[test]
fn sharpness_raises_edge_contrast() {
    let src = halves(40, 20);
    let mut s = EditStack::default();
    s.adjust.sharpness = 1.0;
    let out = render(&src, &s, None);
    // next to the edge the dark side gets darker, the bright side brighter
    assert!(luma(out.get_pixel(19, 10)) < 60.0);
    assert!(luma(out.get_pixel(20, 10)) > 200.0);
}
