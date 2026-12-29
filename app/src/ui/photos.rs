//! A grid of the library's items a filter takes, by day (by month at the densest), newest first: the photos'
//! screen (all of them), an album's, the favorites', the videos', the trash's.

use crate::state::Library;
use crate::ui::filter::Filter;
use crate::ui::grid::MediaGrid;
use crate::ui::actions::SelectionBar;
use sergi_index::{GridEntry, MediaItem, Selection, day_entries, group_by_day_where, group_by_month_where, month_entries, shows_months};
use kompoz::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

/// Opens the viewer: the order it pages through (indices into the library's items) and where it starts.
pub type OnOpen = Rc<dyn Fn(Rc<[usize]>, usize)>;

#[kompozable]
pub fn FilteredGrid(
    library: Library,
    filter: Filter,
    columns: MutableState<u32>,
    on_open: OnOpen,
    #[default(None)] header: Option<Rc<dyn Fn()>>,
    #[default(0.dp())] bottom: Dp,
    // told whether a selection is on (what floats over the bottom gives way to its bar)
    #[default(None)] selecting: Option<MutableState<bool>>,
) {
    let items = library.items.clone();
    let months = shows_months(columns.get());
    // (the moving pictures again as motion photos are found)
    let found = if filter == Filter::Moving { crate::moving::version() } else { 0 };
    let key = (Arc::as_ptr(&items) as *const u8 as usize, months, filter, found);
    let entries = remember_keyed(key, || {
        // (each photo's day by the local time on its own date: summer time counted)
        let offset = chrono::Local;
        let keep = move |i: &sergi_index::MediaItem| filter.keeps(i);
        let t = std::time::Instant::now();
        let entries = Rc::new(if months {
            month_entries(&group_by_month_where(&items, &offset, keep))
        } else {
            day_entries(&group_by_day_where(&items, &offset, keep))
        });
        crate::perf::took(&format!("grouping {} items", items.len()), t);
        entries
    });
    // The order the viewer pages through: the grid's items, top to bottom.
    let order: Rc<[usize]> = remember_keyed(key, || {
        entries.iter().filter_map(|e| if let GridEntry::Item(i) = e { Some(*i) } else { None }).collect()
    });
    // A selection is the grid's own; what disappeared from the library leaves it.
    let selection = remember(|| mutable_state_of(Selection::default()));
    LaunchedEffect(key, async {
        let ids: Vec<i64> = order.iter().map(|&i| items[i].id).collect();
        let mut s = selection.get();
        s.retain(&ids);
        if s != selection.get() {
            selection.set(s);
        }
    });
    // Konrul's fling sends the selection.
    let ids_now = selection.get().ids();
    let shown_items = items.clone();
    LaunchedEffect(ids_now.clone(), async {
        let shown: Vec<crate::platform::Shown> = shown_items
            .iter()
            .filter(|i| ids_now.contains(&i.id))
            .cloned()
            .map(crate::platform::Shown::Media)
            .collect();
        crate::platform::set_shown(&shown);
    });
    BackHandler(enabled = selection.get().is_active(), on_back = || selection.set(Selection::default()));
    // (told when the grid is empty too: its last items may just have been deleted)
    if let Some(flag) = selecting.clone() {
        let on = selection.get().is_active() && !order.is_empty();
        SideEffect(move || {
            if flag.get() != on {
                flag.set(on);
            }
        });
    }
    if order.is_empty() {
        Box(
            modifier = Modifier.fill_max_size(),
            content_alignment = Alignment::Center,
            content = || Text(string_resource(crate::Res::string::empty_album())),
        );
        return;
    }
    let open = Rc::new(move |x: usize| {
        let at = order.iter().position(|&i| i == x).unwrap_or(0);
        on_open(order.clone(), at)
    });
    let selected: Vec<MediaItem> = {
        let s = selection.get();
        if s.is_active() { items.iter().filter(|i| s.contains(i.id)).cloned().collect() } else { Vec::new() }
    };
    Box(
        modifier = Modifier.fill_max_size(),
        content = move || {
            MediaGrid(items.clone(), entries.clone(), columns.clone(), selection.clone(), open.clone(), header = header.clone(), bottom = bottom, konrul = library.konrul.clone());
            if !selected.is_empty() {
                let sel = selection.clone();
                SelectionBar(
                    selected.clone(),
                    filter == Filter::Trash,
                    library.konrul.clone(),
                    Rc::new(move || sel.set(Selection::default())),
                    modifier = Modifier.align(Alignment::BottomCenter),
                );
            }
        },
    );
}
