//! The hidden albums' files encrypted, if the user wants it: each is sealed into the app's own folder (`gallery-vault`),
//! read back and compared, and only then the system is asked to delete the original, so other apps no longer see it.
//! Turning it off puts every file back.
//!
//! The master key is random. It is kept sealed twice in `key.txt`: by the phone's key store, and by the recovery code
//! the user writes down. It is in memory only while the hidden albums are open (or a job runs).
//!
//! The rule everywhere here: the last copy of a file is never removed. An original goes only by the system's own
//! question; a sealed copy only when its content was read back from outside and is the same, or when the user deletes
//! it.

use crate::platform::{Original, ask_delete, bridge};
use gallery_index::{MediaItem, MediaKind, media_from_rows, media_to_rows, thumb_key};
use gallery_vault::{Entry, Key, Reader, Store, finish, holds_files, new_key, open_with_code, seal_with_code, sha_of};
use kompoz::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Left free on the phone, whatever is sealed or put back.
const ROOM: u64 = 300 << 20;
/// Sealed before the system is asked to delete their originals (until then both take space).
const BATCH_FILES: usize = 200;
const BATCH_BYTES: u64 = 4 << 30;
/// The start of an encrypted item's path (then its sealed file's name and its own: "vault:3f…/IMG_1.jpg").
const PREFIX: &str = "vault:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Sealing,
    TakingOut,
    Deleting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub work: Work,
    pub done: usize,
    pub total: usize,
}

/// Why a job ended before its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoSpace,
    /// Photos' places can't be read: a copy without them wouldn't be the same file.
    NeedsLocation,
    /// The system's question was answered with no.
    Declined,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub work: Work,
    pub done: usize,
    /// Not done: as they were.
    pub left: usize,
    pub why: Option<Why>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Safe {
    /// The user turned encrypting on.
    pub on: bool,
    /// The encrypted items, while the area is open.
    pub items: Arc<[MediaItem]>,
    /// Files the key doesn't open (damaged).
    pub unreadable: usize,
    /// The phone's key store no longer opens the key: the recovery code does.
    pub needs_code: bool,
    pub job: Option<Job>,
    pub report: Option<Report>,
    /// Counts the changes to `items` (and to the originals).
    pub version: u64,
}

fn cell() -> &'static MutableState<Safe> {
    static STATE: OnceLock<MutableState<Safe>> = OnceLock::new();
    STATE.get_or_init(|| {
        let on = bridge().vault_dir().is_some_and(|d| key_file(&d).exists() || holds_files(&d));
        mutable_state_of(Safe { on, items: Arc::from(Vec::new()), unreadable: 0, needs_code: false, job: None, report: None, version: 0 })
    })
}

/// The encrypted files' state (the UI follows it).
pub fn state() -> Safe {
    cell().get()
}

fn change(f: impl FnOnce(&mut Safe)) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = cell().get();
    f(&mut s);
    cell().set(s);
}

/// The key, while the area is open.
static KEY: Mutex<Option<Key>> = Mutex::new(None);
/// The encrypted items' files, by the items' ids.
static FILES: Mutex<Option<HashMap<i64, Entry>>> = Mutex::new(None);
/// The area is open: what is read may be shown.
static WANTED: AtomicBool = AtomicBool::new(false);
/// A job runs (or the files are being looked at): one at a time.
static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
/// The app is on the screen: the system's question can be shown.
static IN_FRONT: AtomicBool = AtomicBool::new(true);

pub fn set_in_front(front: bool) {
    IN_FRONT.store(front, Ordering::Relaxed);
}

/// Whether the platform has it.
pub fn offered() -> bool {
    bridge().has(crate::platform::Feature::Encryption) && bridge().vault_dir().is_some()
}

pub fn is_sealed(item: &MediaItem) -> bool {
    item.path.starts_with(PREFIX)
}

/// Whether an item can be encrypted: in the phone's own storage, not in the trash, and (a photo) of a kind that can be
/// shown from memory, so it never has to be written out to be looked at.
pub fn can_seal(item: &MediaItem) -> bool {
    !item.trashed
        && !is_sealed(item)
        && (!cfg!(target_os = "android") || item.path.starts_with("/storage/emulated/"))
        && (item.kind == MediaKind::Video
            || matches!(item.mime.as_str(), "image/jpeg" | "image/jpg" | "image/png" | "image/webp" | "image/bmp" | "image/x-ms-bmp" | "image/gif")
            || (HEIF_FROM_MEMORY && matches!(item.mime.as_str(), "image/heic" | "image/heif" | "image/avif")))
}

