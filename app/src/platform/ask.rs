//! Where Android's system asks before a change it can't take back (deleting for good, writing over an original),
//! Linux has no one to ask but Sergi: the question waits here, `ui::confirm` shows it, the answer does the change.

use super::{REQUEST_DELETE, REQUEST_OVERWRITE, request_result};
use gallery_index::MediaItem;
use kompoz::prelude::*;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    /// These files deleted for good.
    DeleteForever(Vec<MediaItem>),
    /// The edit at `temp` written over `item`'s file.
    Overwrite { item: MediaItem, temp: PathBuf },
}

fn state() -> &'static MutableState<Option<Confirm>> {
    static ASKED: std::sync::OnceLock<MutableState<Option<Confirm>>> = std::sync::OnceLock::new();
    ASKED.get_or_init(|| mutable_state_of(None))
}

/// Asks the user (replacing a question still open, answered no).
pub fn ask(c: Confirm) {
    if asked().is_some() {
        answer(false);
    }
    state().set(Some(c));
}

/// The open question (a state: the dialog follows it).
pub fn asked() -> Option<Confirm> {
    state().get()
}

/// The user's answer to the open question: on yes the change is made; either way the request's result is told (as
/// Android's system would tell it). Nothing if no question is open.
pub fn answer(yes: bool) {
    let Some(c) = state().get() else { return };
    state().set(None);
    match c {
        Confirm::DeleteForever(items) => {
            if yes {
                for i in &items {
                    if let Err(e) = std::fs::remove_file(&i.path) {
                        super::log(&format!("deleting {}: {e}", i.path));
                    }
                }
            }
            request_result(REQUEST_DELETE, yes);
        }
        Confirm::Overwrite { item, temp } => {
            let ok = yes && replace(&temp, std::path::Path::new(&item.path));
            request_result(REQUEST_OVERWRITE, ok);
        }
    }
}

/// `file` replaced by a copy of `temp`: written whole beside it first, then renamed over it, so a failed write
/// leaves the original as it was.
fn replace(temp: &std::path::Path, file: &std::path::Path) -> bool {
    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let beside = file.with_file_name(format!(".{name}.sergi-part"));
    let done = std::fs::copy(temp, &beside).is_ok() && std::fs::rename(&beside, file).is_ok();
    if !done {
        let _ = std::fs::remove_file(&beside);
        super::log(&format!("writing over {}: failed, the original kept", file.display()));
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_runs_the_action_once() {
        let (_lock, base) = super::super::test_env();
        let dir = base.join("ask");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.jpg");
        std::fs::write(&file, "a").unwrap();
        let item = gallery_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &dir).unwrap();
        ask(Confirm::DeleteForever(vec![item]));
        assert!(asked().is_some());
        answer(true);
        assert!(!file.exists());
        assert!(asked().is_none());
        std::fs::write(&file, "b").unwrap();
        answer(true);
        assert!(file.exists());
    }

    #[test]
    fn overwrite_puts_a_whole_new_file_in_place() {
        use std::os::unix::fs::MetadataExt;
        let (_lock, base) = super::super::test_env();
        let dir = base.join("over");
        std::fs::create_dir_all(&dir).unwrap();
        let (file, temp) = (dir.join("a.jpg"), dir.join("edit.tmp"));
        std::fs::write(&file, "old").unwrap();
        std::fs::write(&temp, "new").unwrap();
        let before = std::fs::metadata(&file).unwrap().ino();
        let item = gallery_index::probe::item_of(&file, &std::fs::metadata(&file).unwrap(), &dir).unwrap();
        ask(Confirm::Overwrite { item, temp: temp.clone() });
        answer(true);
        // (renamed into place, never truncated first: a failed write leaves the original whole)
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_ne!(std::fs::metadata(&file).unwrap().ino(), before);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }
}
