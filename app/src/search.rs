//! Content search's index: every photo's and video's vector (sergi-ai's SigLIP 2), made once in the background
//! from its 256 px thumbnail (the grid's own, so no extra decoding), kept on disk (`search/<id>_<modified>.vec`,
//! 3 KB each) and in memory; and the search itself (a text's vector against them all).

use crate::platform::bridge;
use sergi_ai::{Models, search};
use sergi_index::MediaItem;
use kompoz::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The thumbnails' size the vectors are made from (SigLIP's own input side; the grid's at 4 columns and more).
const FROM_SIZE: u32 = 256;
/// At most this many results.
const MAX_RESULTS: usize = 400;

/// How far the index is: done of total.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

/// Each item's vector: by id, with the change time it was made for.
type Vectors = HashMap<i64, (i64, Arc<[f32]>)>;

struct Index {
    /// The library to index (the latest), and whether it changed since the worker last looked.
    items: Mutex<(Arc<[MediaItem]>, bool)>,
    wake: Condvar,
    vectors: Mutex<Vectors>,
    progress: MutableState<Progress>,
}

fn models() -> Models {
    Models::at(bridge().models_dir())
}

fn dir() -> PathBuf {
    bridge().cache_dir().join("search")
}

fn index() -> &'static Index {
    static INDEX: OnceLock<&'static Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let index: &'static Index = Box::leak(Box::new(Index {
            items: Mutex::new((Arc::from(Vec::new()), false)),
            wake: Condvar::new(),
            vectors: Mutex::new(HashMap::new()),
            progress: mutable_state_of(Progress::default()),
        }));
        std::thread::Builder::new().name("sergi-search-index".into()).spawn(move || work(index)).expect("search index worker");
        index
    })
}

/// Whether search can run here (its models are on the device).
pub fn available() -> bool {
    search::ready(&models())
}

/// The index's progress (a state: the UI follows it).
pub fn progress() -> Progress {
    index().progress.get()
}

/// Indexes `items` (the library as it is now) in the background; called on each read of the library.
pub fn update(items: Arc<[MediaItem]>) {
    if !available() {
        return;
    }
    let index = index();
    *index.items.lock().unwrap() = (items, true);
    index.wake.notify_one();
}

fn work(index: &'static Index) {
    let _ = std::fs::create_dir_all(dir());
    loop {
        let items = {
            let mut guard = index.items.lock().unwrap();
            while !guard.1 {
                guard = index.wake.wait(guard).unwrap();
            }
            guard.1 = false;
            guard.0.clone()
        };
        let models = models();
        // the newest first (what the user most likely looks for), the trash not
        let mut todo: Vec<&MediaItem> = items.iter().filter(|i| !i.trashed).collect();
        todo.sort_by_key(|i| std::cmp::Reverse(i.sort_time_ms()));
        let total = todo.len();
        let mut done = 0;
        // what left the library leaves the index, its file too
        {
            let ids: std::collections::HashSet<i64> = todo.iter().map(|i| i.id).collect();
            index.vectors.lock().unwrap().retain(|id, _| ids.contains(id));
            for entry in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let id = name.split('_').next().and_then(|n| n.parse::<i64>().ok());
                if id.is_some_and(|id| !ids.contains(&id)) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        for item in todo {
            if index.items.lock().unwrap().1 {
                break; // the library changed: start again with it
            }
            let known = index.vectors.lock().unwrap().get(&item.id).is_some_and(|(m, _)| *m == item.modified_ms);
            if !known && let Some(v) = vector(&models, item) {
                index.vectors.lock().unwrap().insert(item.id, (item.modified_ms, v));
            }
            done += 1;
            if done % 25 == 0 || done == total {
                index.progress.set(Progress { done, total });
            }
        }
        index.progress.set(Progress { done, total });
    }
}

/// An item's vector: from the disk, else made from its thumbnail (and written); none if it can't be.
fn vector(models: &Models, item: &MediaItem) -> Option<Arc<[f32]>> {
    let file = dir().join(format!("{}_{}.vec", item.id, item.modified_ms));
    if let Some(v) = search::read_vector(&file) {
        return Some(v.into());
    }
    let thumb = crate::thumbs::thumbnail_file(item, FROM_SIZE)?;
    let img = ::image::open(&thumb).ok()?.to_rgba8();
    let v = search::embed_image(models, &img).ok()?;
    let tmp = file.with_extension("part");
    if std::fs::write(&tmp, search::vector_bytes(&v)).is_ok() {
        let _ = std::fs::rename(&tmp, &file);
    }
    Some(v.into())
}

/// The items closest to `text`, best first (their ids and how close): on a worker (the text model runs).
pub fn find(text: &str) -> Result<Vec<(i64, f32)>, String> {
    static QUERY: OnceLock<Result<search::Query, String>> = OnceLock::new();
    let models = models();
    let query = QUERY.get_or_init(|| search::Query::new(&models).map_err(|e| e.to_string())).as_ref().map_err(|e| e.clone())?;
    let q = query.embed(&models, text).map_err(|e| e.to_string())?;
    let vectors = index().vectors.lock().unwrap();
    let mut scored: Vec<(i64, f32)> = vectors.iter().map(|(id, (_, v))| (*id, search::similarity(&q, v))).collect();
    drop(vectors);
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    // SigLIP's scores are low and close together: what is near the best (and not near nothing) is kept
    let best = scored.first().map_or(0.0, |s| s.1);
    scored.retain(|s| s.1 >= (best - 0.04).max(0.045));
    scored.truncate(MAX_RESULTS);
    Ok(scored)
}