/// Whether KompozR decodes HEIC and AVIF from memory here (Android's decoders do; Linux has none for them).
const HEIF_FROM_MEMORY: bool = cfg!(target_os = "android");

/// Whether these first bytes are of a photo KompozR decodes from memory (a file's name may say otherwise).
fn shows_from_memory(b: &[u8]) -> bool {
    // (HEIC and AVIF: an ISO box `ftyp` whose brand is a still picture's, not a video's nor an image sequence's)
    let heif = || b.get(4..8) == Some(b"ftyp") && matches!(b.get(8..12), Some(b"heic" | b"heix" | b"heim" | b"mif1" | b"avif"));
    b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(b"\x89PNG\r\n\x1a\n")
        || b.starts_with(b"BM")
        || (b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"))
        || b.starts_with(b"GIF87a")
        || b.starts_with(b"GIF89a")
        || (HEIF_FROM_MEMORY && heif())
}

// ---- the keys ----

fn key_file(dir: &Path) -> PathBuf {
    dir.join("key.txt")
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Keys {
    phone: Vec<u8>,
    code: Vec<u8>,
}

impl Keys {
    fn read(dir: &Path) -> Option<Keys> {
        let text = std::fs::read_to_string(key_file(dir)).ok()?;
        let of = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)).and_then(|h| from_hex(h.trim()));
        Some(Keys { phone: of("phone ").unwrap_or_default(), code: of("code ")? })
    }

    /// Written whole or not at all, and on the disk before it counts.
    fn write(&self, dir: &Path) -> bool {
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(dir)?;
            let tmp = dir.join("key.new");
            let mut f = File::create(&tmp)?;
            f.write_all(format!("phone {}\ncode {}\n", hex(&self.phone), hex(&self.code)).as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, key_file(dir))?;
            File::open(dir)?.sync_all()
        };
        write().is_ok() && Keys::read(dir).as_ref() == Some(self)
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    (s.is_ascii() && s.len().is_multiple_of(2)).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
}

/// (what the key store gave back is wiped either way)
fn phone_opens(sealed: &[u8]) -> Option<Key> {
    Key::try_from(bridge().unwrap_key(sealed)?).map_err(|mut v| v.fill(0)).ok()
}

/// Turns encrypting on with a new key, opened by `code` too; false if it couldn't be kept (nothing changed).
pub fn turn_on(code: &str) -> bool {
    let Some(dir) = bridge().vault_dir() else { return false };
    // (never over a key that files may need)
    if key_file(&dir).exists() || holds_files(&dir) {
        return false;
    }
    let make = || {
        let key = new_key().ok()?;
        let keys = Keys { phone: bridge().wrap_key(key.as_bytes())?, code: seal_with_code(&key, code)? };
        // (both tried before anything relies on them)
        (phone_opens(&keys.phone).as_ref() == Some(&key) && open_with_code(&keys.code, code).as_ref() == Some(&key) && keys.write(&dir))
            .then_some(key)
    };
    let Some(key) = make() else { return false };
    *KEY.lock().unwrap() = Some(key);
    change(|s| {
        s.on = true;
        s.needs_code = false;
        s.report = None;
    });
    true
}

/// Whether `code` is the recovery code (for a forgotten PIN).
pub fn is_code(code: &str) -> bool {
    key_from(code).is_some()
}

fn key_from(code: &str) -> Option<Key> {
    open_with_code(&Keys::read(&bridge().vault_dir()?)?.code, code)
}

/// The key opened with the recovery code, and sealed again by the phone's key store.
pub fn recover(code: &str) -> bool {
    let (Some(dir), Some(key)) = (bridge().vault_dir(), key_from(code)) else { return false };
    if let (Some(phone), Some(keys)) = (bridge().wrap_key(key.as_bytes()), Keys::read(&dir))
        && phone_opens(&phone).as_ref() == Some(&key)
    {
        Keys { phone, ..keys }.write(&dir);
    }
    *KEY.lock().unwrap() = Some(key);
    change(|s| s.needs_code = false);
    look();
    true
}

// ---- the area opens and closes ----

