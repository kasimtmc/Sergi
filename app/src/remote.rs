//! Another device's pictures through AirLink (API 5): its pages, the thumbnails and whole photos kept in the cache
//! (`cache/remote/<device>/`), a video's stream, and a copy saved here. Every call blocks: on a worker thread.

use crate::airlink::{self, RemoteItem};
use serde_json::json;
use gallery_index::airlink::{Transfer, TransferState};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// The cache folder of a device's files.
fn dir(device: &str) -> PathBuf {
    let short: String = device.chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect();
    crate::platform::bridge().cache_dir().join("remote").join(short)
}

/// A page of the device's photos and videos.
pub fn page(device: &str, offset: usize) -> Result<airlink::Page, String> {
    let v = airlink::call("media.list", json!({ "device": device, "kind": "visual", "offset": offset }))?;
    airlink::page(&v).ok_or_else(|| "bad_answer".into())
}

/// The file a thumbnail is kept in, fetched first if it isn't there yet.
pub fn thumb(device: &str, item: &RemoteItem, size: u32) -> Option<PathBuf> {
    let path = dir(device).join(format!("{}_{size}.img", item.key()));
    if path.exists() {
        return Some(path);
    }
    let v = airlink::call("media.thumb", json!({ "device": device, "kind": "visual", "id": item.id, "size": size })).ok()?;
    write(&path, &airlink::base64(&v, "image")?)
}

/// The whole photo, read in pieces into the cache (`progress`: 0..=1 as they come).
pub fn whole(device: &str, item: &RemoteItem, progress: &dyn Fn(f32)) -> Option<PathBuf> {
    let ext = std::path::Path::new(&item.name).extension().and_then(|e| e.to_str()).unwrap_or("img");
    let path = dir(device).join(format!("{}.{ext}", item.key()));
    if path.exists() {
        return Some(path);
    }
    let mut data = Vec::with_capacity(item.size as usize);
    loop {
        let v = airlink::call("files.read", json!({ "device": device, "path": item.path, "offset": data.len() })).ok()?;
        let piece = airlink::base64(&v, "data")?;
        let size = v.get("size").and_then(|s| s.as_u64()).unwrap_or(0) as usize;
        data.extend_from_slice(&piece);
        progress(if size > 0 { data.len() as f32 / size as f32 } else { 1.0 });
        if piece.is_empty() || data.len() >= size {
            break;
        }
    }
    write(&path, &data)
}

fn write(path: &std::path::Path, bytes: &[u8]) -> Option<PathBuf> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).ok()?;
    std::fs::rename(&part, path).ok()?;
    Some(path.to_path_buf())
}

/// An address a player plays the item from, without downloading it.
pub fn stream(device: &str, item: &RemoteItem) -> Result<String, String> {
    let v = airlink::call("files.stream", json!({ "device": device, "path": item.path }))?;
    v.get("url").and_then(|u| u.as_str()).map(String::from).ok_or_else(|| "bad_answer".into())
}

/// Where a copy saved here goes: Pictures/Sergi.
#[cfg(target_os = "android")]
fn save_dir() -> PathBuf {
    PathBuf::from("/storage/emulated/0/Pictures/Sergi")
}

#[cfg(not(target_os = "android"))]
fn save_dir() -> PathBuf {
    crate::platform::library_roots().first().cloned().unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Pictures")).join("Sergi")
}

/// Fetches the items into Pictures/Sergi here in the background (AirLink brings them); followed in [`saves`].
pub fn save_here(device: &str, items: &[RemoteItem]) -> Result<(), String> {
    let paths: Vec<&str> = items.iter().map(|i| i.path.as_str()).collect();
    let v = airlink::call("files.get", json!({ "device": device, "paths": paths, "dest": save_dir().to_string_lossy() }))?;
    let id = v.get("transfer_id").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).ok_or("bad_answer")?;
    let mut list = saves().get();
    list.push(Transfer { id: id.into(), name: String::new(), files_done: 0, files_total: items.len() as u32, bytes_done: 0, bytes_total: 0, state: TransferState::Queued, error: None });
    saves().set(list);
    follow();
    Ok(())
}

