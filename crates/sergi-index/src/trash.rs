//! Sergi's own trash on Linux: a file moved within its disk into a trash folder (`files/`) beside a note of where it
//! was and when (`info/<name>.txt`), kept 30 days. Which trash a file goes to — or whether it is deleted for good
//! after asking — is [`place_for`]'s.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// How long a trashed file is kept (ms).
pub const KEEP_MS: i64 = 30 * 24 * 3_600_000;

/// Where trashed files go (Settings, "Trash location").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashMode {
    /// Each internal disk its own trash.
    PerDisk,
    /// One, on the disk Sergi is on (files of other internal disks copied there).
    OneOnHome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Moved into this trash folder.
    Into(PathBuf),
    /// Not trashed: the user is asked to delete it for good.
    AskDelete,
}

/// The device of `path`, or of its nearest folder that exists.
fn device(path: &Path) -> Option<u64> {
    path.ancestors().find_map(|p| std::fs::metadata(p).ok()).map(|m| m.dev())
}

/// The disk a file is on, as the platform tells it: where it is mounted, and whether it is one of the computer's own
/// (not a USB disk, a card, a network share or a disc).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub mount: PathBuf,
    pub internal: bool,
}

/// The trash folder Sergi keeps at the top of a disk of its own (per disk).
pub const DISK_TRASH: &str = ".sergi-trash";

/// Where `file` goes when trashed, `home_trash` being the trash on Sergi's own disk and `disk` the disk `file` is on
/// (none: not known). A file on Sergi's disk goes into its trash; one on another internal disk into that disk's own
/// trash (per disk) or, copied, into Sergi's (one on home); one on a USB disk, a share or a disk not known asks to be
/// deleted for good.
pub fn place_for(file: &Path, home_trash: &Path, mode: TrashMode, disk: Option<&Disk>) -> Place {
    match (device(file), device(home_trash)) {
        (Some(a), Some(b)) if a == b => return Place::Into(home_trash.to_path_buf()),
        (None, _) => return Place::AskDelete,
        _ => {}
    }
    match (disk, mode) {
        (Some(d), TrashMode::PerDisk) if d.internal => Place::Into(d.mount.join(DISK_TRASH)),
        (Some(d), TrashMode::OneOnHome) if d.internal => Place::Into(home_trash.to_path_buf()),
        _ => Place::AskDelete,
    }
}

/// The trash a trashed file is in (its `files/` folder's parent).
pub fn trash_of(entry: &Path) -> Option<PathBuf> {
    let files = entry.parent()?;
    (files.file_name()? == "files").then(|| files.parent().map(Path::to_path_buf)).flatten()
}

fn info_of(trash_dir: &Path, entry_name: &str) -> PathBuf {
    trash_dir.join("info").join(format!("{entry_name}.txt"))
}

/// Moves `file` into `trash_dir` (renamed `<n>-<name>`, `n` the first number free), noting where it was and `now_ms`;
/// the path it has in the trash. A rename where the trash is on the file's own disk, else a copy and the file removed.
pub fn put(file: &Path, trash_dir: &Path, now_ms: i64) -> std::io::Result<PathBuf> {
    let (files, info) = (trash_dir.join("files"), trash_dir.join("info"));
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = file.file_name().ok_or_else(|| std::io::Error::other("no file name"))?.to_string_lossy();
    let entry = (1..).map(|n| format!("{n}-{name}")).find(|e| !files.join(e).exists() && !info_of(trash_dir, e).exists()).unwrap();
    std::fs::write(info_of(trash_dir, &entry), format!("path={}\ntrashed={now_ms}\n", file.display()))?;
    let moved = files.join(&entry);
    let across = |e: std::io::Error| -> std::io::Result<()> {
        if e.kind() != std::io::ErrorKind::CrossesDevices {
            return Err(e);
        }
        // (another disk: copied whole, then the file removed; a copy that failed is taken away)
        std::fs::copy(file, &moved).and_then(|_| std::fs::remove_file(file)).inspect_err(|_| {
            if file.exists() {
                let _ = std::fs::remove_file(&moved);
            }
        })
    };
    if let Err(e) = std::fs::rename(file, &moved).or_else(across) {
        let _ = std::fs::remove_file(info_of(trash_dir, &entry));
        return Err(e);
    }
    Ok(moved)
}

fn read_info(path: &Path) -> Option<(PathBuf, i64)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut original = None;
    let mut trashed = None;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("path=") {
            original = Some(PathBuf::from(p));
        } else if let Some(t) = line.strip_prefix("trashed=") {
            trashed = t.parse().ok();
        }
    }
    Some((original?, trashed?))
}

/// What `trash_dir` holds: (the file in the trash, where it was, when it was trashed).
pub fn list(trash_dir: &Path) -> Vec<(PathBuf, PathBuf, i64)> {
    let Ok(entries) = std::fs::read_dir(trash_dir.join("info")) else { return Vec::new() };
    let mut out: Vec<(PathBuf, PathBuf, i64)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().strip_suffix(".txt")?.to_string();
            let file = trash_dir.join("files").join(&name);
            let (original, trashed) = read_info(&e.path())?;
            file.exists().then_some((file, original, trashed))
        })
        .collect();
    out.sort_by_key(|e| e.2);
    out
}

/// `path` if it is free, else `name (2).ext`, `name (3).ext`…
fn free(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..).map(|n| path.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

/// Moves `entry` (a file in `trash_dir`) back where it was — beside a file that took its name, under a numbered name —
/// or into `fallback_dir` if its folder is gone; where it went.
pub fn restore(entry: &Path, trash_dir: &Path, fallback_dir: &Path) -> std::io::Result<PathBuf> {
    let name = entry.file_name().ok_or_else(|| std::io::Error::other("no file name"))?.to_string_lossy().to_string();
    let info = info_of(trash_dir, &name);
    let (original, _) = read_info(&info).ok_or_else(|| std::io::Error::other("no note of where it was"))?;
    let target = match original.parent() {
        Some(dir) if dir.is_dir() => free(original.clone()),
        _ => {
            std::fs::create_dir_all(fallback_dir)?;
            free(fallback_dir.join(original.file_name().unwrap_or_default()))
        }
    };
    if std::fs::rename(entry, &target).is_err() {
        // (the fallback on another disk than the trash: copied over)
        std::fs::copy(entry, &target)?;
        std::fs::remove_file(entry)?;
    }
    let _ = std::fs::remove_file(info);
    Ok(target)
}

/// Deletes what was trashed more than [`KEEP_MS`] before `now_ms`; how many.
pub fn purge(trash_dir: &Path, now_ms: i64) -> usize {
    let mut gone = 0;
    for (file, _, trashed) in list(trash_dir) {
        if now_ms - trashed > KEEP_MS && std::fs::remove_file(&file).is_ok() {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            let _ = std::fs::remove_file(info_of(trash_dir, &name));
            gone += 1;
        }
    }
    gone
}
