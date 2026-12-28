//! Another device's pictures through Konrul (API 5): its pages, the thumbnails, previews (SD) and whole photos (HD) kept in the cache
//! (`cache/remote/<device>/`), a video's stream, and a copy saved here. Every call blocks: on a worker thread.

use crate::json_fields::{string, unsigned};
use crate::konrul::{self, RemoteItem, params};
use kompoz::prelude::JsonArray;
use sergi_index::konrul::{Transfer, TransferState};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// The cache folder of a device's files.
fn dir(device: &str) -> PathBuf {
    let short: String = device.chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect();
    crate::platform::bridge().cache_dir().join("remote").join(short)
}

/// The size a photo is shown at in the viewer while SD is chosen: one a screen fills, not the whole file (HD).
pub const PREVIEW: u32 = 1440;

/// How much of a file one `files.read` asks for: its base64 answer fits in Android's provider's (binder's) 1 MiB.
const PIECE: usize = 256 * 1024;

/// A page of the device's photos and videos.
pub fn page(device: &str, offset: usize) -> Result<konrul::Page, String> {
    let v = konrul::call(
        "media.list",
        params(|p| {
            p.put("device", device);
            p.put("kind", "visual");
            p.put("offset", offset);
        }),
    )?;
    konrul::page(&v).ok_or_else(|| "bad_answer".into())
}

/// A thumbnail's file in the cache, if it is there already (looked at on the UI thread: a file's metadata).
pub fn cached_thumb(device: &str, item: &RemoteItem, size: u32) -> Option<PathBuf> {
    Some(dir(device).join(thumb_name(item, size))).filter(|p| p.exists())
}

/// What the files kept of an item start with: its key, its date and its size, so a file changed on the other device
/// (another date or size) gets new ones, and the old ones are left over for [`forget_gone`].
fn stamp(item: &RemoteItem) -> String {
    format!("{}_{}-{}", item.key(), item.date_ms, item.size)
}

fn thumb_name(item: &RemoteItem, size: u32) -> String {
    format!("{}_{size}.img", stamp(item))
}

fn whole_name(item: &RemoteItem) -> String {
    let ext = std::path::Path::new(&item.name).extension().and_then(|e| e.to_str()).unwrap_or("img");
    format!("{}.{ext}", stamp(item))
}

/// The files of the cache that belong to none of `items`: an item gone from the other device, or changed on it.
fn left_over(on_disk: &[String], items: &[RemoteItem]) -> Vec<String> {
    let stamps: std::collections::HashSet<String> = items.iter().map(stamp).collect();
    on_disk
        .iter()
        // (a stamp ends where its name goes on with `_size` or `.ext`)
        .filter(|name| !name.match_indices(['_', '.']).any(|(i, _)| stamps.contains(&name[..i])))
        .cloned()
        .collect()
}

/// A device's whole list read, page by page, and then its cache swept with [`forget_gone`]; nothing deleted if a
/// page doesn't come (a list read only in part would make the rest look gone).
pub fn sweep(device: &str) {
    let mut items = Vec::new();
    let mut offset = Some(0);
    while let Some(o) = offset {
        let Ok(p) = page(device, o) else { return };
        offset = konrul::next_offset(&p);
        items.extend(p.items);
    }
    forget_gone(device, &items);
}

