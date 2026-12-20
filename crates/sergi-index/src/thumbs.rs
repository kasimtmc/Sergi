//! The thumbnails' disk cache: one JPEG per item, size and version (`{id}_{modified}_{size}.jpg`), a `.fail` marker
//! for an item that couldn't be read (so it isn't tried on every frame). A file's time is when it was last used;
//! past the cap the least recently used go first.

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

pub fn thumb_key(id: i64, modified_ms: i64, size: u32) -> String {
    format!("{id}_{modified_ms}_{size}.jpg")
}

pub struct ThumbCache {
    dir: PathBuf,
    cap_bytes: u64,
}

impl ThumbCache {
    pub fn new(dir: PathBuf, cap_bytes: u64) -> ThumbCache {
        let _ = fs::create_dir_all(&dir);
        ThumbCache { dir, cap_bytes }
    }

    pub fn path_for(&self, key: &str) -> PathBuf {
        self.dir.join(key)
    }

    fn fail_path(&self, key: &str) -> PathBuf {
        // (".fail2": videos the system can't read got a second way, mpv's, on 2026-12-07; the earlier marks
        // are not read, so those are tried again)
        self.dir.join(format!("{key}.fail2"))
    }

    /// The thumbnail's file if it is made (and marks it used now).
    /// The thumbnail's file if it is made, without marking it used (one look at the disk: for the UI thread).
    pub fn made(&self, key: &str) -> Option<PathBuf> {
        let path = self.path_for(key);
        path.exists().then_some(path)
    }

    pub fn ready(&self, key: &str) -> Option<PathBuf> {
        let path = self.path_for(key);
        let file = fs::File::options().write(true).open(&path).ok()?;
        let _ = file.set_modified(SystemTime::now());
        Some(path)
    }

    pub fn mark_failed(&self, key: &str) {
        let _ = fs::write(self.fail_path(key), b"");
    }

    pub fn is_failed(&self, key: &str) -> bool {
        self.fail_path(key).exists()
    }

    /// Removes the least recently used thumbnails until the cache is within its cap.
    pub fn evict_to_cap(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else { return };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file().then(|| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        files.sort_by_key(|f| f.0);
        for (_, len, path) in files {
            if total <= self.cap_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
    }
}
