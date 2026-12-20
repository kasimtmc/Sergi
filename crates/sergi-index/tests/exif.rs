use sergi_index::*;
use std::path::Path;

fn data(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

#[test]
fn reads_camera_and_exposure() {
    let e = read_exif(&data("exif.jpg")).expect("exif");
    assert_eq!(e.camera.as_deref(), Some("TestMaker TestCam 1"));
    assert_eq!(e.lens.as_deref(), Some("TestLens"));
    assert_eq!(e.f_number, Some(1.8));
    assert_eq!(e.exposure.as_deref(), Some("1/120"));
    assert_eq!(e.iso, Some(200));
    assert_eq!(e.focal_mm, Some(6.3));
}

#[test]
fn reads_gps_as_decimal_degrees() {
    let (lat, lon) = read_exif(&data("exif.jpg")).unwrap().gps.expect("gps");
    assert!((lat - 41.01).abs() < 1e-6, "{lat}");
    assert!((lon - (28.0 + 58.0 / 60.0 + 48.0 / 3600.0)).abs() < 1e-6, "{lon}");
}

#[test]
fn no_exif_returns_none() {
    assert!(read_exif(&data("plain.jpg")).is_none());
    assert!(read_exif(&data("missing.jpg")).is_none());
}
