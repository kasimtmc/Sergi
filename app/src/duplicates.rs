//! Duplicate photos: each photo's difference hash (gallery-edit's `dupes`), made once in the background from its
//! 256 px thumbnail and kept on disk (`dupes.tsv`: id, change time, hash), the groups found among them, and which of
//! a group to keep.

use crate::platform::bridge;
use gallery_edit::dupes;
use gallery_index::{MediaItem, MediaKind};
use kompoz::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The one of `group` to keep: the most pixels, then the biggest file, then the oldest.
pub fn keeper(group: &[MediaItem]) -> usize {
    (0..group.len())
        .max_by(|&a, &b| {
            let (x, y) = (&group[a], &group[b]);
            let px = |i: &MediaItem| i.width as u64 * i.height as u64;
            px(x).cmp(&px(y)).then(x.size.cmp(&y.size)).then(y.sort_time_ms().cmp(&x.sort_time_ms()))
        })
        .unwrap_or(0)
}

/// How far the hashing is: done of total.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// Each photo's hash: by id, with the change time it was made for.
type Hashes = HashMap<i64, (i64, u64)>;

struct Index {
    /// The library (the latest), and whether it changed since the worker last looked.
    items: Mutex<(Arc<[MediaItem]>, bool)>,
    wake: Condvar,
    progress: MutableState<Progress>,
    /// The groups found, by ids, the newest group first.
    groups: MutableState<Vec<Vec<i64>>>,
}

fn file() -> PathBuf {
    bridge().cache_dir().join("dupes.tsv")
}

fn index() -> &'static Index {
    static INDEX: OnceLock<&'static Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let index: &'static Index = Box::leak(Box::new(Index {
            items: Mutex::new((Arc::from(Vec::new()), false)),
            wake: Condvar::new(),
            progress: mutable_state_of(Progress::default()),
            groups: mutable_state_of(Vec::new()),
        }));
        std::thread::Builder::new().name("gallery-duplicates".into()).spawn(move || work(index)).expect("duplicates worker");
        index
    })
}

/// Looks for duplicates among `items` (the library as it is now) in the background; called on each read of it.
pub fn update(items: Arc<[MediaItem]>) {
    let index = index();
    *index.items.lock().unwrap() = (items, true);
    index.wake.notify_one();
}

pub fn progress() -> Progress {
    index().progress.get()
}

/// The groups of duplicates found so far (ids; two or more each), the newest first.
pub fn groups() -> Vec<Vec<i64>> {
    index().groups.get()
}

fn read(path: &std::path::Path) -> Hashes {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let id = f.next()?.parse().ok()?;
            let modified = f.next()?.parse().ok()?;
            let hash = u64::from_str_radix(f.next()?, 16).ok()?;
            Some((id, (modified, hash)))
        })
        .collect()
}

fn write(path: &std::path::Path, hashes: &Hashes) {
    let text: String = hashes.iter().map(|(id, (m, h))| format!("{id}\t{m}\t{h:016x}\n")).collect();
    let tmp = path.with_extension("part");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn work(index: &'static Index) {
    let mut hashes = read(&file());
    loop {
        let items = {
            let mut guard = index.items.lock().unwrap();
            while !guard.1 {
                guard = index.wake.wait(guard).unwrap();
            }
            guard.1 = false;
            guard.0.clone()
        };
        // the photos, newest first; not the trash's, nor videos
        let mut todo: Vec<&MediaItem> = items.iter().filter(|i| !i.trashed && !i.offline && i.kind == MediaKind::Image).collect();
        todo.sort_by_key(|i| std::cmp::Reverse(i.sort_time_ms()));
        let ids: std::collections::HashSet<i64> = todo.iter().map(|i| i.id).collect();
        hashes.retain(|id, _| ids.contains(id));
        let total = todo.len();
        let found = |hashes: &Hashes| {
            let list: Vec<(i64, u64)> = todo.iter().filter_map(|i| Some((i.id, hashes.get(&i.id)?.1))).collect();
            dupes::groups(&list, dupes::SAME)
        };
        let mut changed = false;
        let mut restart = false;
        for (done, item) in todo.iter().enumerate() {
            if index.items.lock().unwrap().1 {
                restart = true;
                break; // the library changed: start again with it
            }
            let known = hashes.get(&item.id).is_some_and(|(m, _)| *m == item.modified_ms);
            if !known && let Some(h) = hash(item) {
                hashes.insert(item.id, (item.modified_ms, h));
                changed = true;
            }
            if (done + 1) % 200 == 0 {
                index.progress.set(Progress { done: done + 1, total });
                index.groups.set(found(&hashes));
            }
        }
        if changed {
            write(&file(), &hashes);
        }
        if !restart {
            index.progress.set(Progress { done: total, total });
            index.groups.set(found(&hashes));
        }
    }
}

/// A photo's hash, from its thumbnail.
fn hash(item: &MediaItem) -> Option<u64> {
    let thumb = crate::thumbs::thumbnail_file(item, 256)?;
    let img = ::image::open(&thumb).ok()?.to_rgba8();
    Some(dupes::dhash(&img))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gallery_index::media_from_rows;

    fn photo(id: i64, w: u32, h: u32, size: u64, taken: i64) -> MediaItem {
        let row = format!("{id}\t/DCIM/{id}.jpg\timage/jpeg\tI\t{taken}\t{taken}\t{w}\t{h}\t{size}\t0\t9\tDCIM\t0\t0\t0");
        media_from_rows(&row).pop().unwrap()
    }

    #[test]
    fn the_hashes_are_kept_on_disk_as_written() {
        let dir = std::env::temp_dir().join(format!("sergi-dupes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dupes.tsv");
        let hashes: Hashes = [(7, (100, 0xDEAD_BEEF_0000_0001)), (9, (200, u64::MAX))].into_iter().collect();
        write(&path, &hashes);
        assert_eq!(read(&path), hashes);
        // a broken line is left out, the rest read
        std::fs::write(&path, "7\t100\tzz\n9\t200\tffffffffffffffff\n").unwrap();
        assert_eq!(read(&path).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_biggest_picture_is_kept_then_the_biggest_file_then_the_oldest() {
        // a messenger's smaller copy against the camera's own
        assert_eq!(keeper(&[photo(1, 1600, 1200, 300_000, 5), photo(2, 4000, 3000, 3_000_000, 9)]), 1);
        // the same size: the bigger file (less compressed)
        assert_eq!(keeper(&[photo(1, 4000, 3000, 2_000_000, 5), photo(2, 4000, 3000, 3_000_000, 9)]), 1);
        // all alike: the first taken
        assert_eq!(keeper(&[photo(1, 4000, 3000, 3_000_000, 9), photo(2, 4000, 3000, 3_000_000, 5)]), 1);
    }
}
