//! Linux (and every build that isn't Android): the library is the photos and videos under the chosen folders, kept
//! between runs and read again only where files changed (`sergi_index::scan`); thumbnails decoded here; favourites
//! and the trash kept by Sergi itself (`linux_store`, `sergi_index::trash`). `$SERGI_DIR` makes one folder the whole
//! library (development), `$SERGI_MODELS` the models' folder.

use super::{Bridge, Permission};
use sergi_index::probe::hash_of;
use sergi_index::{MediaItem, MediaKind};
use kompoz::secrets::{SecretBackend, SecretCancel, secret_backend};
use sergi_vault::Key;
use std::fs::File;
use std::path::{Path, PathBuf};

struct Desktop;

/// The development vault: its key sealed by nothing (never for real files; see `vault_dir`).
fn dev_vault() -> bool {
    std::env::var_os("SERGI_DEV_VAULT").is_some()
}

/// What a master key sealed through the keyring starts with (a development vault's is the key itself).
const KEYRING_SEALED: &[u8] = b"keyring1";
/// The keyring's entry (in Sergi's service, its id): the key the master key is sealed with, as the phone's Keystore
/// keeps one. Neither it alone nor the vault's file alone opens anything.
const KEEPING_KEY: &str = "hidden albums";

/// A call to the system's keyring (KompozR's secret store, set as the platform starts: the Secret Service), made on
/// a worker as the store's calls must be; it may show the keyring's own prompt. None: no keyring, or it failed.
fn keyring<T: Send + 'static>(
    call: impl FnOnce(&dyn SecretBackend, &str, &SecretCancel) -> Result<T, kompoz::secrets::SecretStoreError> + Send + 'static,
) -> Option<T> {
    let backend = secret_backend()?;
    std::thread::spawn(move || call(&*backend, &backend.default_service(), &SecretCancel::new()).ok()).join().ok().flatten()
}

/// The keeping key from the keyring; a new one kept there if there is none and `make`.
fn keeping_key(make: bool) -> Option<Key> {
    match keyring(|b, service, cancel| b.get(service, KEEPING_KEY, cancel))? {
        Some(kept) => Key::try_from(kept).map_err(|mut v| v.fill(0)).ok(),
        None if make => {
            let key = sergi_vault::new_key().ok()?;
            let mut bytes = key.as_bytes().to_vec();
            keyring(move |b, service, cancel| {
                let kept = b.set(service, KEEPING_KEY, &bytes, cancel);
                bytes.fill(0);
                kept
            })?;
            Some(key)
        }
        None => None,
    }
}

pub fn bridge() -> &'static dyn Bridge {
    static DESKTOP: Desktop = Desktop;
    &DESKTOP
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// `$XDG_<name>` if set, else `~/<fallback>` (the base directories; the user's folders are [`user_folder`]'s).
fn xdg_base(name: &str, fallback: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

/// One of the user's folders as the desktop names it (XDG's user-dirs: `~/Resimler` in Turkish), else `~/<fallback>`.
fn user_folder(dir: kompoz::ui::user_dirs::UserDirectory, fallback: &str) -> PathBuf {
    kompoz::ui::user_dirs::user_directory_path(dir).unwrap_or_else(|| home().join(fallback))
}

/// The user's Pictures: where new albums are made and what is put back goes.
pub fn pictures_dir() -> PathBuf {
    user_folder(kompoz::ui::user_dirs::UserDirectory::Pictures, "Pictures")
}

/// The user's Pictures and Videos, those that are there: the library when none is chosen.
fn user_folders() -> Vec<PathBuf> {
    let videos = user_folder(kompoz::ui::user_dirs::UserDirectory::Videos, "Videos");
    let mut folders = vec![pictures_dir()];
    if !folders.contains(&videos) {
        folders.push(videos);
    }
    folders.into_iter().filter(|p| p.is_dir()).collect()
}

/// The library's folders: `$SERGI_DIR` alone if set, else the ones chosen in Settings, else the user's Pictures and
/// Videos.
pub fn roots() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("SERGI_DIR") {
        return vec![PathBuf::from(dir)];
    }
    let chosen = crate::settings::get().folders;
    if !chosen.is_empty() {
        return chosen;
    }
    user_folders()
}

