use sergi_index::*;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sergi-thumbs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn key_changes_when_modified() {
    assert_eq!(thumb_key(42, 1000, 256), "42_1000_256.jpg");
    assert_ne!(thumb_key(42, 1000, 256), thumb_key(42, 2000, 256));
    assert_ne!(thumb_key(42, 1000, 256), thumb_key(42, 1000, 512));
}

#[test]
fn ready_only_when_file_exists() {
    let cache = ThumbCache::new(temp_dir("ready"), 1 << 20);
    let key = thumb_key(1, 1, 256);
    assert!(cache.ready(&key).is_none());
    fs::write(cache.path_for(&key), b"jpeg").unwrap();
    assert_eq!(cache.ready(&key), Some(cache.path_for(&key)));
}

#[test]
fn evicts_oldest_accessed_first() {
    let dir = temp_dir("evict");
    let cache = ThumbCache::new(dir.clone(), 250);
    let now = SystemTime::now();
    for (i, age) in [(1, 30), (2, 10), (3, 20)] {
        let p = cache.path_for(&thumb_key(i, 0, 256));
        fs::write(&p, vec![0u8; 100]).unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_modified(now - Duration::from_secs(age)).unwrap();
    }
    cache.evict_to_cap();
    assert!(!cache.path_for(&thumb_key(1, 0, 256)).exists(), "oldest goes");
    assert!(cache.path_for(&thumb_key(2, 0, 256)).exists());
    assert!(cache.path_for(&thumb_key(3, 0, 256)).exists());
}

#[test]
fn ready_marks_access() {
    let cache = ThumbCache::new(temp_dir("touch"), 150);
    let old = cache.path_for(&thumb_key(1, 0, 256));
    let new = cache.path_for(&thumb_key(2, 0, 256));
    let now = SystemTime::now();
    for (p, age) in [(&old, 30), (&new, 10)] {
        fs::write(p, vec![0u8; 100]).unwrap();
        fs::File::options().write(true).open(p).unwrap().set_modified(now - Duration::from_secs(age)).unwrap();
    }
    assert!(cache.ready(&thumb_key(1, 0, 256)).is_some()); // used now: the newest
    cache.evict_to_cap();
    assert!(old.exists());
    assert!(!new.exists());
}

#[test]
fn thumb_failure_is_cached_as_failed() {
    let cache = ThumbCache::new(temp_dir("fail"), 1 << 20);
    let key = thumb_key(9, 9, 256);
    assert!(!cache.is_failed(&key));
    cache.mark_failed(&key);
    assert!(cache.is_failed(&key));
    assert!(cache.ready(&key).is_none());
}
