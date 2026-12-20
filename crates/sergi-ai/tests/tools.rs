//! The three tools against the real models (`models/` at the workspace's root; a test is skipped without them).

use sergi_ai::{Models, Point, background, erase, select};
use image::{GrayImage, Luma, Rgba, RgbaImage};
use std::path::PathBuf;
use std::time::Instant;

fn models() -> Option<Models> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models");
    let m = Models::at(dir);
    if m.all_present() { Some(m) } else {
        eprintln!("skipped: no models in models/");
        None
    }
}

const W: u32 = 512;
const H: u32 = 384;
const R: f32 = 100.0;

/// A blue disc on white, in the middle.
fn disc() -> RgbaImage {
    RgbaImage::from_fn(W, H, |x, y| {
        let (dx, dy) = (x as f32 - W as f32 / 2.0, y as f32 - H as f32 / 2.0);
        if (dx * dx + dy * dy).sqrt() < R { Rgba([30, 60, 200, 255]) } else { Rgba([250, 250, 250, 255]) }
    })
}

fn inside(x: u32, y: u32, r: f32) -> bool {
    let (dx, dy) = (x as f32 - W as f32 / 2.0, y as f32 - H as f32 / 2.0);
    (dx * dx + dy * dy).sqrt() < r
}

/// The share of `region`'s pixels the mask takes (> 127).
fn share(mask: &GrayImage, region: impl Fn(u32, u32) -> bool) -> f32 {
    let (mut on, mut n) = (0u32, 0u32);
    for (x, y, p) in mask.enumerate_pixels() {
        if region(x, y) {
            n += 1;
            on += (p[0] > 127) as u32;
        }
    }
    on as f32 / n.max(1) as f32
}

#[test]
fn matte_finds_the_subject() {
    let Some(m) = models() else { return };
    let t = Instant::now();
    let matte = background::matte(&m, &disc()).unwrap();
    eprintln!("matte: {:?}", t.elapsed());
    assert_eq!(matte.dimensions(), (W, H));
    assert!(share(&matte, |x, y| inside(x, y, R * 0.8)) > 0.9);
    assert!(share(&matte, |x, y| !inside(x, y, R * 1.3)) < 0.05);
}

#[test]
fn cut_out_makes_the_background_clear() {
    let mut matte = GrayImage::new(4, 4);
    matte.put_pixel(1, 1, Luma([255]));
    let out = background::cut_out(&RgbaImage::from_pixel(4, 4, Rgba([9, 9, 9, 255])), &matte);
    assert_eq!(out.get_pixel(1, 1)[3], 255);
    assert_eq!(out.get_pixel(0, 0)[3], 0);
}

#[test]
fn tap_selects_the_shape() {
    let Some(m) = models() else { return };
    let t = Instant::now();
    let seg = select::Segmenter::new(&m, &disc()).unwrap();
    eprintln!("select encoder: {:?}", t.elapsed());
    let t = Instant::now();
    let mask = seg.mask(&[Point { x: W as f32 / 2.0, y: H as f32 / 2.0, positive: true }]).unwrap();
    eprintln!("select decoder: {:?}", t.elapsed());
    assert_eq!(mask.dimensions(), (W, H));
    assert!(share(&mask, |x, y| inside(x, y, R * 0.8)) > 0.9);
    assert!(share(&mask, |x, y| !inside(x, y, R * 1.3)) < 0.05);
}

/// A left-to-right gradient with a black square hole in the middle (and its mask).
fn holed() -> (RgbaImage, GrayImage, RgbaImage) {
    let clean = RgbaImage::from_fn(256, 256, |x, _| Rgba([x as u8, 128, 255 - x as u8, 255]));
    let hole = |x: u32, y: u32| (108..148).contains(&x) && (108..148).contains(&y);
    let img = RgbaImage::from_fn(256, 256, |x, y| if hole(x, y) { Rgba([0, 0, 0, 255]) } else { *clean.get_pixel(x, y) });
    let mask = GrayImage::from_fn(256, 256, |x, y| Luma([if hole(x, y) { 255 } else { 0 }]));
    (img, mask, clean)
}

#[test]
fn erase_fills_a_hole() {
    let Some(m) = models() else { return };
    let (img, mask, clean) = holed();
    let t = Instant::now();
    let out = erase::erase(&m, &img, &mask).unwrap();
    eprintln!("erase: {:?}", t.elapsed());
    let mut diff = 0.0;
    let mut n = 0.0;
    for y in 112..144 {
        for x in 112..144 {
            for c in 0..3 {
                diff += (out.get_pixel(x, y)[c] as f32 - clean.get_pixel(x, y)[c] as f32).abs();
                n += 1.0;
            }
        }
    }
    assert!(diff / n < 30.0, "mean difference {}", diff / n);
}

