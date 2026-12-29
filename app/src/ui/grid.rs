//! The media grid: headers over the whole line, square cells of thumbnails; the photos' screen, an album's and the
//! trash's show it. A pinch changes its density.

use crate::thumbs::{ThumbState, remember_thumbnail};
use crate::ui::labels::header_text;
use sergi_index::{GridEntry, MediaItem, MediaKind, Selection, next_columns};
use kompoz::coil::ImageData;
use kompoz::prelude::*;
use kompoz::ui::draw::ContentDrawScope;
use kompoz::ui::draganddrop::DragAndDropTransferData;
use kompoz::ui::input::{AwaitPointerEventScope, PointerEvent, PointerEventPass, PointerEventType, PointerInputChange, PointerInputScope, PointerType};
use kompoz::ui::platform::HapticFeedbackType;
use std::rc::Rc;
use std::sync::Arc;

/// The thumbnails' size: 256 px, 512 for the two biggest densities.
fn thumb_size(columns: u32) -> u32 {
    if columns <= 3 { 512 } else { 256 }
}

/// The item under `at` (the grid's own coordinates), from what the grid laid out; `before` the grid's items ahead
/// of the entries (its header: the entries' indexes are the grid's less it).
fn item_at(state: &LazyGridState, entries: &[GridEntry], items: &[MediaItem], before: i32, at: Offset) -> Option<i64> {
    state.layout_info().visible_items_info().into_iter().find_map(|info| {
        let (o, z) = (info.offset(), info.size());
        let inside = at.x >= o.x as f32 && at.x < (o.x + z.width) as f32 && at.y >= o.y as f32 && at.y < (o.y + z.height) as f32;
        match (inside, usize::try_from(info.index() - before).ok().and_then(|i| entries.get(i))) {
            (true, Some(GridEntry::Item(x))) => Some(items[*x].id),
            _ => None,
        }
    })
}

/// The ids of the items under the header at `at` (up to the next header).
fn section_ids(entries: &[GridEntry], items: &[MediaItem], at: usize) -> Vec<i64> {
    entries[at + 1..]
        .iter()
        .map_while(|e| if let GridEntry::Item(x) = e { Some(items[*x].id) } else { None })
        .collect()
}

