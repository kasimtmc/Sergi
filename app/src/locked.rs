//! The locked album: single photos and videos put under the hidden albums' lock, without hiding the album they are
//! in. Which ones is a list of their ids in the settings; they are shown as one album of their own in the hidden
//! albums' area, and encrypted there too when that is on.

use gallery_index::MediaItem;

/// The locked album's id, as if it were a folder (no folder's id is this).
pub const BUCKET: i64 = i64::MIN + 7;

/// An item as the locked album shows it.
pub fn marked(mut item: MediaItem, name: &str) -> MediaItem {
    item.bucket_id = BUCKET;
    item.bucket_name = name.to_string();
    item
}

pub fn is_locked(item: &MediaItem) -> bool {
    item.bucket_id == BUCKET
}

/// Puts items in the locked album; they are encrypted too, if that is on.
pub fn lock(items: &[MediaItem], name: &str) {
    crate::settings::change(|s| {
        for i in items {
            if !s.locked.contains(&i.id) {
                s.locked.push(i.id);
            }
        }
    });
    if crate::safe::state().on {
        crate::safe::seal(items.iter().map(|i| marked(i.clone(), name)).collect());
    }
}

/// Takes items out of the locked album, back into their own; encrypted ones are taken out of the vault.
pub fn unlock(items: &[MediaItem]) {
    let sealed: Vec<MediaItem> = items.iter().filter(|i| crate::safe::is_sealed(i)).cloned().collect();
    if !sealed.is_empty() {
        crate::safe::take_out(&sealed);
    }
    crate::settings::change(|s| s.locked.retain(|id| !items.iter().any(|i| i.id == *id)));
}

/// The library in two: what the screens show, and what goes to the hidden albums' area (the hidden albums' items as
/// they are, the locked ones in the locked album).
pub fn split(items: &[MediaItem], hidden: &[i64], locked: &[i64], name: &str) -> (Vec<MediaItem>, Vec<MediaItem>) {
    let (mut shown, mut away) = (Vec::new(), Vec::new());
    for i in items {
        if locked.contains(&i.id) {
            away.push(marked(i.clone(), name));
        } else if hidden.contains(&i.bucket_id) {
            away.push(i.clone());
        } else {
            shown.push(i.clone());
        }
    }
    (shown, away)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gallery_index::MediaKind;

    fn item(id: i64, bucket: i64) -> MediaItem {
        MediaItem {
            id,
            path: format!("/p/{id}.jpg"),
            mime: "image/jpeg".into(),
            kind: MediaKind::Image,
            taken_ms: 0,
            modified_ms: 0,
            width: 1,
            height: 1,
            size: 1,
            duration_ms: 0,
            bucket_id: bucket,
            bucket_name: format!("b{bucket}"),
            favorite: false,
            trashed: false,
            expires_ms: 0,
            offline: false,
        }
    }

    #[test]
    fn locked_items_leave_their_album_for_the_locked_one() {
        let items = [item(1, 10), item(2, 10), item(3, 20), item(4, 30)];
        let (shown, away) = split(&items, &[20], &[2], "Locked");
        assert_eq!(shown.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 4]);
        assert_eq!(away.iter().map(|i| i.id).collect::<Vec<_>>(), [2, 3]);
        assert!(is_locked(&away[0]));
        assert_eq!(away[0].bucket_name, "Locked");
        // (a hidden album's item stays in its own album)
        assert_eq!(away[1].bucket_id, 20);
        assert!(!is_locked(&away[1]));
    }

    #[test]
    fn a_locked_item_in_a_hidden_album_is_in_the_locked_album() {
        let (shown, away) = split(&[item(1, 20)], &[20], &[1], "Locked");
        assert!(shown.is_empty());
        assert!(is_locked(&away[0]));
    }

    #[test]
    fn nothing_locked_or_hidden_leaves_all_shown() {
        let items = [item(1, 10), item(2, 20)];
        let (shown, away) = split(&items, &[], &[], "Locked");
        assert_eq!(shown, items);
        assert!(away.is_empty());
    }
}
