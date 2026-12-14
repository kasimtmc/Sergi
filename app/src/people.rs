//! People albums: every photo's faces found (YuNet) and turned into vectors (SFace) in the background from a 1024 px
//! copy made for it (not kept), kept on disk (`faces.tsv`: id, change time, each face's box and vector) and grouped
//! into people (`gallery_index::people`); a person's name kept in `people.tsv` (the app's data: the user's choice).

use crate::platform::bridge;
use gallery_ai::{Feature, Models};
use gallery_index::{MediaItem, MediaKind};
use kompoz::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The side the photos are looked at.
const READ_SIZE: u32 = 1024;
/// A face at least this many pixels wide there (smaller ones are told apart badly).
const MIN_SIDE: f32 = 40.0;
/// A face's cover's side.
const COVER: u32 = 192;

/// A face seen: its box in the photo (fractions of its width and height: x, y, w, h) and its vector.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub rect: [f32; 4],
    pub vector: Vec<f32>,
}

/// Each photo's faces, by id: the change time they were found for, the faces (none: no face).
type Faces = HashMap<i64, (i64, Vec<Seen>)>;

/// A person: their key (their first face's: photo id × 64 + the face's place), name, photos, a face's cover file.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub key: i64,
    pub name: Option<String>,
    pub photos: Arc<HashSet<i64>>,
    pub cover: PathBuf,
    /// Their faces' keys (a name given to any of them is theirs).
    faces: Arc<[i64]>,
}

/// How far the faces' finding is: done of total.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

fn face_key(photo: i64, n: usize) -> i64 {
    photo * 64 + n as i64
}

/// One line of `faces.tsv`: id, change time, the faces (`;` between them: x,y,w,h and the vector as signed bytes
/// in hex).
fn line(id: i64, modified: i64, faces: &[Seen]) -> String {
    let faces: Vec<String> = faces
        .iter()
        .map(|f| {
            let bytes: String = f.vector.iter().map(|v| format!("{:02x}", ((v * 127.0).round().clamp(-127.0, 127.0) as i8) as u8)).collect();
            format!("{:.4},{:.4},{:.4},{:.4},{bytes}", f.rect[0], f.rect[1], f.rect[2], f.rect[3])
        })
        .collect();
    format!("{id}\t{modified}\t{}", faces.join(";"))
}

/// `faces.tsv` read (a broken line is skipped).
fn parse(file: &str) -> Faces {
    let face = |f: &str| -> Option<Seen> {
        let parts: Vec<&str> = f.split(',').collect();
        let [x, y, w, h, hex] = parts.as_slice() else { return None };
        let rect = [x.parse().ok()?, y.parse().ok()?, w.parse().ok()?, h.parse().ok()?];
        let raw: Vec<f32> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok().map(|b| b as i8 as f32))
            .collect::<Option<_>>()?;
        let n = raw.iter().map(|a| a * a).sum::<f32>().sqrt();
        (n > 0.0).then(|| Seen { rect, vector: raw.iter().map(|a| a / n).collect() })
    };
    file.lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let id = parts.next()?.parse().ok()?;
            let modified = parts.next()?.parse().ok()?;
            let rest = parts.next()?;
            let faces = if rest.is_empty() { Vec::new() } else { rest.split(';').map(face).collect::<Option<Vec<_>>>()? };
            Some((id, (modified, faces)))
        })
        .collect()
}

struct Index {
    /// The library to look through (the latest), and whether it changed since the worker last looked.
    items: Mutex<(Arc<[MediaItem]>, bool)>,
    wake: Condvar,
    faces: Mutex<Faces>,
    people: MutableState<Arc<[Person]>>,
    progress: MutableState<Progress>,
}

fn models() -> Models {
    Models::at(bridge().models_dir())
}

fn faces_file() -> PathBuf {
    bridge().cache_dir().join("faces.tsv")
}

fn covers() -> PathBuf {
    bridge().cache_dir().join("people")
}

fn names_file() -> PathBuf {
    bridge().data_dir().join("people.tsv")
}

fn index() -> &'static Index {
    static INDEX: OnceLock<&'static Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let faces = std::fs::read_to_string(faces_file()).map(|f| parse(&f)).unwrap_or_default();
        let index: &'static Index = Box::leak(Box::new(Index {
            items: Mutex::new((Arc::from(Vec::new()), false)),
            wake: Condvar::new(),
            faces: Mutex::new(faces),
            people: mutable_state_of(Arc::from(Vec::new())),
            progress: mutable_state_of(Progress::default()),
        }));
        std::thread::Builder::new().name("gallery-people".into()).spawn(move || work(index)).expect("people worker");
        index
    })
}

