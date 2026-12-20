//! A file on the computer as a media item (Linux's library, where Android's MediaStore gives the same): its kind by its
//! name, its size and times from the file system, when it was shot and its size from its header (not its pixels).

use crate::exif::read_exif;
use crate::{MediaItem, MediaKind};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// A path's id, positive: FNV-1a of its bytes, the same in every build (ids are kept between runs).
pub fn hash_of(path: &Path) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_os_str().as_bytes() {
        h = (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    (h >> 1) as i64
}

/// The mime type and kind of a photo or video, by its name's extension; none for anything else.
pub fn kind_of(path: &Path) -> Option<(&'static str, MediaKind)> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" => ("image/jpeg", MediaKind::Image),
        "png" => ("image/png", MediaKind::Image),
        "webp" => ("image/webp", MediaKind::Image),
        "gif" => ("image/gif", MediaKind::Image),
        "heic" | "heif" => ("image/heif", MediaKind::Image),
        "avif" => ("image/avif", MediaKind::Image),
        "mp4" | "m4v" => ("video/mp4", MediaKind::Video),
        "mov" => ("video/quicktime", MediaKind::Video),
        "mkv" => ("video/x-matroska", MediaKind::Video),
        "webm" => ("video/webm", MediaKind::Video),
        "avi" => ("video/x-msvideo", MediaKind::Video),
        "wmv" => ("video/x-ms-wmv", MediaKind::Video),
        "flv" => ("video/x-flv", MediaKind::Video),
        "m2ts" | "mts" | "ts" => ("video/mp2t", MediaKind::Video),
        "3gp" => ("video/3gpp", MediaKind::Video),
        _ => return None,
    })
}

/// The file at `path` (its `meta`) as an item of the album `bucket` (its folder), or none if it isn't a photo or a
/// video. A photo's shot time and size come from its header; a header that can't be read leaves them 0 (it is still
/// listed, by its file's time).
pub fn item_of(path: &Path, meta: &std::fs::Metadata, bucket: &Path) -> Option<MediaItem> {
    let (mime, kind) = kind_of(path)?;
    let modified_ms = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    let (mut taken_ms, mut width, mut height) = (0, 0, 0);
    if kind == MediaKind::Image {
        let exif = read_exif(path);
        taken_ms = exif.as_ref().and_then(|e| e.taken_ms).unwrap_or(0);
        if let Ok((w, h)) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|_| ()).and_then(|r| r.into_dimensions().map_err(|_| ())) {
            // (turned a quarter by its EXIF: shown the other way round)
            let turned = matches!(exif_orientation(path), Some(5..=8));
            (width, height) = if turned { (h, w) } else { (w, h) };
        }
    }
    Some(MediaItem {
        id: hash_of(path),
        path: path.to_string_lossy().into(),
        mime: mime.into(),
        kind,
        taken_ms,
        modified_ms,
        width,
        height,
        size: meta.len(),
        duration_ms: 0,
        bucket_id: hash_of(bucket),
        bucket_name: bucket.file_name().map(|n| n.to_string_lossy().into()).unwrap_or_default(),
        favorite: false,
        trashed: false,
        expires_ms: 0,
        offline: false,
    })
}

/// A photo's EXIF orientation (1–8), if it has one.
fn exif_orientation(path: &Path) -> Option<u32> {
    let file = std::fs::File::open(path).ok()?;
    let exif = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(file)).ok()?;
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?.value.get_uint(0)
}
