//! The layers laid over an edited photo (other photos blended in, stickers, texts): their pictures loaded as asked
//! for, their shapes, and their drawing with KompozR.

pub mod draw;
pub mod shapes;

use ::image::RgbaImage;
use kompoz::prelude::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

type Key = (String, u32);

struct Loads {
    /// Pictures read in the background, waiting to become bitmaps on the UI thread.
    ready: Mutex<HashMap<Key, RgbaImage>>,
    asked: Mutex<HashSet<Key>>,
    /// Counts each picture read (read it to be drawn again when one comes).
    version: MutableState<u64>,
}

fn loads() -> &'static Loads {
    static LOADS: OnceLock<&'static Loads> = OnceLock::new();
    LOADS.get_or_init(|| {
        Box::leak(Box::new(Loads { ready: Mutex::new(HashMap::new()), asked: Mutex::new(HashSet::new()), version: mutable_state_of(0) }))
    })
}

thread_local! {
    static BITMAPS: RefCell<HashMap<Key, ImageBitmap>> = RefCell::new(HashMap::new());
}

/// Read to be drawn again as layers' pictures come in.
pub fn version() -> u64 {
    loads().version.get()
}

/// The picture at `path` no bigger than `max` on its longer side (its EXIF turn applied), read now.
pub fn read(path: &str, max: u32) -> Option<RgbaImage> {
    let img = sergi_edit::load_oriented(std::path::Path::new(path)).ok()?;
    Some(sergi_edit::render(&img, &sergi_edit::EditStack::default(), Some(max)))
}

/// Keeps a picture read elsewhere (in the background) for [`bitmap`].
pub fn keep(path: &str, max: u32, img: RgbaImage) {
    loads().ready.lock().unwrap().insert((path.to_string(), max), img);
}

/// The picture at `path` as a bitmap, on the UI thread: none until it is read (asked for now, in the background).
pub fn bitmap(path: &str, max: u32) -> Option<ImageBitmap> {
    let key = (path.to_string(), max);
    if let Some(b) = BITMAPS.with(|m| m.borrow().get(&key).cloned()) {
        return Some(b);
    }
    let l = loads();
    if let Some(img) = l.ready.lock().unwrap().remove(&key) {
        let b = ImageBitmap::from_pixels(img.width() as i32, img.height() as i32, img.into_raw())?;
        BITMAPS.with(|m| m.borrow_mut().insert(key, b.clone()));
        return Some(b);
    }
    if l.asked.lock().unwrap().insert(key.clone()) {
        std::thread::spawn(move || {
            if let Some(img) = read(&key.0, key.1) {
                let l = loads();
                l.ready.lock().unwrap().insert(key, img);
                l.version.set(l.version.get() + 1);
            }
        });
    }
    None
}

/// Lets go of the pictures read at `max` (read for a save, not needed after it).
pub fn forget(max: u32) {
    BITMAPS.with(|m| m.borrow_mut().retain(|k, _| k.1 != max));
    let l = loads();
    l.ready.lock().unwrap().retain(|k, _| k.1 != max);
    l.asked.lock().unwrap().retain(|k| k.1 != max);
}
