//! What Sergi needs of the platform: the library's items, the permission to read them, thumbnails, the cache's
//! folder. Android's through SergiBridge (Kotlin, `android.rs`); the desktop's a folder scanned (`desktop.rs`, for
//! development until the desktop version has its own index).

use sergi_index::MediaItem;
use sergi_index::konrul::KonrulStatus;
use std::cell::RefCell;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

#[cfg(target_os = "android")]
mod android;
#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
mod linux_store;
/// The library's folders on Linux (`$SERGI_DIR`, else the chosen ones, else Pictures and Videos).
#[cfg(not(target_os = "android"))]
pub fn library_roots() -> Vec<PathBuf> {
    desktop::roots()
}
/// The library's folders and the disks watched (Linux; Android's MediaStore tells its own changes).
#[cfg(not(target_os = "android"))]
pub use desktop::{LibraryWatch, SecondLaunches};
/// (Android: MediaStore tells the library's changes itself)
#[cfg(target_os = "android")]
#[kompoz::prelude::kompozable]
pub fn LibraryWatch() {}
/// (Android: another app's open comes as an intent, through SergiBridge)
#[cfg(target_os = "android")]
#[kompoz::prelude::kompozable]
pub fn SecondLaunches() {}
mod ask;
mod opening;
pub use opening::open_request_of;

/// What is slow to learn the first time, learnt on a worker as Sergi starts (once): on Linux, whether videos can be
/// exported (the system's encoders tried).
pub fn warm_up() {
    #[cfg(not(target_os = "android"))]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            std::thread::spawn(desktop::can_export);
        });
    }
}

/// Tests that touch the bridge or the open question: one at a time, the bridge's folders under a temp base (set once,
/// before anything reads them). The base.
#[cfg(all(test, not(target_os = "android")))]
pub fn test_env() -> (std::sync::MutexGuard<'static, ()>, PathBuf) {
    static LOCK: Mutex<()> = Mutex::new(());
    static BASE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = BASE
        .get_or_init(|| {
            let base = std::env::temp_dir().join(format!("sergi-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(base.join("root")).unwrap();
            // (SAFETY: set once, under the lock, before any bridge call of these tests)
            unsafe {
                std::env::set_var("SERGI_DIR", base.join("root"));
                std::env::set_var("XDG_DATA_HOME", base.join("data"));
                std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
                // (the development vault off, even where the developer has it on)
                std::env::remove_var("SERGI_DEV_VAULT");
            }
            base
        })
        .clone();
    (guard, base)
}
pub use ask::{Confirm, answer, ask, asked};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// Nothing can be read: the app asks.
    None,
    /// Only the photos the user picked (Android 14's partial access).
    Partial,
    Full,
}

/// What a platform may or may not have: the screens offer a thing only where it is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// Sending to a paired device and its settings.
    Konrul,
    /// The system's share sheet.
    Share,
    /// The window's picture blurred in the recent apps.
    RecentsBlur,
    /// The phone's own lock (PIN, fingerprint) for the hidden albums.
    PhoneLock,
    /// The hidden albums' files encrypted (their key sealed by the system's key store).
    Encryption,
    /// mpv's picture in the window (else mpv plays nothing Sergi can show).
    MpvPicture,
    /// The video editor (its preview and its saving).
    VideoEditing,
    /// The system's "use as" (wallpaper, contact photo).
    SetAs,
    /// Files shown in the desktop's file manager ("Show in folder").
    ShowInFolder,
}

impl Feature {
    pub const ALL: [Feature; 9] = [
        Feature::Konrul,
        Feature::Share,
        Feature::RecentsBlur,
        Feature::PhoneLock,
        Feature::Encryption,
        Feature::MpvPicture,
        Feature::VideoEditing,
        Feature::SetAs,
        Feature::ShowInFolder,
    ];
}