/// Whether a burst of a watched folder's events changes the library: a photo or a video came, went or was renamed, a
/// folder (no extension: what was in it went with it), or events were lost. A file being written (`.part`) or any
/// other file doesn't.
pub fn changes_the_library(events: &[kompoz::folder_watch::FolderEvent]) -> bool {
    use kompoz::folder_watch::FolderEvent;
    let counts = |p: &Path| sergi_index::probe::kind_of(p).is_some() || p.extension().is_none();
    events.iter().any(|e| match e {
        FolderEvent::Overflowed => true,
        FolderEvent::Renamed { from, to } => counts(from) || counts(to),
        FolderEvent::Created(p) | FolderEvent::Removed(p) | FolderEvent::Modified(p) => counts(p),
    })
}

/// The library's folders watched while it is composed: a change in them reads the library again (a new photo shows
/// up without a restart), as does a disk plugged in or taken out (its items come back, or go offline).
#[kompoz::prelude::kompozable]
pub fn LibraryWatch() {
    use kompoz::prelude::*;
    for root in roots() {
        key(&root.clone(), || {
            FolderWatchEffect(
                root.clone(),
                recursive = true,
                debounce_ms = 500,
                on_error = |e: FolderWatchError| super::log(&format!("watching the library: {e}")),
                on_events = |events: Vec<FolderEvent>| {
                    if changes_the_library(&events) {
                        super::media_changed();
                    }
                },
            );
        });
    }
    StorageVolumeChangeHandler(|_| super::media_changed());
}

/// Sergi launched again while it runs (a file opened with it from the file manager): the new launch's files open
/// here (relative to where it was started), and the window comes to the front (KompozR's single instance).
#[kompoz::prelude::kompozable]
pub fn SecondLaunches() {
    use kompoz::prelude::*;
    SecondInstanceHandler(on_second_instance = |launch: SecondInstance| {
        let args = launch.args.get(1..).unwrap_or_default();
        if let Some(request) = super::open_request_of(args, std::path::Path::new(&launch.cwd)) {
            super::open_requested(request);
        }
    });
}

/// Whether KompozR's transformer exports here (an encoder of the system's starts). Its first answer tries the
/// system's encoders: asked once, on a worker as Sergi starts ([`super::warm_up`]), then kept.
pub fn can_export() -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CAN.get_or_init(kompoz::media_transformer::Transformer::is_supported)
}

/// The trash on Sergi's own disk.
fn home_trash() -> PathBuf {
    bridge().data_dir().join("trash")
}

/// Whether a volume is one of the computer's own disks (not a USB disk, a card, a share or a disc).
fn is_internal(v: &kompoz::storage_volumes::StorageVolume) -> bool {
    v.kind == kompoz::storage_volumes::StorageVolumeKind::Internal && !v.is_removable && v.is_mounted()
}

/// The disk `path` is on, as KompozR's storage volumes tell it (none: not known).
fn disk_of(path: &Path) -> Option<sergi_index::trash::Disk> {
    let v = kompoz::storage_volumes::StorageManager::default().storage_volume_of(path.to_str()?)?;
    Some(sergi_index::trash::Disk { mount: PathBuf::from(v.directory.as_ref()?), internal: is_internal(&v) })
}