/// Whether people can be found here (their models are on the device).
pub fn available() -> bool {
    models().has(Feature::People)
}

/// Looks through `items` (the library as it is now) in the background; called on each read of the library.
pub fn update(items: Arc<[MediaItem]>) {
    if !available() {
        return;
    }
    let index = index();
    *index.items.lock().unwrap() = (items, true);
    index.wake.notify_one();
}

/// The people found, the most seen first (a state: the UI follows it).
pub fn people() -> Arc<[Person]> {
    if !available() {
        return Arc::from(Vec::new());
    }
    index().people.get()
}

/// The faces' finding's progress (a state).
pub fn progress() -> Progress {
    index().progress.get()
}

/// Whether the person `key` is in the photo `id`.
pub fn has(key: i64, id: i64) -> bool {
    index().people.get().iter().any(|p| p.key == key && p.photos.contains(&id))
}

fn names() -> HashMap<i64, String> {
    std::fs::read_to_string(names_file())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, n) = l.split_once('\t')?;
            Some((k.parse().ok()?, n.to_string()))
        })
        .collect()
}

/// Names the person `key` (an empty name takes it away).
pub fn rename(key: i64, name: &str) {
    let index = index();
    let people = index.people.get();
    let Some(person) = people.iter().find(|p| p.key == key) else { return };
    let mut all = names();
    for f in person.faces.iter() {
        all.remove(f);
    }
    let name = name.trim().replace(['\t', '\n'], " ");
    if !name.is_empty() {
        all.insert(key, name.clone());
    }
    let body: Vec<String> = all.iter().map(|(k, n)| format!("{k}\t{n}")).collect();
    let _ = std::fs::create_dir_all(bridge().data_dir());
    let _ = std::fs::write(names_file(), body.join("\n"));
    let renamed: Vec<Person> = people
        .iter()
        .map(|p| if p.key == key { Person { name: (!name.is_empty()).then(|| name.clone()), ..p.clone() } } else { p.clone() })
        .collect();
    index.people.set(Arc::from(renamed));
}

fn save(faces: &Faces) {
    let body: Vec<String> = faces.iter().map(|(id, (m, f))| line(*id, *m, f)).collect();
    let tmp = faces_file().with_extension("part");
    if std::fs::write(&tmp, body.join("\n")).is_ok() {
        let _ = std::fs::rename(&tmp, faces_file());
    }
}

/// The faces in a photo (their boxes as fractions), from a copy of it at `READ_SIZE`.
fn find(models: &Models, item: &MediaItem, tmp: &std::path::Path) -> Vec<Seen> {
    if !bridge().thumbnail(item, READ_SIZE, tmp) {
        return Vec::new();
    }
    let Ok(img) = ::image::open(tmp).map(|i| i.to_rgba8()) else { return Vec::new() };
    let (w, h) = (img.width() as f32, img.height() as f32);
    let faces = gallery_ai::face::detect(models, &img).unwrap_or_default();
    faces
        .iter()
        .filter(|f| f.rect[2].min(f.rect[3]) >= MIN_SIDE)
        .filter_map(|f| {
            let vector = gallery_ai::face::embed(models, &img, f).ok()?;
            Some(Seen { rect: [f.rect[0] / w, f.rect[1] / h, f.rect[2] / w, f.rect[3] / h], vector })
        })
        .collect()
}

/// A face's cover (a square round it, `COVER` on its side), made once.
fn cover(item: &MediaItem, rect: [f32; 4], to: &std::path::Path) {
    if to.exists() {
        return;
    }
    let tmp = covers().join("cover-read.jpg");
    if !bridge().thumbnail(item, 512, &tmp) {
        return;
    }
    let Ok(img) = ::image::open(&tmp).map(|i| i.to_rgb8()) else { return };
    let _ = std::fs::remove_file(&tmp);
    let (w, h) = (img.width() as f32, img.height() as f32);
    let side = (rect[2] * w).max(rect[3] * h) * 1.6;
    let (cx, cy) = ((rect[0] + rect[2] / 2.0) * w, (rect[1] + rect[3] / 2.0) * h);
    let side = side.min(w).min(h).max(1.0);
    let x = (cx - side / 2.0).clamp(0.0, w - side) as u32;
    let y = (cy - side / 2.0).clamp(0.0, h - side) as u32;
    let crop = ::image::imageops::crop_imm(&img, x, y, side as u32, side as u32).to_image();
    let small = ::image::imageops::resize(&crop, COVER, COVER, ::image::imageops::FilterType::Triangle);
    let _ = small.save(to);
}