/// The cache of a device's files, once its whole list is known: what belongs to no item of it any more deleted.
pub fn forget_gone(device: &str, items: &[RemoteItem]) {
    let dir = dir(device);
    let Ok(read) = std::fs::read_dir(&dir) else { return };
    let on_disk: Vec<String> = read.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    for name in left_over(&on_disk, items) {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// Thumbnails waiting to be fetched, each with who waits for it: the one asked for last first (the cells on the
/// screen now), one fetch for all who wait for the same, and none for one no one waits for any more (a cell scrolled
/// away before its turn).
struct Waiting<W> {
    // (oldest first)
    list: Vec<(String, Vec<(u64, W)>)>,
}

impl<W> Default for Waiting<W> {
    fn default() -> Self {
        Waiting { list: Vec::new() }
    }
}

impl<W> Waiting<W> {
    fn want(&mut self, key: &str, ticket: u64, waiter: W) {
        let mut waiters = match self.list.iter().position(|(k, _)| k == key) {
            Some(i) => self.list.remove(i).1,
            None => Vec::new(),
        };
        waiters.push((ticket, waiter));
        self.list.push((key.to_string(), waiters));
    }

    fn unwant(&mut self, key: &str, ticket: u64) {
        if let Some(i) = self.list.iter().position(|(k, _)| k == key) {
            self.list[i].1.retain(|(t, _)| *t != ticket);
            if self.list[i].1.is_empty() {
                self.list.remove(i);
            }
        }
    }

    fn next(&mut self) -> Option<(String, Vec<(u64, W)>)> {
        self.list.pop()
    }
}

type ThumbDone = Box<dyn FnOnce(Option<PathBuf>) + Send>;

struct ThumbJob {
    device: String,
    item: RemoteItem,
    size: u32,
    done: ThumbDone,
}

/// The thumbnails' own workers (two: a computer's Konrul makes one at a time), apart from the app's background
/// workers, which a call waiting up to 25 s for Konrul would hold.
fn thumbs() -> &'static (std::sync::Mutex<Waiting<ThumbJob>>, std::sync::Condvar) {
    static THUMBS: std::sync::OnceLock<(std::sync::Mutex<Waiting<ThumbJob>>, std::sync::Condvar)> = std::sync::OnceLock::new();
    THUMBS.get_or_init(|| {
        for _ in 0..2 {
            std::thread::spawn(|| {
                let (lock, ready) = thumbs();
                loop {
                    let (_, waiters) = {
                        let mut q = lock.lock().unwrap();
                        loop {
                            if let Some(next) = q.next() {
                                break next;
                            }
                            q = ready.wait(q).unwrap();
                        }
                    };
                    let Some((_, first)) = waiters.first() else { continue };
                    let got = thumb(&first.device, &first.item, first.size);
                    for (_, job) in waiters {
                        (job.done)(got.clone());
                    }
                }
            });
        }
        (std::sync::Mutex::new(Waiting::default()), std::sync::Condvar::new())
    })
}

/// Asks for a thumbnail in the background: `done` gets its file (none if it couldn't be had), unless
/// [`unwant_thumb`] with the ticket this gives comes before its turn.
pub fn want_thumb(device: &str, item: &RemoteItem, size: u32, done: impl FnOnce(Option<PathBuf>) + Send + 'static) -> u64 {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
    let (lock, ready) = thumbs();
    let job = ThumbJob { device: device.to_string(), item: item.clone(), size, done: Box::new(done) };
    lock.lock().unwrap().want(&thumb_key(device, item, size), ticket, job);
    ready.notify_one();
    ticket
}

/// No longer waiting for a thumbnail asked for with [`want_thumb`].
pub fn unwant_thumb(device: &str, item: &RemoteItem, size: u32, ticket: u64) {
    thumbs().0.lock().unwrap().unwant(&thumb_key(device, item, size), ticket);
}

/// A thumbnail asked for with [`want_thumb`], as a future: dropped before it is done (the cell's coroutine cancelled,
/// the cell scrolled away or the screen left), it is no longer waited for.
pub struct ThumbLater {
    shared: std::sync::Arc<std::sync::Mutex<(Option<Option<PathBuf>>, Option<std::task::Waker>)>>,
    asked: (String, RemoteItem, u32, u64),
}

pub fn thumb_later(device: &str, item: &RemoteItem, size: u32) -> ThumbLater {
    let shared = std::sync::Arc::new(std::sync::Mutex::new((None, None::<std::task::Waker>)));
    let s = shared.clone();
    let ticket = want_thumb(device, item, size, move |got| {
        let mut st = s.lock().unwrap();
        st.0 = Some(got);
        if let Some(w) = st.1.take() {
            w.wake();
        }
    });
    ThumbLater { shared, asked: (device.to_string(), item.clone(), size, ticket) }
}

impl std::future::Future for ThumbLater {
    type Output = Option<PathBuf>;
    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Self::Output> {
        let mut st = self.shared.lock().unwrap();
        match st.0.take() {
            Some(got) => std::task::Poll::Ready(got),
            None => {
                st.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }
}

impl Drop for ThumbLater {
    fn drop(&mut self) {
        let (device, item, size, ticket) = &self.asked;
        unwant_thumb(device, item, *size, *ticket);
    }
}

fn thumb_key(device: &str, item: &RemoteItem, size: u32) -> String {
    format!("{device}/{}/{size}", item.key())
}

/// The file a thumbnail is kept in, fetched first if it isn't there yet.
pub fn thumb(device: &str, item: &RemoteItem, size: u32) -> Option<PathBuf> {
    let path = dir(device).join(thumb_name(item, size));
    if path.exists() {
        return Some(path);
    }
    // (Konrul keeps its JPEG under 230 KiB; an older one may not, and on Android an answer over 1 MiB doesn't come:
    // once more at half the size)
    let ask = |size: u32| {
        // (one known only by its path, another app's: by its path, at most 1024 there)
        if item.id.is_null() {
            return konrul::call(
                "files.thumb",
                params(|p| {
                    p.put("device", device);
                    p.put("path", item.path.as_str());
                    p.put("size", size.min(1024));
                }),
            );
        }
        konrul::call(
            "media.thumb",
            params(|p| {
                p.put("device", device);
                p.put("kind", "visual");
                p.put("id", &item.id);
                p.put("size", size);
            }),
        )
    };
    let v = match ask(size) {
        Err(code) if code != "no_thumb" && size > 128 => ask(size / 2).ok()?,
        other => other.ok()?,
    };
    write(&path, &konrul::base64(&v, "image")?)
}

/// The whole photo, read in pieces into the cache (`progress`: 0..=1 as they come); stopped by `stop` (its viewer
/// left, or SD chosen again), it goes on from there the next time.
pub fn whole(device: &str, item: &RemoteItem, progress: &dyn Fn(f32), stop: &AtomicBool) -> Option<PathBuf> {
    let path = dir(device).join(whole_name(item));
    if path.exists() {
        return Some(path);
    }
    let read = |offset: usize| {
        let p = params(|p| {
            p.put("device", device);
            p.put("path", item.path.as_str());
            p.put("offset", offset);
            p.put("length", PIECE);
        });
        let v = konrul::call("files.read", p).ok()?;
        Some((konrul::base64(&v, "data")?, unsigned(v.get("size")).unwrap_or(0) as usize))
    };
    // (one at a time: one stopped finishes its piece before another goes on with the same part)
    static FETCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    if path.exists() {
        return Some(path);
    }
    fetch_into(&path, &read, progress, stop)
}

/// A file fetched piece by piece into `path`'s `.part` beside it, from where the part already ends (a fetch stopped
/// before goes on); `read(offset)` gives the piece there and the whole size. Stopped when `stop` is set, between
/// pieces: the part stays for the next time.
fn fetch_into(path: &std::path::Path, read: &dyn Fn(usize) -> Option<(Vec<u8>, usize)>, progress: &dyn Fn(f32), stop: &AtomicBool) -> Option<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(path.parent()?).ok()?;
    let part = path.with_extension("part");
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&part).ok()?;
    let mut have = out.metadata().ok()?.len() as usize;
    loop {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        let (piece, size) = read(have)?;
        out.write_all(&piece).ok()?;
        have += piece.len();
        progress(if size > 0 { have as f32 / size as f32 } else { 1.0 });
        if piece.is_empty() || have >= size {
            break;
        }
    }
    drop(out);
    std::fs::rename(&part, path).ok()?;
    Some(path.to_path_buf())
}

fn write(path: &std::path::Path, bytes: &[u8]) -> Option<PathBuf> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).ok()?;
    std::fs::rename(&part, path).ok()?;
    Some(path.to_path_buf())
}