/// The hidden albums opened: the encrypted ones are read.
pub fn opened() {
    WANTED.store(true, Ordering::SeqCst);
    if !state().on || KEY.lock().unwrap().is_some() {
        return;
    }
    std::thread::spawn(|| {
        let key = bridge().vault_dir().and_then(|d| Keys::read(&d)).and_then(|k| phone_opens(&k.phone));
        match key {
            None => change(|s| s.needs_code = true),
            Some(key) => {
                *KEY.lock().unwrap() = Some(key);
                look();
            }
        }
        forget_if_closed();
    });
}

/// The hidden albums closed: nothing of the encrypted ones stays in memory (a running job keeps its own key).
pub fn closed() {
    WANTED.store(false, Ordering::SeqCst);
    forget_if_closed();
}

fn forget_if_closed() {
    if WANTED.load(Ordering::SeqCst) {
        return;
    }
    // (the key wipes itself as it is dropped, as does each job's and reader's copy when they end)
    drop(KEY.lock().unwrap().take());
    *FILES.lock().unwrap() = None;
    stop_playing();
    let s = state();
    if !s.items.is_empty() || s.report.is_some() {
        change(|s| {
            s.items = Arc::from(Vec::new());
            s.report = None;
            s.version += 1;
        });
    }
}

fn store() -> Option<Store> {
    Some(Store::new(bridge().vault_dir()?, KEY.lock().unwrap().clone()?))
}

/// On a worker: what a run that was cut off left is settled (unless a job runs now), then the files are listed.
fn look() {
    let Some(store) = store() else { return };
    std::thread::spawn(move || {
        if !BUSY.swap(true, Ordering::SeqCst) {
            let _busy = Busy;
            store.clean();
            for e in store.list().0.iter().filter(|e| e.pending) {
                if let Some(item) = original_item(e) {
                    settle(e, &item);
                }
            }
        }
        list(&store);
        forget_if_closed();
    });
}

/// Ends a job, however its thread ends.
struct Busy;

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
        change(|s| s.job = None);
    }
}

/// The item an entry was made of, as it was.
fn original_item(e: &Entry) -> Option<MediaItem> {
    media_from_rows(&e.meta).pop()
}

/// An entry as the grids show it: an id of its own (below zero; MediaStore's are above), no file others could open.
fn shown_item(e: &Entry) -> Option<MediaItem> {
    let item = original_item(e)?;
    let stem = e.file.file_stem()?.to_str()?;
    let id = -((u64::from_str_radix(stem.get(..16)?, 16).ok()? >> 1) as i64) - 1;
    let name = item.path.rsplit('/').next().unwrap_or_default();
    Some(MediaItem { id, path: format!("{PREFIX}{stem}/{name}"), size: e.size, trashed: false, expires_ms: 0, ..item })
}

fn list(store: &Store) {
    let (entries, mut unreadable) = store.list();
    let (mut items, mut files) = (Vec::new(), HashMap::new());
    for e in entries {
        match shown_item(&e) {
            Some(i) => {
                files.insert(i.id, e);
                items.push(i);
            }
            None => unreadable += 1,
        }
    }
    if WANTED.load(Ordering::SeqCst) {
        *FILES.lock().unwrap() = Some(files);
        change(|s| {
            s.items = Arc::from(items);
            s.unreadable = unreadable;
            s.version += 1;
        });
    } else {
        // (the originals changed all the same)
        change(|s| s.version += 1);
    }
}

fn entry(item: &MediaItem) -> Option<Entry> {
    FILES.lock().unwrap().as_ref()?.get(&item.id).cloned()
}

// ---- looking at them ----

fn reader(item: &MediaItem) -> Option<Reader> {
    store()?.open(&entry(item)?.file).ok()
}

/// An encrypted item's thumbnail (a JPEG).
pub fn thumb(item: &MediaItem) -> Option<Vec<u8>> {
    reader(item)?.thumb().ok().filter(|t| !t.is_empty())
}

/// An encrypted photo's file, in memory only.
pub fn content(item: &MediaItem) -> Option<Vec<u8>> {
    let r = reader(item)?;
    r.read_at(0, usize::try_from(r.size).ok()?).ok()
}

/// The video playing: its descriptor is the app's, the players read it or a copy.
static PLAYING: Mutex<Option<OwnedFd>> = Mutex::new(None);

/// An encrypted video as the player takes it.
pub fn play(item: &MediaItem) -> Option<String> {
    let fd = bridge().stream(reader(item)?)?;
    let source = format!("fd://{}", fd.as_raw_fd());
    stop_playing();
    *PLAYING.lock().unwrap() = Some(fd);
    Some(source)
}

