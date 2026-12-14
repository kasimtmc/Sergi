//! The second set of tools against the real models (a test is skipped without them).

use gallery_ai::{Model, Models, Style, colorize, enhance, style};
use image::{Rgba, RgbaImage};
use std::path::PathBuf;

fn models(needed: &[Model]) -> Option<Models> {
    let m = Models::at(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"));
    if needed.iter().all(|n| m.present(*n)) { Some(m) } else {
        eprintln!("skipped: models missing in models/");
        None
    }
}

/// A photo-like picture: a sky's gradient, a ground, a sun; with noise.
fn scene(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let n = ((x * 7919 + y * 104_729) % 17) as i32 - 8;
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let base = if fy < 0.6 {
            [(90.0 + 80.0 * fy) as i32, (140.0 + 60.0 * fy) as i32, 230]
        } else {
            [110, (90.0 + 40.0 * fx) as i32, 50]
        };
        let sun = ((fx - 0.7).powi(2) + (fy - 0.25).powi(2)).sqrt() < 0.08;
        let c = |v: i32| (if sun { 250 } else { v } + n).clamp(0, 255) as u8;
        Rgba([c(base[0]), c(base[1]), c(base[2]), 255])
    })
}

fn grey(img: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        let v = ((p[0] as u32 * 30 + p[1] as u32 * 59 + p[2] as u32 * 11) / 100) as u8;
        Rgba([v, v, v, p[3]])
    })
}

/// How coloured a picture is: the mean spread of its pixels' channels.
fn colourfulness(img: &RgbaImage) -> f32 {
    img.pixels().map(|p| (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as f32).sum::<f32>() / (img.width() * img.height()) as f32
}

#[test]
fn enhance_small_photo_doubles() {
    let Some(m) = models(&[Model::Enhance]) else { return };
    let out = enhance::enhance(&m, &scene(300, 200)).unwrap();
    assert_eq!(out.dimensions(), (600, 400));
}

/// A big photo (here 3000 × 2000) keeps its size; it is enhanced at half size, in tiles.
#[test]
fn enhance_big_photo_keeps_size() {
    let Some(m) = models(&[Model::Enhance]) else { return };
    let img = scene(3000, 2000);
    let t = std::time::Instant::now();
    let out = enhance::enhance(&m, &img).unwrap();
    eprintln!("enhance 3000×2000: {:.2?}", t.elapsed());
    assert_eq!(out.dimensions(), (3000, 2000));
    // the picture is the same picture: the sky still blue, the ground still green-brown
    let (s, g) = (out.get_pixel(500, 300), out.get_pixel(500, 1800));
    assert!(s[2] > s[0] + 60, "sky {s:?}");
    assert!(g[1] > g[2], "ground {g:?}");
}

#[test]
fn colorize_gray_gets_color() {
    let Some(m) = models(&[Model::Colorize]) else { return };
    let img = grey(&scene(640, 480));
    assert!(colourfulness(&img) < 1.0);
    let out = colorize::colorize(&m, &img).unwrap();
    assert_eq!(out.dimensions(), img.dimensions());
    eprintln!("colourfulness after: {:.1}", colourfulness(&out));
    assert!(colourfulness(&out) > 8.0, "{}", colourfulness(&out));
}

#[test]
fn every_style_changes_the_picture() {
    let needed: Vec<Model> = Style::ALL.iter().map(|s| Model::Style(*s)).collect();
    let Some(m) = models(&needed) else { return };
    let img = scene(500, 333);
    for s in Style::ALL {
        let out = style::stylize(&m, &img, s).unwrap();
        assert_eq!(out.dimensions(), img.dimensions());
        let diff = out.pixels().zip(img.pixels()).map(|(a, b)| (a[0] as i32 - b[0] as i32).abs()).sum::<i32>() as f32
            / (500.0 * 333.0);
        assert!(diff > 10.0, "{s:?} changed by only {diff}");
    }
}

#[test]
fn sketch_is_grey_lines_on_white() {
    let Some(m) = models(&[Model::Sketch]) else { return };
    let out = style::sketch(&m, &scene(400, 300)).unwrap();
    assert_eq!(out.dimensions(), (400, 300));
    assert!(colourfulness(&out) < 1.0);
    let mean = out.pixels().map(|p| p[0] as f32).sum::<f32>() / (400.0 * 300.0);
    assert!(mean > 150.0, "mostly white: {mean}");
}

/// A cut-out (its background clear) stays cut out through every tool.
#[test]
fn tools_keep_alpha() {
    let needed = [Model::Enhance, Model::Colorize, Model::Sketch, Model::Style(Style::Mosaic)];
    let Some(m) = models(&needed) else { return };
    let mut img = scene(240, 160);
    for (x, _, p) in img.enumerate_pixels_mut() {
        if x < 120 {
            p[3] = 0;
        }
    }
    let check = |out: RgbaImage, name: &str| {
        let (w, h) = out.dimensions();
        assert_eq!(out.get_pixel(w / 8, h / 2)[3], 0, "{name}: the clear half");
        assert_eq!(out.get_pixel(w * 7 / 8, h / 2)[3], 255, "{name}: the solid half");
    };
    check(enhance::enhance(&m, &img).unwrap(), "enhance");
    check(colorize::colorize(&m, &img).unwrap(), "colorize");
    check(style::sketch(&m, &img).unwrap(), "sketch");
    check(style::stylize(&m, &img, Style::Mosaic).unwrap(), "style");
}

/// No face in the picture: restoring says so (an error), it doesn't change anything.
#[test]
fn restore_faces_without_a_face_is_an_error() {
    let Some(m) = models(&[Model::FaceDetect, Model::FaceRestore]) else { return };
    let img = scene(640, 480);
    assert!(gallery_ai::face::detect(&m, &img).unwrap().is_empty());
    assert!(gallery_ai::face::restore_faces(&m, &img).is_err());
}

#[test]
fn the_sky_is_found_above_the_ground() {
    let Some(m) = models(&[Model::SkySeg]) else { return };
    let img = scene(480, 320);
    let mask = gallery_ai::sky::mask(&m, &img).unwrap();
    assert_eq!(mask.dimensions(), (480, 320));
    let mean = |y0: u32, y1: u32| {
        let v: Vec<f32> = mask.enumerate_pixels().filter(|(_, y, _)| (y0..y1).contains(y)).map(|(_, _, p)| p[0] as f32).collect();
        v.iter().sum::<f32>() / v.len() as f32
    };
    // the sky (the top 60 %, the sun in it) against the ground
    assert!(mean(10, 150) > 150.0, "sky {}", mean(10, 150));
    assert!(mean(220, 320) < 60.0, "ground {}", mean(220, 320));
}

#[test]
fn text_is_read_with_turkish_letters() {
    let Some(m) = models(&[Model::TextDetect, Model::TextRead, Model::TextDict]) else { return };
    let img = image::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/text.png")).unwrap().to_rgba8();
    let lines = gallery_ai::text::read(&m, &img).unwrap();
    let all = gallery_ai::text::joined(&lines);
    assert_eq!(lines.len(), 2, "{all}");
    assert!(lines[0].rect.y < lines[1].rect.y);
    assert_eq!(lines[0].text.trim(), "Merhaba dünya", "{all}");
    assert_eq!(lines[1].text.trim(), "Şeker 42 TL", "{all}");
}