pub trait Bridge: Send + Sync {
    /// Whether this platform has `f` (none unless it says so).
    fn has(&self, _f: Feature) -> bool {
        false
    }
    fn query_media(&self, include_trashed: bool) -> Vec<MediaItem>;
    fn permission(&self) -> Permission;
    fn request_permission(&self);
    /// Writes the item's thumbnail (`size` pixels on its longer side, JPEG) to `out`; false if it can't be read.
    fn thumbnail(&self, item: &MediaItem, size: u32, out: &Path) -> bool;
    fn cache_dir(&self) -> PathBuf;
    /// The app's lasting files (not a cache: what the user chose).
    fn data_dir(&self) -> PathBuf {
        self.cache_dir().join("data")
    }
    /// Where the AI models are.
    fn models_dir(&self) -> PathBuf;
    /// Downloads `url` to `to` (going on from what `to` holds), on the caller's thread: true once it is all there.
    fn download(&self, _url: &str, _to: &Path) -> bool {
        false
    }
    /// Installs Sergi's update from the downloaded APK (Android's package installer, which asks to confirm).
    fn install_update(&self, _apk: &Path) -> Result<(), crate::updates::Failure> {
        Err(crate::updates::Failure::Other("no installer here".into()))
    }
    /// Opens an address, or a file, in the system's own app for it.
    fn open_link(&self, _target: &str) {}
    /// The system's share sheet with the items.
    fn share(&self, items: &[MediaItem]);
    /// Each change below asks the system's confirmation; the library is read again after it.
    fn set_favorite(&self, items: &[MediaItem], favorite: bool);
    /// Into the trash (`true`) or back out of it.
    fn trash(&self, items: &[MediaItem], to_trash: bool);
    fn delete_forever(&self, items: &[MediaItem]);
    /// The items put in the album folder `dir` (one there or a new one), copied when `keep`, else moved; the answer
    /// as a confirmation's (REQUEST_MOVE, REQUEST_COPY), the library read again after it.
    fn put_in_album(&self, _items: &[MediaItem], _dir: &Path, _keep: bool) {}
    /// Photos and videos dropped from another app (`uris`, content URIs) opened now, while the drop lets Sergi read
    /// them, and copied into `dir` on a worker (Android); the library read again after it, as a copy's
    /// (REQUEST_COPY). Elsewhere dropped files are copied by `dragging::copy_into`.
    fn import_dropped(&self, _uris: &[String], _dir: &Path) {}
    /// Where new albums are made (Pictures); none where albums can't be made.
    fn albums_root(&self) -> Option<PathBuf> {
        None
    }
    /// An edited photo (a JPEG at `temp`) saved as a new photo beside `src`, named `name`: its id.
    fn save_copy(&self, src: &MediaItem, temp: &Path, name: &str) -> Option<i64>;
    /// The edit written over `src` after the system's confirmation; the answer comes as [`request_result`] 104.
    fn overwrite(&self, src: &MediaItem, temp: &Path);
    /// Shares the photo another app opened in Sergi (by its own uri).
    fn share_opened(&self);
    /// Leaves Sergi for the app that opened what it showed (Android: the activity finishes).
    fn leave(&self) {}
    /// Konrul's status and paired devices, or `None` if Konrul isn't there (docs/konrul-contract.md).
    fn konrul_status(&self) -> Option<KonrulStatus>;
    /// The items to a computer or phone through Konrul (`None`: Konrul's own choice); its answer comes as request 105.
    fn send_to_device(&self, items: &[MediaItem], device: Option<&str>);
    /// A send's progress (contract §3a), or `None` if Konrul has no row for it.
    fn konrul_transfer(&self, id: &str) -> Option<sergi_index::konrul::Transfer>;
    /// One line of Konrul's local API (API 5) and its answer; `None` when Konrul isn't there.
    fn konrul_call(&self, _line: &str) -> Option<String> {
        None
    }
    fn cancel_transfer(&self, id: &str);
    /// What Sergi shows now (Konrul's fling asks for it).
    fn set_shown(&self, shown: &[Shown]);
    /// Opens the item in another app (a video in the system's player until Sergi has its own).
    fn open_external(&self, item: &MediaItem);
    /// A video's edited copy (from `start_ms` to `end_ms`, turned `rotation` degrees more, without sound if `mute`),
    /// put next to it under `name`, without re-encoding: its id, or none (a format that can't be written, a
    /// failure). Blocks: call it on a worker.
    fn edit_video(&self, _item: &MediaItem, _start_ms: i64, _end_ms: i64, _rotation: i32, _mute: bool, _name: &str) -> Option<i64> {
        None
    }
    /// An exported video `file` put in the library next to `source` (its folder, its date taken) under `name`: its id,
    /// or none. Blocks: call it on a worker.
    fn insert_video(&self, _file: &std::path::Path, _source: &MediaItem, _name: &str) -> Option<i64> {
        None
    }
    /// A video's place (latitude, longitude) as its container says, if it says.
    fn video_location(&self, _path: &str) -> Option<(f64, f64)> {
        None
    }
    /// Whether photos' places (their GPS) can be read.
    fn has_location(&self) -> bool {
        true
    }
    /// A country's name in the UI's language (ISO 3166 code in).
    fn country_name(&self, code: &str) -> String {
        code.to_string()
    }
    /// This device's make and model as EXIF writes it ("Xiaomi 24030PN60G"), and its name as sold ("Xiaomi 14
    /// Ultra"), if known.
    fn device_name(&self) -> Option<(String, String)> {
        None
    }
    /// Whether Sergi left the front for something of the system's it opened itself (a delete's question, the share
    /// sheet, a permission).
    fn system_screen_open(&self) -> bool {
        false
    }
    /// The system's "use as" (wallpaper, contact photo…) for a photo.
    fn set_as(&self, _item: &MediaItem) {}