#[kompozable]
pub fn MediaGrid(
    items: Arc<[MediaItem]>,
    entries: Rc<Vec<GridEntry>>,
    columns: MutableState<u32>,
    selection: MutableState<Selection>,
    on_open: Rc<dyn Fn(usize)>,
    // what goes above the first day (the photos' title and counts), scrolling with the grid
    #[default(None)] header: Option<Rc<dyn Fn()>>,
    // room left under the last row (for what floats over the grid's bottom)
    #[default(0.dp())] bottom: Dp,
    // whether a wide window's keys come here when it is shown (not under a search field)
    #[default(true)] take_focus: bool,
    // Konrul as the library last saw it: the right-click menu sends to a device through it where it can
    #[default(None)] konrul: Option<sergi_index::konrul::KonrulStatus>,
) {
    let grid = remember_lazy_grid_state();
    // While a drag selects, the grid doesn't scroll (its scroll would take the drag).
    let dragging = remember(|| mutable_state_of(false));
    // A long press starts a selection, a drag after it selects the run under the finger.
    let order: Rc<Vec<i64>> = remember_keyed(Rc::as_ptr(&entries) as usize, || {
        Rc::new(entries.iter().filter_map(|e| if let GridEntry::Item(x) = e { Some(items[*x].id) } else { None }).collect())
    });
    let before = header.is_some() as i32;
    // A mouse drag from empty space: the box drawn (its corners in the grid's px) and what was selected before it.
    let boxed = remember(|| mutable_state_of(None::<(Offset, Offset)>));
    // where a mouse was pressed on empty space: a box once it moves a few pixels (a click there is a click)
    let pressed = remember(|| mutable_state_of(None::<Offset>));
    let box_before = remember(|| mutable_state_of(Selection::default()));
    let grid_width = remember(|| mutable_state_of(0.0f32));
    let window = LocalWindowInfo.current();
    // The keyboard's focus: an entry index (none until a key moves it), and the grid taking the keys.
    let focus = remember(|| mutable_state_of(None::<usize>));
    let focus_requester = remember(FocusRequester::new);
    let fr = focus_requester.clone();
    // (when it is what is on screen: not under the viewer or another screen; again when they close)
    let shown = take_focus
        && sergi_index::wide::is_wide(crate::ui::window_width_dp())
        && crate::ui::root::on_top(crate::ui::root::LocalLayer.current())
        && crate::ui::flight::away().is_none();
    LaunchedEffect(shown, async move {
        if shown {
            fr.request_focus();
        }
    });
    let clipboard = LocalClipboardManager.current();
    let menu_scope = remember_coroutine_scope();
    // what the right-click menu sends while Konrul's devices are offered to choose from
    let picking = remember(|| mutable_state_of(None::<Vec<MediaItem>>));
    if let (Some(chosen), Some(status)) = (picking.get(), konrul.clone()) {
        let p = picking.clone();
        crate::ui::send::DeviceSheet(status, chosen, Rc::new(move || p.set(None)));
    }
    // what Konrul would paste, asked again every few seconds while it runs on a computer (copied on another device in
    // the meantime: the menu's item there at the next right click)
    let clip = remember(|| mutable_state_of(None::<crate::konrul::Clip>));
    if !cfg!(target_os = "android") && konrul.is_some() {
        let clip = clip.clone();
        LaunchedEffect((), async move {
            loop {
                let now = with_context_background(Dispatchers::IO, || async { crate::konrul::read_clip() }).await;
                if clip.get() != now {
                    clip.set(now);
                }
                delay(5_000).await;
            }
        });
    }
    let send_to = SendTo { konrul, picking, clip };
    // Felt as it selects: a press at its start, a tick for each change after it.
    let haptics = LocalHapticFeedback.current();
    let drag_select = {
        let haptics = haptics.clone();
        let (grid, entries, items, order, selection) = (grid.clone(), entries.clone(), items.clone(), order.clone(), selection.clone());
        let dragging = dragging.clone();
        move |s: PointerInputScope| {
            let (g1, g2, e1, e2, i1, i2, sel1, sel2) = (
                grid.clone(), grid.clone(), entries.clone(), entries.clone(), items.clone(), items.clone(),
                selection.clone(), selection.clone(),
            );
            let order = order.clone();
            let (press, tick) = (haptics.clone(), haptics.clone());
            let (dr1, dr2, dr3) = (dragging.clone(), dragging.clone(), dragging.clone());
            async move {
                dr1.set(false); // (begun again in the middle of a drag, the grid's entries changed)
                s.detect_drag_gestures_after_long_press(move |change: &PointerInputChange, _| {
                    if let Some(id) = item_at(&g1, &e1, &i1, before, change.position()) {
                        let mut sel = sel1.get();
                        let had = sel.len();
                        sel.range_to(id, &order);
                        if sel.len() != had {
                            tick.perform_haptic_feedback(HapticFeedbackType::SegmentFrequentTick);
                        }
                        sel1.set(sel);
                    }
                })
                .on_drag_cancel(move || dr1.set(false))
                .on_drag_end(move || dr2.set(false))
                .on_drag_start(move |at| {
                    dr3.set(true);
                    if let Some(id) = item_at(&g2, &e2, &i2, before, at) {
                        let mut sel = sel2.get();
                        if sel.contains(id) { sel.start_drag(id) } else { sel.start(id) }
                        sel2.set(sel);
                        press.perform_haptic_feedback(HapticFeedbackType::LongPress);
                    }
                })
                .await
            }
        }
    };
    // Where its cells are, for the viewer (a picture grows out of its cell and goes back into it).
    let spot = remember(|| Rc::new(std::cell::Cell::new(Rect::Zero)));
    let floating = LocalDensity.current().to_px(bottom);
    let (g, e, it, at) = (grid.clone(), entries.clone(), items.clone(), spot.clone());
    DisposableEffect((Rc::as_ptr(&entries) as usize, before, floating.to_bits()), move || {
        let index_of = {
            let (e, it) = (e.clone(), it.clone());
            move |id: i64| e.iter().position(|e| matches!(e, GridEntry::Item(x) if it[*x].id == id)).map(|i| i as i32 + before)
        };
        // (from what is laid out: no look through all of the entries)
        let place = {
            let (g, at) = (g.clone(), at.clone());
            move |id: i64| {
                let cell = g.layout_info().visible_items_info().into_iter().find(|info| {
                    usize::try_from(info.index() - before).ok().and_then(|i| e.get(i)).is_some_and(|e| matches!(e, GridEntry::Item(x) if it[*x].id == id))
                })?;
                let (o, z, grid) = (cell.offset(), cell.size(), at.get());
                let (left, top) = (grid.left + o.x as f32, grid.top + o.y as f32);
                let cell = Rect::new(left, top, left + z.width as f32, top + z.height as f32);
                (cell.bottom > grid.top && cell.top < grid.bottom).then_some(cell)
            }
        };
        let seen = place.clone();
        let number = crate::ui::flight::add(crate::ui::flight::Cells {
            place: Box::new(place),
            reveal: Box::new(move |id| {
                let grid = at.get();
                if seen(id).is_some_and(|c| c.top >= grid.top && c.bottom <= grid.bottom - floating) {
                    return;
                }
                if let Some(i) = index_of(id) {
                    g.request_scroll_to_item(i, scroll_offset = -(grid.height() / 3.0) as i32);
                }
            }),
        });
        on_dispose(move || crate::ui::flight::remove(number))
    });
    // A pinch's zoom gathered until it is enough for one step (×1.25 or ×0.8).
    let gathered = remember(|| mutable_state_of(1.0f32));
    let (g, cols) = (gathered.clone(), columns.clone());
    let pinch = remember_transformable_state(move |_, zoom, _, _| {
        let (gathered, columns) = (&g, &cols);
        let z = gathered.get() * zoom;
        if z > 1.25 || z < 0.8 {
            columns.set(next_columns(columns.get(), z > 1.0));
            gathered.set(1.0);
        } else {
            gathered.set(z);
        }
    });
    let n = columns.get();
    let count = entries.len() as i32;
    let wheel_cols = columns.clone();
    let on_key = {
        let (grid, entries, items, order, selection, focus, on_open) =
            (grid.clone(), entries.clone(), items.clone(), order.clone(), selection.clone(), focus.clone(), on_open.clone());
        move |e: &KeyEvent| -> bool {
            if e.r#type != KeyEventType::KeyDown {
                return false;
            }
            let item_of = |i: usize| match entries.get(i) {
                Some(GridEntry::Item(x)) => Some(*x),
                _ => None,
            };
            let moved = match e.key {
                Key::DirectionLeft => Some(sergi_index::wide::Key::Left),
                Key::DirectionRight => Some(sergi_index::wide::Key::Right),
                Key::DirectionUp => Some(sergi_index::wide::Key::Up),
                Key::DirectionDown => Some(sergi_index::wide::Key::Down),
                Key::MoveHome => Some(sergi_index::wide::Key::Home),
                Key::MoveEnd => Some(sergi_index::wide::Key::End),
                Key::PageUp => Some(sergi_index::wide::Key::PageUp),
                Key::PageDown => Some(sergi_index::wide::Key::PageDown),
                _ => None,
            };
            if let Some(k) = moved {
                let info = grid.layout_info();
                let cell = info.visible_items_info().first().map_or(1, |i| i.size().height.max(1));
                let page = (info.viewport_size().height / cell).max(1) as u32;
                let old = focus.get();
                let to = sergi_index::wide::move_focus(old.unwrap_or(usize::MAX), k, &entries, n, page);
                let Some(x) = item_of(to) else { return true };
                focus.set(Some(to));
                if e.is_shift_pressed() {
                    let mut sel = selection.get();
                    if !sel.is_active()
                        && let Some(prev) = old.and_then(item_of)
                    {
                        sel.toggle(items[prev].id);
                    }
                    sel.select_range(&order, items[x].id);
                    selection.set(sel);
                }
                // (into view: a cell not laid out, or cut by the edges)
                let shown = info.visible_items_info().into_iter().any(|i| {
                    i.index() - before == to as i32 && i.offset().y >= 0 && i.offset().y + i.size().height <= info.viewport_size().height
                });
                if !shown {
                    grid.request_scroll_to_item(to as i32 + before, scroll_offset = -(info.viewport_size().height / 3));
                }
                return true;
            }
            let focused = focus.get().and_then(item_of);
            let chosen = || -> Vec<MediaItem> {
                let sel = selection.get();
                if sel.is_active() { items.iter().filter(|i| sel.contains(i.id)).cloned().collect() } else { focused.map(|x| vec![items[x].clone()]).unwrap_or_default() }
            };
            match e.key {
                Key::Enter | Key::Spacebar => {
                    if let Some(x) = focused {
                        selection.set(Selection::default());
                        on_open(x);
                    }
                    focused.is_some()
                }
                Key::Delete => {
                    let gone = chosen();
                    match delete_key_for(&gone) {
                        Some(DeleteKey::Trash) => crate::platform::bridge().trash(&gone, true),
                        Some(DeleteKey::Forever) => crate::platform::bridge().delete_forever(&gone),
                        None => return false,
                    }
                    let s = selection.clone();
                    crate::platform::after_confirmation(move |ok| if ok { s.set(Selection::default()) });
                    true
                }
                Key::A if e.is_ctrl_pressed() => {
                    let mut sel = Selection::default();
                    sel.toggle_all(&order);
                    selection.set(sel);
                    true
                }
                Key::Escape if selection.get().is_active() => {
                    selection.set(Selection::default());
                    true
                }
                _ => false,
            }
        }
    };
    let width_set = grid_width.clone();
    let shown_box = boxed.clone();
    let primary = MaterialTheme::color_scheme().primary;
    let (box_fill, box_line) = (primary.copy(alpha = 0.15), primary);
    // A mouse's press on empty space starts a box (a finger's drag scrolls, as it did); read before the grid's scroll
    // would take the drag.
    let box_press = {
        let (grid, entries, items, selection, pressed, box_before, fr) =
            (grid.clone(), entries.clone(), items.clone(), selection.clone(), pressed.clone(), box_before.clone(), focus_requester.clone());
        move |_: &AwaitPointerEventScope, e: &PointerEvent| {
            let Some(c) = e.changes.first() else { return };
            if c.r#type != PointerType::Mouse {
                return;
            }
            // (a mouse in the grid: the keys come here, after the search field or another screen had them)
            fr.request_focus();
            if !e.buttons.is_primary_pressed() || item_at(&grid, &entries, &items, before, c.position).is_some() {
                return;
            }
            box_before.set(if e.keyboard_modifiers.is_ctrl_pressed() { selection.get() } else { Selection::default() });
            pressed.set(Some(c.position));
        }
    };
    let box_move = {
        let (grid, entries, items, selection, boxed, box_before, grid_width, pressed) =
            (grid.clone(), entries.clone(), items.clone(), selection.clone(), boxed.clone(), box_before.clone(), grid_width.clone(), pressed.clone());
        move |_: &AwaitPointerEventScope, e: &PointerEvent| {
            let (Some(start), Some(c)) = (pressed.get(), e.changes.first()) else { return };
            let end = c.position;
            if boxed.get().is_none() && !box_live(start, end) {
                return;
            }
            boxed.set(Some((start, end)));
            c.consume();
            let w = grid_width.get();
            let (Some(a), Some(b)) = (cell_at_point(&grid, start, n, before, w), cell_at_point(&grid, end, n, before, w)) else { return };
            // (what was selected before the box, and what it covers)
            let mut sel = box_before.get();
            for i in sergi_index::wide::cells_in_box(&entries, n, a, b) {
                if let GridEntry::Item(x) = entries[i]
                    && !sel.contains(items[x].id)
                {
                    sel.toggle(items[x].id);
                }
            }
            if sel != selection.get() {
                selection.set(sel);
            }
        }
    };
    let box_release = {
        let (boxed, pressed) = (boxed.clone(), pressed.clone());
        move |_: &AwaitPointerEventScope, e: &PointerEvent| {
            if pressed.get().is_some() {
                pressed.set(None);
            }
            if boxed.get().is_some() {
                boxed.set(None);
                for c in &e.changes {
                    c.consume();
                }
            }
        }
    };
    let size = thumb_size(n);
    // measured (docs/perf.md): the first frame the grid is drawn in, each scroll's frames
    if crate::perf::enabled() {
        // (once per run; a grid that leaves the composition says so: it would lose its scroll)
        static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        let n = entries.len();
        SideEffect(move || {
            if n > 0 && FIRST.swap(false, std::sync::atomic::Ordering::Relaxed) {
                crate::perf::mark(&format!("first grid frame ({n} entries)"));
            }
        });
        DisposableEffect((), || on_dispose(|| crate::perf::mark("grid left the composition")));
        let scrolling = grid.is_scroll_in_progress();
        let frames = remember(|| std::rc::Rc::new(std::cell::RefCell::new(Vec::<i64>::new())));
        let g = grid.clone();
        LaunchedEffect(scrolling, async move {
            if scrolling {
                frames.borrow_mut().clear();
                while g.is_scroll_in_progress() {
                    let t = with_frame_nanos(|t| t).await;
                    frames.borrow_mut().push(t);
                }
            } else {
                crate::perf::scroll_frames(&frames.borrow());
                frames.borrow_mut().clear();
            }
        });
    }
    LazyVerticalGrid(
        columns = GridCells::Fixed(n as i32),
        state = Some(grid.clone()),
        user_scroll_enabled = !dragging.get(),
        modifier = Modifier
            .fill_max_size()
            .on_globally_positioned(move |c: &LayoutCoordinates| spot.set(c.bounds_in_root()))
            .transformable_with_can_pan(pinch, |_| false)
            .pointer_input((Rc::as_ptr(&entries) as usize, before), drag_select)
            .on_pointer_event(PointerEventType::Press, pass = PointerEventPass::Initial, on_event = box_press)
            .on_pointer_event(PointerEventType::Move, pass = PointerEventPass::Initial, on_event = box_move)
            .on_pointer_event(PointerEventType::Release, pass = PointerEventPass::Initial, on_event = box_release)
            // Ctrl + the wheel: the columns, as a pinch (taken before the grid would scroll)
            .on_pointer_event(PointerEventType::Scroll, pass = PointerEventPass::Initial, on_event = move |_, e: &PointerEvent| {
                if !e.keyboard_modifiers.is_ctrl_pressed() {
                    return;
                }
                let dy: f32 = e.changes.iter().map(|c| c.scroll_delta.y).sum();
                if dy != 0.0 {
                    wheel_cols.set(next_columns(wheel_cols.get(), dy < 0.0));
                }
                for c in &e.changes {
                    c.consume();
                }
            })
            .on_size_changed(move |s: IntSize| width_set.set(s.width as f32))
            .focus_requester(&focus_requester)
            .on_key_event(on_key)
            .focusable()
            .draw_with_content(move |s: &mut ContentDrawScope<'_>| {
                s.draw_content();
                if let Some((a, b)) = shown_box.get() {
                    let (tl, br) = (Offset::new(a.x.min(b.x), a.y.min(b.y)), Offset::new(a.x.max(b.x), a.y.max(b.y)));
                    let size = Size::new(br.x - tl.x, br.y - tl.y);
                    named_args!(s.draw_rect(box_fill, top_left = tl, size = size));
                    named_args!(s.draw_rect(box_line, top_left = tl, size = size, style = named_args!(Stroke(width = 1.5)).into()));
                }
            }),
        horizontal_arrangement = Arrangement::spaced_by(2.dp()),
        vertical_arrangement = Some(Arrangement::spaced_by(2.dp())),
        content_padding = PaddingValues::new(0.dp(), 0.dp(), 0.dp(), bottom),
        content = move |this: &mut LazyGridScope| {
            if let Some(header) = header.clone() {
                this.item(
                    key = Some(LazyKey::from("header".to_string())),
                    span = Some(Rc::new(|s: &LazyGridItemSpanScope| GridItemSpan(s.max_line_span()))),
                    content = move || header(),
                );
            }
            let (keys, spans, types, cells) = (entries.clone(), entries.clone(), entries.clone(), entries.clone());
            let (items_k, items_c, on_open, selection) = (items.clone(), items.clone(), on_open.clone(), selection.clone());
            let (order, window, clipboard, menu_scope) = (order.clone(), window.clone(), clipboard.clone(), menu_scope.clone());
            let send_to = send_to.clone();
            let focus_at = focus.clone();
            this.items(
                count,
                key = Some(Rc::new(move |i: i32| match keys[i as usize] {
                    GridEntry::Item(x) => LazyKey::from(items_k[x].id),
                    GridEntry::Day(d) => LazyKey::from(format!("d{d}")),
                    GridEntry::Month(y, m) => LazyKey::from(format!("m{y}-{m}")),
                })),
                span = Some(Rc::new(move |scope: &LazyGridItemSpanScope, i: i32| match spans[i as usize] {
                    GridEntry::Item(_) => GridItemSpan(1),
                    _ => GridItemSpan(scope.max_line_span()),
                })),
                content_type = Some(Rc::new(move |i: i32| {
                    Some(SlotKey::new(if matches!(types[i as usize], GridEntry::Item(_)) { "cell" } else { "header" }))
                })),
                item_content = move |i: i32| match cells[i as usize] {
                    GridEntry::Item(x) => {
                        let (open, sel, held, haptics) = (on_open.clone(), selection.clone(), dragging.clone(), haptics.clone());
                        let id = items_c[x].id;
                        let selecting = selection.get().is_active();
                        let (order, window) = (order.clone(), window.clone());
                        let click: Rc<dyn Fn()> = Rc::new(move || {
                            if held.get() {
                                // (a long press let go where it was is a click too: it would undo its selection)
                                return;
                            }
                            let keys = kompoz::ui::input::PointerKeyboardModifiers(window.keyboard_modifiers());
                            match click_effect(&sel.get(), id, &order, keys.is_ctrl_pressed(), keys.is_shift_pressed()) {
                                Click::Open => open(x),
                                Click::Select(s) => {
                                    sel.set(s);
                                    haptics.perform_haptic_feedback(HapticFeedbackType::SegmentTick);
                                }
                            }
                        });
                        let (item, selected) = (items_c[x].clone(), selection.get().contains(id));
                        let focused = focus_at.get() == Some(i as usize);
                        let menu = cell_menu(items_c.clone(), x, selection.clone(), on_open.clone(), clipboard.clone(), menu_scope.clone(), send_to.clone());
                        // dragged out to another app: the item, or the selection it is in
                        let drag: Rc<dyn Fn() -> Option<DragAndDropTransferData>> = {
                            let (items, sel, item) = (items_c.clone(), selection.clone(), item.clone());
                            Rc::new(move || {
                                let s = sel.get();
                                let chosen: Vec<MediaItem> = items.iter().filter(|i| s.contains(i.id)).cloned().collect();
                                crate::dragging::transfer(&item, &chosen)
                            })
                        };
                        MenuCell(menu, move || GridCell(item.clone(), size, selecting, selected, focused, click.clone(), drag.clone()));
                    }
                    entry => {
                        let ids = section_ids(&cells, &items_c, i as usize);
                        let sel = selection.clone();
                        let selecting = selection.get().is_active();
                        // the day's place: the most common of its photos' (drawn again as places come in)
                        let _ = crate::places::version();
                        let place = crate::places::place_of_many(&ids).map(|p| crate::places::label(&p));
                        let title = header_text(entry);
                        Row(
                            modifier = Modifier
                                .fill_max_width()
                                .clickable(enabled = selecting, on_click = move || {
                                    let mut s = sel.get();
                                    s.toggle_all(&ids);
                                    sel.set(s);
                                })
                                .padding_sides(start = 16.dp(), top = 28.dp(), end = 16.dp(), bottom = 14.dp()),
                            vertical_alignment = Alignment::CenterVertically,
                            content = move || {
                                // (the place gives way first: cut with an ellipsis where the row is too narrow)
                                Text(title.clone(), style = MaterialTheme::typography().title_medium, max_lines = 1, overflow = TextOverflow::Ellipsis);
                                if let Some(place) = place.clone() {
                                    let muted = MaterialTheme::color_scheme().on_surface_variant;
                                    Box(modifier = Modifier.padding_hv(8.dp(), 0.dp()).width(1.dp()).height(14.dp()).background(muted.copy(alpha = 0.5)));
                                    Text(
                                        place,
                                        style = MaterialTheme::typography().title_medium,
                                        color = muted,
                                        max_lines = 1,
                                        overflow = TextOverflow::Ellipsis,
                                        modifier = Modifier.weight(1.0, false),
                                    );
                                }
                            },
                        );
                    }
                },
            );
        },
    );
}

