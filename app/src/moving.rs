//! Which pictures move: GIFs, and WebPs whose header says they are animated (MediaStore calls both kinds of WebP the
//! same). The WebPs are looked at on the worker that reads the library, each once.
//!
//! Motion photos (a short video in the photo's file) are looked for in the background, what was found kept on disk
//! (`motion.tsv`: id, change time, 1 or 0).

use crate::platform::bridge;
use sergi_index::motion::motion_video;
use sergi_index::{MediaItem, MediaKind};
use kompoz::prelude::*;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The WebPs looked at (their id and change time): whether they move.
static WEBPS: Mutex<Option<HashMap<(i64, i64), bool>>> = Mutex::new(None);

/// On a worker: looks at the WebPs not seen yet.
pub fn look(items: &[MediaItem]) {
    for i in items.iter().filter(|i| i.mime == "image/webp") {
        let key = (i.id, i.modified_ms);
        if WEBPS.lock().unwrap().get_or_insert_default().contains_key(&key) {
            continue;
        }
        let mut head = [0u8; 21];
        let read = std::fs::File::open(&i.path).and_then(|mut f| f.read_exact(&mut head)).is_ok();
        WEBPS.lock().unwrap().get_or_insert_default().insert(key, read && animated_webp(&head));
    }
}

/// The extended header's animation flag.
fn animated_webp(head: &[u8; 21]) -> bool {
    &head[..4] == b"RIFF" && &head[8..16] == b"WEBPVP8X" && head[20] & 0x02 != 0
}

/// A GIF or an animated WebP.
pub fn is_moving(item: &MediaItem) -> bool {
    item.kind == MediaKind::Image
        && (item.mime == "image/gif"
            || (item.mime == "image/webp"
                && WEBPS.lock().unwrap().as_ref().and_then(|w| w.get(&(item.id, item.modified_ms)).copied()).unwrap_or(false)))
}

struct Motion {
    items: Mutex<Option<Arc<[MediaItem]>>>,
    wake: Condvar,
    /// Each photo looked at: the change time it was read for, whether it has a video.
    known: Mutex<HashMap<i64, (i64, bool)>>,
    /// Counts up as motion photos are found (the UI reads it, so it draws them).
    version: MutableState<u64>,
}

fn motion() -> &'static Motion {
    static MOTION: OnceLock<&'static Motion> = OnceLock::new();
    MOTION.get_or_init(|| {
        let motion: &'static Motion = Box::leak(Box::new(Motion {
            items: Mutex::new(None),
            wake: Condvar::new(),
            known: Mutex::new(HashMap::new()),
            version: mutable_state_of(0),
        }));
        std::thread::Builder::new().name("sergi-motion".into()).spawn(move || work(motion)).expect("motion worker");
        motion
    })
}

/// Looks for the motion photos of the library in the background; called on each read of it.
pub fn update(items: Arc<[MediaItem]>) {
    let m = motion();
    *m.items.lock().unwrap() = Some(items);
    m.wake.notify_one();
}

fn work(m: &'static Motion) {
    let file = bridge().cache_dir().join("motion.tsv");
    for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
        let mut f = line.split('\t').map(|v| v.parse::<i64>().ok());
        if let (Some(Some(id)), Some(Some(modified)), Some(Some(has))) = (f.next(), f.next(), f.next()) {
            m.known.lock().unwrap().insert(id, (modified, has == 1));
        }
    }
    m.version.set(1);
    loop {
        let items = {
            let mut guard = m.items.lock().unwrap();
            loop {
                match guard.take() {
                    Some(items) => break items,
                    None => guard = m.wake.wait(guard).unwrap(),
                }
            }
        };
        let (mut changed, mut found) = (false, 0);
        for item in items.iter().filter(|i| matches!(i.mime.as_str(), "image/jpeg" | "image/heic" | "image/heif")) {
            if m.items.lock().unwrap().is_some() {
                break; // the library changed: start again with it
            }
            if crate::safe::is_sealed(item) || m.known.lock().unwrap().get(&item.id).is_some_and(|(t, _)| *t == item.modified_ms) {
                continue;
            }
            let has = motion_video(Path::new(&item.path)).is_some();
            let before = m.known.lock().unwrap().insert(item.id, (item.modified_ms, has));
            changed = true;
            if has || before.is_some_and(|(_, had)| had) {
                found += 1;
            }
            if found >= 100 {
                found = 0;
                m.version.set(m.version.get() + 1);
            }
        }
        let ids: HashSet<i64> = items.iter().map(|i| i.id).collect();
        let mut known = m.known.lock().unwrap();
        let before = known.len();
        known.retain(|id, _| ids.contains(id));
        if changed || known.len() != before {
            let rows: String = known.iter().map(|(id, (t, has))| format!("{id}\t{t}\t{}\n", *has as u8)).collect();
            let part = file.with_extension("part");
            if std::fs::write(&part, rows).is_ok() {
                let _ = std::fs::rename(&part, &file);
            }
        }
        drop(known);
        if found > 0 {
            m.version.set(m.version.get() + 1);
        }
    }
}

/// The motion photos' version (read it to be drawn again as they are found).
pub fn version() -> u64 {
    motion().version.get()
}

/// Whether the photo has a short video in its file.
pub fn is_motion(item: &MediaItem) -> bool {
    motion().known.lock().unwrap().get(&item.id).is_some_and(|(t, has)| *has && *t == item.modified_ms)
}

/// On a worker: the motion photo's video as a file of its own, in the cache (one at a time).
pub fn video_of(item: &MediaItem) -> Option<PathBuf> {
    let video = motion_video(Path::new(&item.path))?;
    let mut photo = std::fs::File::open(&item.path).ok()?;
    photo.seek(SeekFrom::Start(video.start)).ok()?;
    let out = bridge().cache_dir().join("motion.mp4");
    // (another file each time: a player on its way out may still read the old one)
    let _ = std::fs::remove_file(&out);
    std::io::copy(&mut photo.take(video.end - video.start), &mut std::fs::File::create(&out).ok()?).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_webps_header_says_whether_it_moves() {
        let head = |kind: &[u8; 4], flags: u8| {
            let mut h = *b"RIFF\0\0\0\0WEBP\0\0\0\0\x0a\0\0\0\0";
            h[12..16].copy_from_slice(kind);
            h[20] = flags;
            h
        };
        assert!(animated_webp(&head(b"VP8X", 0x12)));
        assert!(!animated_webp(&head(b"VP8X", 0x10)) && !animated_webp(&head(b"VP8 ", 0x02)));
    }
}
