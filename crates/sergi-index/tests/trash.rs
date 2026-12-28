use sergi_index::trash::{Disk, KEEP_MS, Place, TrashMode, list, place_for, purge, put, restore, trash_of};
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sergi-trash-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn put_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn put_and_list() {
    let base = temp_dir("list");
    let (file, trash) = (base.join("Pictures/a.jpg"), base.join("trash"));
    put_file(&file, "a");
    let moved = put(&file, &trash, 1_000).unwrap();
    assert!(!file.exists());
    assert!(moved.exists());
    assert_eq!(list(&trash), vec![(moved, file, 1_000)]);
}

#[test]
fn same_name_twice() {
    let base = temp_dir("twice");
    let trash = base.join("trash");
    let (one, two) = (base.join("x/a.jpg"), base.join("y/a.jpg"));
    put_file(&one, "one");
    put_file(&two, "two");
    let m1 = put(&one, &trash, 1).unwrap();
    let m2 = put(&two, &trash, 2).unwrap();
    assert_ne!(m1, m2);
    assert_eq!(list(&trash).len(), 2);
    assert_eq!(restore(&m1, &trash, &base.join("fallback")).unwrap(), one);
    assert_eq!(restore(&m2, &trash, &base.join("fallback")).unwrap(), two);
    assert_eq!(std::fs::read_to_string(&one).unwrap(), "one");
    assert_eq!(std::fs::read_to_string(&two).unwrap(), "two");
    assert!(list(&trash).is_empty());
}

#[test]
fn restore_into_pictures_when_folder_gone() {
    let base = temp_dir("gone");
    let (file, trash, fallback) = (base.join("Old/a.jpg"), base.join("trash"), base.join("Pictures/Sergi"));
    put_file(&file, "a");
    let moved = put(&file, &trash, 1).unwrap();
    std::fs::remove_dir_all(base.join("Old")).unwrap();
    let back = restore(&moved, &trash, &fallback).unwrap();
    assert_eq!(back, fallback.join("a.jpg"));
    assert!(back.exists());
}

#[test]
fn restore_beside_a_file_that_took_its_name() {
    let base = temp_dir("taken");
    let (file, trash) = (base.join("P/a.jpg"), base.join("trash"));
    put_file(&file, "old");
    let moved = put(&file, &trash, 1).unwrap();
    put_file(&file, "new");
    let back = restore(&moved, &trash, &base.join("fallback")).unwrap();
    assert_ne!(back, file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
    assert_eq!(std::fs::read_to_string(&back).unwrap(), "old");
}

#[test]
fn purge_after_30_days() {
    let base = temp_dir("purge");
    let (file, trash) = (base.join("P/a.jpg"), base.join("trash"));
    put_file(&file, "a");
    let moved = put(&file, &trash, 1_000).unwrap();
    assert_eq!(purge(&trash, 1_000 + KEEP_MS), 0);
    assert_eq!(purge(&trash, 1_000 + KEEP_MS + 1), 1);
    assert!(!moved.exists());
    assert!(list(&trash).is_empty());
    assert_eq!(std::fs::read_dir(trash.join("info")).unwrap().count(), 0);
}

#[test]
fn other_device_asks() {
    let base = temp_dir("device");
    let (file, trash) = (base.join("P/a.jpg"), base.join("data/trash"));
    put_file(&file, "a");
    std::fs::create_dir_all(base.join("data")).unwrap();
    assert_eq!(place_for(&file, &trash, TrashMode::PerDisk, None), Place::Into(trash.clone()));
    assert_eq!(place_for(&file, &trash, TrashMode::OneOnHome, None), Place::Into(trash.clone()));
    // (procfs is another device than the temp folder's, of no disk Sergi knows)
    assert_eq!(place_for(Path::new("/proc/self/status"), &trash, TrashMode::PerDisk, None), Place::AskDelete);
}

#[test]
fn another_internal_disk_has_its_own_trash_or_sends_to_sergis() {
    let base = temp_dir("internal");
    let trash = base.join("data/trash");
    std::fs::create_dir_all(base.join("data")).unwrap();
    let file = Path::new("/proc/self/status");
    let disk = Disk { mount: PathBuf::from("/proc"), internal: true };
    assert_eq!(place_for(file, &trash, TrashMode::PerDisk, Some(&disk)), Place::Into(PathBuf::from("/proc/.sergi-trash")));
    assert_eq!(place_for(file, &trash, TrashMode::OneOnHome, Some(&disk)), Place::Into(trash.clone()));
    // (a USB disk's, a network share's: deleted for good, after asking)
    let usb = Disk { mount: PathBuf::from("/proc"), internal: false };
    assert_eq!(place_for(file, &trash, TrashMode::PerDisk, Some(&usb)), Place::AskDelete);
    assert_eq!(place_for(file, &trash, TrashMode::OneOnHome, Some(&usb)), Place::AskDelete);
}

#[test]
fn a_trashed_file_knows_its_trash() {
    let base = temp_dir("trash-of");
    let (file, trash) = (base.join("P/a.jpg"), base.join("disk/.sergi-trash"));
    put_file(&file, "a");
    let moved = put(&file, &trash, 1).unwrap();
    assert_eq!(trash_of(&moved), Some(trash.clone()));
    assert_eq!(restore(&moved, &trash_of(&moved).unwrap(), &base.join("fallback")).unwrap(), file);
}

/// One trash for every internal disk: a file of another disk is copied into it, and back.
#[test]
fn a_file_of_another_disk_goes_into_sergis_trash_and_back() {
    // (the build's own folder, beside the temp folder: another file system where /tmp is a tmpfs)
    let other = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("sergi-trash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&other);
    let base = temp_dir("across");
    use std::os::unix::fs::MetadataExt;
    std::fs::create_dir_all(&other).unwrap();
    if std::fs::metadata(&other).unwrap().dev() == std::fs::metadata(&base).unwrap().dev() {
        eprintln!("skipped: the temp folder and the build's are on one disk");
        return;
    }
    let (file, trash) = (other.join("P/a.jpg"), base.join("trash"));
    put_file(&file, "across");
    let moved = put(&file, &trash, 1).unwrap();
    assert!(!file.exists());
    assert_eq!(std::fs::read_to_string(&moved).unwrap(), "across");
    assert_eq!(list(&trash).len(), 1);
    assert_eq!(restore(&moved, &trash, &base.join("fallback")).unwrap(), file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "across");
    let _ = std::fs::remove_dir_all(&other);
}