#[kompozable]
fn GridCell(
    item: MediaItem,
    size: u32,
    selecting: bool,
    selected: bool,
    focused: bool,
    on_click: Rc<dyn Fn()>,
    drag: Rc<dyn Fn() -> Option<DragAndDropTransferData>>,
) {
    let thumb = remember_thumbnail(item.clone(), size);
    let video = item.kind == MediaKind::Video;
    let id = item.id;
    let _ = crate::moving::version();
    let motion = crate::moving::is_motion(&item);
    let favorite = item.favorite;
    let duration = item.duration_ms;
    let days_left = (item.trashed && item.expires_ms > 0)
        .then(|| ((item.expires_ms - chrono::Utc::now().timestamp_millis()).max(0) / 86_400_000) as i32);
    Box(
        modifier = Modifier
            .aspect_ratio(1.0)
            .background(MaterialTheme::color_scheme().surface_container_high)
            // (its picture is in the viewer: an empty place)
            .draw_with_content(move |s: &mut ContentDrawScope<'_>| {
                if crate::ui::flight::away() != Some(id) {
                    s.draw_content();
                }
                // (the keyboard's focus: a ring inside the cell)
                if focused {
                    let inset = 2.0;
                    let size = Size::new(s.size().width - 2.0 * inset, s.size().height - 2.0 * inset);
                    named_args!(s.draw_rect(Color::White, top_left = Offset::new(inset, inset), size = size, style = named_args!(Stroke(width = 3.0)).into()));
                }
            })
            // (before the clickable: the mouse drags it out, a finger still taps and long presses as it did)
            .drag_and_drop_source(move |_| drag())
            .clickable(on_click = move || on_click()),
        content = move || {
            match thumb.clone() {
                ThumbState::Ready(path) => AsyncImage(
                    path.to_string_lossy().to_string(),
                    None,
                    modifier = Modifier.fill_max_size(),
                    content_scale = ContentScale::Crop,
                ),
                ThumbState::Bytes(b) => AsyncImage(ImageData::Bytes(b), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop),
                ThumbState::Failed => Box(
                    modifier = Modifier.fill_max_size(),
                    content_alignment = Alignment::Center,
                    content = || {
                        VectorIcon(
                            crate::ui::icons::BrokenImage(),
                            None,
                            tint = MaterialTheme::color_scheme().on_surface_variant,
                        )
                    },
                ),
                ThumbState::Pending => {}
            }
            if video {
                Text(
                    sergi_index::cell_length(duration),
                    color = Color::White,
                    style = MaterialTheme::typography().label_small,
                    modifier = Modifier.align(Alignment::TopEnd).padding(4.dp()),
                );
            }
            if motion {
                VectorIcon(
                    crate::ui::icons::MotionPhotosOn(),
                    None,
                    tint = Color::White,
                    modifier = Modifier.align(Alignment::TopEnd).padding(4.dp()).size(16.dp()),
                );
            }
            if let Some(days) = days_left {
                Text(
                    plural_string_resource_formatted(crate::Res::plurals::days_left(), days, &[&days]),
                    color = Color::White,
                    style = MaterialTheme::typography().label_small,
                    modifier = Modifier.align(Alignment::BottomEnd).padding(4.dp()),
                );
            }
            if selecting {
                Box(
                    modifier = Modifier
                        .fill_max_size()
                        .background(if selected { Color::Black.copy(alpha = 0.3) } else { Color::Transparent }),
                );
                VectorIcon(
                    if selected { crate::ui::icons::CheckCircle() } else { crate::ui::icons::Circle() },
                    None,
                    tint = if selected { MaterialTheme::color_scheme().primary } else { Color::White },
                    modifier = Modifier.align(Alignment::TopStart).padding(6.dp()).size(22.dp()),
                );
            }
            if favorite {
                VectorIcon(
                    crate::ui::icons::Favorite(),
                    None,
                    tint = Color::White,
                    modifier = Modifier.align(Alignment::BottomStart).padding(4.dp()).size(16.dp()),
                );
            }
        },
    );
}