    // ---- the hidden albums' encrypted files (`safe.rs`); the calls that read or write files are for workers ----

    /// Where they are kept (the app's own, never backed up); none where encrypting isn't offered.
    fn vault_dir(&self) -> Option<PathBuf> {
        None
    }
    /// The master key sealed by the phone's own key store, and opened again.
    fn wrap_key(&self, _key: &[u8]) -> Option<Vec<u8>> {
        None
    }
    fn unwrap_key(&self, _sealed: &[u8]) -> Option<Vec<u8>> {
        None
    }
    /// The bytes free where they are kept.
    fn free_space(&self) -> u64 {
        0
    }
    /// The item's file as it is on the disk (its GPS too).
    fn original(&self, _item: &MediaItem) -> Original {
        Original::Unknown
    }
    /// The system's confirmation to delete the items for good; its answer comes as request 107. Use [`ask_delete`].
    fn ask_delete(&self, _items: &[MediaItem]) {
        request_result(REQUEST_VAULT_DELETE, false);
    }
    /// A new file, not seen by others yet, for an item put back: in its old folder (or Pictures/Sergi, if
    /// `to_pictures` or its folder can't be written). The file, and its place for [`Bridge::put_back_done`].
    fn put_back(&self, _item: &MediaItem, _to_pictures: bool) -> Option<(File, String)> {
        None
    }
    /// The file put back is whole: others see it now (true if so); or not (`keep` false): it is removed.
    fn put_back_done(&self, _place: &str, _keep: bool) -> bool {
        false
    }
    /// A descriptor that reads an encrypted video's content, opened piece by piece as it is read.
    fn stream(&self, _reader: sergi_vault::Reader) -> Option<OwnedFd> {
        None
    }
}

/// What became of an encrypted item's original.
pub enum Original {
    There(File),
    Gone,
    /// It can't be told (no permission, the system didn't answer).
    Unknown,
}

/// A line in the platform's log (Android: logcat, tag "sergi"; elsewhere stderr).
pub fn log(text: &str) {
    #[cfg(target_os = "android")]
    android::log(text);
    #[cfg(not(target_os = "android"))]
    eprintln!("sergi: {text}");
}

