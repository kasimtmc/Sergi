//! The grids' selection: a long press starts it, taps add and remove, a drag after the long press selects the run
//! from where it began to the finger (both ways; what it passes back over is let go), a day's header takes or lets go
//! of the whole day.

use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    ids: BTreeSet<i64>,
    /// Where the drag began, and what was selected before it.
    drag: Option<(i64, BTreeSet<i64>)>,
    /// The last item toggled or started on: where a Shift-click's range begins.
    anchor: Option<i64>,
}

impl Selection {
    pub fn is_active(&self) -> bool {
        !self.ids.is_empty()
    }

    pub fn contains(&self, id: i64) -> bool {
        self.ids.contains(&id)
    }

    /// The selected ids, in id order.
    pub fn ids(&self) -> Vec<i64> {
        self.ids.iter().copied().collect()
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// A long press on `id`: selected, and a drag may follow from it.
    pub fn start(&mut self, id: i64) {
        self.start_drag(id);
        self.ids.insert(id);
        self.anchor = Some(id);
    }

    /// A drag from `id` over what is selected now.
    pub fn start_drag(&mut self, id: i64) {
        self.drag = Some((id, self.ids.clone()));
    }

    pub fn toggle(&mut self, id: i64) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        self.anchor = Some(id);
    }

    /// A Shift-click on `id`: the run (in the grid's `order`) from the anchor to it added; with no anchor, just `id`.
    pub fn select_range(&mut self, order: &[i64], id: i64) {
        let at = |x: i64| order.iter().position(|o| *o == x);
        match (self.anchor.and_then(at), at(id)) {
            (Some(a), Some(b)) => self.ids.extend(order[a.min(b)..=a.max(b)].iter().copied()),
            _ => {
                self.ids.insert(id);
                self.anchor = Some(id);
            }
        }
    }

    /// The drag is over `id`: the run from its start to `id` (in the grid's `order`) on top of what was before it.
    pub fn range_to(&mut self, id: i64, order: &[i64]) {
        let Some((anchor, before)) = &self.drag else { return };
        let (Some(a), Some(b)) = (order.iter().position(|x| x == anchor), order.iter().position(|x| *x == id)) else {
            return;
        };
        let (lo, hi) = (a.min(b), a.max(b));
        let mut ids = before.clone();
        ids.extend(order[lo..=hi].iter().copied());
        self.ids = ids;
    }

    /// A day's header: all of `ids` selected, unless they all are (then none).
    pub fn toggle_all(&mut self, ids: &[i64]) {
        if ids.iter().all(|id| self.ids.contains(id)) {
            for id in ids {
                self.ids.remove(id);
            }
        } else {
            self.ids.extend(ids.iter().copied());
        }
    }

    /// Only the ids still in the library stay.
    pub fn retain(&mut self, existing: &[i64]) {
        let keep: BTreeSet<i64> = existing.iter().copied().collect();
        self.ids.retain(|id| keep.contains(id));
    }

    pub fn clear(&mut self) {
        self.ids.clear();
        self.drag = None;
    }
}
