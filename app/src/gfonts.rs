//! Google Fonts for the watermarks: the catalogue (Google's own list: names, categories, scripts, popularity), each
//! family's name drawn in its own letters (a file of just those glyphs, fetched as a row shows), and the families
//! downloaded to be written with (regular and bold, kept in the app's data). KompozR draws them from the files.

use crate::json_fields::{string, unsigned};
use crate::platform::bridge;
use kompoz::prelude::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Sans,
    Serif,
    Display,
    Handwriting,
    Mono,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub name: String,
    pub category: Category,
    /// It has the Latin letters beyond the basic ones (Turkish's ğ, ş, İ…).
    pub latin_ext: bool,
    /// Google's rank (1 the most used).
    pub popularity: u32,
    /// Its upright weights.
    pub weights: Vec<u16>,
}

/// A family's download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    No,
    Busy,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Catalog {
    Loading,
    Failed,
    Ready(Arc<Vec<Family>>),
}

struct State {
    catalog: MutableState<Catalog>,
    /// Counts each preview fetched and each install's change (read it to be drawn again).
    version: MutableState<u64>,
    previews: Mutex<HashMap<String, PathBuf>>,
    queue: Mutex<(VecDeque<String>, HashSet<String>)>,
    wake: Condvar,
    installs: Mutex<HashMap<String, Install>>,
}

fn dir() -> PathBuf {
    bridge().cache_dir().join("gfonts")
}

fn fonts_dir() -> PathBuf {
    bridge().data_dir().join("fonts")
}

/// A family's folder name: its name, spaces as underscores.
fn safe(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

fn state() -> &'static State {
    static STATE: OnceLock<&'static State> = OnceLock::new();
    STATE.get_or_init(|| {
        let s: &'static State = Box::leak(Box::new(State {
            catalog: mutable_state_of(Catalog::Loading),
            version: mutable_state_of(0),
            previews: Mutex::new(HashMap::new()),
            queue: Mutex::new((VecDeque::new(), HashSet::new())),
            wake: Condvar::new(),
            installs: Mutex::new(HashMap::new()),
        }));
        let _ = std::fs::create_dir_all(dir().join("preview"));
        std::thread::Builder::new().name("gfonts-catalog".into()).spawn(move || load_catalog(s)).expect("catalog");
        std::thread::Builder::new().name("gfonts-previews".into()).spawn(move || previews(s)).expect("previews");
        s
    })
}

/// The catalogue (fetched on first use, again after a week).
pub fn catalog() -> Catalog {
    state().catalog.get()
}

/// Read to be drawn again as previews and downloads come in.
pub fn version() -> u64 {
    state().version.get()
}

fn bump(s: &State) {
    s.version.set(s.version.get() + 1);
}

/// `url` fetched into `to` from scratch (the platform's download goes on from what a file has).
fn fetch(url: &str, to: &std::path::Path) -> bool {
    let _ = std::fs::remove_file(to);
    bridge().download(url, to)
}

fn load_catalog(s: &'static State) {
    let file = dir().join("catalog.json");
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 7 * 24 * 3600));
    if !fresh {
        let part = dir().join("catalog.part");
        if fetch("https://fonts.google.com/metadata/fonts", &part) {
            let _ = std::fs::rename(&part, &file);
        }
    }
    match std::fs::read_to_string(&file).ok().and_then(|t| parse_catalog(&t)) {
        Some(list) => s.catalog.set(Catalog::Ready(Arc::new(list))),
        None => s.catalog.set(Catalog::Failed),
    }
}

