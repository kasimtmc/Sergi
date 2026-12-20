//! Content search against the real models (skipped without them).

use sergi_ai::{Models, search};
use image::{Rgba, RgbaImage};
use std::path::PathBuf;

fn models() -> Option<Models> {
    let m = Models::at(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models"));
    if search::ready(&m) { Some(m) } else {
        eprintln!("skipped: search models missing in models/");
        None
    }
}

/// A plain picture of one colour.
fn plain(c: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(320, 240, Rgba([c[0], c[1], c[2], 255]))
}

#[test]
fn vectors_have_length_one() {
    let Some(m) = models() else { return };
    let v = search::embed_image(&m, &plain([200, 30, 30])).unwrap();
    assert_eq!(v.len(), search::DIM);
    assert!((search::similarity(&v, &v) - 1.0).abs() < 1e-3);
}

/// Colours, in English and in Turkish: each text is closest to its own picture.
#[test]
fn texts_find_their_pictures() {
    let Some(m) = models() else { return };
    let red = search::embed_image(&m, &plain([210, 20, 20])).unwrap();
    let blue = search::embed_image(&m, &plain([20, 40, 210])).unwrap();
    let q = search::Query::new(&m).unwrap();
    for (text, is_red) in [("red", true), ("blue", false), ("kırmızı", true), ("mavi", false)] {
        let t = q.embed(&m, text).unwrap();
        let (r, b) = (search::similarity(&t, &red), search::similarity(&t, &blue));
        eprintln!("{text}: red {r:.3} blue {b:.3}");
        assert_eq!(r > b, is_red, "{text}: red {r} blue {b}");
    }
}

/// Upper case and Turkish's I/İ don't change a query (it is lowercased, ı and i kept apart).
#[test]
fn case_doesnt_matter() {
    let Some(m) = models() else { return };
    let q = search::Query::new(&m).unwrap();
    let a = q.embed(&m, "İSTANBUL KIZ KULESİ").unwrap();
    let b = q.embed(&m, "istanbul kız kulesi").unwrap();
    assert!(search::similarity(&a, &b) > 0.999);
}
