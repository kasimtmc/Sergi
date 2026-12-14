//! Text recognition's index: every photo's text (gallery-ai's PP-OCRv5), read once in the background from a 1280 px
//! picture of it (made for the reading, not kept), kept on disk (`texts.tsv`: id, change time, text) and in memory;
//! search finds a photo by its words ("fatura", "seker" for "Şeker").

use crate::platform::bridge;
use gallery_ai::{Feature, Models};
use gallery_index::{MediaItem, MediaKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// The side the photos are read at.
const READ_SIZE: u32 = 1280;

/// Each photo's text, by id: the change time it was read for, the text (empty: none).
type Texts = HashMap<i64, (i64, String)>;

/// `s` for matching: lower case, Turkish and other accents taken off (ş → s, ı and İ → i), spaces made one.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let plain = match c {
            'ş' | 'Ş' => 's',
            'ğ' | 'Ğ' => 'g',
            'ç' | 'Ç' => 'c',
            'ı' | 'İ' | 'I' | 'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Î' => 'i',
            'ö' | 'Ö' | 'ó' | 'ò' | 'ô' | 'Ó' | 'Ô' => 'o',
            'ü' | 'Ü' | 'ú' | 'ù' | 'û' | 'Ú' | 'Û' => 'u',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' => 'e',
            'á' | 'à' | 'â' | 'ä' | 'Á' | 'Â' => 'a',
            'ñ' | 'Ñ' => 'n',
            c if c.is_whitespace() => ' ',
            c => {
                out.extend(c.to_lowercase());
                continue;
            }
        };
        if plain == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(plain);
    }
    out.trim_end().to_string()
}

/// One line of `texts.tsv` (tabs, new lines and backslashes escaped).
fn line(id: i64, modified: i64, text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n");
    format!("{id}\t{modified}\t{escaped}")
}

/// `texts.tsv` read: what it holds (a broken line is skipped).
fn parse(file: &str) -> Texts {
    let unescape = |s: &str| {
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        }
        out
    };
    file.lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let id = parts.next()?.parse().ok()?;
            let modified = parts.next()?.parse().ok()?;
            Some((id, (modified, unescape(parts.next()?))))
        })
        .collect()
}

/// The ids whose text has every word of `query` (folded), the most recent first as `texts` is ordered by the caller.
fn matching(texts: &Texts, query: &str) -> Vec<i64> {
    let q = fold(query);
    let words: Vec<&str> = q.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    texts
        .iter()
        .filter(|(_, (_, t))| !t.is_empty() && {
            let t = fold(t);
            words.iter().all(|w| t.contains(w))
        })
        .map(|(id, _)| *id)
        .collect()
}

struct Index {
    /// The library to read (the latest), and whether it changed since the worker last looked.
    items: Mutex<(Arc<[MediaItem]>, bool)>,
    wake: Condvar,
    texts: Mutex<Texts>,
}

fn models() -> Models {
    Models::at(bridge().models_dir())
}

fn file() -> PathBuf {
    bridge().cache_dir().join("texts.tsv")
}

fn index() -> &'static Index {
    static INDEX: OnceLock<&'static Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let texts = std::fs::read_to_string(file()).map(|f| parse(&f)).unwrap_or_default();
        let index: &'static Index =
            Box::leak(Box::new(Index { items: Mutex::new((Arc::from(Vec::new()), false)), wake: Condvar::new(), texts: Mutex::new(texts) }));
        std::thread::Builder::new().name("gallery-texts".into()).spawn(move || work(index)).expect("text index worker");
        index
    })
}

/// Whether text can be read here (its models are on the device).
pub fn available() -> bool {
    models().has(Feature::Text)
}

/// Reads `items` (the library as it is now) in the background; called on each read of the library.
pub fn update(items: Arc<[MediaItem]>) {
    if !available() {
        return;
    }
    let index = index();
    *index.items.lock().unwrap() = (items, true);
    index.wake.notify_one();
}

/// The photos whose text has the query's words (none before the models are here).
pub fn find(query: &str) -> Vec<i64> {
    if !available() {
        return Vec::new();
    }
    matching(&index().texts.lock().unwrap(), query)
}

/// The photo's text, read now from the photo itself (the viewer's): on a worker.
pub fn read_now(item: &MediaItem) -> Result<String, String> {
    let img = gallery_edit::load_oriented(Path::new(&item.path)).map_err(|e| e.to_string())?;
    let lines = gallery_ai::text::read(&models(), &img).map_err(|e| e.to_string())?;
    Ok(gallery_ai::text::joined(&lines))
}

fn save(texts: &Texts) {
    let body: Vec<String> = texts.iter().map(|(id, (m, t))| line(*id, *m, t)).collect();
    let tmp = file().with_extension("part");
    if std::fs::write(&tmp, body.join("\n")).is_ok() {
        let _ = std::fs::rename(&tmp, file());
    }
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
            let ids: std::collections::HashSet<i64> = todo.iter().map(|i| i.id).collect();
            index.texts.lock().unwrap().retain(|id, _| ids.contains(id));
        }
        let tmp = bridge().cache_dir().join("texts-read.jpg");
        let mut unsaved = 0;
        for item in todo {
            if index.items.lock().unwrap().1 {
                break; // the library changed: start again with it
            }
            let known = index.texts.lock().unwrap().get(&item.id).is_some_and(|(m, _)| *m == item.modified_ms);
            if known {
                continue;
            }
            let text = if bridge().thumbnail(item, READ_SIZE, &tmp)
                && let Ok(img) = ::image::open(&tmp)
            {
                gallery_ai::text::read(&models, &img.to_rgba8()).map(|l| gallery_ai::text::joined(&l)).unwrap_or_default()
            } else {
                String::new()
            };
            index.texts.lock().unwrap().insert(item.id, (item.modified_ms, text));
            unsaved += 1;
            if unsaved >= 20 {
                save(&index.texts.lock().unwrap());
                unsaved = 0;
            }
        }
        let _ = std::fs::remove_file(&tmp);
        save(&index.texts.lock().unwrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_takes_turkish_letters_and_case_off() {
        assert_eq!(fold("Şeker  İĞNE ılık ÇÖÜ"), "seker igne ilik cou");
        assert_eq!(fold("Café\nMenü"), "cafe menu");
    }

    #[test]
    fn the_file_keeps_any_text() {
        let text = "Merhaba\tdünya\nikinci \\ satır";
        let file = [line(7, 100, text), line(8, 200, ""), "broken".to_string()].join("\n");
        let read = parse(&file);
        assert_eq!(read.len(), 2);
        assert_eq!(read[&7], (100, text.to_string()));
        assert_eq!(read[&8], (200, String::new()));
    }

    #[test]
    fn every_word_of_the_query_must_be_there() {
        let mut texts = Texts::new();
        texts.insert(1, (0, "Şeker 42 TL\nMerhaba".into()));
        texts.insert(2, (0, "seker yok".into()));
        texts.insert(3, (0, String::new()));
        let mut a = matching(&texts, "seker");
        a.sort();
        assert_eq!(a, vec![1, 2]);
        assert_eq!(matching(&texts, "ŞEKER tl"), vec![1]);
        assert!(matching(&texts, "  ").is_empty());
    }
}
