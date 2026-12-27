//! Drag and drop between Sergi and other apps. Photos and videos are dragged out of the grid as files (paths on a
//! desktop, MediaStore's content URIs on Android), the whole selection when the dragged one is in it; never one of a
//! hidden album, the locked album, an encrypted one, one in the trash or one on a disk that isn't there. Photos and
//! videos dropped on Sergi are copied into the library: into the album open at the time (one of the user's own), else
//! into Pictures/Sergi; other files are left out, and a name already taken there gets a number.

use sergi_index::{MediaItem, MediaKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The kinds of file taken when dropped (by their extension).
const PHOTOS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "avif", "bmp", "tif", "tiff", "dng", "jxl"];
const VIDEOS: &[&str] = &["mp4", "m4v", "mov", "mkv", "webm", "avi", "3gp", "ts", "mts", "m2ts", "mpg", "mpeg", "wmv"];

/// Whether an item may leave Sergi by a drag: not in a hidden album (`hidden`: their folders' ids), not locked, not
/// encrypted (`sealed`), not in the trash, not on a missing disk.
pub fn may_leave(item: &MediaItem, hidden: &[i64], locked: bool, sealed: bool) -> bool {
    !item.trashed && !item.offline && !locked && !sealed && !hidden.contains(&item.bucket_id)
}

/// What a drag from `item` carries: the selection (`chosen`) when the item is in it, else the item; only those
/// `may` lets leave (none left: no drag).
pub fn carried(item: &MediaItem, chosen: &[MediaItem], may: impl Fn(&MediaItem) -> bool) -> Vec<MediaItem> {
    let all: Vec<MediaItem> =
        if chosen.iter().any(|c| c.id == item.id) { chosen.to_vec() } else { vec![item.clone()] };
    all.into_iter().filter(|i| may(i)).collect()
}

/// Whether a dropped file is a photo or a video (by its name's extension).
pub fn is_media_name(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else { return false };
    let ext = ext.to_ascii_lowercase();
    PHOTOS.contains(&ext.as_str()) || VIDEOS.contains(&ext.as_str())
}

/// Where a file named `name` goes in `dir`: its own name, else "name (2).ext", "name (3).ext", … the first not taken.
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).expect("a free name")
}

/// Copies the photos and videos among `files` into `dir` (made if missing), each under a free name: how many went.
/// Blocks: call it on a worker.
pub fn copy_into(files: &[PathBuf], dir: &Path) -> usize {
    if std::fs::create_dir_all(dir).is_err() {
        return 0;
    }
    files
        .iter()
        .filter(|f| f.is_file())
        .filter_map(|f| f.file_name().and_then(|n| n.to_str()).map(|n| (f, n.to_string())))
        .filter(|(_, n)| is_media_name(n))
        .filter(|(f, n)| std::fs::copy(f, free_path(dir, n)).is_ok())
        .count()
}

/// Where dropped files go: the album open (its folder), else Pictures/Sergi (`default`).
pub fn destination(album: Option<PathBuf>, default: PathBuf) -> PathBuf {
    album.unwrap_or(default)
}

/// Where photos and videos dropped on a screen go: the album `bucket` shown (its folder), unless it is hidden or
/// the locked album; else Pictures/Sergi.
pub fn drop_folder(items: &[MediaItem], bucket: Option<i64>) -> PathBuf {
    let hidden = crate::settings::get().hidden;
    let album = bucket
        .filter(|b| !hidden.contains(b) && *b != crate::locked::BUCKET)
        .and_then(|b| sergi_index::filing::album_dir(items, b));
    destination(album, crate::remote::save_dir())
}

/// An item's address for another app: MediaStore's content URI on Android, its path elsewhere.
pub fn address(item: &MediaItem, android: bool) -> String {
    if !android {
        return item.path.clone();
    }
    let kind = if item.kind == MediaKind::Video { "video" } else { "images" };
    format!("content://media/external/{kind}/media/{}", item.id)
}

