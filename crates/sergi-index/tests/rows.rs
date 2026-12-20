use sergi_index::*;

// id, path, mime, kind (I|V), taken, modified, width, height, size, duration, bucket id, bucket name, favorite, trashed,
// expires (ms; 0 when not in the trash)
const IMG: &str = "42\t/storage/emulated/0/DCIM/Camera/IMG_1.jpg\timage/jpeg\tI\t1796256000000\t1796256001000\t4000\t3000\t123456\t0\t7\tCamera\t1\t0\t0";
const VID: &str = "43\t/storage/emulated/0/DCIM/Camera/VID_1.mp4\tvideo/mp4\tV\t0\t1796256002000\t1920\t1080\t999\t65000\t7\tCamera\t0\t1\t1798848000000";

#[test]
fn media_from_rows_parses_all_fields() {
    let items = media_from_rows(&format!("{IMG}\n{VID}\n"));
    assert_eq!(items.len(), 2);
    let a = &items[0];
    assert_eq!(a.id, 42);
    assert_eq!(a.path, "/storage/emulated/0/DCIM/Camera/IMG_1.jpg");
    assert_eq!(a.mime, "image/jpeg");
    assert_eq!(a.kind, MediaKind::Image);
    assert_eq!(a.taken_ms, 1_796_256_000_000);
    assert_eq!(a.modified_ms, 1_796_256_001_000);
    assert_eq!((a.width, a.height), (4000, 3000));
    assert_eq!(a.size, 123_456);
    assert_eq!(a.bucket_id, 7);
    assert_eq!(a.bucket_name, "Camera");
    assert!(a.favorite && !a.trashed);
    let v = &items[1];
    assert_eq!(v.kind, MediaKind::Video);
    assert_eq!(v.duration_ms, 65_000);
    assert!(!v.favorite && v.trashed);
    assert_eq!(a.expires_ms, 0);
    assert_eq!(v.expires_ms, 1_798_848_000_000);
}

#[test]
fn media_from_rows_skips_malformed() {
    let text = format!("{IMG}\nnot a row\n1\t2\n{}\n{VID}", IMG.replacen("42", "x", 1));
    let items = media_from_rows(&text);
    assert_eq!(items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![42, 43]);
}

#[test]
fn media_from_rows_empty() {
    assert!(media_from_rows("").is_empty());
    assert!(media_from_rows("\n\n").is_empty());
}

#[test]
fn empty_bucket_name_is_kept_empty() {
    // MediaStore leaves BUCKET_DISPLAY_NAME null for files at the storage's root.
    let row = IMG.replace("\tCamera\t", "\t\t");
    assert_eq!(media_from_rows(&row)[0].bucket_name, "");
}

#[test]
fn tabs_in_names_do_not_break_parse() {
    // The Kotlin side writes names through `clean()`, which turns tabs and newlines into spaces.
    assert_eq!(clean_field("a\tb\nc\rd"), "a b c d");
}

/// The library kept between runs reads back as it was written.
#[test]
fn media_to_rows_round_trips() {
    let items = media_from_rows(&format!("{IMG}\n{VID}"));
    assert_eq!(media_from_rows(&media_to_rows(&items)), items);
}