/// Every trash Sergi keeps: its own, and the one at the top of each internal disk that has one.
fn trashes() -> Vec<PathBuf> {
    let mut all = vec![home_trash()];
    for v in kompoz::storage_volumes::StorageManager::default().storage_volumes().iter().filter(|v| is_internal(v)) {
        let Some(dir) = &v.directory else { continue };
        let trash = Path::new(dir).join(sergi_index::trash::DISK_TRASH);
        if trash.is_dir() && !all.contains(&trash) {
            all.push(trash);
        }
    }
    all
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// What a trash holds, as trashed items (expiring 30 days after they went).
fn trashed_items(trash_dir: &Path) -> Vec<MediaItem> {
    sergi_index::trash::list(trash_dir)
        .into_iter()
        .filter_map(|(file, original, at)| {
            let meta = std::fs::metadata(&file).ok()?;
            let folder = original.parent().unwrap_or(Path::new("/")).to_path_buf();
            let mut item = sergi_index::probe::item_of(&file, &meta, &folder)?;
            item.trashed = true;
            item.expires_ms = at + sergi_index::trash::KEEP_MS;
            Some(item)
        })
        .collect()
}

/// The videos' lengths, where their headers tell them (MP4, QuickTime, Matroska, WebM, MPEG-TS, AVI, FLV, ASF: read by
/// KompozR, a little of each file); the rest stay 0, shown without one. Kept ones already have theirs.
fn fill_lengths(items: &mut [MediaItem]) {
    use kompoz::media_engine::probe::{ProbeOutcome, probe_uri};
    for i in items.iter_mut().filter(|i| i.kind == MediaKind::Video && i.duration_ms == 0) {
        if let ProbeOutcome::Known(m) = probe_uri(&i.path, &Default::default()) {
            i.duration_ms = m.duration_ms.unwrap_or(0).max(0) as u64;
        }
    }
}

impl Bridge for Desktop {
    fn query_media(&self, include_trashed: bool) -> Vec<MediaItem> {
        let kept = std::fs::read_to_string(self.cache_dir().join("library.tsv"))
            .map(|t| sergi_index::media_from_rows(&t))
            .unwrap_or_default();
        let kept: Vec<MediaItem> = kept.into_iter().filter(|i| !i.trashed).collect();
        let mut items = sergi_index::scan::scan(&roots(), &kept);
        let favorites = super::linux_store::favorites(&self.data_dir());
        for i in &mut items {
            i.favorite = favorites.contains(&i.path);
        }
        for trash in trashes() {
            sergi_index::trash::purge(&trash, now_ms());
            if include_trashed {
                items.extend(trashed_items(&trash));
            }
        }
        fill_lengths(&mut items);
        items
    }
    fn permission(&self) -> Permission {
        Permission::Full
    }
    fn request_permission(&self) {}
    fn thumbnail(&self, item: &MediaItem, size: u32, out: &Path) -> bool {
        // (a video: false, the thumbnails' own fallback (mpv) makes it)
        if item.kind != MediaKind::Image {
            return false;
        }
        let Ok(img) = sergi_edit::load_oriented(Path::new(&item.path)) else { return false };
        let small = sergi_edit::render(&img, &sergi_edit::EditStack::default(), Some(size));
        let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
        let Ok(file) = File::create(out) else { return false };
        image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 85).encode_image(&rgb).is_ok()
    }
    fn share(&self, _: &[MediaItem]) {}
    fn set_favorite(&self, items: &[MediaItem], favorite: bool) {
        let paths: Vec<String> = items.iter().map(|i| i.path.clone()).collect();
        super::linux_store::set(&self.data_dir(), &paths, favorite);
        super::media_changed();
    }
    fn trash(&self, items: &[MediaItem], to_trash: bool) {
        use sergi_index::trash::{self, Place};
        let home_bin = home_trash();
        if to_trash {
            let mode = crate::settings::get().trash_mode;
            let mut ask = Vec::new();
            // (an offline item's disk isn't there: nothing to move)
            for i in items.iter().filter(|i| !i.offline) {
                let file = Path::new(&i.path);
                match trash::place_for(file, &home_bin, mode, disk_of(file).as_ref()) {
                    Place::Into(dir) => {
                        if let Err(e) = trash::put(Path::new(&i.path), &dir, now_ms()) {
                            super::log(&format!("trashing {}: {e}", i.path));
                        }
                    }
                    Place::AskDelete => ask.push(i.clone()),
                }
            }
            if !ask.is_empty() {
                super::ask(super::Confirm::DeleteForever(ask));
            }
        } else {
            let fallback = roots().first().cloned().unwrap_or_else(pictures_dir).join("Sergi");
            for i in items {
                let entry = Path::new(&i.path);
                let bin = trash::trash_of(entry).unwrap_or_else(|| home_bin.clone());
                if let Err(e) = trash::restore(entry, &bin, &fallback) {
                    super::log(&format!("restoring {}: {e}", i.path));
                }
            }
        }
        super::media_changed();
    }
    fn delete_forever(&self, items: &[MediaItem]) {
        super::ask(super::Confirm::DeleteForever(items.to_vec()));
    }
    fn share_opened(&self) {}
    fn konrul_status(&self) -> Option<sergi_index::konrul::KonrulStatus> {
        crate::konrul::read_status()
    }
    fn send_to_device(&self, items: &[MediaItem], device: Option<&str>) {
        crate::konrul::send(items.iter().map(|i| i.path.clone()).collect(), device.map(String::from));
    }
    fn konrul_call(&self, line: &str) -> Option<String> {
        crate::konrul::socket_call(line)
    }
    fn set_shown(&self, _: &[super::Shown]) {}
    // Encryption where the system has a keyring (the Secret Service, through KompozR): the master key sealed with a key
    // the keyring keeps, as the phone's Keystore does. A vault a development run left (its key kept as it was, sealed
    // by nothing) is still read. `$SERGI_DEV_VAULT` turns that development vault on, for the tests of the encrypted
    // files (`tests/safe.rs`).
    fn has(&self, f: super::Feature) -> bool {
        match f {
            super::Feature::Encryption => dev_vault() || secret_backend().is_some(),
            // (while Konrul runs: its socket is there)
            super::Feature::Konrul => crate::konrul::socket_path().exists(),
            // (KompozR's mpv draws in the window, where libmpv is installed)
            super::Feature::MpvPicture => kompoz::mpv::is_mpv_available(),
            // (the video editor saves through KompozR's transformer: where the platform can export)
            super::Feature::VideoEditing => can_export(),
            // (the desktop's file manager, over D-Bus or xdg-open: KompozR's shell)
            super::Feature::ShowInFolder => true,
            _ => false,
        }
    }
    fn vault_dir(&self) -> Option<PathBuf> {
        let dir = self.data_dir().join("vault");
        (dev_vault() || secret_backend().is_some() || dir.join("key.txt").exists()).then_some(dir)
    }
    fn wrap_key(&self, key: &[u8]) -> Option<Vec<u8>> {
        if dev_vault() {
            return Some(key.to_vec());
        }
        let key = Key::try_from(key.to_vec()).map_err(|mut v| v.fill(0)).ok()?;
        Some([KEYRING_SEALED, &sergi_vault::seal_with_key(&key, &keeping_key(true)?)?].concat())
    }
    fn unwrap_key(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        match sealed.strip_prefix(KEYRING_SEALED) {
            Some(sealed) => Some(sergi_vault::open_with_key(sealed, &keeping_key(false)?)?.as_bytes().to_vec()),
            // (a development vault's)
            None => (dev_vault() || self.data_dir().join("vault").join("key.txt").exists()).then(|| sealed.to_vec()),
        }
    }
    fn free_space(&self) -> u64 {
        u64::MAX
    }
    fn original(&self, item: &MediaItem) -> super::Original {
        match File::open(&item.path) {
            Ok(f) => super::Original::There(f),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => super::Original::Gone,
            Err(_) => super::Original::Unknown,
        }
    }
    fn ask_delete(&self, items: &[MediaItem]) {
        let ok = items.iter().all(|i| std::fs::remove_file(&i.path).is_ok());
        super::request_result(super::REQUEST_VAULT_DELETE, ok);
    }
    fn put_back(&self, item: &MediaItem, to_pictures: bool) -> Option<(File, String)> {
        let old = Path::new(&item.path);
        let dir = if to_pictures { roots().first().cloned().unwrap_or_else(pictures_dir).join("Sergi") } else { old.parent()?.to_path_buf() };
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(old.file_name()?);
        let f = File::options().read(true).write(true).create_new(true).open(&path).ok()?;
        Some((f, path.to_string_lossy().into()))
    }
    fn put_back_done(&self, place: &str, keep: bool) -> bool {
        keep || std::fs::remove_file(place).is_ok()
    }
    fn stream(&self, reader: sergi_vault::Reader) -> Option<std::os::fd::OwnedFd> {
        let path = self.vault_dir()?.join("playing.part");
        let mut f = File::options().read(true).write(true).create(true).truncate(true).open(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        reader.copy_to(&mut f).ok()?;
        std::io::Seek::rewind(&mut f).ok()?;
        Some(f.into())
    }
    fn konrul_transfer(&self, id: &str) -> Option<sergi_index::konrul::Transfer> {
        crate::konrul::read_transfer(id)
    }
    fn cancel_transfer(&self, id: &str) {
        let id = id.to_string();
        std::thread::spawn(move || crate::konrul::call("cancel", crate::konrul::params(|p| _ = p.put("transfer_id", id))));
    }
    fn albums_root(&self) -> Option<PathBuf> {
        Some(roots().first().cloned().unwrap_or_else(pictures_dir))
    }
    fn put_in_album(&self, items: &[MediaItem], dir: &Path, keep: bool) {
        // (an offline item's disk isn't there: nothing to move)
        let (mut favorite, mut gone) = (Vec::new(), Vec::new());
        for i in sergi_index::filing::to_file(items, dir).iter().filter(|i| !i.offline) {
            match sergi_index::filing::put_in(Path::new(&i.path), dir, keep) {
                Ok(to) if i.favorite => {
                    // (favourites are kept by path: the new file is one too, the moved one's old path isn't)
                    favorite.push(to.to_string_lossy().into_owned());
                    if !keep {
                        gone.push(i.path.clone());
                    }
                }
                Ok(_) => {}
                Err(e) => super::log(&format!("into {}: {}: {e}", dir.display(), i.path)),
            }
        }
        super::linux_store::set(&self.data_dir(), &favorite, true);
        super::linux_store::set(&self.data_dir(), &gone, false);
        super::media_changed();
    }
    fn save_copy(&self, src: &MediaItem, temp: &Path, name: &str) -> Option<i64> {
        let out = Path::new(&src.path).with_file_name(name);
        std::fs::copy(temp, &out).ok()?;
        Some(hash_of(&out))
    }
    // (beside its source, at its time: a video's time is its file's; a file of that name already there is kept)
    fn insert_video(&self, file: &Path, source: &MediaItem, name: &str) -> Option<i64> {
        let out = Path::new(&source.path).with_file_name(name);
        let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(&out).ok()?;
        let copied = std::io::copy(&mut File::open(file).ok()?, &mut to);
        let at = if source.taken_ms > 0 { source.taken_ms } else { source.modified_ms };
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_millis(at.max(0) as u64);
        if copied.is_err() || to.set_modified(time).is_err() {
            drop(to);
            let _ = std::fs::remove_file(&out);
            return None;
        }
        Some(hash_of(&out))
    }
    fn overwrite(&self, src: &MediaItem, temp: &Path) {
        super::ask(super::Confirm::Overwrite { item: src.clone(), temp: temp.to_path_buf() });
    }
    fn open_external(&self, item: &MediaItem) {
        let _ = std::process::Command::new("xdg-open").arg(&item.path).spawn();
    }
    fn open_link(&self, target: &str) {
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
    fn download(&self, url: &str, to: &Path) -> bool {
        // (development: curl, going on from what is there)
        std::process::Command::new("curl")
            .args(["-sSL", "--fail", "-C", "-", "-o"])
            .arg(to)
            .arg(url)
            .status()
            .is_ok_and(|s| s.success())
    }
    fn models_dir(&self) -> PathBuf {
        std::env::var_os("SERGI_MODELS").map(PathBuf::from).unwrap_or_else(|| self.data_dir().join("models"))
    }
    fn cache_dir(&self) -> PathBuf {
        xdg_base("XDG_CACHE_HOME", ".cache").join("sergi")
    }
    fn data_dir(&self) -> PathBuf {
        xdg_base("XDG_DATA_HOME", ".local/share").join("sergi")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kompoz::secrets::{MemorySecretBackend, set_secret_backend};
    use std::sync::Arc;

    /// The keyring the platform would have set as it started: a test's own, or none.
    fn keyring(on: bool) -> Option<Arc<MemorySecretBackend>> {
        let memory = on.then(|| Arc::new(MemorySecretBackend::new().with_default_service("com.plyg.sergi")));
        set_secret_backend(memory.clone().map(|m| m as _));
        memory
    }

    #[test]
    fn the_keyring_seals_the_key_with_one_it_keeps() {
        let (_lock, _base) = super::super::test_env();
        let b = bridge();
        let _ = std::fs::remove_dir_all(b.data_dir().join("vault"));
        let memory = keyring(true).unwrap();
        assert!(b.has(super::super::Feature::Encryption));
        assert_eq!(b.vault_dir(), Some(b.data_dir().join("vault")));

        let key = b"0123456789abcdef0123456789abcdef";
        let sealed = b.wrap_key(key).unwrap();
        assert!(!sealed.windows(key.len()).any(|w| w == key), "the key isn't in what is kept");
        assert_eq!(memory.len(), 1, "one keeping key, in the keyring");
        assert_eq!(b.unwrap_key(&sealed), Some(key.to_vec()));
        // (sealed again: the same keeping key)
        let again = b.wrap_key(key).unwrap();
        assert_ne!(again, sealed);
        assert_eq!(memory.len(), 1);
        assert_eq!(b.unwrap_key(&sealed), Some(key.to_vec()));

        // (the keyring's entry gone: nothing opens it)
        keyring(true);
        assert_eq!(b.unwrap_key(&sealed), None);
        keyring(false);
        assert_eq!(b.unwrap_key(&sealed), None);
    }

    /// The Secret Service itself (a keyring of its own: `dbus-run-session`, `gnome-keyring-daemon --unlock`, a HOME
    /// of its own), run by hand: `cargo test -p sergi --lib real_keyring -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_keyring_seals_and_opens_the_key() {
        let (_lock, _base) = super::super::test_env();
        kompoz::secrets::linux::install();
        let b = bridge();
        let key = b"0123456789abcdef0123456789abcdef";
        let sealed = b.wrap_key(key).expect("sealed through the Secret Service");
        assert_eq!(b.unwrap_key(&sealed), Some(key.to_vec()));
        assert!(super::keyring(|b, service, cancel| b.delete(service, KEEPING_KEY, cancel)).unwrap());
        assert_eq!(b.unwrap_key(&sealed), None);
    }

    #[test]
    fn encryption_is_not_offered_without_the_keyring() {
        let (_lock, _base) = super::super::test_env();
        keyring(false);
        let b = bridge();
        // (the environment is shared: no vault another test left)
        let _ = std::fs::remove_dir_all(b.data_dir().join("vault"));
        assert!(b.vault_dir().is_none());
        assert!(b.wrap_key(b"0123456789abcdef0123456789abcdef").is_none());
        assert!(!crate::safe::offered());
    }

    #[test]
    fn existing_vault_is_still_read() {
        // (a development vault from before: its key sealed by nothing, kept so its files can be taken out)
        let (_lock, _base) = super::super::test_env();
        keyring(false);
        let b = bridge();
        let dir = b.data_dir().join("vault");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("key.txt"), "phone=00\ncode=00\n").unwrap();
        assert_eq!(b.vault_dir(), Some(dir));
        assert_eq!(b.unwrap_key(b"key"), Some(b"key".to_vec()));
        // (nothing new sealed, nothing offered)
        assert!(b.wrap_key(b"key").is_none());
        assert!(!crate::safe::offered());
        std::fs::remove_dir_all(b.data_dir().join("vault")).unwrap();
    }

    #[test]
    fn the_library_defaults_to_the_users_own_pictures_and_videos() {
        let (_lock, base) = super::super::test_env();
        let (config, pictures, videos) = (base.join("config"), base.join("Resimler"), base.join("Videolar"));
        for d in [&config, &pictures, &videos] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(
            config.join("user-dirs.dirs"),
            format!("XDG_PICTURES_DIR=\"{}\"\nXDG_VIDEOS_DIR=\"{}\"\n", pictures.display(), videos.display()),
        )
        .unwrap();
        let old = std::env::var_os("XDG_CONFIG_HOME");
        // (SAFETY: under the tests' lock)
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &config) };
        let folders = user_folders();
        let pictures_now = pictures_dir();
        std::fs::remove_dir_all(&videos).unwrap();
        let without_videos = user_folders();
        unsafe {
            match old {
                Some(v) => std::env::set_var("XDG_CONFIG_HOME", v),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
        assert_eq!(folders, vec![pictures.clone(), videos]);
        assert_eq!(pictures_now, pictures);
        // (a folder that isn't there isn't the library's)
        assert_eq!(without_videos, vec![pictures]);
    }

    /// The platform's disks as a test says: `dir`, internal or on USB.
    fn disk(dir: &Path, internal: bool) {
        use kompoz::storage_volumes::*;
        let volume = StorageVolume {
            id: dir.display().to_string(),
            uuid: None,
            description: "Data".into(),
            directory: Some(dir.display().to_string()),
            is_primary: false,
            is_removable: !internal,
            is_emulated: false,
            state: StorageVolumeState::Mounted,
            kind: if internal { StorageVolumeKind::Internal } else { StorageVolumeKind::Usb },
            file_system: "ext4".into(),
            total_bytes: 0,
            free_bytes: 0,
        };
        set_storage_volumes_backend(Some(std::sync::Arc::new(FakeStorageVolumes::new(vec![volume]))));
    }

    /// A folder on another disk than the tests' temp folder (the build's, where /tmp is a tmpfs); none if it isn't.
    fn other_disk(base: &Path) -> Option<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/sergi-disk-test")).join(std::process::id().to_string());
        std::fs::create_dir_all(&dir).ok()?;
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        if dev(&dir) == dev(base) {
            let _ = std::fs::remove_dir_all(&dir);
            return None;
        }
        Some(std::fs::canonicalize(dir).ok()?)
    }

    #[test]
    fn another_internal_disk_trashes_into_its_own_trash() {
        let (_lock, base) = super::super::test_env();
        let Some(other) = other_disk(&base) else { return eprintln!("skipped: no other disk") };
        disk(&other, true);
        let file = other.join("P/a.jpg");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "a").unwrap();
        let item = sergi_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &other.join("P")).unwrap();
        let b = bridge();
        b.trash(&[item], true);
        let trashed: Vec<MediaItem> = b.query_media(true).into_iter().filter(|i| i.trashed).collect();
        let result = (file.exists(), super::super::asked().is_none(), trashed.clone());
        if !trashed.is_empty() {
            b.trash(&trashed, false);
        }
        let back = file.exists();
        kompoz::storage_volumes::set_storage_volumes_backend(None);
        let _ = std::fs::remove_dir_all(&other);
        assert!(!result.0, "moved out of its folder");
        assert!(result.1, "nothing asked");
        assert_eq!(result.2.len(), 1);
        assert!(result.2[0].path.starts_with(other.join(".sergi-trash/files").to_str().unwrap()), "{}", result.2[0].path);
        assert!(back, "restored where it was");
    }

    #[test]
    fn a_usb_disks_file_is_deleted_for_good_after_asking() {
        let (_lock, base) = super::super::test_env();
        let Some(other) = other_disk(&base) else { return eprintln!("skipped: no other disk") };
        disk(&other, false);
        let file = other.join("a.jpg");
        std::fs::write(&file, "a").unwrap();
        let item = sergi_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &other).unwrap();
        bridge().trash(&[item], true);
        let asked = matches!(super::super::asked(), Some(super::super::Confirm::DeleteForever(ref v)) if v.len() == 1);
        super::super::answer(false);
        let still = file.exists();
        kompoz::storage_volumes::set_storage_volumes_backend(None);
        let _ = std::fs::remove_dir_all(&other);
        assert!(asked);
        assert!(still, "nothing deleted without a yes");
    }

    #[test]
    fn photos_videos_and_folders_change_the_library_other_files_dont() {
        use kompoz::folder_watch::FolderEvent;
        let p = |s: &str| PathBuf::from(s);
        assert!(changes_the_library(&[FolderEvent::Created(p("/P/a.jpg"))]));
        assert!(changes_the_library(&[FolderEvent::Removed(p("/P/b.MP4"))]));
        assert!(changes_the_library(&[FolderEvent::Renamed { from: p("/P/x.part"), to: p("/P/c.heic") }]));
        assert!(changes_the_library(&[FolderEvent::Renamed { from: p("/P/d.png"), to: p("/P/d.txt") }]));
        // (a folder: what was in it came or went with it)
        assert!(changes_the_library(&[FolderEvent::Removed(p("/P/Holiday"))]));
        assert!(changes_the_library(&[FolderEvent::Overflowed]));
        assert!(!changes_the_library(&[FolderEvent::Modified(p("/P/notes.txt")), FolderEvent::Created(p("/P/.a.jpg.part"))]));
        assert!(!changes_the_library(&[]));
    }

    #[test]
    fn avi_and_mpeg_ts_videos_have_their_lengths() {
        let data = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data"));
        let mut items: Vec<MediaItem> = ["red-second-and-a-half.avi", "blue-second-and-a-half.ts"]
            .iter()
            .map(|name| {
                let file = data.join(name);
                sergi_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), data).unwrap()
            })
            .collect();
        fill_lengths(&mut items);
        for i in &items {
            assert!((1400..=1600).contains(&i.duration_ms), "{}: {} ms", i.path, i.duration_ms);
        }
    }

    #[test]
    fn linux_has_none_of_the_phone_features() {
        use super::super::Feature;
        let (_lock, _base) = super::super::test_env();
        keyring(false);
        let desktop_ones = [Feature::Konrul, Feature::MpvPicture, Feature::VideoEditing, Feature::ShowInFolder];
        for f in Feature::ALL.into_iter().filter(|f| !desktop_ones.contains(f)) {
            assert!(!Desktop.has(f), "{f:?}");
        }
        // (Konrul: while it runs, through its socket)
        assert_eq!(Desktop.has(Feature::Konrul), crate::konrul::socket_path().exists());
        // (mpv's picture in the window: where libmpv is there)
        assert_eq!(Desktop.has(Feature::MpvPicture), kompoz::mpv::is_mpv_available());
        // (the video editor: where KompozR's transformer can export)
        assert_eq!(Desktop.has(Feature::VideoEditing), kompoz::media_transformer::Transformer::is_supported());
        // (the files in the file manager)
        assert!(Desktop.has(Feature::ShowInFolder));
    }

    #[test]
    fn an_exported_video_goes_beside_its_source_at_its_time() {
        let (_lock, base) = super::super::test_env();
        let dir = base.join("root").join("trip");
        std::fs::create_dir_all(&dir).unwrap();
        let source_path = dir.join("clip.avi");
        std::fs::write(&source_path, b"source").unwrap();
        let mut source = sergi_index::probe::item_of(&source_path, &std::fs::metadata(&source_path).unwrap(), &dir).unwrap();
        source.modified_ms = 1_600_000_000_000;
        let exported = base.join("exported.mp4");
        std::fs::write(&exported, b"edited").unwrap();

        let id = Desktop.insert_video(&exported, &source, "clip_edit.mp4").expect("put beside it");
        let out = dir.join("clip_edit.mp4");
        assert_eq!(std::fs::read(&out).unwrap(), b"edited");
        assert_eq!(id, hash_of(&out));
        // (sorted next to its source: a video's time is its file's)
        let item = sergi_index::probe::item_of(&out, &std::fs::metadata(&out).unwrap(), &dir).unwrap();
        assert_eq!(item.modified_ms, 1_600_000_000_000);
        // (a file of that name already there is left alone)
        std::fs::write(&exported, b"again").unwrap();
        assert_eq!(Desktop.insert_video(&exported, &source, "clip_edit.mp4"), None);
        assert_eq!(std::fs::read(&out).unwrap(), b"edited");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn trash_and_restore_through_the_bridge() {
        let (_lock, base) = super::super::test_env();
        let root = base.join("root");
        let file = root.join("a.jpg");
        std::fs::write(&file, "a").unwrap();
        let b = bridge();
        let items: Vec<MediaItem> = b.query_media(false).into_iter().filter(|i| i.path.ends_with("a.jpg")).collect();
        assert_eq!(items.len(), 1);
        b.trash(&items, true);
        assert!(!file.exists());
        assert!(super::super::asked().is_none());
        let trashed: Vec<MediaItem> = b.query_media(true).into_iter().filter(|i| i.trashed).collect();
        assert_eq!(trashed.len(), 1);
        assert!(trashed[0].path.starts_with(base.join("data/sergi/trash/files").to_str().unwrap()));
        assert!(b.query_media(false).iter().all(|i| !i.path.ends_with("a.jpg")));
        b.trash(&trashed, false);
        assert!(file.exists());
        assert!(b.query_media(true).iter().all(|i| !i.trashed));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_video_has_its_length() {
        let (_lock, base) = super::super::test_env();
        let file = base.join("root/clip.mkv");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/plyg-mpv/tests/data/clip.mkv"), &file).unwrap();
        // (one the header doesn't tell: none, never a wrong one)
        let avi = base.join("root/old.avi");
        std::fs::write(&avi, "RIFF").unwrap();
        let items = bridge().query_media(false);
        let length = |name: &str| items.iter().find(|i| i.path.ends_with(name)).unwrap().duration_ms;
        let (clip, old) = (length("clip.mkv"), length("old.avi"));
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_file(&avi).unwrap();
        assert!((2000..2100).contains(&clip), "{clip}");
        assert_eq!(old, 0);
    }

    #[test]
    fn offline_items_are_not_trashed() {
        let (_lock, base) = super::super::test_env();
        let file = base.join("root/off.jpg");
        std::fs::write(&file, "a").unwrap();
        let mut item = sergi_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &base.join("root")).unwrap();
        item.offline = true;
        bridge().trash(&[item], true);
        assert!(file.exists());
        assert!(super::super::asked().is_none());
        std::fs::remove_file(&file).unwrap();
    }
}
