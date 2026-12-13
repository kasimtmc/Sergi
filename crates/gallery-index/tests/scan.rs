use gallery_index::scan::scan;
use gallery_index::{MediaItem, media_from_rows, media_to_rows};
use std::path::{Path, PathBuf};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("gallery-scan-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn jpeg() -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/plain.jpg")).unwrap()
}

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn by_name<'a>(items: &'a [MediaItem], name: &str) -> Option<&'a MediaItem> {
    items.iter().find(|i| i.path.ends_with(name))
}

#[test]
fn first_scan_finds_photos_and_videos() {
    let root = temp_dir("first").join("root");
    put(&root.join("a.jpg"), &jpeg());
    put(&root.join("b/c.mp4"), b"video");
    put(&root.join(".hidden/d.jpg"), &jpeg());
    put(&root.join("notes.txt"), b"x");
    let items = scan(std::slice::from_ref(&root), &[]);
    assert_eq!(items.len(), 2);
    assert_eq!(by_name(&items, "a.jpg").unwrap().bucket_name, "root");
    assert_eq!(by_name(&items, "c.mp4").unwrap().bucket_name, "b");
    assert!(items.iter().all(|i| !i.offline));
}

#[test]
fn unchanged_items_are_reused() {
    let root = temp_dir("reuse");
    put(&root.join("a.jpg"), &jpeg());
    let mut kept = scan(std::slice::from_ref(&root), &[]);
    kept[0].width = 999; // (as if read before: an unchanged file isn't read again)
    let again = scan(std::slice::from_ref(&root), &kept);
    assert_eq!(again[0].width, 999);
}

#[test]
fn changed_file_is_read_again() {
    let root = temp_dir("changed");
    let a = root.join("a.jpg");
    put(&a, &jpeg());
    let kept = scan(std::slice::from_ref(&root), &[]);
    let mut bigger = jpeg();
    bigger.extend_from_slice(&[0; 100]);
    std::fs::write(&a, &bigger).unwrap();
    let again = scan(std::slice::from_ref(&root), &kept);
    assert_eq!(again[0].size, bigger.len() as u64);
}

#[test]
fn moved_file_is_a_new_item() {
    let root = temp_dir("moved");
    put(&root.join("a.jpg"), &jpeg());
    let kept = scan(std::slice::from_ref(&root), &[]);
    std::fs::rename(root.join("a.jpg"), root.join("z.jpg")).unwrap();
    let again = scan(std::slice::from_ref(&root), &kept);
    assert_eq!(again.len(), 1);
    assert!(by_name(&again, "z.jpg").is_some());
    assert_ne!(again[0].id, kept[0].id);
}

#[test]
fn missing_root_keeps_its_items_offline() {
    let base = temp_dir("offline");
    let (r1, r2) = (base.join("r1"), base.join("r2"));
    put(&r1.join("a.jpg"), &jpeg());
    put(&r2.join("b.jpg"), &jpeg());
    let roots = [r1.clone(), r2.clone()];
    let kept = scan(&roots, &[]);
    std::fs::remove_dir_all(&r2).unwrap();
    let again = scan(&roots, &kept);
    assert!(!by_name(&again, "a.jpg").unwrap().offline);
    assert!(by_name(&again, "b.jpg").unwrap().offline);
}

#[test]
fn rows_round_trip_offline() {
    let root = temp_dir("rows");
    put(&root.join("a.jpg"), &jpeg());
    let mut items = scan(std::slice::from_ref(&root), &[]);
    items[0].offline = true;
    let back = media_from_rows(&media_to_rows(&items));
    assert_eq!(back, items);
}

#[test]
fn nested_roots_list_each_file_once() {
    let base = temp_dir("nested");
    put(&base.join("Pictures/a.jpg"), &jpeg());
    put(&base.join("Pictures/Shots/b.jpg"), &jpeg());
    let roots = [base.join("Pictures"), base.clone(), base.join("Pictures/Shots")];
    let items = scan(&roots, &[]);
    assert_eq!(items.len(), 2);
}

#[test]
fn emptied_mount_point_keeps_its_items_offline() {
    // (a disk in fstab, unmounted: its mount point stays, empty)
    let base = temp_dir("mountpoint");
    let disk = base.join("disk");
    put(&disk.join("a.jpg"), &jpeg());
    let kept = scan(std::slice::from_ref(&disk), &[]);
    std::fs::remove_file(disk.join("a.jpg")).unwrap();
    let again = scan(std::slice::from_ref(&disk), &kept);
    assert_eq!(again.len(), 1);
    assert!(again[0].offline);
}
