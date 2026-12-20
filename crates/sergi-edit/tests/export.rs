#![allow(clippy::field_reassign_with_default)] // (a test sets the one tool it is about)

use sergi_edit::*;
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn out(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sergi-edit-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn luma(p: &image::Rgba<u8>) -> f32 {
    0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
}

#[test]
fn load_applies_exif_orientation() {
    let img = load_oriented(&data("turned.jpg")).unwrap();
    assert_eq!(img.dimensions(), (20, 40));
    // turned clockwise: the left (dark) half is on top
    assert!(luma(img.get_pixel(10, 5)) < 100.0);
}

#[test]
fn export_applies_exif_orientation() {
    let o = out("turned.jpg");
    export(&data("turned.jpg"), &EditStack::default(), &o).unwrap();
    let img = image::open(&o).unwrap().to_rgba8();
    assert_eq!(img.dimensions(), (20, 40));
    assert_eq!(read_orientation(&o), Some(1));
}

#[test]
fn export_keeps_exif_camera() {
    let o = out("camera.jpg");
    let mut s = EditStack::default();
    s.adjust.exposure = 0.2;
    export(&data("turned.jpg"), &s, &o).unwrap();
    let bytes = std::fs::read(&o).unwrap();
    assert!(bytes.windows(9).any(|w| w == b"TestCam 1"));
}

#[test]
fn export_png_source() {
    let o = out("png.jpg");
    export(&data("plain.png"), &EditStack::default(), &o).unwrap();
    let img = image::open(&o).unwrap();
    assert_eq!((img.width(), img.height()), (40, 20));
    assert_eq!(image::ImageFormat::from_path(&o).unwrap(), image::ImageFormat::Jpeg);
}

#[test]
fn export_identity_same_size() {
    let o = out("same.jpg");
    let mut s = EditStack::default();
    s.quarter_turns = 1;
    export(&data("plain.png"), &s, &o).unwrap();
    let img = image::open(&o).unwrap();
    assert_eq!((img.width(), img.height()), (20, 40));
}

#[test]
fn export_image_with_clear_parts_is_png() {
    let mut img = image::RgbaImage::from_pixel(8, 6, image::Rgba([10, 20, 30, 255]));
    img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
    assert!(has_clear_parts(&img));
    let o = out("clear.png");
    export_image(&img, &data("turned.jpg"), &EditStack::default(), &o, QUALITY).unwrap();
    assert_eq!(image::ImageFormat::from_path(&o).unwrap(), image::ImageFormat::Png);
    let back = image::open(&o).unwrap().to_rgba8();
    assert_eq!(back.get_pixel(0, 0)[3], 0);
    assert_eq!(back.get_pixel(1, 1)[3], 255);
}

#[test]
fn export_image_opaque_is_jpeg_with_exif() {
    let img = image::RgbaImage::from_pixel(8, 6, image::Rgba([10, 20, 30, 255]));
    assert!(!has_clear_parts(&img));
    let o = out("opaque.jpg");
    export_image(&img, &data("turned.jpg"), &EditStack::default(), &o, QUALITY).unwrap();
    let bytes = std::fs::read(&o).unwrap();
    assert!(bytes.windows(9).any(|w| w == b"TestCam 1"));
    assert_eq!(read_orientation(&o), Some(1));
}

#[test]
fn a_lower_quality_makes_a_smaller_file() {
    let img = image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba([(x * 37 % 256) as u8, (y * 53 % 256) as u8, (x * y % 256) as u8, 255]));
    let size = |quality: u8| {
        let o = out(&format!("quality-{quality}.jpg"));
        export_image(&img, &data("turned.jpg"), &EditStack::default(), &o, quality).unwrap();
        std::fs::metadata(&o).unwrap().len()
    };
    assert!(size(85) < size(92));
    assert!(size(92) < size(100));
}

#[test]
fn an_edit_keeps_the_photos_colour_profile() {
    let profile = |space: &[u8; 4], len: usize| {
        let mut p: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        p[16..20].copy_from_slice(space);
        p
    };
    let photo = |name: &str, p: Vec<u8>| {
        let o = out(name);
        std::fs::write(&o, with_color_profile(std::fs::read(data("turned.jpg")).unwrap(), p).unwrap()).unwrap();
        o
    };
    // (the long one takes more than one of the file's segments)
    for len in [600, 150_000] {
        let rgb = profile(b"RGB ", len);
        let src = photo("profile.jpg", rgb.clone());
        let o = out("profile-edit.jpg");
        export(&src, &EditStack::default(), &o).unwrap();
        assert!(color_profile(&o) == Some(rgb.clone()), "{len}");
        assert_eq!(read_orientation(&o), Some(1));
        // the EXIF, then the profile, both before the frame header (readers stop looking there)
        let bytes = std::fs::read(&o).unwrap();
        let at = |what: &[u8]| bytes.windows(what.len()).position(|w| w == what).unwrap();
        let frame = at(&[0xFF, 0xC0, 0, 17]);
        assert!(at(b"Exif\0\0") < at(b"ICC_PROFILE\0\x01") && at(b"ICC_PROFILE\0\x01") < frame, "{len}");
        let clear = image::RgbaImage::from_pixel(8, 6, image::Rgba([10, 20, 30, 0]));
        let o = out("profile-edit.png");
        export_image(&clear, &src, &EditStack::default(), &o, QUALITY).unwrap();
        assert!(color_profile(&o) == Some(rgb), "{len}");
    }
    assert_eq!(color_profile(&photo("grey.jpg", profile(b"GRAY", 600))), None);
    assert_eq!(color_profile(&data("turned.jpg")), None);
}