/// An item of a cell's menu: its words, its icon, whether a line parts it from the one before, what it does.
#[derive(Clone)]
struct MenuEntry {
    label: String,
    icon: ImageVector,
    line: bool,
    run: Rc<dyn Fn()>,
}

/// An icon of the platform's own menu, drawn in the colour that menu draws its words in (its own where it says none).
struct MenuIcon {
    vector: VectorPainter,
    tint: Option<ColorFilter>,
}

impl Painter for MenuIcon {
    fn intrinsic_size(&self) -> Size {
        self.vector.intrinsic_size()
    }
    fn on_draw(&self, scope: &mut kompoz::ui::draw::DrawScope<'_>) {
        let size = scope.size();
        self.vector.draw(scope, size, 1.0, self.tint.as_ref());
    }
}

/// A cell with its menu, as plyGround's apps show one: the platform's own where it has one (Windows, macOS), else
/// Sergi's of frosted glass where it was asked for (a right click, the Menu key). A phone keeps the long press for
/// the selection; a mouse there gets the menu KompozR draws.
#[kompozable]
fn MenuCell(entries: Rc<dyn Fn() -> Vec<MenuEntry>>, content: impl Fn() + 'static) {
    if cfg!(target_os = "android") {
        ContextMenuArea(
            items = move || {
                entries()
                    .into_iter()
                    .map(|e| {
                        let run = e.run;
                        ContextMenuItem::new(e.label, move || run())
                    })
                    .collect()
            },
            content = content,
        );
        return;
    }
    let open = remember(|| mutable_state_of(false));
    let at = remember(|| Rc::new(std::cell::Cell::new(Offset::Zero)));
    let shown = remember(|| Rc::new(std::cell::RefCell::new(Vec::<MenuEntry>::new())));
    let density = LocalDensity.current();
    let tint = LocalPlatformContextMenu
        .current()
        .content_color(kompoz::ui::context_menu::PlatformContextMenuStyle::Menu)
        .map(|color| ColorFilter::tint(color, BlendMode::SrcIn));
    let fallback: Rc<dyn Fn(Offset)> = {
        let (entries, open, at, shown) = (entries.clone(), open.clone(), at.clone(), shown.clone());
        Rc::new(move |place: Offset| {
            *shown.borrow_mut() = entries();
            at.set(place);
            open.set(true);
        })
    };
    let modifier = named_args!(Modifier.platform_context_menu(fallback = Some(fallback), move |scope: &MenuScope| {
        for entry in entries() {
            if entry.line {
                scope.Separator();
            }
            let icon = Rc::new(MenuIcon { vector: VectorPainter::new(entry.icon.clone(), density), tint }) as Rc<dyn Painter>;
            let run = entry.run.clone();
            named_args!(scope.Item(entry.label.clone(), icon = Some(icon), move || run()));
        }
    }));
    let content = Rc::new(content);
    Box(modifier = modifier, content = move || {
        content();
        if open.get() {
            GlassMenu(open.clone(), at.get(), shown.borrow().clone());
        }
    });
}

