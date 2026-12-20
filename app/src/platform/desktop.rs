//! Linux (and every build that isn't Android): the library is the photos and videos under the chosen folders, kept
//! between runs and read again only where files changed (`gallery_index::scan`); thumbnails decoded here; favourites
//! and the trash kept by Sergi itself (`linux_store`, `gallery_index::trash`). `$GALLERY_DIR` makes one folder the whole
//! library (development), `$GALLERY_MODELS` the models' folder.

use super::{Bridge, Permission};
use gallery_index::probe::hash_of;
use gallery_index::{MediaItem, MediaKind};
use std::fs::File;
use std::path::{Path, PathBuf};

struct Desktop;

/// The development vault: its key sealed by nothing (never for real files; see `vault_dir`).
fn dev_vault() -> bool {
    std::env::var_os("GALLERY_DEV_VAULT").is_some()
}

pub fn bridge() -> &'static dyn Bridge {
    static DESKTOP: Desktop = Desktop;
    &DESKTOP
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// `$XDG_<name>` if set, else `~/<fallback>` (the base directories: not the user's folders, which KompozR will give).
fn xdg_base(name: &str, fallback: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

/// The library's folders: `$GALLERY_DIR` alone if set, else the ones chosen in Settings, else ~/Pictures and ~/Videos.
pub fn roots() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("GALLERY_DIR") {
        return vec![PathBuf::from(dir)];
    }
    let chosen = crate::settings::get().folders;
    if !chosen.is_empty() {
        return chosen;
    }
    ["Pictures", "Videos"].iter().map(|d| home().join(d)).filter(|p| p.is_dir()).collect()
}