/// What a drag from the grid's `item` gives another app (the selection `chosen` when the item is in it): the files,
/// or none when none of them may leave. Sergi's own drag is marked as under way until it ends.
pub fn transfer(item: &MediaItem, chosen: &[MediaItem]) -> Option<kompoz::ui::draganddrop::DragAndDropTransferData> {
    let hidden = crate::settings::get().hidden;
    let going = carried(item, chosen, |i| may_leave(i, &hidden, crate::locked::is_locked(i), crate::safe::is_sealed(i)));
    if going.is_empty() {
        return None;
    }
    let android = cfg!(target_os = "android");
    let addresses: Vec<String> = going.iter().map(|i| address(i, android)).collect();
    let clip_entry = if android {
        kompoz::ui::clipboard::ClipEntry::with_uris(addresses)
    } else {
        kompoz::ui::clipboard::ClipEntry::with_files(addresses)
    };
    set_own_drag(true);
    Some(kompoz::ui::draganddrop::DragAndDropTransferData {
        clip_entry,
        // (a copy: the other app never takes the file away)
        supported_actions: vec![kompoz::ui::draganddrop::DragAndDropTransferAction::Copy],
        on_transfer_completed: Some(std::rc::Rc::new(|_| set_own_drag(false))),
        ..Default::default()
    })
}

/// The addresses of what was dropped: the files' paths on a desktop, their content URIs on Android.
pub fn dropped(event: &kompoz::ui::draganddrop::DragAndDropEvent) -> Vec<String> {
    use kompoz::ui::draganddrop::DragData;
    let entry = match event.drag_data() {
        DragData::FilesList(e) | DragData::Image(e) => e,
        _ => return Vec::new(),
    };
    if cfg!(target_os = "android") { entry.uris() } else { entry.files() }
}

/// Whether a drag coming in may carry files Sergi takes (Sergi's own never: nothing to copy).
pub fn wanted(event: &kompoz::ui::draganddrop::DragAndDropEvent) -> bool {
    !own_drag() && ["text/uri-list", "image/*", "video/*"].iter().any(|m| event.has_mime_type(m))
}

/// A drag of Sergi's own under way (set as it starts, cleared as it ends): dropped back on Sergi, nothing is copied.
static OWN_DRAG: AtomicBool = AtomicBool::new(false);

/// Sergi's own drag started (`true`) or ended.
pub fn set_own_drag(on: bool) {
    OWN_DRAG.store(on, Ordering::SeqCst);
}