/// Sergi's own menu of `entries` while `open`, its corner at `at` in the cell: frosted glass with a thin edge, an
/// icon before each item, a line between its groups.
#[kompozable]
fn GlassMenu(open: MutableState<bool>, at: Offset, entries: Vec<MenuEntry>) {
    let density = LocalDensity.current();
    Box(modifier = Modifier.align(Alignment::TopStart).offset(density.to_dp(at.x), density.to_dp(at.y)), content = move || {
        let (glass, shape, edge) = crate::ui::glass::context_menu();
        let (closer, open, entries) = (open.clone(), open.clone(), entries.clone());
        DropdownMenu(
            expanded = open.get(),
            on_dismiss_request = move || closer.set(false),
            modifier = glass,
            shape = shape,
            container_color = Color::Transparent,
            shadow_elevation = 0.dp(),
            tonal_elevation = 0.dp(),
            border = edge,
            content = move || {
                for entry in entries.iter() {
                    if entry.line {
                        HorizontalDivider();
                    }
                    let (open, run, label, icon) = (open.clone(), entry.run.clone(), entry.label.clone(), entry.icon.clone());
                    DropdownMenuItem(
                        text = move || Text(label.clone()),
                        leading_icon = Some(Rc::new(move || VectorIcon(icon.clone(), None)) as Rc<dyn Fn()>),
                        on_click = move || {
                            open.set(false);
                            run();
                        },
                    );
                }
            },
        );
    });
}

