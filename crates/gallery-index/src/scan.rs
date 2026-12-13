//! The library on Linux: every photo and video under the roots (the folders the user chose), read again only where a
//! file changed. A root that isn't there (a disk not mounted) keeps its items, marked offline, so what is kept of them
//! by id (favourites, hidden albums, search) survives until it comes back.

use crate::MediaItem;
use crate::probe::item_of;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The items under `roots`: `kept` (the last scan's) reused where a file's path, size and modified time are the same.
pub fn scan(roots: &[PathBuf], kept: &[MediaItem]) -> Vec<MediaItem> {
    let known: HashMap<&str, &MediaItem> = kept.iter().map(|i| (i.path.as_str(), i)).collect();
    let mut out = Vec::new();
    for root in roots {
        if root.is_dir() {
            walk(root, &known, &mut out);
        } else {
            out.extend(kept.iter().filter(|i| Path::new(&i.path).starts_with(root)).map(|i| MediaItem { offline: true, ..i.clone() }));
        }
    }
    out
}

fn walk(dir: &Path, known: &HashMap<&str, &MediaItem>, out: &mut Vec<MediaItem>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            walk(&path, known, out);
            continue;
        }
        let modified_ms = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        let text = path.to_string_lossy();
        match known.get(text.as_ref()) {
            Some(k) if k.size == meta.len() && k.modified_ms == modified_ms => out.push(MediaItem { offline: false, ..(*k).clone() }),
            _ => out.extend(item_of(&path, &meta, dir)),
        }
    }
}