/// An address a player plays the item from, without downloading it; `low`: made smaller on the other device (SD;
/// a Konrul that can't sends it as it is).
pub fn stream(device: &str, item: &RemoteItem, low: bool) -> Result<String, String> {
    let ask = |low: bool| {
        konrul::call(
            "files.stream",
            params(|p| {
                p.put("device", device);
                p.put("path", item.path.as_str());
                if low {
                    p.put("quality", "preview");
                }
            }),
        )
    };
    // (no lighter copy of this one, a phone's video say: the original)
    let (v, low) = match ask(low) {
        Err(code) if low && matches!(code.as_str(), "unsupported" | "not_a_video" | "bad_request") => (ask(false)?, false),
        other => (other?, low),
    };
    let url = string(v.get("url")).map(String::from).ok_or_else(|| String::from("bad_answer"))?;
    if low {
        remember_live(&url, item.duration_ms as i64);
    }
    Ok(url)
}

/// A video's lighter copy as Konrul makes it while it plays (`quality: "preview"`): its length unknown to the player
/// and no seeking in it; it starts where its address says (`?start_ms=`), its length is the list's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Live {
    /// Where in the video it starts (its position 0).
    pub offset_ms: i64,
    pub length_ms: i64,
}

/// The lighter copies' addresses (without `?start_ms=`) and their videos' lengths.
fn lives() -> &'static std::sync::Mutex<std::collections::HashMap<String, i64>> {
    static LIVES: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, i64>>> = std::sync::OnceLock::new();
    LIVES.get_or_init(Default::default)
}