/// The trash on Sergi's own disk.
fn home_trash() -> PathBuf {
    bridge().data_dir().join("trash")
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// What a trash holds, as trashed items (expiring 30 days after they went).
fn trashed_items(trash_dir: &Path) -> Vec<MediaItem> {
    gallery_index::trash::list(trash_dir)
        .into_iter()
        .filter_map(|(file, original, at)| {
            let meta = std::fs::metadata(&file).ok()?;
            let folder = original.parent().unwrap_or(Path::new("/")).to_path_buf();
            let mut item = gallery_index::probe::item_of(&file, &meta, &folder)?;
            item.trashed = true;
            item.expires_ms = at + gallery_index::trash::KEEP_MS;
            Some(item)
        })
        .collect()
}

/// The videos' lengths, where their headers tell them (MP4, QuickTime, Matroska, WebM: read by KompozR, a little of
/// each file); the rest stay 0, shown without one. Kept ones already have theirs.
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
            .map(|t| gallery_index::media_from_rows(&t))
            .unwrap_or_default();
        let kept: Vec<MediaItem> = kept.into_iter().filter(|i| !i.trashed).collect();
        let mut items = gallery_index::scan::scan(&roots(), &kept);
        let favorites = super::linux_store::favorites(&self.data_dir());
        for i in &mut items {
            i.favorite = favorites.contains(&i.path);
        }
        let trash = home_trash();
        gallery_index::trash::purge(&trash, now_ms());
        if include_trashed {
            items.extend(trashed_items(&trash));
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
        let Ok(img) = gallery_edit::load_oriented(Path::new(&item.path)) else { return false };
        let small = gallery_edit::render(&img, &gallery_edit::EditStack::default(), Some(size));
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
        use gallery_index::trash::{self, Place};
        let home_bin = home_trash();
        if to_trash {
            let mode = crate::settings::get().trash_mode;
            let mut ask = Vec::new();
            // (an offline item's disk isn't there: nothing to move)
            for i in items.iter().filter(|i| !i.offline) {
                match trash::place_for(Path::new(&i.path), &home_bin, mode) {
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
            let fallback = roots().first().cloned().unwrap_or_else(|| home().join("Pictures")).join("Sergi");
            for i in items {
                if let Err(e) = trash::restore(Path::new(&i.path), &home_bin, &fallback) {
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
    fn airlink_status(&self) -> Option<gallery_index::airlink::AirLinkStatus> {
        crate::airlink::read_status()
    }
    fn send_to_device(&self, items: &[MediaItem], device: Option<&str>) {
        crate::airlink::send(items.iter().map(|i| i.path.clone()).collect(), device.map(String::from));
    }
    fn airlink_call(&self, line: &str) -> Option<String> {
        crate::airlink::socket_call(line)
    }
    fn set_shown(&self, _: &[super::Shown]) {}
    // Encryption waits for the system's keyring (Secret Service, through KompozR): nothing new is sealed. A vault a
    // development run left (its key kept as it was, sealed by nothing) is still read, so its files can be taken out.
    // `$GALLERY_DEV_VAULT` turns that development vault on, for the tests of the encrypted files (`tests/safe.rs`).
    fn has(&self, f: super::Feature) -> bool {
        match f {
            super::Feature::Encryption => dev_vault(),
            // (while AirLink runs: its socket is there)
            super::Feature::AirLink => crate::airlink::socket_path().exists(),
            _ => false,
        }
    }
    fn vault_dir(&self) -> Option<PathBuf> {
        let dir = self.data_dir().join("vault");
        (dev_vault() || dir.join("key.txt").exists()).then_some(dir)
    }
    fn wrap_key(&self, key: &[u8]) -> Option<Vec<u8>> {
        dev_vault().then(|| key.to_vec())
    }
    fn unwrap_key(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        self.vault_dir().map(|_| sealed.to_vec())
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
        let dir = if to_pictures { roots().first().cloned().unwrap_or_else(|| home().join("Pictures")).join("Sergi") } else { old.parent()?.to_path_buf() };
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(old.file_name()?);
        let f = File::options().read(true).write(true).create_new(true).open(&path).ok()?;
        Some((f, path.to_string_lossy().into()))
    }
    fn put_back_done(&self, place: &str, keep: bool) -> bool {
        keep || std::fs::remove_file(place).is_ok()
    }
    fn stream(&self, reader: gallery_vault::Reader) -> Option<std::os::fd::OwnedFd> {
        let path = self.vault_dir()?.join("playing.part");
        let mut f = File::options().read(true).write(true).create(true).truncate(true).open(&path).ok()?;
        std::fs::remove_file(&path).ok()?;
        reader.copy_to(&mut f).ok()?;
        std::io::Seek::rewind(&mut f).ok()?;
        Some(f.into())
    }
    fn airlink_transfer(&self, id: &str) -> Option<gallery_index::airlink::Transfer> {
        crate::airlink::read_transfer(id)
    }
    fn cancel_transfer(&self, id: &str) {
        let id = id.to_string();
        std::thread::spawn(move || crate::airlink::call("cancel", serde_json::json!({ "transfer_id": id })));
    }
    fn albums_root(&self) -> Option<PathBuf> {
        Some(roots().first().cloned().unwrap_or_else(|| home().join("Pictures")))
    }
    fn put_in_album(&self, items: &[MediaItem], dir: &Path, keep: bool) {
        // (an offline item's disk isn't there: nothing to move)
        let (mut favorite, mut gone) = (Vec::new(), Vec::new());
        for i in gallery_index::filing::to_file(items, dir).iter().filter(|i| !i.offline) {
            match gallery_index::filing::put_in(Path::new(&i.path), dir, keep) {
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
    fn overwrite(&self, src: &MediaItem, temp: &Path) {
        super::ask(super::Confirm::Overwrite { item: src.clone(), temp: temp.to_path_buf() });
    }
    fn open_external(&self, item: &MediaItem) {
        let _ = std::process::Command::new("xdg-open").arg(&item.path).spawn();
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
        std::env::var_os("GALLERY_MODELS").map(PathBuf::from).unwrap_or_else(|| self.data_dir().join("models"))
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

    #[test]
    fn encryption_is_not_offered_without_the_keyring() {
        let (_lock, _base) = super::super::test_env();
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
    fn linux_has_none_of_the_phone_features() {
        use super::super::Feature;
        let (_lock, _base) = super::super::test_env();
        for f in Feature::ALL.into_iter().filter(|f| *f != Feature::AirLink) {
            assert!(!Desktop.has(f), "{f:?}");
        }
        // (AirLink: while it runs, through its socket)
        assert_eq!(Desktop.has(Feature::AirLink), crate::airlink::socket_path().exists());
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
        let mut item = gallery_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &base.join("root")).unwrap();
        item.offline = true;
        bridge().trash(&[item], true);
        assert!(file.exists());
        assert!(super::super::asked().is_none());
        std::fs::remove_file(&file).unwrap();
    }
}
