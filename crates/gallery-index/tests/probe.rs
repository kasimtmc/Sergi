use gallery_index::MediaKind;
use gallery_index::probe::{item_of, kind_of};
use std::path::{Path, PathBuf};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn probe(path: &Path) -> Option<gallery_index::MediaItem> {
    let meta = std::fs::metadata(path).ok()?;
    item_of(path, &meta, path.parent().unwrap())
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gallery-probe-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn exif_jpg_has_taken_time() {
    // DateTimeOriginal 2024:05:13 15:03:35, OffsetTimeOriginal +03:00
    let item = probe(&data("dated.jpg")).expect("item");
    assert_eq!(item.taken_ms, 1_715_601_815_000);
    assert_eq!(item.kind, MediaKind::Image);
    assert_eq!(item.mime, "image/jpeg");
}

#[test]
fn plain_jpg_falls_back_to_zero_taken() {
    let item = probe(&data("plain.jpg")).expect("item");
    assert_eq!(item.taken_ms, 0);
    assert_eq!(item.sort_time_ms(), item.modified_ms);
    assert!(item.modified_ms > 0);
}

#[test]
fn sizes_from_header() {
    let item = probe(&data("plain.jpg")).unwrap();
    assert_eq!((item.width, item.height), (8, 6));
    assert_eq!(item.size, std::fs::metadata(data("plain.jpg")).unwrap().len());
    // turned by its EXIF (orientation 6): shown 6 wide, 8 high
    let turned = probe(&data("dated.jpg")).unwrap();
    assert_eq!((turned.width, turned.height), (6, 8));
}

#[test]
fn broken_image_still_listed() {
    let dir = temp_dir("broken");
    let p = dir.join("x.jpg");
    std::fs::write(&p, b"not a jpeg").unwrap();
    let item = probe(&p).expect("listed");
    assert_eq!((item.width, item.height), (0, 0));
    assert_eq!(item.bucket_name, dir.file_name().unwrap().to_string_lossy());
}

#[test]
fn unknown_extension_is_skipped() {
    let dir = temp_dir("txt");
    let p = dir.join("a.txt");
    std::fs::write(&p, b"hello").unwrap();
    assert!(probe(&p).is_none());
    assert!(kind_of(&p).is_none());
    assert_eq!(kind_of(Path::new("/x/clip.MKV")).map(|k| k.1), Some(MediaKind::Video));
    assert_eq!(kind_of(Path::new("/x/p.heic")).map(|k| k.1), Some(MediaKind::Image));
}

#[test]
fn ids_are_stable_across_builds() {
    // (FNV-1a of the path's bytes, halved: kept ids must not change with the toolchain)
    assert_eq!(gallery_index::probe::hash_of(Path::new("/a/b.jpg")), 4_289_978_161_204_586_944);
}