/// A cell's right-click menu: the selection's actions (the cell alone if it isn't in it).
struct MenuLabels {
    open: String,
    edit: String,
    favorite: String,
    unfavorite: String,
    trash: String,
    restore: String,
    delete_forever: String,
    take_out: String,
    show_in_folder: String,
    copy_path: String,
    send: String,
    paste: String,
}

/// Konrul in the right-click menu: its status, the items whose device is being chosen (its sheet), and what it would
/// paste now (none: nothing, or a Konrul that can't yet).
#[derive(Clone)]
struct SendTo {
    konrul: Option<sergi_index::konrul::KonrulStatus>,
    picking: MutableState<Option<Vec<MediaItem>>>,
    clip: MutableState<Option<crate::konrul::Clip>>,
}

fn cell_menu(
    items: Arc<[MediaItem]>,
    x: usize,
    selection: MutableState<Selection>,
    on_open: Rc<dyn Fn(usize)>,
    clipboard: kompoz::ui::platform::ClipboardManager,
    scope: CoroutineScope,
    send_to: SendTo,
) -> Rc<dyn Fn() -> Vec<MenuEntry>> {
    use crate::Res;
    use crate::ui::icons;
    use crate::platform::bridge;
    // (where Konrul would paste from this cell's menu: its photo's folder)
    let into = paste_dir(&items[x]);
    let labels = Rc::new(MenuLabels {
        open: string_resource(Res::string::grid_open()),
        edit: string_resource(Res::string::edit()),
        favorite: string_resource(Res::string::favorite()),
        unfavorite: string_resource(Res::string::grid_unfavorite()),
        trash: string_resource(Res::string::grid_trash()),
        restore: string_resource(Res::string::restore()),
        delete_forever: string_resource(Res::string::delete_forever()),
        take_out: string_resource(Res::string::safe_take_out()),
        show_in_folder: string_resource(Res::string::grid_show_in_folder()),
        copy_path: string_resource(Res::string::grid_copy_path()),
        send: string_resource(Res::string::grid_send_with_konrul()),
        paste: string_resource_formatted(Res::string::grid_paste_from_konrul(), &[&into.as_ref().map(|(_, name)| name.clone()).unwrap_or_default()]),
    });
    Rc::new(move || {
        let item = items[x].clone();
        let mut sel = selection.get();
        if !sel.contains(item.id) {
            sel = Selection::default();
            sel.toggle(item.id);
            selection.set(sel.clone());
        }
        let chosen: Vec<MediaItem> = items.iter().filter(|i| sel.contains(i.id)).cloned().collect();
        // (the selection over once it is done)
        let done = {
            let s = selection.clone();
            move || {
                let s = s.clone();
                crate::platform::after_confirmation(move |ok| if ok { s.set(Selection::default()) });
            }
        };
        let can = Can {
            file_manager: bridge().has(crate::platform::Feature::ShowInFolder),
            send: crate::ui::send::can_send(&send_to.konrul),
            paste: send_to.clip.get().is_some() && into.is_some(),
        };
        let menu = menu_for(&item, &chosen, can);
        let lines = lines_before(&menu);
        menu.into_iter()
            .zip(lines)
            .map(|(m, line)| {
                let (chosen, selection, done) = (chosen.clone(), selection.clone(), done.clone());
                let entry = |label: &String, icon: ImageVector, run: Rc<dyn Fn()>| MenuEntry { label: label.clone(), icon, line, run };
                match m {
                    Menu::Open => {
                        let open = on_open.clone();
                        entry(&labels.open, icons::OpenInNew(), Rc::new(move || {
                            selection.set(Selection::default());
                            open(x)
                        }))
                    }
                    Menu::Edit => {
                        let it = item.clone();
                        entry(&labels.edit, icons::Edit(), Rc::new(move || {
                            selection.set(Selection::default());
                            crate::ui::root::edit(it.clone())
                        }))
                    }
                    Menu::Favorite(on) => entry(
                        if on { &labels.favorite } else { &labels.unfavorite },
                        if on { icons::FavoriteBorder() } else { icons::Favorite() },
                        Rc::new(move || {
                            bridge().set_favorite(&chosen, on);
                            done()
                        }),
                    ),
                    Menu::Trash => entry(&labels.trash, icons::Delete(), Rc::new(move || {
                        bridge().trash(&chosen, true);
                        done()
                    })),
                    Menu::Restore => entry(&labels.restore, icons::Restore(), Rc::new(move || {
                        bridge().trash(&chosen, false);
                        done()
                    })),
                    Menu::DeleteForever => entry(&labels.delete_forever, icons::DeleteForever(), Rc::new(move || {
                        bridge().delete_forever(&chosen);
                        done()
                    })),
                    Menu::TakeOut => entry(&labels.take_out, icons::LockOpen(), Rc::new(move || {
                        if crate::safe::take_out(&chosen) {
                            selection.set(Selection::default());
                        }
                    })),
                    Menu::ShowInFolder => {
                        let (paths, scope): (Vec<std::path::PathBuf>, _) = (chosen.iter().map(|i| i.path.clone().into()).collect(), scope.clone());
                        entry(&labels.show_in_folder, icons::Folder(), Rc::new(move || {
                            selection.set(Selection::default());
                            let paths = paths.clone();
                            scope.launch(async move {
                                if let Err(e) = kompoz::ui::shell::show_in_folder(paths).await {
                                    crate::platform::log(&format!("show in folder: {e:?}"));
                                }
                            });
                        }))
                    }
                    Menu::Send => {
                        let send_to = send_to.clone();
                        entry(&labels.send, icons::Send(), Rc::new(move || {
                            let (picking, it) = (send_to.picking.clone(), chosen.clone());
                            crate::ui::send::send(&send_to.konrul, &chosen, &move || picking.set(Some(it.clone())));
                            selection.set(Selection::default());
                        }))
                    }
                    Menu::Paste => {
                        let dir = into.as_ref().map(|(dir, _)| dir.clone()).unwrap_or_default();
                        entry(&labels.paste, icons::Download(), Rc::new(move || {
                            crate::konrul::paste(dir.clone());
                            selection.set(Selection::default());
                        }))
                    }
                    Menu::CopyPath => {
                        let (paths, clip) = (chosen.iter().map(|i| i.path.clone()).collect::<Vec<_>>().join("\n"), clipboard.clone());
                        entry(&labels.copy_path, icons::ContentCopy(), Rc::new(move || clip.set_text(AnnotatedString::from(paths.clone()))))
                    }
                }
            })
            .collect()
    })
}