fn stop_playing() {
    if let Some(fd) = PLAYING.lock().unwrap().take() {
        // (a player on its way out may still read it)
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            drop(fd);
        });
    }
}

// ---- in and out ----

/// Runs a job on its own thread with the key of now; false if one runs already or the key isn't there.
fn start(work: Work, total: usize, job: impl FnOnce(&Store) -> Report + Send + 'static) -> bool {
    let Some(store) = store() else { return false };
    if BUSY.swap(true, Ordering::SeqCst) {
        return false;
    }
    STOP.store(false, Ordering::SeqCst);
    change(|s| {
        s.report = None;
        s.job = Some(Job { work, done: 0, total });
    });
    std::thread::spawn(move || {
        let busy = Busy;
        let report = job(&store);
        list(&store);
        change(|s| s.report = Some(report));
        drop(busy);
        forget_if_closed();
    });
    true
}

pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
}

fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

fn one_done() {
    change(|s| {
        if let Some(j) = &mut s.job {
            j.done += 1;
        }
    });
}

/// Encrypts the items that can be.
pub fn seal(items: Vec<MediaItem>) -> bool {
    // (never into a vault only kept to be taken out of)
    if !offered() {
        return false;
    }
    let items: Vec<MediaItem> = items.into_iter().filter(can_seal).collect();
    !items.is_empty() && start(Work::Sealing, items.len(), move |store| seal_all(store, items))
}

fn batches(items: Vec<MediaItem>) -> Vec<Vec<MediaItem>> {
    let (mut out, mut bytes): (Vec<Vec<MediaItem>>, u64) = (Vec::new(), 0);
    for i in items {
        match out.last_mut() {
            Some(b) if b.len() < BATCH_FILES && bytes + i.size <= BATCH_BYTES => {
                bytes += i.size;
                b.push(i);
            }
            _ => {
                bytes = i.size;
                out.push(vec![i]);
            }
        }
    }
    out
}

/// A sealed copy and the original it was made of.
struct Made {
    entry: Entry,
    item: MediaItem,
    changed: Option<std::time::SystemTime>,
}

fn seal_all(store: &Store, items: Vec<MediaItem>) -> Report {
    let total = items.len();
    let (mut done, mut why) = (0, None);
    if !bridge().has_location() {
        return Report { work: Work::Sealing, done, left: total, why: Some(Why::NeedsLocation) };
    }
    for batch in batches(items) {
        let mut made = Vec::new();
        for item in batch {
            if stopped() {
                break;
            }
            if bridge().free_space() < item.size.saturating_add(ROOM) {
                why = Some(Why::NoSpace);
                break;
            }
            made.extend(seal_one(store, item));
            one_done();
        }
        // the system's question needs the app on the screen
        while !IN_FRONT.load(Ordering::Relaxed) && !stopped() {
            std::thread::sleep(Duration::from_millis(300));
        }
        // (changed since it was read: the copy isn't it any more)
        made.retain(|m| {
            let Original::There(f) = bridge().original(&m.item) else { return false };
            let same = f.metadata().is_ok_and(|d| d.len() == m.entry.size && d.modified().ok() == m.changed);
            if !same {
                let _ = std::fs::remove_file(&m.entry.file);
            }
            same
        });
        if !made.is_empty() && !stopped() {
            let originals: Vec<MediaItem> = made.iter().map(|m| m.item.clone()).collect();
            if !ask_delete(&originals) {
                why = Some(Why::Declined);
            }
        }
        for m in &made {
            if settle(&m.entry, &m.item) {
                done += 1;
            }
        }
        list(store);
        if stopped() {
            why = Some(Why::Stopped);
        }
        if why.is_some() {
            break;
        }
    }
    Report { work: Work::Sealing, done, left: total - done, why }
}

fn seal_one(store: &Store, item: MediaItem) -> Option<Made> {
    let Original::There(mut file) = bridge().original(&item) else { return None };
    let before = file.metadata().ok()?;
    if item.kind == MediaKind::Image {
        let mut first = [0u8; 12];
        file.read_exact(&mut first).ok()?;
        file.rewind().ok()?;
        if !shows_from_memory(&first) {
            return None;
        }
    }
    let thumb = crate::thumbs::thumbnail_file(&item, 512).and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    let entry = store.add(media_to_rows(std::slice::from_ref(&item)).trim_end(), &thumb, &mut file).ok()?;
    Some(Made { entry, item, changed: before.modified().ok() })
}

