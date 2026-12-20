//! Where the photos and videos were taken: each photo's EXIF GPS (a video's container's place) read once in the background (Android shows it only with
//! ACCESS_MEDIA_LOCATION), named on the device (sergi-index's places, GeoNames), kept on disk
//! (`places.tsv`: id, change time, country, division) and in memory. The UI asks for a place by item, or the most
//! common one of a day's items.

use crate::platform::bridge;
use sergi_index::places::{Place, place_at};
use sergi_index::{MediaItem, MediaKind};
use kompoz::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// Each item's place (none: no GPS, or nowhere named), with the change time it was read for.
type Known = HashMap<i64, (i64, Option<Place>)>;

struct Index {
    items: Mutex<(Arc<[MediaItem]>, bool)>,
    wake: Condvar,
    known: Mutex<Known>,
    /// Counts each batch of places found: the UI reads it, so it draws them.
    version: MutableState<u64>,
}

fn file() -> PathBuf {
    bridge().cache_dir().join("places.tsv")
}

fn index() -> &'static Index {
    static INDEX: OnceLock<&'static Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let index: &'static Index = Box::leak(Box::new(Index {
            items: Mutex::new((Arc::from(Vec::new()), false)),
            wake: Condvar::new(),
            known: Mutex::new(HashMap::new()),
            version: mutable_state_of(0),
        }));
        std::thread::Builder::new().name("sergi-places".into()).spawn(move || work(index)).expect("places worker");
        index
    })
}

/// Reads the places of `items` (the library now) in the background; called on each read of the library.
pub fn update(items: Arc<[MediaItem]>) {
    let index = index();
    *index.items.lock().unwrap() = (items, true);
    index.wake.notify_one();
}

fn load() -> Known {
    let mut known = HashMap::new();
    for line in std::fs::read_to_string(file()).unwrap_or_default().lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            continue;
        }
        let (Ok(id), Ok(m)) = (f[0].parse::<i64>(), f[1].parse::<i64>()) else { continue };
        let place = (!f[2].is_empty()).then(|| Place { country: f[2].to_string(), division: (!f[3].is_empty()).then(|| f[3].to_string()) });
        known.insert(id, (m, place));
    }
    known
}

fn save(known: &Known) {
    let mut out = String::with_capacity(known.len() * 32);
    for (id, (m, p)) in known {
        let (c, d) = p.as_ref().map_or(("", ""), |p| (p.country.as_str(), p.division.as_deref().unwrap_or("")));
        out.push_str(&format!("{id}\t{m}\t{c}\t{d}\n"));
    }
    let tmp = file().with_extension("part");
    if std::fs::write(&tmp, out).is_ok() {
        let _ = std::fs::rename(&tmp, file());
    }
}

fn work(index: &'static Index) {
    *index.known.lock().unwrap() = load();
    index.version.set(1);
    loop {
        let items = {
            let mut guard = index.items.lock().unwrap();
            while !guard.1 {
                guard = index.wake.wait(guard).unwrap();
            }
            guard.1 = false;
            guard.0.clone()
        };
        // (without the permission the GPS reads as nothing: nothing is kept, it is read again once given)
        if !bridge().has_location() {
            continue;
        }
        let mut todo: Vec<&MediaItem> = items.iter().filter(|i| !i.trashed).collect();
        todo.sort_by_key(|i| std::cmp::Reverse(i.sort_time_ms()));
        let (mut found, mut changed) = (0, false);
        for item in todo {
            if index.items.lock().unwrap().1 {
                break; // the library changed: start again with it
            }
            let known = index.known.lock().unwrap().get(&item.id).is_some_and(|(m, _)| *m == item.modified_ms);
            if known {
                continue;
            }
            // a photo's EXIF; a video's container (©xyz, as the platform reads it)
            let gps = if item.kind == MediaKind::Video {
                bridge().video_location(&item.path)
            } else {
                sergi_index::read_exif(std::path::Path::new(&item.path)).and_then(|e| e.gps)
            };
            let place = gps.and_then(|(lat, lon)| place_at(lat, lon));
            index.known.lock().unwrap().insert(item.id, (item.modified_ms, place));
            changed = true;
            found += 1;
            if found % 200 == 0 {
                index.version.set(index.version.get() + 1);
            }
        }
        // what left the library leaves the places
        let ids: std::collections::HashSet<i64> = items.iter().map(|i| i.id).collect();
        let mut known = index.known.lock().unwrap();
        let before = known.len();
        known.retain(|id, _| ids.contains(id));
        if changed || known.len() != before {
            save(&known);
            drop(known);
            index.version.set(index.version.get() + 1);
        }
    }
}

/// The places' version (read it to be drawn again as places come in).
pub fn version() -> u64 {
    index().version.get()
}

/// The item's place, if known.
pub fn place_of(id: i64) -> Option<Place> {
    index().known.lock().unwrap().get(&id).and_then(|(_, p)| p.clone())
}

/// The most common place of these items (a day's), if any has one.
pub fn place_of_many(ids: &[i64]) -> Option<Place> {
    let known = index().known.lock().unwrap();
    let mut counts: HashMap<&Place, usize> = HashMap::new();
    for id in ids {
        if let Some((_, Some(p))) = known.get(id) {
            *counts.entry(p).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(p, _)| p.clone())
}

/// A place as the UI writes it: "Türkiye, Çorum".
pub fn label(place: &Place) -> String {
    static NAMES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let names = NAMES.get_or_init(Default::default);
    let country = {
        let mut n = names.lock().unwrap();
        n.entry(place.country.clone()).or_insert_with(|| bridge().country_name(&place.country)).clone()
    };
    match &place.division {
        Some(d) if !d.is_empty() => format!("{country}, {d}"),
        _ => country,
    }
}