fn remember_live(url: &str, length_ms: i64) {
    lives().lock().unwrap_or_else(|e| e.into_inner()).insert(live_base(url).to_string(), length_ms);
}

fn live_base(url: &str) -> &str {
    url.split_once("?start_ms=").map_or(url, |(base, _)| base)
}

/// The lighter copy `source` plays, if it is one.
pub fn live(source: &str) -> Option<Live> {
    let length_ms = *lives().lock().unwrap_or_else(|e| e.into_inner()).get(live_base(source))?;
    let offset_ms = source.split_once("?start_ms=").and_then(|(_, at)| at.parse().ok()).unwrap_or(0);
    Some(Live { offset_ms, length_ms })
}

/// The address of the same lighter copy, from `at_ms` on.
pub fn live_from(source: &str, at_ms: i64) -> String {
    // (a length the list doesn't know, 0: no end)
    let end = live(source).map(|l| l.length_ms).filter(|l| *l > 0).unwrap_or(i64::MAX);
    format!("{}?start_ms={}", live_base(source), at_ms.clamp(0, end))
}

/// Where the player starts a video another device's Konrul sends again in the other quality: from where it was.
fn starts() -> &'static std::sync::Mutex<Option<(String, i64)>> {
    static START: std::sync::Mutex<Option<(String, i64)>> = std::sync::Mutex::new(None);
    &START
}

pub fn start_from(source: &str, at_ms: i64) {
    *starts().lock().unwrap() = Some((source.to_string(), at_ms));
}

/// Where `source` starts, once (none for another video).
pub fn take_start(source: &str) -> Option<i64> {
    let mut start = starts().lock().unwrap();
    match start.take() {
        Some((s, at)) if s == source => Some(at),
        other => {
            *start = other;
            None
        }
    }
}

/// Where a copy saved here goes: Pictures/Sergi.
#[cfg(target_os = "android")]
pub(crate) fn save_dir() -> PathBuf {
    PathBuf::from("/storage/emulated/0/Pictures/Sergi")
}

#[cfg(not(target_os = "android"))]
pub(crate) fn save_dir() -> PathBuf {
    crate::platform::library_roots().first().cloned().unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Pictures")).join("Sergi")
}