/// Decides about a pending copy by what became of its original: gone, the copy is the file from now on (true); there
/// and the same, the copy goes; there but another file by now, both stay; not known, it waits for the next look.
fn settle(entry: &Entry, item: &MediaItem) -> bool {
    let kept = match bridge().original(item) {
        Original::Gone => true,
        Original::There(mut f) => match sha_of(&mut f) {
            Ok(sha) if sha == entry.sha => {
                let _ = std::fs::remove_file(&entry.file);
                false
            }
            Ok(_) => true,
            Err(_) => false,
        },
        Original::Unknown => false,
    };
    if kept {
        forget_thumbs(item);
    }
    kept && finish(&entry.file).is_ok()
}

/// The readable thumbnails of an item that is encrypted now.
fn forget_thumbs(item: &MediaItem) {
    for size in [128, 256, 512] {
        let _ = std::fs::remove_file(crate::thumbs::cache().path_for(&thumb_key(item.id, item.modified_ms, size)));
    }
}

/// Takes the items out, into Pictures/Sergi (seen on Sergi's other screens, and by other apps).
pub fn take_out(items: &[MediaItem]) -> bool {
    let entries: Vec<Entry> = items.iter().filter_map(entry).collect();
    !entries.is_empty()
        && start(Work::TakingOut, entries.len(), move |store| {
            let report = take_all(store, entries, true);
            retire_leftover();
            report
        })
}

/// Puts an album's items back in their folder; then the album is no longer hidden.
pub fn unhide(bucket: i64) -> bool {
    let entries: Vec<Entry> = state().items.iter().filter(|i| i.bucket_id == bucket).filter_map(entry).collect();
    start(Work::TakingOut, entries.len(), move |store| {
        let report = take_all(store, entries, false);
        if report.left == 0 {
            crate::settings::change(|s| s.hidden.retain(|b| *b != bucket));
        }
        retire_leftover();
        report
    })
}

/// Where encrypting isn't offered (a vault a development run left on Linux), the vault ends once nothing is in it:
/// its key goes, and encrypting is off.
fn retire_leftover() {
    let Some(dir) = bridge().vault_dir() else { return };
    if !offered() && !holds_files(&dir) && std::fs::remove_file(key_file(&dir)).is_ok() {
        *KEY.lock().unwrap() = None;
        change(|s| s.on = false);
    }
}

/// Puts everything back; encrypting is off once nothing is left.
pub fn turn_off() -> bool {
    let Some(dir) = bridge().vault_dir() else { return false };
    let total = state().items.len();
    start(Work::TakingOut, total, move |store| {
        let report = take_all(store, store.list().0, false);
        // (the key goes only when no file could need it)
        if !holds_files(&dir) && std::fs::remove_file(key_file(&dir)).is_ok() {
            *KEY.lock().unwrap() = None;
            change(|s| s.on = false);
        }
        report
    })
}

fn take_all(store: &Store, entries: Vec<Entry>, to_pictures: bool) -> Report {
    let total = entries.len();
    let (mut done, mut why) = (0, None);
    for e in entries {
        if stopped() {
            why = Some(Why::Stopped);
            break;
        }
        if bridge().free_space() < e.size.saturating_add(ROOM) {
            why = Some(Why::NoSpace);
            break;
        }
        if take_one(store, &e, to_pictures).is_some() {
            done += 1;
        }
        one_done();
    }
    Report { work: Work::TakingOut, done, left: total - done, why }
}

/// One file written outside, read back and compared; only then is its encrypted copy removed.
fn take_one(store: &Store, e: &Entry, to_pictures: bool) -> Option<()> {
    let item = original_item(e)?;
    let sealed = store.open(&e.file).ok()?;
    let (mut file, place) = bridge().put_back(&item, to_pictures)?;
    let mut write = || -> std::io::Result<bool> {
        sealed.copy_to(&mut file)?;
        file.sync_all()?;
        file.rewind()?;
        let same = sha_of(&mut file)? == e.sha;
        // (its old date, where the system lets it be set)
        let _ = file.set_modified(std::time::UNIX_EPOCH + Duration::from_millis(item.modified_ms.max(0) as u64));
        Ok(same)
    };
    let whole = write().unwrap_or(false);
    drop(file);
    if whole && bridge().put_back_done(&place, true) {
        return std::fs::remove_file(&e.file).ok();
    }
    bridge().put_back_done(&place, false);
    None
}

