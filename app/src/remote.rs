//! Another device's pictures through AirLink (API 5): its pages, the thumbnails and whole photos kept in the cache
//! (`cache/remote/<device>/`), a video's stream, and a copy saved here. Every call blocks: on a worker thread.

use crate::airlink::{self, RemoteItem};
use serde_json::json;
use std::path::PathBuf;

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

/// Fetches the items into Pictures/Sergi here (AirLink brings them; its transfer shows as a send's does).
pub fn save_here(device: &str, items: &[RemoteItem]) -> Result<(), String> {
    let paths: Vec<&str> = items.iter().map(|i| i.path.as_str()).collect();
    let v = airlink::call("files.get", json!({ "device": device, "paths": paths, "dest": save_dir().to_string_lossy() }))?;
    if let Some(id) = v.get("transfer_id").and_then(|t| t.as_str()).filter(|t| !t.is_empty()) {
        airlink::sent().set(Some(id.to_string()));
    }
    Ok(())
}