/// What a click on a cell does, by the keys held: Shift a range from the last one clicked, Ctrl one more or less, a
/// plain click toggles while selecting, else opens.
#[derive(Debug, PartialEq)]
pub(crate) enum Click {
    Open,
    Select(Selection),
}

pub(crate) fn click_effect(sel: &Selection, id: i64, order: &[i64], ctrl: bool, shift: bool) -> Click {
    let mut s = sel.clone();
    if shift {
        s.select_range(order, id);
    } else if ctrl || sel.is_active() {
        s.toggle(id);
    } else {
        return Click::Open;
    }
    Click::Select(s)
}

/// The grid's (row, column) under `at` (the grid's own px), its rows those of [`sergi_index::wide`] (a header a row
/// of its own): from what is laid out, a point above or below it taken to the nearest row.
fn cell_at_point(state: &LazyGridState, at: Offset, columns: u32, before: i32, width: f32) -> Option<(usize, usize)> {
    let infos = state.layout_info().visible_items_info();
    let row = infos
        .iter()
        .min_by_key(|i| {
            let (top, bottom) = (i.offset().y as f32, (i.offset().y + i.size().height) as f32);
            if at.y < top { (top - at.y) as i64 } else if at.y > bottom { (at.y - bottom) as i64 } else { 0 }
        })
        .map(|i| grid_row(i.row(), before))?;
    let col = ((at.x / (width / columns.max(1) as f32)).floor().max(0.0) as usize).min(columns as usize - 1);
    Some((row, col))
}

/// The grid's own row of a laid-out line: the title above the first day (when there is one) counts as the first.
fn grid_row(row: i32, before: i32) -> usize {
    (row - before).max(0) as usize
}

/// Whether a mouse pressed on empty space has moved far enough to draw a box.
fn box_live(start: Offset, now: Offset) -> bool {
    const SLOP: f32 = 4.0;
    (now - start).get_distance() > SLOP
}

/// What the right-click menu offers for these (`item` the one under the mouse): what the selection bar offers for
/// the same items, hidden ones only taken out, trashed ones only restored or deleted for good.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Menu {
    Open,
    Edit,
    /// favourite (true) or not
    Favorite(bool),
    Trash,
    Restore,
    DeleteForever,
    TakeOut,
    /// To one of Konrul's devices (the one last sent to, else chosen).
    Send,
    /// What Konrul has (copied on another device, or come last) into the folder of the item under the mouse.
    Paste,
    /// The files in the desktop's file manager.
    ShowInFolder,
    CopyPath,
}

/// What the menu can offer beyond the items' own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Can {
    /// There is a file manager to show the files in ([`crate::platform::Feature::ShowInFolder`]).
    pub file_manager: bool,
    /// Konrul can send them ([`crate::ui::send::can_send`]).
    pub send: bool,
    /// Konrul has photos or videos to paste, and the item a folder to take them ([`paste_dir`]).
    pub paste: bool,
}

pub(crate) fn menu_for(item: &MediaItem, chosen: &[MediaItem], can: Can) -> Vec<Menu> {
    if chosen.iter().any(crate::safe::is_sealed) {
        return vec![Menu::Open, Menu::TakeOut];
    }
    if item.trashed {
        return vec![Menu::Open, Menu::CopyPath, Menu::Restore, Menu::DeleteForever];
    }
    let mut menu = vec![Menu::Open];
    if item.kind == MediaKind::Image {
        menu.push(Menu::Edit);
    }
    menu.push(Menu::Favorite(!chosen.iter().all(|i| i.favorite)));
    if can.send {
        menu.push(Menu::Send);
    }
    if can.paste {
        menu.push(Menu::Paste);
    }
    if can.file_manager {
        menu.push(Menu::ShowInFolder);
    }
    menu.push(Menu::CopyPath);
    menu.push(Menu::Trash);
    menu
}

impl Menu {
    /// The group it is in, in the menu's order: opening it, its favourite, its file (sent, shown, its path), what takes
    /// it away.
    fn group(self) -> u8 {
        match self {
            Menu::Open | Menu::Edit => 0,
            Menu::Favorite(_) => 1,
            Menu::Send | Menu::Paste | Menu::ShowInFolder | Menu::CopyPath => 2,
            Menu::Trash | Menu::Restore | Menu::DeleteForever | Menu::TakeOut => 3,
        }
    }
}

/// The folder Konrul pastes into from `item`'s menu, and its name: the one the item is in, where it is a file of this
/// computer (not a hidden album's).
pub(crate) fn paste_dir(item: &MediaItem) -> Option<(String, String)> {
    let path = std::path::Path::new(&item.path);
    if !path.is_absolute() {
        return None;
    }
    let dir = path.parent()?;
    let name = dir.file_name().unwrap_or(dir.as_os_str());
    Some((dir.to_string_lossy().into_owned(), name.to_string_lossy().into_owned()))
}

/// Whether a line parts each of `menu`'s items from the one before it: where a group ends and another begins.
pub(crate) fn lines_before(menu: &[Menu]) -> Vec<bool> {
    menu.iter().enumerate().map(|(i, m)| i > 0 && menu[i - 1].group() != m.group()).collect()
}

/// What the Delete key does to these: none for hidden ones (their bar asks first) or a mix in and out of the trash.
#[derive(Debug, PartialEq)]
pub(crate) enum DeleteKey {
    Trash,
    Forever,
}