/// Deletes encrypted items for good (the user was asked).
pub fn delete(items: &[MediaItem]) -> bool {
    let entries: Vec<Entry> = items.iter().filter_map(entry).collect();
    let total = entries.len();
    start(Work::Deleting, total, move |_| {
        let done = entries.iter().filter(|e| std::fs::remove_file(&e.file).is_ok()).count();
        Report { work: Work::Deleting, done, left: total - done, why: None }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(size: u64) -> MediaItem {
        let row = format!("7\t/storage/emulated/0/DCIM/Özel/a b.jpg\timage/jpeg\tI\t5\t6\t1\t1\t{size}\t0\t9\tÖzel\t0\t0\t0");
        media_from_rows(&row).pop().unwrap()
    }

    fn of_mime(mime: &str) -> MediaItem {
        MediaItem { mime: mime.into(), ..item(1) }
    }

    #[test]
    fn gifs_and_on_android_heic_and_avif_can_be_encrypted() {
        assert!(can_seal(&of_mime("image/gif")));
        for mime in ["image/heic", "image/heif", "image/avif"] {
            assert_eq!(can_seal(&of_mime(mime)), cfg!(target_os = "android"), "{mime}");
        }
        assert!(!can_seal(&of_mime("image/tiff")));
    }

    #[test]
    fn gif_heic_and_avif_are_known_by_their_first_bytes() {
        assert!(shows_from_memory(b"GIF89a\x01\x00\x01\x00\x80\x00"));
        assert!(shows_from_memory(b"GIF87a\x01\x00\x01\x00\x80\x00"));
        for brand in [b"heic", b"heix", b"mif1", b"avif"] {
            let mut first = *b"\x00\x00\x00\x18ftyp____";
            first[8..].copy_from_slice(brand);
            assert_eq!(shows_from_memory(&first), cfg!(target_os = "android"), "{}", String::from_utf8_lossy(brand));
        }
        // an MP4's brand is a video's, an AVIF sequence's is moving: neither is a photo shown from memory
        assert!(!shows_from_memory(b"\x00\x00\x00\x18ftypisom"));
        assert!(!shows_from_memory(b"\x00\x00\x00\x18ftypavis"));
        assert!(!shows_from_memory(b"GIF8"));
    }

    #[test]
    fn batches_keep_within_files_and_bytes() {
        let sizes = |v: Vec<MediaItem>| batches(v).iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(sizes(vec![item(1); 450]), [200, 200, 50]);
        assert_eq!(sizes(vec![item(3 << 30); 3]), [1, 1, 1]);
        assert_eq!(sizes(vec![item(2 << 30); 3]), [2, 1]);
        assert!(sizes(vec![]).is_empty());
    }

    #[test]
    fn an_encrypted_item_shows_as_itself_but_has_no_file() {
        let e = Entry {
            file: "/x/ffffffffffffffff0000000000000000.bin".into(),
            meta: media_to_rows(&[item(3)]).trim_end().into(),
            size: 3,
            sha: [0; 32],
            pending: false,
        };
        let i = shown_item(&e).unwrap();
        assert!(i.id < 0 && is_sealed(&i) && !can_seal(&i) && i.path.ends_with("/a b.jpg"));
        assert_eq!((i.bucket_id, i.taken_ms), (9, 5));
        assert_eq!(original_item(&e).unwrap(), item(3));
    }

    #[test]
    fn a_leftover_vault_is_never_written_to() {
        let (_lock, _base) = crate::platform::test_env();
        let dir = bridge().data_dir().join("vault");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(key_file(&dir), "phone=00\ncode=00\n").unwrap();
        *KEY.lock().unwrap() = Some(Key::from([7; 32]));
        let sealed = seal(vec![item(3)]);
        *KEY.lock().unwrap() = None;
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!sealed, "nothing new is sealed where encrypting isn't offered");
    }

    #[test]
    fn a_leftover_vault_turns_off_once_empty() {
        let (_lock, _base) = crate::platform::test_env();
        let dir = bridge().data_dir().join("vault");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(key_file(&dir), "phone=00\ncode=00\n").unwrap();
        change(|s| s.on = true);
        retire_leftover();
        let gone = !key_file(&dir).exists();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(gone && !state().on);
    }

    #[test]
    fn keys_are_read_as_written() {
        let d = std::env::temp_dir().join(format!("gallery-keys-{}", std::process::id()));
        let k = Keys { phone: vec![0, 255, 16], code: vec![7; 64] };
        assert!(k.write(&d));
        assert_eq!(Keys::read(&d), Some(k));
        assert_eq!(from_hex("0g"), None);
    }
}