/// Whether the drag under way is Sergi's own.
pub fn own_drag() -> bool {
    OWN_DRAG.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, path: &str, bucket: i64) -> MediaItem {
        MediaItem {
            id,
            path: path.into(),
            mime: "image/jpeg".into(),
            kind: MediaKind::Image,
            taken_ms: 0,
            modified_ms: 0,
            width: 1,
            height: 1,
            size: 1,
            duration_ms: 0,
            bucket_id: bucket,
            bucket_name: String::new(),
            favorite: false,
            trashed: false,
            expires_ms: 0,
            offline: false,
        }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sergi-dragging-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn hidden_locked_sealed_trashed_and_offline_items_never_leave() {
        let ok = item(1, "/p/a.jpg", 5);
        assert!(may_leave(&ok, &[], false, false));
        assert!(!may_leave(&ok, &[5], false, false), "in a hidden album");
        assert!(!may_leave(&ok, &[], true, false), "locked");
        assert!(!may_leave(&ok, &[], false, true), "encrypted");
        assert!(!may_leave(&MediaItem { trashed: true, ..ok.clone() }, &[], false, false), "in the trash");
        assert!(!may_leave(&MediaItem { offline: true, ..ok }, &[], false, false), "on a missing disk");
    }

    #[test]
    fn a_drag_carries_the_selection_when_the_item_is_in_it_else_the_item() {
        let (a, b, c) = (item(1, "/a.jpg", 0), item(2, "/b.jpg", 0), item(3, "/c.jpg", 9));
        let ids = |v: Vec<MediaItem>| v.iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(ids(carried(&a, &[a.clone(), b.clone()], |_| true)), vec![1, 2]);
        assert_eq!(ids(carried(&c, &[a.clone(), b.clone()], |_| true)), vec![3]);
        assert_eq!(ids(carried(&a, &[], |_| true)), vec![1]);
        // (the ones that may not leave are left out; none left, no drag)
        assert_eq!(ids(carried(&a, &[a.clone(), c.clone()], |i| i.bucket_id != 9)), vec![1]);
        assert!(carried(&c, &[], |i| i.bucket_id != 9).is_empty());
    }

    #[test]
    fn only_photos_and_videos_are_taken() {
        for n in ["a.jpg", "B.JPEG", "c.png", "d.heic", "e.mp4", "f.MOV", "g.mkv", "h.webp"] {
            assert!(is_media_name(n), "{n}");
        }
        for n in ["notes.txt", "song.mp3", "archive.zip", "noext", ".jpg."] {
            assert!(!is_media_name(n), "{n}");
        }
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let d = temp("names");
        assert_eq!(free_path(&d, "a.jpg"), d.join("a.jpg"));
        std::fs::write(d.join("a.jpg"), b"1").unwrap();
        assert_eq!(free_path(&d, "a.jpg"), d.join("a (2).jpg"));
        std::fs::write(d.join("a (2).jpg"), b"2").unwrap();
        assert_eq!(free_path(&d, "a.jpg"), d.join("a (3).jpg"));
        std::fs::write(d.join("noext"), b"3").unwrap();
        assert_eq!(free_path(&d, "noext"), d.join("noext (2)"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn dropped_photos_and_videos_are_copied_in_and_the_rest_left_out() {
        let (from, to) = (temp("from"), temp("to").join("Sergi"));
        for (n, b) in [("a.jpg", b"jpg".as_slice()), ("b.mp4", b"mp4"), ("c.txt", b"txt")] {
            std::fs::write(from.join(n), b).unwrap();
        }
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("a.jpg"), b"old").unwrap();
        let files: Vec<PathBuf> = ["a.jpg", "b.mp4", "c.txt", "missing.jpg"].iter().map(|n| from.join(n)).collect();
        assert_eq!(copy_into(&files, &to), 2);
        assert_eq!(std::fs::read(to.join("a.jpg")).unwrap(), b"old", "what was there is kept");
        assert_eq!(std::fs::read(to.join("a (2).jpg")).unwrap(), b"jpg");
        assert_eq!(std::fs::read(to.join("b.mp4")).unwrap(), b"mp4");
        assert!(!to.join("c.txt").exists());
        assert!(from.join("a.jpg").exists(), "a copy: the dropped file stays");
        let _ = std::fs::remove_dir_all(&from);
        let _ = std::fs::remove_dir_all(to.parent().unwrap());
    }

    #[test]
    fn dropped_files_go_into_the_open_album_else_pictures_sergi() {
        let default = PathBuf::from("/home/u/Pictures/Sergi");
        assert_eq!(destination(None, default.clone()), default);
        assert_eq!(destination(Some(PathBuf::from("/home/u/Pictures/Tatil")), default), PathBuf::from("/home/u/Pictures/Tatil"));
    }

    #[test]
    fn another_app_gets_a_path_on_a_desktop_and_a_content_uri_on_android() {
        let photo = item(42, "/storage/emulated/0/DCIM/a.jpg", 0);
        assert_eq!(address(&photo, false), "/storage/emulated/0/DCIM/a.jpg");
        assert_eq!(address(&photo, true), "content://media/external/images/media/42");
        let video = MediaItem { kind: MediaKind::Video, ..photo };
        assert_eq!(address(&video, true), "content://media/external/video/media/42");
    }
}
