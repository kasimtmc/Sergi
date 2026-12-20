//! The viewer's place when the library changes under it (a delete here or in another app).

/// Where the viewer goes when its list changes from `old_ids` to `new_ids` while on `current`: the same item if it
/// is still there, else the one after it (the one before if it was the last); `None` when the list is empty.
pub fn viewer_index_after_removal(old_ids: &[i64], new_ids: &[i64], current: usize) -> Option<usize> {
    if new_ids.is_empty() {
        return None;
    }
    if let Some(id) = old_ids.get(current)
        && let Some(at) = new_ids.iter().position(|x| x == id)
    {
        return Some(at);
    }
    // The first item after `current` that is still there.
    for id in old_ids.iter().skip(current + 1) {
        if let Some(at) = new_ids.iter().position(|x| x == id) {
            return Some(at);
        }
    }
    Some(new_ids.len() - 1)
}