/// Before the first video player: Android gives FFmpeg the Java VM (MediaCodec decoding, the video output).
pub fn prepare_video() {
    #[cfg(target_os = "android")]
    android::prepare_video();
}

/// A folder of fonts for subtitles (libass), or none: on Android the system's Roboto copied once into the cache
/// (Latin with Turkish, Greek, Cyrillic), since mpv there has no font lookup of its own that finds them.
pub fn subtitle_fonts() -> Option<PathBuf> {
    if !cfg!(target_os = "android") {
        return None;
    }
    let dir = bridge().cache_dir().join("fonts");
    let font = dir.join("Roboto-Regular.ttf");
    if !font.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        let tmp = dir.join("Roboto-Regular.ttf.part");
        std::fs::copy("/system/fonts/Roboto-Regular.ttf", &tmp).ok()?;
        std::fs::rename(&tmp, &font).ok()?;
    }
    Some(dir)
}

pub fn bridge() -> &'static dyn Bridge {
    #[cfg(target_os = "android")]
    return android::bridge();
    #[cfg(not(target_os = "android"))]
    return desktop::bridge();
}

thread_local! {
    /// Told when the library (or the permission) changed: set by the app's root, called on the UI thread.
    static ON_CHANGE: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// An item Sergi shows, for Konrul's fling.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    Media(MediaItem),
    /// A file of Sergi's own (another app's photo opened here).
    File { path: PathBuf, mime: String },
}

thread_local! {
    /// What was last told to Konrul as shown (a screen over another puts it back as it closes).
    static SHOWN: RefCell<Vec<Shown>> = const { RefCell::new(Vec::new()) };
}

/// Tells Konrul what Sergi shows now (and keeps it: [`shown_now`]).
pub fn set_shown(shown: &[Shown]) {
    // (an encrypted item has no file to send)
    let shown = shown.iter().filter(|s| !matches!(s, Shown::Media(i) if crate::safe::is_sealed(i))).cloned().collect();
    SHOWN.with(|s| *s.borrow_mut() = shown);
    tell_shown();
}

/// Tells Konrul what is shown, or nothing while the hidden albums' lock is over it.
pub fn tell_shown() {
    if crate::vault::area() == crate::vault::Area::Locked {
        bridge().set_shown(&[]);
    } else {
        bridge().set_shown(&shown_now());
    }
}

/// What was last told to Konrul as shown.
pub fn shown_now() -> Vec<Shown> {
    SHOWN.with(|s| s.borrow().clone())
}

/// The rows the Kotlin side's `setShown` takes.
pub fn shown_rows(shown: &[Shown]) -> String {
    let clean = sergi_index::clean_field;
    shown
        .iter()
        .map(|s| match s {
            Shown::Media(i) => format!(
                "M\t{}\t{}\t{}\t{}\n",
                i.id,
                if i.kind == sergi_index::MediaKind::Video { 'V' } else { 'I' },
                clean(&i.mime),
                clean(i.path.rsplit('/').next().unwrap_or_default())
            ),
            Shown::File { path, mime } => format!(
                "F\t{}\t{}\t{}\n",
                clean(&path.to_string_lossy()),
                clean(mime),
                clean(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            ),
        })
        .collect()
}

/// Another app asked Sergi to show something.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenRequest {
    /// One of the library's items.
    Media(i64),
    /// A photo that isn't (copied into the cache).
    File { path: PathBuf, mime: String },
    /// A video, played at once: a path or `fdclose://N`, and its name.
    Video { source: String, title: String },
    /// Several photos that may not be in the library, paged through (the desktop's "Open with").
    Files(Vec<PathBuf>),
    /// A photo on its way: being copied from the app that opened it (its screen shows that it comes, not the photo
    /// before); `File` follows, or `Failed`.
    Coming,
    /// The photo on its way couldn't be read.
    Failed,
    /// A photo or video on another Konrul device, by its path there (Raf's files): shown as Sergi shows another
    /// device's pictures, SD first.
    Remote { device: String, item: crate::konrul::RemoteItem },
}

