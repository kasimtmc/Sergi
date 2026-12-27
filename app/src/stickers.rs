//! Sticker and emoji packs (sets of others, under their licences): their list from the gallery-stickers repository,
//! each downloaded when the user asks, unpacked into the app's data (a WebP a sticker, with its name and group).
//! A pack's file: `PLYGSTK1`, a little-endian u32, that much JSON (its items: file, name, group, offset, length),
//! then their data (scripts/build-sticker-packs.py makes them).

use crate::json_fields::{string, unsigned};
use crate::platform::bridge;
use kompoz::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

const BASE: &str = "https://github.com/kasimtmc/gallery-stickers/releases/latest/download";

/// What a pack holds: emoji (shown under Emoji) or stickers. A pack that doesn't say is an emoji set (the first
/// packs were all emoji).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Emoji,
    Sticker,
}

impl Kind {
    fn of(v: Option<&JsonElement>) -> Kind {
        if string(v) == Some("sticker") { Kind::Sticker } else { Kind::Emoji }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub author: String,
    pub license: String,
    pub home: String,
    pub count: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sticker {
    /// Its picture (a WebP in the pack's folder).
    pub path: String,
    pub name: String,
    pub group: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Get {
    No,
    Busy,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum List {
    Loading,
    Failed,
    Ready(Arc<Vec<Pack>>),
}

struct State {
    list: MutableState<List>,
    gets: Mutex<HashMap<String, Get>>,
    /// Counts each download's change (read it to be drawn again).
    version: MutableState<u64>,
}

fn dir() -> PathBuf {
    bridge().data_dir().join("stickers").join("packs")
}

fn state() -> &'static State {
    static STATE: OnceLock<&'static State> = OnceLock::new();
    STATE.get_or_init(|| {
        let s: &'static State =
            Box::leak(Box::new(State { list: mutable_state_of(List::Loading), gets: Mutex::new(HashMap::new()), version: mutable_state_of(0) }));
        std::thread::spawn(move || {
            let file = bridge().cache_dir().join("sticker-packs.json");
            let _ = std::fs::remove_file(&file);
            let got = bridge().download(&format!("{BASE}/packs.json"), &file);
            let list = got.then(|| std::fs::read_to_string(&file).ok()).flatten().and_then(|t| parse_list(&t));
            s.list.set(match list {
                Some(l) => List::Ready(Arc::new(l)),
                None => List::Failed,
            });
        });
        s
    })
}

fn parse_list(text: &str) -> Option<Vec<Pack>> {
    let v = Json.try_parse_to_json_element(text).ok()?;
    Some(
        v.as_array()?
            .iter()
            .filter_map(|p| {
                let s = |k: &str| string(p.get(k)).unwrap_or("").to_string();
                Some(Pack {
                    id: string(p.get("id"))?.to_string(),
                    kind: Kind::of(p.get("kind")),
                    name: s("name"),
                    author: s("author"),
                    license: s("license"),
                    home: s("home"),
                    count: unsigned(p.get("count")).unwrap_or(0) as u32,
                    bytes: unsigned(p.get("bytes")).unwrap_or(0),
                })
            })
            .collect(),
    )
}

/// The packs there are (fetched once a run).
pub fn list() -> List {
    state().list.get()
}

pub fn version() -> u64 {
    state().version.get()
}

/// A pack's cover's address (shown before it is downloaded).
pub fn cover_url(id: &str) -> String {
    format!("{BASE}/{id}-cover.webp")
}

pub fn get_state(id: &str) -> Get {
    if dir().join(id).join("index.json").exists() {
        return Get::Done;
    }
    state().gets.lock().unwrap().get(id).copied().unwrap_or(Get::No)
}

/// The downloaded packs' ids of a kind.
pub fn downloaded(kind: Kind) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("index.json").exists())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| kind_of(id) == kind)
        .collect();
    v.sort();
    v
}

/// A downloaded pack's kind.
fn kind_of(id: &str) -> Kind {
    let text = std::fs::read_to_string(dir().join(id).join("index.json")).unwrap_or_default();
    let v = Json.try_parse_to_json_element(&text).unwrap_or_default();
    Kind::of(v.get("kind"))
}

fn bump(s: &State) {
    s.version.set(s.version.get() + 1);
}

