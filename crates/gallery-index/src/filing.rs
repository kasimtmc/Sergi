//! Putting items in an album (a folder): moved or copied, a new album's name, the folder as MediaStore names it.

use crate::MediaItem;
use std::path::{Path, PathBuf};

/// A new album's name as typed, made one folder's name: trimmed; none if empty, too long, hidden (a leading dot) or
/// with a slash in it.
pub fn album_name(typed: &str) -> Option<String> {
    let name = typed.trim();
    let bad = name.is_empty() || name.len() > 100 || name.starts_with('.') || name.contains(['/', '\\', '\0']);
    (!bad).then(|| name.to_string())
}

/// The folder of the album `bucket_id`: its items' folder.
pub fn album_dir(items: &[MediaItem], bucket_id: i64) -> Option<PathBuf> {
    let item = items.iter().find(|i| i.bucket_id == bucket_id && !i.trashed)?;
    Path::new(&item.path).parent().map(Path::to_path_buf)
}

/// `dir` as MediaStore's RELATIVE_PATH names it on the volume at `root` ("Pictures/Tatil/"); none off that volume.
pub fn relative_to(dir: &Path, root: &Path) -> Option<String> {
    let rel = dir.strip_prefix(root).ok()?.to_str()?;
    (!rel.is_empty()).then(|| format!("{}/", rel.trim_end_matches('/')))
}

/// The items not in `dir` already.
pub fn to_file(items: &[MediaItem], dir: &Path) -> Vec<MediaItem> {
    items.iter().filter(|i| Path::new(&i.path).parent() != Some(dir)).cloned().collect()
}

/// `name` in `dir`, or "name (1).ext", "name (2).ext"… where it is taken.
pub fn free_path(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !taken(p)).unwrap()
}

/// The file `src` put in `dir` (made if needed) under a free name, copied when `keep`, else moved (copied and the
/// original removed when it is on another disk); its change time kept. Where it is now.
pub fn put_in(src: &Path, dir: &Path, keep: bool) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let name = src.file_name().ok_or_else(|| std::io::Error::other("no file name"))?.to_string_lossy();
    let to = free_path(dir, &name, |p| p.exists());
    if !keep && std::fs::rename(src, &to).is_ok() {
        return Ok(to);
    }
    let modified = std::fs::metadata(src)?.modified()?;
    std::fs::copy(src, &to)?;
    let done = std::fs::File::options().write(true).open(&to).and_then(|f| f.set_modified(modified));
    if let Err(e) = done.and_then(|_| if keep { Ok(()) } else { std::fs::remove_file(src) }) {
        let _ = std::fs::remove_file(&to);
        return Err(e);
    }
    Ok(to)
}