pub(crate) fn delete_key_for(chosen: &[MediaItem]) -> Option<DeleteKey> {
    if chosen.is_empty() || chosen.iter().any(crate::safe::is_sealed) {
        None
    } else if chosen.iter().all(|i| i.trashed) {
        Some(DeleteKey::Forever)
    } else if chosen.iter().all(|i| !i.trashed) {
        Some(DeleteKey::Trash)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(id: i64, path: &str, trashed: bool) -> MediaItem {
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
            bucket_id: 0,
            bucket_name: String::new(),
            favorite: false,
            trashed,
            expires_ms: 0,
            offline: false,
        }
    }

    #[test]
    fn hidden_items_are_taken_out_never_trashed() {
        let one = photo(1, "vault:abc", false);
        assert_eq!(menu_for(&one, std::slice::from_ref(&one), Can { file_manager: true, send: true, paste: false }), vec![Menu::Open, Menu::TakeOut]);
        assert_eq!(delete_key_for(std::slice::from_ref(&one)), None);
        // (a selection with a hidden one in it: the key does nothing)
        assert_eq!(delete_key_for(&[one, photo(2, "/p/a.jpg", false)]), None);
    }

    #[test]
    fn trashed_items_are_restored_or_deleted_for_good() {
        let one = photo(1, "/p/a.jpg", true);
        assert_eq!(menu_for(&one, std::slice::from_ref(&one), Can { file_manager: true, send: true, paste: false }), vec![Menu::Open, Menu::CopyPath, Menu::Restore, Menu::DeleteForever]);
        assert_eq!(delete_key_for(&[one]), Some(DeleteKey::Forever));
    }

    #[test]
    fn library_items_get_the_whole_menu() {
        let one = photo(1, "/p/a.jpg", false);
        assert_eq!(menu_for(&one, std::slice::from_ref(&one), Can { file_manager: false, send: false, paste: false }), vec![Menu::Open, Menu::Edit, Menu::Favorite(true), Menu::CopyPath, Menu::Trash]);
        assert_eq!(delete_key_for(&[one]), Some(DeleteKey::Trash));
        assert_eq!(delete_key_for(&[]), None);
    }

    #[test]
    fn a_file_manager_shows_library_items_in_their_folder() {
        let one = photo(1, "/p/a.jpg", false);
        assert_eq!(
            menu_for(&one, std::slice::from_ref(&one), Can { file_manager: true, send: false, paste: false }),
            vec![Menu::Open, Menu::Edit, Menu::Favorite(true), Menu::ShowInFolder, Menu::CopyPath, Menu::Trash]
        );
    }

    #[test]
    fn konrul_sends_library_items_from_the_menu() {
        let one = photo(1, "/p/a.jpg", false);
        assert_eq!(
            menu_for(&one, std::slice::from_ref(&one), Can { file_manager: true, send: true, paste: false }),
            vec![Menu::Open, Menu::Edit, Menu::Favorite(true), Menu::Send, Menu::ShowInFolder, Menu::CopyPath, Menu::Trash]
        );
        // (with the file's group: a line before it, none after it)
        assert_eq!(lines_before(&[Menu::Open, Menu::Favorite(true), Menu::Send, Menu::CopyPath]), vec![false, true, true, false]);
    }

    #[test]
    fn konrul_pastes_into_a_library_items_folder() {
        let one = photo(1, "/home/me/Pictures/Trip/a.jpg", false);
        assert_eq!(
            menu_for(&one, std::slice::from_ref(&one), Can { file_manager: true, send: true, paste: true }),
            vec![Menu::Open, Menu::Edit, Menu::Favorite(true), Menu::Send, Menu::Paste, Menu::ShowInFolder, Menu::CopyPath, Menu::Trash]
        );
        // (with the file's group, as sending is)
        assert_eq!(lines_before(&[Menu::Favorite(true), Menu::Paste, Menu::CopyPath]), vec![false, true, false]);
        // never into the trash or a hidden album
        let all = Can { file_manager: true, send: true, paste: true };
        let trashed = photo(2, "/home/me/Pictures/a.jpg", true);
        assert!(!menu_for(&trashed, std::slice::from_ref(&trashed), all).contains(&Menu::Paste));
        let hidden = photo(3, "vault:abc", false);
        assert!(!menu_for(&hidden, std::slice::from_ref(&hidden), all).contains(&Menu::Paste));
    }

    #[test]
    fn a_photos_folder_is_where_konrul_pastes() {
        assert_eq!(paste_dir(&photo(1, "/home/me/Pictures/Trip/a.jpg", false)), Some(("/home/me/Pictures/Trip".to_string(), "Trip".to_string())));
        // (a disk's root has no name of its own: its path)
        assert_eq!(paste_dir(&photo(1, "/a.jpg", false)), Some(("/".to_string(), "/".to_string())));
        // no folder of this computer: a hidden photo, one that is only a name
        assert_eq!(paste_dir(&photo(1, "vault:abc", false)), None);
        assert_eq!(paste_dir(&photo(1, "a.jpg", false)), None);
    }

    #[test]
    fn a_line_parts_the_menus_groups() {
        // (opening, the favourite, the file, what takes it away: a line before each group but the first)
        let menu = [Menu::Open, Menu::Edit, Menu::Favorite(true), Menu::ShowInFolder, Menu::CopyPath, Menu::Trash];
        assert_eq!(lines_before(&menu), vec![false, false, true, true, false, true]);
        assert_eq!(lines_before(&[Menu::Open, Menu::CopyPath, Menu::Restore, Menu::DeleteForever]), vec![false, true, true, false]);
        assert_eq!(lines_before(&[Menu::Open, Menu::TakeOut]), vec![false, true]);
        assert_eq!(lines_before(&[]), Vec::<bool>::new());
    }

    #[test]
    fn a_box_starts_past_a_few_pixels() {
        let o = Offset::new(10.0, 10.0);
        assert!(!box_live(o, Offset::new(12.0, 11.0)));
        assert!(box_live(o, Offset::new(10.0, 20.0)));
    }

    #[test]
    fn the_title_counts_as_the_first_row() {
        assert_eq!(grid_row(0, 1), 0);
        assert_eq!(grid_row(3, 1), 2);
        assert_eq!(grid_row(2, 0), 2);
    }

    #[test]
    fn plain_click_opens_unless_selecting() {
        assert_eq!(click_effect(&Selection::default(), 2, &[1, 2, 3], false, false), Click::Open);
        let mut s = Selection::default();
        s.toggle(1);
        let Click::Select(after) = click_effect(&s, 2, &[1, 2, 3], false, false) else { panic!() };
        assert_eq!(after.ids(), vec![1, 2]);
    }

    #[test]
    fn ctrl_click_toggles() {
        let Click::Select(after) = click_effect(&Selection::default(), 2, &[1, 2, 3], true, false) else { panic!() };
        assert_eq!(after.ids(), vec![2]);
        let Click::Select(after) = click_effect(&after, 2, &[1, 2, 3], true, false) else { panic!() };
        assert!(after.is_empty());
    }

    #[test]
    fn shift_click_selects_the_run() {
        let order = [1, 2, 3, 4, 5];
        let Click::Select(s) = click_effect(&Selection::default(), 2, &order, true, false) else { panic!() };
        let Click::Select(s) = click_effect(&s, 4, &order, false, true) else { panic!() };
        assert_eq!(s.ids(), vec![2, 3, 4]);
    }
}