#[test]
fn erase_empty_mask_is_identity() {
    let Some(m) = models() else { return };
    let (img, _, _) = holed();
    assert_eq!(erase::erase(&m, &img, &GrayImage::new(256, 256)).unwrap(), img);
}

#[test]
fn erase_touches_only_the_mask_area() {
    let Some(m) = models() else { return };
    // a big picture with a small hole: far from it, nothing changes
    let mut img = RgbaImage::from_fn(2000, 1500, |x, y| Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
    let mut mask = GrayImage::new(2000, 1500);
    for y in 700..760 {
        for x in 900..960 {
            img.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            mask.put_pixel(x, y, Luma([255]));
        }
    }
    let out = erase::erase(&m, &img, &mask).unwrap();
    assert_eq!(out.dimensions(), img.dimensions());
    for (x, y) in [(10, 10), (1990, 1490), (500, 750), (1500, 200)] {
        assert_eq!(out.get_pixel(x, y), img.get_pixel(x, y));
    }
}

#[test]
fn missing_model_is_an_error() {
    let m = Models::at(PathBuf::from("/nonexistent"));
    assert!(!m.all_present());
    assert!(background::matte(&m, &disc()).is_err());
}

/// What the app gives: the object still in the hole (a red square on the gradient), not a black hole.
#[test]
fn erase_removes_an_object_not_just_fills_black() {
    let Some(m) = models() else { return };
    let clean = RgbaImage::from_fn(512, 512, |x, _| Rgba([(x / 2) as u8, 128, 255 - (x / 2) as u8, 255]));
    let object = |x: u32, y: u32| (200..312).contains(&x) && (200..312).contains(&y);
    let img = RgbaImage::from_fn(512, 512, |x, y| if object(x, y) { Rgba([230, 20, 20, 255]) } else { *clean.get_pixel(x, y) });
    let mask = GrayImage::from_fn(512, 512, |x, y| Luma([if object(x, y) { 255 } else { 0 }]));
    let out = erase::erase(&m, &img, &mask).unwrap();
    let (mut red, mut diff, mut n) = (0.0, 0.0, 0.0);
    for y in 210..302 {
        for x in 210..302 {
            let p = out.get_pixel(x, y);
            red += (p[0] as f32 - p[2] as f32).max(0.0) - (clean.get_pixel(x, y)[0] as f32 - clean.get_pixel(x, y)[2] as f32).max(0.0);
            for c in 0..3 {
                diff += (p[c] as f32 - clean.get_pixel(x, y)[c] as f32).abs();
            }
            n += 1.0;
        }
    }
    eprintln!("extra red {:.1}, mean difference {:.1}", red / n, diff / (3.0 * n));
    assert!(diff / (3.0 * n) < 30.0, "mean difference {}", diff / (3.0 * n));
}

/// As Select gives it: a tight mask; the object's soft edge and shadow are outside it (here a blue disc with a
/// 10 px soft rim and a shadow below). What is left must not be blue.
#[test]
fn erase_with_a_tight_mask_leaves_no_halo() {
    let Some(m) = models() else { return };
    let (cx, cy, r) = (256.0f32, 240.0f32, 80.0f32);
    let bg = |x: u32, y: u32| {
        let n = ((x * 7 + y * 13) % 17) as f32; // a little texture
        [200.0 - y as f32 * 0.1 + n, 190.0 - y as f32 * 0.1 + n, 170.0 - y as f32 * 0.1 + n]
    };
    let img = RgbaImage::from_fn(512, 512, |x, y| {
        let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
        let mut c = bg(x, y);
        // shadow: a dark ellipse under the disc
        let sd = ((x as f32 - cx) / 100.0).powi(2) + ((y as f32 - (cy + 90.0)) / 20.0).powi(2);
        if sd < 1.0 {
            c = c.map(|v| v * (0.55 + 0.45 * sd));
        }
        // the disc, its rim fading over 10 px
        let a = ((r + 10.0 - d) / 10.0).clamp(0.0, 1.0);
        let blue = [40.0, 90.0, 220.0];
        let p = [0, 1, 2].map(|i| (c[i] * (1.0 - a) + blue[i] * a).clamp(0.0, 255.0) as u8);
        Rgba([p[0], p[1], p[2], 255])
    });
    // the tight mask: the disc's solid part only
    let mask = GrayImage::from_fn(512, 512, |x, y| {
        Luma([if ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt() < r { 255 } else { 0 }])
    });
    let out = erase::erase(&m, &img, &mask).unwrap();
    // inside and around the disc: how blue is it (blue over the background's own balance)?
    let (mut blue, mut n) = (0.0, 0.0);
    for y in 150..335 {
        for x in 166..346 {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            if d < r + 10.0 {
                let p = out.get_pixel(x, y);
                blue += (p[2] as f32 - p[0] as f32).max(0.0);
                n += 1.0;
            }
        }
    }
    eprintln!("blue left: {:.1}", blue / n);
    assert!(blue / n < 8.0, "blue left {}", blue / n);
}

/// A tall, narrow photo with a big hole (as a portrait photo with a big object): the fill must keep the stripes'
/// spacing — the region squeezed into LaMa's square would bend them.
#[test]
fn erase_big_hole_in_a_tall_picture_keeps_proportions() {
    let Some(m) = models() else { return };
    let (w, h) = (600u32, 1600u32);
    let clean = RgbaImage::from_fn(w, h, |_, y| if (y / 24) % 2 == 0 { Rgba([220, 210, 190, 255]) } else { Rgba([90, 80, 70, 255]) });
    let hole = |x: u32, y: u32| (150..450).contains(&x) && (600..1000).contains(&y);
    let img = RgbaImage::from_fn(w, h, |x, y| if hole(x, y) { Rgba([40, 90, 220, 255]) } else { *clean.get_pixel(x, y) });
    let mask = GrayImage::from_fn(w, h, |x, y| Luma([if hole(x, y) { 255 } else { 0 }]));
    let out = erase::erase(&m, &img, &mask).unwrap();
    let (mut diff, mut n) = (0.0, 0.0);
    for y in 650..950 {
        for x in 200..400 {
            for c in 0..3 {
                diff += (out.get_pixel(x, y)[c] as f32 - clean.get_pixel(x, y)[c] as f32).abs();
            }
            n += 3.0;
        }
    }
    eprintln!("tall: mean difference {:.1}", diff / n);
    assert!(diff / n < 45.0, "mean difference {}", diff / n);
}


/// A rounded tile on a plain cream ground with a grid of dots (an illustration): the fill is the ground's tone
/// everywhere, no patch the tile's shape (LaMa's own fill came out a few shades off in blotches).
#[test]
fn erase_on_a_plain_ground_leaves_no_patch() {
    let Some(m) = models() else { return };
    let (w, h) = (680u32, 384u32);
    let ground = [245u8, 240, 230];
    let dot = |x: u32, y: u32| (x % 36) < 4 && (y % 36) < 4;
    let tile = |x: u32, y: u32| (80..200).contains(&x) && (120..240).contains(&y);
    let img = RgbaImage::from_fn(w, h, |x, y| {
        if tile(x, y) {
            Rgba([100, 190, 235, 255])
        } else if dot(x, y) {
            Rgba([200, 190, 170, 255])
        } else {
            Rgba([ground[0], ground[1], ground[2], 255])
        }
    });
    let mask = GrayImage::from_fn(w, h, |x, y| Luma([if tile(x, y) { 255 } else { 0 }]));
    let out = erase::erase(&m, &img, &mask).unwrap();
    // the fill's ground (away from where dots would be): its mean and its worst blotch (a 12 px block's mean)
    let (mut worst, mut total, mut n) = (0f32, 0f32, 0f32);
    for by in (124..236).step_by(12) {
        for bx in (84..196).step_by(12) {
            let (mut sum, mut k) = (0f32, 0f32);
            for y in by..by + 12 {
                for x in bx..bx + 12 {
                    if (x % 36) < 8 || (y % 36) < 8 {
                        continue;
                    }
                    for (c, g) in ground.iter().enumerate() {
                        sum += out.get_pixel(x, y)[c] as f32 - *g as f32;
                    }
                    k += 3.0;
                }
            }
            if k > 0.0 {
                worst = worst.max((sum / k).abs());
                total += sum;
                n += k;
            }
        }
    }
    eprintln!("plain ground: mean off {:.1}, worst block {:.1}", total / n, worst);
    assert!((total / n).abs() < 2.0, "mean off {}", total / n);
    // (without the tone matching: 1.4 here, a visible patch on the phone's illustration)
    assert!(worst < 1.0, "worst block {worst}");
}

/// A mask of another size (a selection made before an undo changed the picture) is an error, not a panic.
#[test]
fn erase_with_a_mask_of_another_size_is_an_error() {
    let Some(m) = models() else { return };
    let img = RgbaImage::from_pixel(400, 300, Rgba([200, 200, 200, 255]));
    let mask = GrayImage::from_pixel(300, 200, Luma([255]));
    assert!(erase::erase(&m, &img, &mask).is_err());
}