/// Unpacks a pack's file into `to` (a WebP a sticker, its index): false if it isn't one.
fn unpack(data: &[u8], to: &std::path::Path) -> bool {
    let Some(head) = data.get(..12) else { return false };
    if &head[..8] != b"PLYGSTK1" {
        return false;
    }
    let n = u32::from_le_bytes([head[8], head[9], head[10], head[11]]) as usize;
    let Some(json) = data.get(12..12 + n) else { return false };
    let blob = &data[12 + n..];
    let Ok(v) = std::str::from_utf8(json).map_err(|_| ()).and_then(|t| Json.try_parse_to_json_element(t).map_err(|_| ())) else { return false };
    let Some(items) = v.get("items").and_then(|i| i.as_array()) else { return false };
    let _ = std::fs::create_dir_all(to);
    let mut index = Vec::new();
    for it in items {
        let (Some(f), Some(o), Some(l)) = (string(it.get("f")), unsigned(it.get("o")), unsigned(it.get("l"))) else {
            continue;
        };
        // (a name that would leave the folder is not one of ours)
        if f.contains('/') || f.contains("..") {
            continue;
        }
        let Some(bytes) = blob.get(o as usize..(o + l) as usize) else { continue };
        if std::fs::write(to.join(f), bytes).is_err() {
            return false;
        }
        index.push(build_json_object(|o| {
            o.put("f", f);
            o.put("n", it.get("n").cloned().unwrap_or(JsonNull));
            o.put("g", it.get("g").cloned().unwrap_or(JsonNull));
        }));
    }
    let meta = build_json_object(|o| {
        for key in ["kind", "name", "author", "license", "home"] {
            o.put(key, v.get(key).cloned().unwrap_or(JsonNull));
        }
        o.put("items", JsonArray::new(index));
    });
    std::fs::write(to.join("index.json"), meta.to_string()).is_ok()
}

/// Downloads and unpacks a pack in the background.
pub fn get(id: &str) {
    let s = state();
    {
        let mut g = s.gets.lock().unwrap();
        if matches!(g.get(id), Some(Get::Busy)) {
            return;
        }
        g.insert(id.to_string(), Get::Busy);
    }
    bump(s);
    let id = id.to_string();
    std::thread::spawn(move || {
        let file = bridge().cache_dir().join(format!("{id}.stickers"));
        let ok = bridge().download(&format!("{BASE}/{id}.stickers"), &file)
            && std::fs::read(&file).is_ok_and(|data| unpack(&data, &dir().join(&id)));
        let _ = std::fs::remove_file(&file);
        if !ok {
            let _ = std::fs::remove_dir_all(dir().join(&id));
        }
        s.gets.lock().unwrap().insert(id, if ok { Get::Done } else { Get::Failed });
        bump(s);
    });
}

/// Removes a downloaded pack (stickers already on photos keep their own copies).
pub fn remove(id: &str) {
    let _ = std::fs::remove_dir_all(dir().join(id));
    state().gets.lock().unwrap().remove(id);
    bump(state());
}

/// A downloaded pack's stickers, in its order.
pub fn stickers(id: &str) -> Vec<Sticker> {
    let d = dir().join(id);
    let Ok(text) = std::fs::read_to_string(d.join("index.json")) else { return Vec::new() };
    let Ok(v) = Json.try_parse_to_json_element(&text) else { return Vec::new() };
    v.get("items")
        .and_then(|i| i.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    let f = string(it.get("f"))?;
                    Some(Sticker {
                        path: d.join(f).to_string_lossy().to_string(),
                        name: string(it.get("n")).unwrap_or("").to_string(),
                        group: string(it.get("g")).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A downloaded pack's name and licence line ("Fluent Emoji 3D · Microsoft · MIT").
pub fn credit(id: &str) -> String {
    let text = std::fs::read_to_string(dir().join(id).join("index.json")).unwrap_or_default();
    let v = Json.try_parse_to_json_element(&text).unwrap_or_default();
    let s = |k: &str| string(v.get(k)).unwrap_or("").to_string();
    [s("name"), s("author"), s("license")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// A sticker kept for an edit: copied out of its pack (so removing the pack leaves edits as they are).
pub fn keep(sticker: &Sticker) -> Option<String> {
    let d = bridge().data_dir().join("stickers").join("used");
    let _ = std::fs::create_dir_all(&d);
    let src = std::path::Path::new(&sticker.path);
    let pack = src.parent()?.file_name()?.to_str()?;
    let to = d.join(format!("{pack}-{}", src.file_name()?.to_str()?));
    if !to.exists() {
        std::fs::copy(src, &to).ok()?;
    }
    Some(to.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_a_pack() {
        let blob = b"abcdef";
        let head = br#"{"name":"T","items":[{"f":"a.webp","n":"A","g":"G","o":0,"l":2},{"f":"../x","n":"","g":"","o":2,"l":2},{"f":"b.webp","n":"B","g":"G","o":2,"l":4}]}"#;
        let mut data = b"PLYGSTK1".to_vec();
        data.extend_from_slice(&(head.len() as u32).to_le_bytes());
        data.extend_from_slice(head);
        data.extend_from_slice(blob);
        let dir = std::env::temp_dir().join(format!("stk-{}", std::process::id()));
        assert!(unpack(&data, &dir));
        assert_eq!(std::fs::read(dir.join("a.webp")).unwrap(), b"ab");
        assert_eq!(std::fs::read(dir.join("b.webp")).unwrap(), b"cdef");
        assert!(!dir.join("../x").exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!unpack(b"nope", &dir));
    }
}
