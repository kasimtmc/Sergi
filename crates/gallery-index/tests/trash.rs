use gallery_index::trash::{KEEP_MS, Place, TrashMode, list, place_for, purge, put, restore};
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gallery-trash-{}-{name}", std::process::id()));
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
    assert_eq!(place_for(&file, &trash, TrashMode::PerDisk), Place::Into(trash.clone()));
    assert_eq!(place_for(&file, &trash, TrashMode::OneOnHome), Place::Into(trash.clone()));
    // (procfs is another device than the temp folder's)
    assert_eq!(place_for(Path::new("/proc/self/status"), &trash, TrashMode::PerDisk), Place::AskDelete);
}
