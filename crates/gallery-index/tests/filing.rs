use gallery_index::filing::{album_dir, album_name, free_path, put_in, relative_to, to_file};
use gallery_index::{MediaItem, MediaKind};
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gallery-filing-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn item(id: i64, path: &str, bucket_id: i64) -> MediaItem {
    MediaItem {
        id,
        path: path.into(),
        mime: "image/jpeg".into(),
        kind: MediaKind::Image,
        taken_ms: 0,
        modified_ms: 0,
        width: 0,
        height: 0,
        size: 0,
        duration_ms: 0,
        bucket_id,
        bucket_name: String::new(),
        favorite: false,
        trashed: false,
        expires_ms: 0,
        offline: false,
    }
}

#[test]
fn an_albums_name_is_one_folder_trimmed() {
    assert_eq!(album_name("  Tatil 2026 ").as_deref(), Some("Tatil 2026"));
    for bad in ["", "   ", "a/b", ".gizli", "..", "a\0b"] {
        assert_eq!(album_name(bad), None, "{bad:?}");
    }
    assert_eq!(album_name(&"x".repeat(200)), None);
}

#[test]
fn an_albums_folder_is_its_items_folder() {
    let items = [item(1, "/sd/DCIM/Camera/a.jpg", 7), item(2, "/sd/Pictures/Tatil/b.jpg", 9)];
    assert_eq!(album_dir(&items, 9), Some(PathBuf::from("/sd/Pictures/Tatil")));
    assert_eq!(album_dir(&items, 3), None);
}

#[test]
fn the_folder_as_mediastore_names_it() {
    let root = Path::new("/storage/emulated/0");
    assert_eq!(relative_to(Path::new("/storage/emulated/0/Pictures/Tatil"), root).as_deref(), Some("Pictures/Tatil/"));
    assert_eq!(relative_to(Path::new("/storage/1234-ABCD/DCIM"), root), None);
    assert_eq!(relative_to(root, root), None);
}

#[test]
fn what_is_already_there_isnt_filed_again() {
    let items = [item(1, "/sd/Pictures/Tatil/a.jpg", 9), item(2, "/sd/DCIM/Camera/b.jpg", 7)];
    let left = to_file(&items, Path::new("/sd/Pictures/Tatil"));
    assert_eq!(left.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);
}

#[test]
fn a_taken_name_gets_a_number() {
    let dir = Path::new("/x");
    let taken = |p: &Path| p == Path::new("/x/a.jpg") || p == Path::new("/x/a (1).jpg");
    assert_eq!(free_path(dir, "a.jpg", taken), PathBuf::from("/x/a (2).jpg"));
    assert_eq!(free_path(dir, "b.jpg", taken), PathBuf::from("/x/b.jpg"));
    assert_eq!(free_path(dir, "noext", |p: &Path| p == Path::new("/x/noext")), PathBuf::from("/x/noext (1)"));
}

#[test]
fn moved_and_copied_files_keep_their_time() {
    let base = temp_dir("put");
    let (from, to) = (base.join("Camera"), base.join("Tatil"));
    std::fs::create_dir_all(&from).unwrap();
    let a = from.join("a.jpg");
    std::fs::write(&a, b"one").unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    std::fs::File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();

    // a copy: the original stays, the folder is made
    let copy = put_in(&a, &to, true).unwrap();
    assert_eq!(copy, to.join("a.jpg"));
    assert!(a.exists());
    assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), old);

    // moved beside the copy: a name of its own
    let moved = put_in(&a, &to, false).unwrap();
    assert_eq!(moved, to.join("a (1).jpg"));
    assert!(!a.exists());
    assert_eq!(std::fs::read(&moved).unwrap(), b"one");
    assert_eq!(std::fs::metadata(&moved).unwrap().modified().unwrap(), old);
    let _ = std::fs::remove_dir_all(&base);
}
