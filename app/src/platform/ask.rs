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
            let ok = yes && std::fs::copy(&temp, &item.path).is_ok();
            request_result(REQUEST_OVERWRITE, ok);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_runs_the_action_once() {
        let dir = std::env::temp_dir().join(format!("gallery-ask-{}", std::process::id()));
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
}