/// Fetches the items into Pictures/Sergi here in the background (Konrul brings them); followed in [`saves`].
pub fn save_here(device: &str, items: &[RemoteItem]) -> Result<(), String> {
    let paths: Vec<&str> = items.iter().map(|i| i.path.as_str()).collect();
    let v = konrul::call(
        "files.get",
        params(|p| {
            p.put("device", device);
            p.put("paths", JsonArray::new(paths));
            p.put("dest", &*save_dir().to_string_lossy());
        }),
    )?;
    let id = string(v.get("transfer_id")).filter(|t| !t.is_empty()).ok_or("bad_answer")?;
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

/// Reads the saves' rows from Konrul until they have all ended, then lets them go.
fn follow() {
    static FOLLOWING: AtomicBool = AtomicBool::new(false);
    if FOLLOWING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        // (how many looks in a row each save wasn't in Konrul's list: after 25, about 10 s, it has ended)
        let mut missing = std::collections::HashMap::<String, u32>::new();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let rows: Vec<Transfer> = konrul::call("transfers", params(|_| {}))
                .ok()
                .and_then(|v| v.as_array().map(|a| a.iter().filter_map(konrul::transfer).collect()))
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

    /// A file of `size` bytes read in 4-byte pieces; the offsets asked for written down.
    fn source(size: usize, asked: &std::cell::RefCell<Vec<usize>>) -> impl Fn(usize) -> Option<(Vec<u8>, usize)> + '_ {
        move |offset| {
            asked.borrow_mut().push(offset);
            let end = (offset + 4).min(size);
            Some(((offset..end).map(|i| i as u8).collect(), size))
        }
    }

    #[test]
    fn a_lighter_copy_starts_where_its_address_says_and_is_as_long_as_the_video() {
        let url = "http://127.0.0.1:4000/k3y/clip.mp4";
        assert_eq!(live(url), None);
        remember_live(url, 90_000);
        assert_eq!(live(url), Some(Live { offset_ms: 0, length_ms: 90_000 }));
        let later = live_from(url, 8_500);
        assert_eq!(later, "http://127.0.0.1:4000/k3y/clip.mp4?start_ms=8500");
        assert_eq!(live(&later), Some(Live { offset_ms: 8_500, length_ms: 90_000 }));
        // (from there on again: one start, not two; never before 0 or past the end)
        assert_eq!(live_from(&later, 20_000), "http://127.0.0.1:4000/k3y/clip.mp4?start_ms=20000");
        assert_eq!(live_from(&later, -5), "http://127.0.0.1:4000/k3y/clip.mp4?start_ms=0");
        assert_eq!(live(&live_from(url, 999_999)).map(|l| l.offset_ms), Some(90_000));
        // (a length the list doesn't know: no end to keep to)
        let unknown = "http://127.0.0.1:4000/n0/clip.mp4";
        remember_live(unknown, 0);
        assert_eq!(live_from(unknown, 50_000), "http://127.0.0.1:4000/n0/clip.mp4?start_ms=50000");
        // (another address: not one)
        assert_eq!(live("http://127.0.0.1:4000/other/clip.mp4"), None);
    }

    #[test]
    fn a_whole_file_stopped_halfway_goes_on_from_where_it_stopped() {
        let dir = std::env::temp_dir().join(format!("sergi-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.jpg");
        let asked = std::cell::RefCell::new(Vec::new());
        let read = source(10, &asked);
        // (stopped after the first piece: nothing whole, the part kept)
        let stop = AtomicBool::new(false);
        let got = fetch_into(&path, &read, &|_| stop.store(true, Ordering::SeqCst), &stop);
        assert_eq!(got, None);
        assert!(!path.exists());
        assert_eq!(std::fs::metadata(path.with_extension("part")).unwrap().len(), 4);
        // (again: from byte 4 on, not from the start)
        asked.borrow_mut().clear();
        let go = AtomicBool::new(false);
        let got = fetch_into(&path, &read, &|_| {}, &go);
        assert_eq!(got.as_deref(), Some(path.as_path()));
        assert_eq!(*asked.borrow(), vec![4, 8]);
        assert_eq!(std::fs::read(&path).unwrap(), (0..10).collect::<Vec<u8>>());
        assert!(!path.with_extension("part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    use sergi_index::konrul::{Transfer, TransferState};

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

    #[test]
    fn a_piece_of_a_file_fits_in_one_answer_of_androids_provider() {
        // (Android's binder answers at most 1 MiB; the piece comes as base64 in a Java string, two bytes a character)
        let base64 = PIECE.div_ceil(3) * 4;
        assert!(2 * base64 + 16 * 1024 < 1024 * 1024, "{PIECE} bytes come as {} bytes", 2 * base64);
        assert!(PIECE >= 128 * 1024);
    }

    #[test]
    fn a_video_opened_again_starts_from_where_it_was_once() {
        start_from("http://a/low", 61_000);
        assert_eq!(take_start("http://a/other"), None);
        assert_eq!(take_start("http://a/low"), Some(61_000));
        assert_eq!(take_start("http://a/low"), None);
    }

    #[test]
    fn the_thumbnail_asked_for_last_comes_first() {
        let mut q = Waiting::default();
        q.want("a", 1, 'a');
        q.want("b", 2, 'b');
        q.want("c", 3, 'c');
        assert_eq!(q.next().map(|(k, w)| (k, w)), Some(("c".to_string(), vec![(3, 'c')])));
        assert_eq!(q.next().map(|(k, _)| k), Some("b".to_string()));
    }

    #[test]
    fn a_thumbnail_asked_for_twice_is_fetched_once_for_both() {
        let mut q = Waiting::default();
        q.want("a", 1, 'x');
        q.want("b", 2, 'y');
        q.want("a", 3, 'z');
        // (asked again: to the front, with both waiting for it)
        assert_eq!(q.next(), Some(("a".to_string(), vec![(1, 'x'), (3, 'z')])));
        assert_eq!(q.next(), Some(("b".to_string(), vec![(2, 'y')])));
        assert_eq!(q.next(), None);
    }

    #[test]
    fn a_thumbnail_no_one_waits_for_any_more_is_not_fetched() {
        let mut q = Waiting::default();
        q.want("a", 1, 'x');
        q.want("a", 2, 'y');
        q.want("b", 3, 'z');
        q.unwant("b", 3);
        q.unwant("a", 1);
        assert_eq!(q.next(), Some(("a".to_string(), vec![(2, 'y')])));
        assert_eq!(q.next(), None);
    }

    fn item(id: &str, date_ms: i64, size: u64) -> RemoteItem {
        RemoteItem {
            id: kompoz::prelude::Json.parse_to_json_element(&format!("\"{id}\"")),
            name: format!("{id}.jpg"),
            path: format!("/p/{id}.jpg"),
            album: String::new(),
            size,
            date_ms,
            video: false,
            width: 0,
            height: 0,
            duration_ms: 0,
        }
    }

    #[test]
    fn a_changed_file_gets_a_thumbnail_of_its_own() {
        let before = item("a", 1000, 50);
        assert_eq!(thumb_name(&before, 256), thumb_name(&item("a", 1000, 50), 256));
        assert_ne!(thumb_name(&before, 256), thumb_name(&item("a", 2000, 50), 256));
        assert_ne!(thumb_name(&before, 256), thumb_name(&item("a", 1000, 60), 256));
        assert_ne!(whole_name(&before), whole_name(&item("a", 2000, 50)));
    }

    #[test]
    fn only_the_files_of_items_gone_or_changed_are_left_over() {
        let (a, b, b_now) = (item("a", 1, 1), item("b", 1, 1), item("b", 2, 1));
        let kept = vec![thumb_name(&a, 256), thumb_name(&a, PREVIEW), whole_name(&a), thumb_name(&b_now, 256)];
        let old = vec![thumb_name(&b, 256), thumb_name(&b, PREVIEW), whole_name(&b), thumb_name(&item("gone", 1, 1), 256)];
        let on_disk: Vec<String> = kept.iter().chain(&old).cloned().collect();
        let mut left = left_over(&on_disk, &[a, b_now]);
        left.sort();
        let mut want = old.clone();
        want.sort();
        assert_eq!(left, want);
    }
}