fn parse_catalog(text: &str) -> Option<Vec<Family>> {
    let json = Json.try_parse_to_json_element(&text[text.find('{')?..]).ok()?;
    let mut out: Vec<Family> = json
        .get("familyMetadataList")?
        .as_array()?
        .iter()
        .filter_map(|f| {
            let name = string(f.get("family"))?.to_string();
            let category = match string(f.get("category"))? {
                "Serif" => Category::Serif,
                "Display" => Category::Display,
                "Handwriting" => Category::Handwriting,
                "Monospace" => Category::Mono,
                _ => Category::Sans,
            };
            let subsets: Vec<&str> = f.get("subsets")?.as_array()?.iter().filter_map(|v| string(Some(v))).collect();
            if !subsets.contains(&"latin") {
                return None; // (a family without Latin letters can't write the watermarks)
            }
            let mut weights: Vec<u16> =
                f.get("fonts")?.as_object()?.keys().into_iter().filter(|k| !k.ends_with('i')).filter_map(|k| k.parse().ok()).collect();
            weights.sort();
            let popularity = unsigned(f.get("popularity")).unwrap_or(u64::MAX) as u32;
            Some(Family { name, category, latin_ext: subsets.contains(&"latin-ext"), popularity, weights })
        })
        .collect();
    out.sort_by_key(|f| f.popularity);
    Some(out)
}

/// `text` for a URL's query: letters and digits as they are, a space a plus, the rest %XX (of its UTF-8).
fn query(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The (weight, URL) of each face a Google Fonts stylesheet names.
fn faces(css: &str) -> Vec<(u16, String)> {
    css.split("@font-face")
        .filter_map(|block| {
            let weight = block.split("font-weight:").nth(1)?.trim().split(';').next()?.trim().parse().unwrap_or(400);
            let url = block.split("url(").nth(1)?.split(')').next()?.to_string();
            Some((weight, url))
        })
        .collect()
}

/// The stylesheet at `url`, as text.
fn stylesheet(url: &str, name: &str) -> Option<String> {
    let file = dir().join(format!("{}.css", safe(name)));
    let ok = fetch(url, &file);
    let css = std::fs::read_to_string(&file).ok();
    let _ = std::fs::remove_file(&file);
    if ok { css } else { None }
}

fn previews(s: &'static State) {
    loop {
        let name = {
            let mut q = s.queue.lock().unwrap();
            loop {
                if let Some(n) = q.0.pop_back() {
                    break n; // (the newest asked first: the rows on screen now)
                }
                q = s.wake.wait(q).unwrap();
            }
        };
        let file = dir().join("preview").join(format!("{}.ttf", safe(&name)));
        let have = file.exists() || {
            let url = format!("https://fonts.googleapis.com/css2?family={}&text={}", query(&name), query(&name));
            stylesheet(&url, &name)
                .and_then(|css| faces(&css).into_iter().next())
                .is_some_and(|(_, font)| fetch(&font, &file))
        };
        if have {
            s.previews.lock().unwrap().insert(name, file);
            bump(s);
        }
    }
}

/// A family's name in its own letters: the file, once fetched (asked for now if it isn't).
pub fn preview(name: &str) -> Option<PathBuf> {
    let s = state();
    if let Some(p) = s.previews.lock().unwrap().get(name) {
        return Some(p.clone());
    }
    let file = dir().join("preview").join(format!("{}.ttf", safe(name)));
    if file.exists() {
        s.previews.lock().unwrap().insert(name.to_string(), file.clone());
        return Some(file);
    }
    let mut q = s.queue.lock().unwrap();
    if q.1.insert(name.to_string()) {
        q.0.push_back(name.to_string());
        if q.0.len() > 60
            && let Some(old) = q.0.pop_front()
        {
            q.1.remove(&old); // (rows long scrolled past)
        }
        s.wake.notify_one();
    }
    None
}

/// The weights to download of the ones a family has: the nearest to regular and to bold.
fn chosen_weights(weights: &[u16]) -> Vec<u16> {
    let near = |w: i32| weights.iter().copied().min_by_key(|&x| (x as i32 - w).abs());
    let mut out: Vec<u16> = [near(400), near(700)].into_iter().flatten().collect();
    out.dedup();
    out
}

/// A downloaded family's files: (weight, file).
pub fn files(name: &str) -> Vec<(u16, PathBuf)> {
    let d = fonts_dir().join(safe(name));
    if !d.join("done").exists() {
        return Vec::new();
    }
    let mut out: Vec<(u16, PathBuf)> = std::fs::read_dir(&d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let w = p.file_stem()?.to_str()?.parse().ok()?;
            (p.extension()? == "ttf").then_some((w, p))
        })
        .collect();
    out.sort();
    out
}