type OnOpen = Option<Box<dyn Fn(OpenRequest)>>;

thread_local! {
    static ON_OPEN: RefCell<OnOpen> = const { RefCell::new(None) };
    /// A request that came before the UI was there to take it.
    static PENDING_OPEN: RefCell<Option<OpenRequest>> = const { RefCell::new(None) };
}

pub fn set_on_open(f: impl Fn(OpenRequest) + 'static) {
    ON_OPEN.with(|c| *c.borrow_mut() = Some(Box::new(f)));
    if let Some(r) = PENDING_OPEN.with(|p| p.borrow_mut().take()) {
        deliver(r);
    }
}

/// The screen that took requests went (Android: its activity closed, the process stays): one coming now waits for
/// the next screen's [`set_on_open`].
pub fn clear_on_open() {
    ON_OPEN.with(|c| *c.borrow_mut() = None);
}

/// On the UI thread: another app asked to show `request` (Android's intents); closing what it shows leaves Sergi
/// ([`close_leaves`]).
pub fn open_from_outside(request: OpenRequest) {
    deliver(request);
    OUTSIDE.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Whether what was just closed was opened by another app, once: then Sergi is left (back to that app).
pub fn close_leaves() -> bool {
    OUTSIDE.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// What another app opened is on the screen.
static OUTSIDE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `request` shown as part of what is open now, whoever opened that (another device's video handed to the player:
/// closing it leaves Sergi if another app opened the video).
pub fn open_keeping_origin(request: OpenRequest) {
    deliver(request);
}

/// On the UI thread: `request` shown (Sergi's own, or from the command line).
pub fn open_requested(request: OpenRequest) {
    OUTSIDE.store(false, std::sync::atomic::Ordering::SeqCst);
    deliver(request);
}

fn deliver(request: OpenRequest) {
    let taken = ON_OPEN.with(|c| match c.borrow().as_ref() {
        Some(f) => {
            f(request.clone());
            true
        }
        None => false,
    });
    if !taken {
        PENDING_OPEN.with(|p| *p.borrow_mut() = Some(request));
    }
}

/// The request codes of a trash's and a delete's confirmation.
pub const REQUEST_TRASH: i32 = 102;
pub const REQUEST_DELETE: i32 = 103;

/// The request code of an overwrite's confirmation.
pub const REQUEST_OVERWRITE: i32 = 104;

/// The request code of deleting the originals of encrypted files ([`ask_delete`]).
pub const REQUEST_VAULT_DELETE: i32 = 107;

static DELETE_ANSWER: Mutex<Option<Sender<bool>>> = Mutex::new(None);

/// On a worker: asks the system to delete the items for good, and waits for the answer however long it takes (while
/// the question is open the originals may still go: nothing else may be decided about them).
pub fn ask_delete(items: &[MediaItem]) -> bool {
    let (tell, answer) = channel();
    *DELETE_ANSWER.lock().unwrap() = Some(tell);
    bridge().ask_delete(items);
    answer.recv().unwrap_or(false)
}

/// Told once whether the next library change's confirmation went through.
type AfterConfirmation = Box<dyn FnOnce(bool)>;

/// Told a confirmation's answer: its request code, whether it went through.
pub type OnRequestResult = Box<dyn Fn(i32, bool)>;

thread_local! {
    static ON_RESULT: RefCell<Option<OnRequestResult>> = const { RefCell::new(None) };
    static AFTER_CONFIRMATION: RefCell<Option<AfterConfirmation>> = const { RefCell::new(None) };
}

/// Items moved into an album, and copied into one: their answers' request codes.
pub const REQUEST_MOVE: i32 = 106;
pub const REQUEST_COPY: i32 = 107;

/// The request codes of a change to the library the system confirms: favorite, trash, delete, moving or copying
/// into an album.
const LIBRARY_CHANGES: [i32; 5] = [101, 102, 103, REQUEST_MOVE, REQUEST_COPY];

/// Runs `f` with the answer to the next confirmation of a change to the library (favorite, trash, delete, into an album; the
/// selection is cleared only once it went through); right away where nothing was asked.
pub fn after_confirmation(f: impl FnOnce(bool) + 'static) {
    // (Linux: only when Sergi itself asked)
    if cfg!(target_os = "android") || asked().is_some() {
        AFTER_CONFIRMATION.with(|a| *a.borrow_mut() = Some(Box::new(f)));
    } else {
        f(true);
    }
}

/// Told the answer to a confirmation the system asked (its request code, whether it went through).
pub fn set_on_request_result(f: Option<OnRequestResult>) {
    ON_RESULT.with(|c| *c.borrow_mut() = f);
}

/// On the UI thread: the system's confirmation `code` was answered.
pub fn request_result(code: i32, ok: bool) {
    if code == REQUEST_VAULT_DELETE {
        // (any thread; the library is read again by the job's end)
        if let Some(tell) = DELETE_ANSWER.lock().unwrap().take() {
            let _ = tell.send(ok);
        }
        return;
    }
    if LIBRARY_CHANGES.contains(&code)
        && let Some(f) = AFTER_CONFIRMATION.with(|a| a.borrow_mut().take())
    {
        f(ok);
    }
    ON_RESULT.with(|c| {
        if let Some(f) = c.borrow().as_ref() {
            f(code, ok)
        }
    });
    media_changed();
}

type OnTransfer = Option<Box<dyn Fn(String)>>;

thread_local! {
    static ON_TRANSFER: RefCell<OnTransfer> = const { RefCell::new(None) };
}

/// Told when a send through Konrul changed (its transfer id).
pub fn set_on_transfer_changed(f: impl Fn(String) + 'static) {
    ON_TRANSFER.with(|c| *c.borrow_mut() = Some(Box::new(f)));
}

/// On the UI thread: Konrul's transfer `id` changed.
pub fn transfer_changed(id: String) {
    ON_TRANSFER.with(|c| {
        if let Some(f) = c.borrow().as_ref() {
            f(id)
        }
    });
}

pub fn set_on_media_changed(f: impl Fn() + 'static) {
    ON_CHANGE.with(|c| *c.borrow_mut() = Some(Box::new(f)));
}

/// On the UI thread: the library changed.
pub fn media_changed() {
    ON_CHANGE.with(|c| {
        if let Some(f) = c.borrow().as_ref() {
            f()
        }
    });
}

/// The rows an action is given: `id\tI|V` a line.
pub fn action_rows(items: &[MediaItem]) -> String {
    items
        .iter()
        .map(|i| format!("{}\t{}\n", i.id, if i.kind == sergi_index::MediaKind::Video { 'V' } else { 'I' }))
        .collect()
}

#[cfg(test)]
mod outside_tests {
    use super::*;

    #[test]
    fn what_another_app_opened_leaves_sergi_once_closed() {
        let photo = || OpenRequest::File { path: PathBuf::from("/p/a.jpg"), mime: String::new() };
        open_from_outside(photo());
        assert!(close_leaves());
        assert!(!close_leaves());
        // (opened again, then something of Sergi's own opened over it: closing that stays)
        open_from_outside(photo());
        open_requested(photo());
        assert!(!close_leaves());
    }

    #[test]
    fn a_request_after_the_screen_went_waits_for_the_next_screen() {
        // (Android: Sergi's screen closed and opened again in the same process, a message coming in between)
        let photo = || OpenRequest::File { path: PathBuf::from("/p/b.jpg"), mime: String::new() };
        let first = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let f = first.clone();
        set_on_open(move |r| f.borrow_mut().push(r));
        clear_on_open();
        open_from_outside(photo());
        assert!(first.borrow().is_empty());
        let next = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let n = next.clone();
        set_on_open(move |r| n.borrow_mut().push(r));
        assert_eq!(*next.borrow(), vec![photo()]);
        clear_on_open();
        let _ = close_leaves();
    }
}