/// The saves here under way, and the ones ended since (until all have).
pub fn saves() -> &'static kompoz::prelude::MutableState<Vec<Transfer>> {
    static SAVES: std::sync::OnceLock<kompoz::prelude::MutableState<Vec<Transfer>>> = std::sync::OnceLock::new();
    SAVES.get_or_init(|| kompoz::prelude::mutable_state_of(Vec::new()))
}

/// Reads the saves' rows from AirLink until they have all ended, then lets them go.
fn follow() {
    static FOLLOWING: AtomicBool = AtomicBool::new(false);
    if FOLLOWING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // (how many looks in a row each save wasn't in AirLink's list: after 25, about 10 s, it has ended)
        let mut missing = std::collections::HashMap::<String, u32>::new();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let rows: Vec<Transfer> = airlink::call("transfers", json!({}))
                .ok()
                .and_then(|v| v.as_array().map(|a| a.iter().filter_map(airlink::transfer).collect()))
                .unwrap_or_default();
            let list: Vec<Transfer> = saves()
                .get()
                .into_iter()
                .map(|t| match rows.iter().find(|r| r.id == t.id) {
                    Some(r) => Transfer { files_total: r.files_total.max(t.files_total), ..r.clone() },
                    None if t.is_finished() => t,
                    None => {
                        let n = missing.entry(t.id.clone()).or_default();
                        *n += 1;
                        if *n > 25 { Transfer { state: TransferState::Failed, ..t } } else { t }
                    }
                })
                .collect();
            let ended = summary(&list).is_none();
            saves().set(if ended { Vec::new() } else { list });
            if ended {
                FOLLOWING.store(false, Ordering::SeqCst);
                // (one more look, in case a save came in just now)
                if summary(&saves().get()).is_none() || FOLLOWING.swap(true, Ordering::SeqCst) {
                    return;
                }
            }
        }
    });
}

/// What the saves under way add up to.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// 0..=1 by bytes, `None` while one's size isn't known yet.
    pub fraction: Option<f32>,
    /// The file being brought now, counted from 1, of `files`.
    pub file: u32,
    pub files: u32,
}

/// The saves together, while any of them runs.
pub fn summary(saves: &[Transfer]) -> Option<Progress> {
    if saves.iter().all(|t| t.is_finished()) {
        return None;
    }
    let files: u32 = saves.iter().map(|t| t.files_total).sum();
    let done: u32 = saves.iter().map(|t| if t.is_finished() { t.files_total } else { t.files_done }).sum();
    let known = saves.iter().all(|t| t.is_finished() || t.fraction().is_some());
    let (b, total) = saves.iter().fold((0u64, 0u64), |(b, total), t| (b + t.bytes_done, total + t.bytes_total));
    Some(Progress { fraction: (known && total > 0).then(|| (b as f64 / total as f64) as f32), file: (done + 1).min(files.max(1)), files: files.max(1) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gallery_index::airlink::{Transfer, TransferState};

    fn t(id: &str, files: (u32, u32), bytes: (u64, u64), state: TransferState) -> Transfer {
        Transfer { id: id.into(), name: String::new(), files_done: files.0, files_total: files.1, bytes_done: bytes.0, bytes_total: bytes.1, state, error: None }
    }

    #[test]
    fn saves_add_up_until_all_end() {
        assert_eq!(summary(&[]), None);
        let one = t("a", (0, 1), (50, 100), TransferState::Running);
        let other = t("b", (1, 1), (300, 300), TransferState::Done);
        // (the files: the next one being brought counts; the bytes of both)
        assert_eq!(summary(&[one.clone(), other.clone()]), Some(Progress { fraction: Some(0.875), file: 2, files: 2 }));
        // waiting for the other device: no fraction yet
        let asked = t("c", (0, 3), (0, 0), TransferState::Queued);
        assert_eq!(summary(&[asked]), Some(Progress { fraction: None, file: 1, files: 3 }));
        // all ended: nothing to show
        assert_eq!(summary(&[other]), None);
    }
}