/// The faces grouped into people again, their names and covers with them.
fn regroup(index: &Index, items: &[MediaItem]) {
    let by_id: HashMap<i64, &MediaItem> = items.iter().map(|i| (i.id, i)).collect();
    let all: Vec<(i64, i64, [f32; 4], Vec<f32>)> = {
        let faces = index.faces.lock().unwrap();
        let mut ids: Vec<&i64> = faces.keys().collect();
        ids.sort_unstable();
        ids.into_iter()
            .flat_map(|id| faces[id].1.iter().enumerate().map(move |(n, f)| (face_key(*id, n), *id, f.rect, f.vector.clone())))
            .collect()
    };
    let vectors: Vec<Vec<f32>> = all.iter().map(|f| f.3.clone()).collect();
    let names = names();
    let _ = std::fs::create_dir_all(covers());
    let mut people = Vec::new();
    for group in gallery_index::people::people(&vectors) {
        let keys: Vec<i64> = group.iter().map(|&i| all[i].0).collect();
        let key = *keys.iter().min().unwrap();
        let name = keys.iter().find_map(|k| names.get(k).cloned());
        let photos: HashSet<i64> = group.iter().map(|&i| all[i].1).collect();
        // the biggest face shows them
        let best = group.iter().copied().max_by(|&a, &b| (all[a].2[2] * all[a].2[3]).total_cmp(&(all[b].2[2] * all[b].2[3]))).unwrap();
        let file = covers().join(format!("{}.jpg", all[best].0));
        if let Some(item) = by_id.get(&all[best].1) {
            cover(item, all[best].2, &file);
        }
        people.push(Person { key, name, photos: Arc::new(photos), cover: file, faces: Arc::from(keys) });
    }
    index.people.set(Arc::from(people));
}

fn work(index: &'static Index) {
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
        // photos only, the newest first, the trash and what isn't on the device not
        let mut todo: Vec<&MediaItem> = items.iter().filter(|i| i.kind == MediaKind::Image && !i.trashed && !i.offline).collect();
        todo.sort_by_key(|i| std::cmp::Reverse(i.sort_time_ms()));
        {
            let ids: HashSet<i64> = todo.iter().map(|i| i.id).collect();
            index.faces.lock().unwrap().retain(|id, _| ids.contains(id));
        }
        let total = todo.len();
        let tmp = bridge().cache_dir().join("people-read.jpg");
        let mut unsaved = 0;
        // (the people shown as they are found: grouped again now and then)
        regroup(index, &items);
        for (done, item) in todo.into_iter().enumerate() {
            if index.items.lock().unwrap().1 {
                break; // the library changed: start again with it
            }
            let known = index.faces.lock().unwrap().get(&item.id).is_some_and(|(m, _)| *m == item.modified_ms);
            if !known {
                let seen = find(&models, item, &tmp);
                index.faces.lock().unwrap().insert(item.id, (item.modified_ms, seen));
                unsaved += 1;
                if unsaved >= 50 {
                    save(&index.faces.lock().unwrap());
                    regroup(index, &items);
                    unsaved = 0;
                }
            }
            if (done + 1) % 25 == 0 || done + 1 == total {
                index.progress.set(Progress { done: done + 1, total });
            }
        }
        let _ = std::fs::remove_file(&tmp);
        save(&index.faces.lock().unwrap());
        regroup(index, &items);
        index.progress.set(Progress { done: total, total });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_survive_the_file_closely() {
        let v: Vec<f32> = (0..128).map(|i| ((i as f32) * 0.37).sin() / 8.0).collect();
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt();
        let v: Vec<f32> = v.into_iter().map(|a| a / n).collect();
        let face = Seen { rect: [0.125, 0.25, 0.5, 0.375], vector: v.clone() };
        let file = [line(5, 99, &[face.clone(), face.clone()]), line(6, 7, &[]), "nonsense".into()].join("\n");
        let read = parse(&file);
        assert_eq!(read.len(), 2);
        assert_eq!(read[&6], (7, Vec::new()));
        let (m, faces) = &read[&5];
        assert_eq!((*m, faces.len()), (99, 2));
        assert_eq!(faces[0].rect, face.rect);
        // (bytes: close, not the same)
        let cos: f32 = faces[0].vector.iter().zip(&v).map(|(a, b)| a * b).sum();
        assert!(cos > 0.999, "{cos}");
    }
}
