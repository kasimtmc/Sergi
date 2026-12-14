//! Thumbnails as the UI asks for them: from the disk cache when made, else made by the thumbnails' own workers (the
//! platform's thumbnail written into the cache), the cell drawn again when it is in. The workers take the newest
//! request first (what the user stopped on after a fling) and skip those whose cell has left the screen.

use crate::platform::bridge;
use gallery_index::{MediaItem, ThumbCache, thumb_key};
use kompoz::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The thumbnails' workers.
const WORKERS: usize = 3;

struct Job {
    item: MediaItem,
    size: u32,
    /// Set when the cell leaves the screen: the job is skipped.
    cancelled: Arc<AtomicBool>,
    done: MutableState<ThumbState>,
}

struct Queue {
    jobs: Mutex<Vec<Job>>,
    ready: Condvar,
}

fn queue() -> &'static Queue {
    static QUEUE: OnceLock<&'static Queue> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let q: &'static Queue = Box::leak(Box::new(Queue { jobs: Mutex::new(Vec::new()), ready: Condvar::new() }));
        for n in 0..WORKERS {
            std::thread::Builder::new()
                .name(format!("gallery-thumbs-{n}"))
                .spawn(move || {
                    loop {
                        let job = {
                            let mut jobs = q.jobs.lock().unwrap();
                            loop {
                                // Newest first; what left the screen is dropped.
                                jobs.retain(|j| !j.cancelled.load(Ordering::Relaxed));
                                if let Some(job) = jobs.pop() {
                                    break job;
                                }
                                jobs = q.ready.wait(jobs).unwrap();
                            }
                        };
                        let state = load(&job.item, job.size);
                        if !job.cancelled.load(Ordering::Relaxed) {
                            job.done.set(state);
                        }
                    }
                })
                .expect("thumbnail worker");
        }
        q
    })
}

fn request(job: Job) {
    let q = queue();
    q.jobs.lock().unwrap().push(job);
    q.ready.notify_one();
}

/// The cache's cap: 500 MB.
const CAP_BYTES: u64 = 500 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum ThumbState {
    Pending,
    Ready(PathBuf),
    /// An encrypted item's: in memory only.
    Bytes(Arc<[u8]>),
    Failed,
}

pub fn cache() -> &'static ThumbCache {
    static CACHE: OnceLock<ThumbCache> = OnceLock::new();
    CACHE.get_or_init(|| ThumbCache::new(bridge().cache_dir().join("thumbs"), CAP_BYTES))
}

/// On a worker: the thumbnail, made if it isn't yet.
fn load(item: &MediaItem, size: u32) -> ThumbState {
    if crate::safe::is_sealed(item) {
        return crate::safe::thumb(item).map_or(ThumbState::Failed, |b| ThumbState::Bytes(b.into()));
    }
    let c = cache();
    let key = thumb_key(item.id, item.modified_ms, size);
    if let Some(path) = c.ready(&key) {
        return ThumbState::Ready(path);
    }
    if c.is_failed(&key) {
        return ThumbState::Failed;
    }
    // (its disk isn't there: no failure kept, it is made when the disk comes back)
    if item.offline {
        return ThumbState::Failed;
    }
    let path = c.path_for(&key);
    // (a video the system can't make one of gets a frame from KompozR's engine, a tenth of the way in; what only mpv
    // reads — AVI, WMV… — from mpv)
    let make = || {
        bridge().thumbnail(item, size, &path)
            || (item.kind == gallery_index::MediaKind::Video
                && (crate::player::kompoz_frame(&item.path, item.duration_ms as i64 / 10, size, &path)
                    || crate::player::video_thumbnail(&item.path, size, &path)))
    };
    if make() {
        return ThumbState::Ready(path);
    }
    // A file changed a moment ago (saved over, still being written or scanned): asked again a little later, and its
    // failure not kept (a later look tries again).
    if just_changed(item) {
        for wait in [400, 1000, 2500] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            if make() {
                return ThumbState::Ready(path);
            }
        }
        return ThumbState::Failed;
    }
    c.mark_failed(&key);
    ThumbState::Failed
}

/// Whether the item's file changed within the last minute.
fn just_changed(item: &MediaItem) -> bool {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    (now - item.modified_ms).abs() < 60_000
}

/// The item's thumbnail file at `size` (made now if it isn't yet; on the caller's thread), none if it can't be.
pub fn thumbnail_file(item: &MediaItem, size: u32) -> Option<PathBuf> {
    match load(item, size) {
        ThumbState::Ready(p) => Some(p),
        _ => None,
    }
}

/// Keeps the cache within its cap (once, at start, on a worker).
pub fn trim_cache() {
    std::thread::spawn(|| {
        // what a killed run left: half-made video frames' folders, the failure marks of before (".fail")
        let dir = bridge().cache_dir().join("thumbs");
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().to_string());
            if name.starts_with(".frame-") {
                let _ = std::fs::remove_dir_all(&path);
            } else if name.ends_with(".fail") {
                let _ = std::fs::remove_file(&path);
            }
        }
        cache().evict_to_cap()
    });
}

#[kompozable]
pub fn remember_thumbnail(item: MediaItem, size: u32) -> ThumbState {
    let key = thumb_key(item.id, item.modified_ms, size);
    let state = remember_keyed(key.clone(), || {
        // (on the UI thread: only a look; marking it used — a write — is the workers')
        mutable_state_of(cache().made(&key).map_or(ThumbState::Pending, ThumbState::Ready))
    });
    DisposableEffect(key.clone(), || {
        let cancelled = Arc::new(AtomicBool::new(false));
        if state.get() == ThumbState::Pending {
            request(Job { item: item.clone(), size, cancelled: cancelled.clone(), done: state.clone() });
        }
        on_dispose(move || cancelled.store(true, Ordering::Relaxed))
    });
    state.get()
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn offline_item_failure_not_kept() {
        let (_lock, base) = crate::platform::test_env();
        let dir = base.join("gone-disk");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.jpg");
        std::fs::write(&file, "x").unwrap();
        let mut item = gallery_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        item.offline = true;
        item.modified_ms = 1_000; // (not just changed: a failure would be kept)
        assert_eq!(load(&item, 256), ThumbState::Failed);
        assert!(!cache().is_failed(&thumb_key(item.id, item.modified_ms, 256)));
    }
}