pub fn install_state(name: &str) -> Install {
    if !files(name).is_empty() {
        return Install::Done;
    }
    state().installs.lock().unwrap().get(name).copied().unwrap_or(Install::No)
}

/// The downloaded families' names.
pub fn installed() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fonts_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("done").exists())
        .filter_map(|e| std::fs::read_to_string(e.path().join("done")).ok())
        .collect();
    names.sort();
    names
}

/// Downloads `family` (its regular and bold) in the background.
pub fn install(family: &Family) {
    let s = state();
    {
        let mut i = s.installs.lock().unwrap();
        if matches!(i.get(&family.name), Some(Install::Busy)) {
            return;
        }
        i.insert(family.name.clone(), Install::Busy);
    }
    bump(s);
    let family = family.clone();
    std::thread::spawn(move || {
        let weights = chosen_weights(&family.weights);
        let spec = if weights.len() > 1 || weights.first().is_some_and(|w| *w != 400) {
            format!("{}:wght@{}", query(&family.name), weights.iter().map(|w| w.to_string()).collect::<Vec<_>>().join(";"))
        } else {
            query(&family.name)
        };
        let d = fonts_dir().join(safe(&family.name));
        let _ = std::fs::create_dir_all(&d);
        let url = format!("https://fonts.googleapis.com/css2?family={spec}");
        let faces = stylesheet(&url, &family.name).map(|css| faces(&css)).unwrap_or_default();
        let ok = !faces.is_empty() && faces.iter().all(|(w, font)| fetch(font, &d.join(format!("{w}.ttf"))));
        if ok {
            let _ = std::fs::write(d.join("done"), &family.name);
        } else {
            let _ = std::fs::remove_dir_all(&d);
        }
        s.installs.lock().unwrap().insert(family.name.clone(), if ok { Install::Done } else { Install::Failed });
        bump(s);
    });
}

thread_local! {
    static FAMILIES: RefCell<HashMap<(String, bool), FontFamily>> = RefCell::new(HashMap::new());
}

/// A family to draw with: the downloaded one (`full`), or its name's preview; none if not there yet.
pub fn font_family(name: &str, full: bool) -> Option<FontFamily> {
    let key = (name.to_string(), full);
    if let Some(f) = FAMILIES.with(|m| m.borrow().get(&key).cloned()) {
        return Some(f);
    }
    let family = if full {
        let files = files(name);
        if files.is_empty() {
            return None;
        }
        FontFamily::new(files.into_iter().map(|(w, p)| Font::file(p).with_weight_and_style(FontWeight { weight: w as i32 }, FontStyle::Normal)))
    } else {
        FontFamily::new(vec![Font::file(preview(name)?)])
    };
    FAMILIES.with(|m| m.borrow_mut().insert(key, family.clone()));
    Some(family)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_stylesheet() {
        let css = "@font-face {\n  font-family: 'Caveat';\n  font-weight: 400;\n  src: url(https://x/a.ttf) format('truetype');\n}\n@font-face {\n  font-weight: 700;\n  src: url(https://x/b.ttf) format('truetype');\n}";
        assert_eq!(faces(css), vec![(400, "https://x/a.ttf".to_string()), (700, "https://x/b.ttf".to_string())]);
    }

    #[test]
    fn picks_regular_and_bold() {
        assert_eq!(chosen_weights(&[100, 300, 400, 900]), vec![400, 900]);
        assert_eq!(chosen_weights(&[400]), vec![400]);
        assert_eq!(chosen_weights(&[300, 600]), vec![300, 600]);
    }

    #[test]
    fn encodes_names() {
        assert_eq!(query("Open Sans"), "Open+Sans");
        assert_eq!(query("Ğ"), "%C4%9E");
    }
}
