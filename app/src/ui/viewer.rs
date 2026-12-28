//! The viewer: the items of the grid it was opened from, one page each; photos zoom (pinch, double tap), videos
//! open in a player (the system's until Plan 2's). A tap hides and shows the bars. A drag down (not zoomed in)
//! moves the page down and fades the viewer to the grid under it: let go past a fifth of the height, it closes;
//! before, it springs back. When the library changes under
//! it (a delete), it stays on the same item, or the next one; it closes when none is left.
//!
//! It opens out of the item's cell in the grid and closes into the cell of the item on screen (`flight.rs`); with no
//! cell to go to (opened from another app) it fades.

use crate::Res;
use crate::state::Library;
use crate::thumbs::{ThumbState, remember_thumbnail};
use crate::ui::flight::{self, Pose};
use crate::ui::info_sheet::InfoSheet;
use crate::ui::labels::full_date;
use sergi_index::{MediaItem, MediaKind, viewer_index_after_removal};
use kompoz::prelude::*;
use kompoz::ui::draw::{ContentDrawScope, DrawScope};
use kompoz::ui::layout::GraphicsLayerScope;
use kompoz::coil::{ImageData, StateListener};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

#[kompozable]
pub fn Viewer(
    library: Library,
    ids: Arc<[i64]>,
    start: usize,
    on_close: Rc<dyn Fn()>,
    on_play: Rc<dyn Fn(MediaItem)>,
    on_edit: Rc<dyn Fn(MediaItem)>,
) {
    // (keyed: another app may open something else while the viewer is up)
    let opened = (Arc::as_ptr(&ids) as *const u8 as usize, start);
    let shown = remember_keyed(opened, || mutable_state_of(ids.clone()));
    let pager = remember_pager_state(initial_page = start as i32, page_count = || shown.get().len() as i32);
    LaunchedEffect(opened, async {
        if pager.current_page() != start as i32 {
            pager.request_scroll_to_page(start as i32);
        }
    });
    let bars = remember(|| mutable_state_of(true));
    // A drag down to close: how far (px), whether a finger is on it, the viewer's height; whether the page on
    // screen is zoomed in (then its drags are its own).
    let pull = remember(|| mutable_state_of(0.0f32));
    let pulling = remember(|| mutable_state_of(false));
    let height = remember(|| mutable_state_of(1.0f32));
    let zoomed = remember(|| mutable_state_of(false));
    let springing = animate_float_as_state(if pulling.get() { pull.get() } else { 0.0 });
    let y = if pulling.get() { pull.get() } else { springing.get() };
    let progress = (y / height.get().max(1.0)).clamp(0.0, 1.0);
    let scale = 1.0 - 0.25 * progress;
    let info = remember(|| mutable_state_of(false));
    // The viewer pages through what it was opened on: the trash's items if opened in the trash, else the others; an
    // item that leaves that (deleted, trashed, restored) is gone from it.
    let in_trash = remember_keyed(opened, || {
        ids.first().and_then(|id| library.items.iter().find(|i| i.id == *id)).is_some_and(|i| i.trashed)
    });
    let by_id: Rc<HashMap<i64, usize>> = remember_keyed((Arc::as_ptr(&library.items) as *const u8 as usize, in_trash), || {
        Rc::new(library.items.iter().enumerate().filter(|(_, i)| i.trashed == in_trash).map(|(x, i)| (i.id, x)).collect())
    });
    // the cell it opens out of
    let first = remember_keyed(opened, || {
        let item = ids.get(start).and_then(|id| by_id.get(id)).map(|&x| &library.items[x])?;
        Some((flight::place(item.id)?, flight::shape(item)))
    });
    // The library changed: keep to the same item, or the next; close if nothing is left.
    let close = on_close.clone();
    LaunchedEffect(Arc::as_ptr(&library.items) as *const u8 as usize, async {
        if !library.loaded {
            return; // (opened from another app before the library's first read)
        }
        let old = shown.get();
        let new: Vec<i64> = old.iter().copied().filter(|id| by_id.contains_key(id)).collect();
        if new.len() != old.len() {
            match viewer_index_after_removal(&old, &new, pager.current_page() as usize) {
                None => close(),
                Some(at) => {
                    shown.set(Arc::from(new));
                    pager.request_scroll_to_page(at as i32);
                }
            }
        }
    });
    let current: Option<MediaItem> =
        shown.get().get(pager.current_page() as usize).and_then(|id| by_id.get(id)).map(|&x| library.items[x].clone());
    // Konrul's fling sends what is on screen.
    let shown_now = current.clone();
    LaunchedEffect(current.as_ref().map(|i| i.id), async {
        let shown: Vec<crate::platform::Shown> = shown_now.iter().cloned().map(crate::platform::Shown::Media).collect();
        crate::platform::set_shown(&shown);
    });
    DisposableEffect((), || on_dispose(|| crate::platform::set_shown(&[])));
    // Its way from and to the grid: 0 in the cell, 1 here; the cell, and the picture's shape.
    let way = remember_keyed(opened, || Animatable(if first.is_some() { 0.0f32 } else { 1.0 }));
    let from = remember_keyed(opened, || mutable_state_of(first));
    // (the bars wait for its end)
    let flying = remember_keyed(opened, || mutable_state_of(first.is_some()));
    let leaving = remember_keyed(opened, || mutable_state_of(false));
    let (w, f, l) = (way.clone(), flying.clone(), leaving.clone());
    let first_id = ids.get(start).copied();
    LaunchedEffect(opened, async move {
        if f.get() {
            // (its cell empties once the picture is off it: till then the grid's stands in for one not read yet)
            w.animate_to(
                1.0,
                animation_spec = Arc::new(tween(flight::MILLIS)),
                block = Some(Box::new(move |a: &Animatable<f32, AnimationVector1D>| {
                    if a.value() > 0.15 {
                        flight::set_away(first_id);
                    }
                })),
            )
            .await;
            if !l.get() {
                f.set(false);
            }
        }
    });
    // The grid under it follows: the item on screen has its cell there, empty.
    let settled = shown.get().get(pager.settled_page() as usize).copied();
    let still = !flying.get();
    LaunchedEffect((settled, still), async move {
        if still && let Some(id) = settled {
            flight::reveal(id);
            flight::set_away(Some(id));
        }
    });
    DisposableEffect((), || on_dispose(|| flight::set_away(None)));
    let scope = remember_coroutine_scope();
    let key_scope = scope.clone();
    let request_close: Rc<dyn Fn()> = {
        let (way, from, flying, leaving, pager, current, done) =
            (way.clone(), from.clone(), flying.clone(), leaving.clone(), pager.clone(), current.clone(), on_close.clone());
        Rc::new(move || {
            if leaving.get() {
                return;
            }
            leaving.set(true);
            flying.set(true);
            let (way, from, pager, current, done) = (way.clone(), from.clone(), pager.clone(), current.clone(), done.clone());
            scope.launch(async move {
                if pager.is_scroll_in_progress() {
                    pager.request_scroll_to_page(pager.current_page());
                }
                if let Some(item) = current {
                    if flight::place(item.id).is_none() {
                        // (the grid scrolls to it in its next frame)
                        flight::reveal(item.id);
                        with_frame_nanos(|_| ()).await;
                        with_frame_nanos(|_| ()).await;
                    }
                    let cell = flight::place(item.id);
                    flight::set_away(cell.map(|_| item.id));
                    from.set(cell.map(|c| (c, flight::shape(&item))));
                }
                way.animate_to(0.0, animation_spec = Arc::new(tween(flight::MILLIS))).await;
                flight::set_away(None);
                done();
            });
        })
    };
    let back = request_close.clone();
    BackHandler(on_back = move || back());
    // Full screen (F11) while the viewer is open: back takes it out of full screen first, closing the viewer ends it.
    let fullscreen = LocalWindowFullscreen.current();
    let leave = fullscreen.clone();
    BackHandler(enabled = fullscreen.is_fullscreen(), on_back = move || leave.set_fullscreen(false));
    let ending = fullscreen.clone();
    DisposableEffect((), move || {
        let ending = ending.clone();
        on_dispose(move || {
            if ending.is_fullscreen() {
                ending.set_fullscreen(false);
            }
        })
    });
    // A motion photo's video playing over it: its id (none once another page shows, or the picture moves).
    let moving = remember_keyed(opened, || mutable_state_of(None::<i64>));
    let plays = moving.clone();
    let quiet = flying.get() || progress > 0.0;
    LaunchedEffect((settled, quiet), async move {
        if plays.get().is_some() && (quiet || plays.get() != settled) {
            plays.set(None);
        }
    });
    // the ground: the theme's, then the photo on screen blurred under the theme's veil, as the home screen's; it
    // fades in as the picture flies in and out as it is pulled down
    let ground = MaterialTheme::color_scheme().background;
    let mut window = Modifier
        .fill_max_size()
        .draw_behind({
            let way = way.clone();
            move |s: &mut DrawScope<'_>| s.draw_rect(ground.copy(alpha = (1.0 - progress) * way.value()))
        })
        .on_size_changed({
            let h = height.clone();
            move |s: IntSize| h.set(s.height as f32)
        });
    if !zoomed.get() && !leaving.get() {
        let (p1, p2, p3, d1, d2, d3, h, close) =
            (pull.clone(), pull.clone(), pull.clone(), pulling.clone(), pulling.clone(), pulling.clone(), height.clone(), request_close.clone());
        window = window.pointer_input(("pull", shown.get().len()), move |s: kompoz::ui::input::PointerInputScope| {
            let (p1, p2, p3, d1, d2, d3, h, close) = (p1.clone(), p2.clone(), p3.clone(), d1.clone(), d2.clone(), d3.clone(), h.clone(), close.clone());
            async move {
                s.detect_vertical_drag_gestures(move |_, dy: f32| p1.set((p1.get() + dy).max(0.0)))
                    .on_drag_start(move |_| {
                        p2.set(0.0);
                        d1.set(true);
                    })
                    .on_drag_end(move || {
                        // past a fifth of the height: closed; else back
                        if p3.get() > h.get() / 5.0 {
                            close(); // (from where it was let go)
                        } else {
                            d2.set(false);
                        }
                    })
                    .on_drag_cancel(move || d3.set(false))
                    .await
            }
        });
    }
    // a desktop's keys and wheel: left and right the next one (zoomed in: they pan, up and down too), + and − zoom
    // (with Ctrl or not; Ctrl+0 back to the whole), the wheel zooms about the pointer, Space plays a video (Ctrl or
    // Alt with the wheel are the zoomable's own)
    // (the zoom of the photo on screen, with its page: a video's page has none)
    let zoom_slot: Rc<std::cell::RefCell<Option<(i32, ZoomableState)>>> = remember(|| Rc::new(std::cell::RefCell::new(None)));
    let zoom_now = {
        let (slot, pager) = (zoom_slot.clone(), pager.clone());
        move || slot.borrow().as_ref().filter(|(p, _)| *p == pager.current_page()).map(|(_, z)| z.clone())
    };
    let focus_requester = remember(FocusRequester::new);
    let fr = focus_requester.clone();
    // (the keys are the viewer's while nothing is over it; again when the editor or the player closes)
    let top = crate::ui::root::on_top(crate::ui::root::remember_layer());
    LaunchedEffect(top, async move {
        if top {
            fr.request_focus();
        }
    });
    let keys = {
        let (pager, zoom_now, scope, current, on_play, zoomed, count) =
            (pager.clone(), zoom_now.clone(), key_scope.clone(), current.clone(), on_play.clone(), zoomed.clone(), shown.get().len() as i32);
        let fullscreen = fullscreen.clone();
        move |e: &KeyEvent| -> bool {
            if e.r#type != KeyEventType::KeyDown {
                return false;
            }
            if let Some(on) = fullscreen_key(e.key, fullscreen.is_fullscreen()) {
                fullscreen.set_fullscreen(on);
                return true;
            }
            let zoom = |factor: Option<f32>| {
                let Some(z) = zoom_now() else { return };
                scope.launch(async move {
                    match factor {
                        Some(f) => z.zoom_by(f).await,
                        None => z.reset_zoom().await,
                    }
                });
            };
            let page = pager.current_page();
            match e.key {
                Key::DirectionLeft | Key::DirectionRight if !zoomed.get() => {
                    let to = if e.key == Key::DirectionLeft { page - 1 } else { page + 1 };
                    if (0..count).contains(&to) {
                        pager.request_scroll_to_page(to);
                    }
                    true
                }
                Key::DirectionLeft | Key::DirectionRight | Key::DirectionUp | Key::DirectionDown => {
                    // (zoomed in: the picture moves the other way, showing what is that way)
                    const STEP: f32 = 100.0;
                    let by = match e.key {
                        Key::DirectionLeft => Offset::new(STEP, 0.0),
                        Key::DirectionRight => Offset::new(-STEP, 0.0),
                        Key::DirectionUp => Offset::new(0.0, STEP),
                        _ => Offset::new(0.0, -STEP),
                    };
                    let Some(z) = zoom_now().filter(|_| zoomed.get()) else { return false };
                    scope.launch(async move { z.pan_by(by).await });
                    true
                }
                Key::Equals | Key::Plus | Key::NumPadAdd => {
                    zoom(Some(1.5));
                    true
                }
                Key::Minus | Key::NumPadSubtract => {
                    zoom(Some(1.0 / 1.5));
                    true
                }
                Key::Zero if e.is_ctrl_pressed() => {
                    zoom(None);
                    true
                }
                Key::Spacebar => match current.clone() {
                    Some(item) if item.kind == MediaKind::Video => {
                        on_play(item);
                        true
                    }
                    _ => false,
                },
                _ => false,
            }
        }
    };
    let wheel = {
        let (zoom_now, scope) = (zoom_now.clone(), key_scope.clone());
        move |_: &kompoz::ui::input::AwaitPointerEventScope, e: &kompoz::ui::input::PointerEvent| {
            let m = e.keyboard_modifiers;
            if m.is_ctrl_pressed() || m.is_alt_pressed() {
                return;
            }
            let Some(c) = e.changes.first() else { return };
            let dy: f32 = e.changes.iter().map(|c| c.scroll_delta.y).sum();
            let Some(z) = zoom_now() else { return };
            if dy == 0.0 {
                return;
            }
            let at = c.position;
            scope.launch(async move { z.zoom_by(wheel_zoom(dy), centroid = at).await });
            for c in &e.changes {
                c.consume();
            }
        }
    };
    window = window
        .on_pointer_event(kompoz::ui::input::PointerEventType::Scroll, on_event = wheel)
        .focus_requester(&focus_requester)
        .on_key_event(keys)
        .focusable();
    let pulled = progress > 0.0;
    let wide = zoomed.clone();
    let end = move |size: Size, picture: Size| {
        // (zoomed in, the picture fills the window)
        let shown = if wide.get() { size } else { Size::new(picture.width * scale, picture.height * scale) };
        Pose { middle: Offset::new(size.width / 2.0, size.height / 2.0 + y), scale, shown }
    };
    let pose_now = {
        let (way, from) = (way.clone(), from.clone());
        Rc::new(move |size: Size| match from.get() {
            Some((cell, shape)) if way.value() < 1.0 => {
                let picture = flight::fitted(shape, size);
                Some(flight::pose(cell, picture, end(size, picture), way.value()))
            }
            _ => None,
        })
    };
    let (cut, moved, faded, no_cell) = (pose_now.clone(), pose_now, way.clone(), from.clone());
    let on_way = flying.get();
    Box(
        modifier = window,
        content = move || {
            let (by_id, items, on_play) = (by_id.clone(), library.items.clone(), on_play.clone());
            let (cut, moved, faded, no_cell) = (cut.clone(), moved.clone(), faded.clone(), no_cell.clone());
            let zoomed_report = zoomed.clone();
            let clip = moving.clone();
            let current_page = pager.current_page();
            {
                let (way, shown) = (faded.clone(), current.clone());
                Box(
                    modifier = Modifier.fill_max_size().graphics_layer_block(move |l: &mut GraphicsLayerScope| l.alpha = (1.0 - progress) * way.value()),
                    content = move || crate::ui::shell::PhotoGround(shown.clone()),
                );
            }
            HorizontalPager(
                pager.clone(),
                modifier = Modifier
                    .fill_max_size()
                    .draw_with_content(move |s: &mut ContentDrawScope<'_>| match cut(s.size()) {
                        Some(p) => {
                            let (w, h) = (p.shown.width / 2.0, p.shown.height / 2.0);
                            s.clip_rect(p.middle.x - w, p.middle.y - h, p.middle.x + w, p.middle.y + h, block = |s| s.draw_content());
                        }
                        None => s.draw_content(),
                    })
                    .graphics_layer_block(move |l: &mut GraphicsLayerScope| {
                        let size = l.size();
                        let p = moved(size);
                        let (middle, scale) = p.map_or((Offset::new(size.width / 2.0, size.height / 2.0 + y), scale), |p| (p.middle, p.scale));
                        l.translation_x = middle.x - size.width / 2.0;
                        l.translation_y = middle.y - size.height / 2.0;
                        l.scale_x = scale;
                        l.scale_y = scale;
                        l.alpha = if no_cell.get().is_none() { faded.value() } else { 1.0 };
                    }),
                page_spacing = 8.dp(),
                key = Some(Rc::new({
                    let shown = shown.clone();
                    move |p: i32| LazyKey::from(shown.get()[p as usize])
                })),
                page_content = move |p: i32| {
                    let id = shown.get()[p as usize];
                    let Some(&x) = by_id.get(&id) else { return };
                    let toggle = {
                        let bars = bars.clone();
                        Rc::new(move || bars.set(!bars.get())) as Rc<dyn Fn()>
                    };
                    // (the page on screen says whether it is zoomed in)
                    let on_zoom: Rc<dyn Fn(bool)> = {
                        let z = zoomed_report.clone();
                        let current = p == current_page;
                        Rc::new(move |zoomed_in: bool| {
                            if current && z.get() != zoomed_in {
                                z.set(zoomed_in);
                            }
                        })
                    };
                    // (the page on screen hands over its zoom, for the keys and the wheel)
                    let on_state: Rc<dyn Fn(ZoomableState)> = {
                        let (slot, current) = (zoom_slot.clone(), p == current_page);
                        Rc::new(move |z: ZoomableState| {
                            if current {
                                *slot.borrow_mut() = Some((p, z));
                            }
                        })
                    };
                    // (in a box: a pager puts a page's own children side by side)
                    let (item, clip, leaving, flying, on_play) = (items[x].clone(), clip.clone(), leaving.clone(), flying.clone(), on_play.clone());
                    Box(
                        modifier = Modifier.fill_max_size(),
                        content = move || match item.kind {
                            MediaKind::Image => {
                                // (keyed by its change time: a photo overwritten by the editor loads again)
                                key(&(item.id, item.modified_ms), || PhotoPage(item.clone(), leaving.clone(), toggle.clone(), on_zoom.clone(), on_state.clone()));
                                if clip.get() == Some(id) {
                                    let clip = clip.clone();
                                    MotionClip(item.clone(), Rc::new(move || clip.set(None)));
                                }
                            }
                            MediaKind::Video => VideoPage(item.clone(), flying.clone(), toggle.clone(), on_play.clone()),
                        },
                    );
                },
            );
            // (the bars stay out of a drag down)
            if bars.get() && !pulled && !on_way {
                let (close, current) = (request_close.clone(), current.clone());
                TopBar(current, close);
            }
            // a wide window's mouse: the previous and next one on the picture's sides, with the bars
            if bars.get() && !pulled && !on_way && !cfg!(target_os = "android") && sergi_index::wide::is_wide(crate::ui::window_width_dp()) {
                let (page, count) = (pager.current_page(), shown.get().len() as i32);
                for next in [false, true] {
                    let to = if next { page + 1 } else { page - 1 };
                    if !(0..count).contains(&to) {
                        continue;
                    }
                    let p = pager.clone();
                    key(&next, || {
                        let p = p.clone();
                        Box(
                            modifier = Modifier.align(if next { Alignment::CenterEnd } else { Alignment::CenterStart }).padding(12.dp()),
                            content = move || {
                                let p = p.clone();
                                IconButton(
                                    on_click = move || p.request_scroll_to_page(to),
                                    content = move || {
                                        let (icon, label) = if next {
                                            (crate::ui::icons::KeyboardArrowRight(), Res::string::viewer_next())
                                        } else {
                                            (crate::ui::icons::KeyboardArrowLeft(), Res::string::viewer_previous())
                                        };
                                        crate::ui::tip::TipIcon(icon, Some(string_resource(label)), tint = MaterialTheme::color_scheme().on_surface);
                                    },
                                );
                            },
                        );
                    });
                }
            }
            if bars.get()
                && !pulled
                && !on_way
                && let Some(item) = current.clone()
            {
                let _ = crate::moving::version();
                if crate::moving::is_motion(&item) && moving.get().is_none() {
                    let (id, moving) = (item.id, moving.clone());
                    MotionButton(Rc::new(move || moving.set(Some(id))));
                }
                let info = info.clone();
                crate::ui::actions::ViewerBar(
                    item,
                    library.konrul.clone(),
                    on_edit.clone(),
                    Rc::new(move || info.set(true)),
                    modifier = Modifier.align(Alignment::BottomCenter),
                );
            }
            // (a sheet would show over the hidden albums' lock)
            if info.get()
                && crate::vault::area() != crate::vault::Area::Locked
                && let Some(item) = current.clone()
            {
                let info = info.clone();
                InfoSheet(item, Rc::new(move || info.set(false)));
            }
        },
    );
}

#[kompozable]
fn TopBar(item: Option<MediaItem>, on_back: Rc<dyn Fn()>) {
    let (date, time) = match &item {
        Some(i) => full_date(i.sort_time_ms()),
        None => (String::new(), String::new()),
    };
    // "13 Aralık, 2026  23:31" (the time smaller) over "IMG_1234.jpg  |  Malta, Ħal Għargħur" (the place once
    // known), the name scrolling when it doesn't fit
    let _ = crate::places::version();
    let place = item.as_ref().and_then(|i| crate::places::place_of(i.id)).map(|p| crate::places::label(&p));
    let under = item.as_ref().map(|i| name_line(&i.path, place.as_deref())).unwrap_or_default();
    Row(
        modifier = Modifier
            .fill_max_width()
            // (frosted: the picture behind it lightly blurred, the bar's own icons and text sharp over it)
            .then(crate::ui::glass::bar())
            .window_insets_padding(WindowInsets::status_bars())
            .padding_hv(8.dp(), 10.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let back = on_back.clone();
            IconButton(
                on_click = move || back(),
                content = || {
                    crate::ui::tip::TipIcon(
                        crate::ui::icons::ArrowBack(),
                        Some(string_resource(Res::string::back())),
                        tint = MaterialTheme::color_scheme().on_surface,
                    )
                },
            );
            Column(
                modifier = Modifier.weight(1.0).padding_sides(start = 8.dp()),
                content = move || {
                    let (date, time) = (date.clone(), time.clone());
                    Row(
                        content = move || {
                            Text(date.clone(), modifier = Modifier.align_by_baseline(), color = MaterialTheme::color_scheme().on_surface, font_size = DATE_SP.sp(), max_lines = 1);
                            Text(
                                time.clone(),
                                modifier = Modifier.align_by_baseline().padding_sides(start = 8.dp()),
                                color = MaterialTheme::color_scheme().on_surface,
                                font_size = (DATE_SP * TIME_SHARE).sp(),
                                max_lines = 1,
                            );
                        },
                    );
                    Text(
                        under.clone(),
                        modifier = Modifier.basic_marquee(iterations = i32::MAX),
                        color = MaterialTheme::color_scheme().on_surface_variant,
                        style = MaterialTheme::typography().body_medium,
                        max_lines = 1,
                    );
                },
            );
        },
    );
}

/// The top bar's date, and its time beside it at this share of the date's size.
const DATE_SP: f32 = 18.0;
const TIME_SHARE: f32 = 0.7;

/// The top bar's second line: the file's name (its extension too), with the place once known.
fn name_line(path: &str, place: Option<&str>) -> String {
    let name = path.rsplit('/').next().unwrap_or_default();
    match place {
        Some(p) => format!("{name}  |  {p}"),
        None => name.to_string(),
    }
}

/// An item's thumbnail where the item will be.
#[kompozable]
fn Preview(item: MediaItem) {
    let (small, sharper) = (remember_thumbnail(item.clone(), 256), remember_thumbnail(item, 512));
    for thumb in [small, sharper] {
        let picture = match thumb {
            ThumbState::Ready(path) => ImageData::from(path.to_string_lossy().to_string()),
            ThumbState::Bytes(b) => ImageData::Bytes(b),
            ThumbState::Pending | ThumbState::Failed => continue,
        };
        AsyncImage(picture, None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Fit);
    }
}

/// A photo as the viewers ask for it: a JPEG scaled down as it is decoded (a big one is there several times as fast).
#[kompozable]
pub(crate) fn photo_request(data: ImageData) -> ImageRequest {
    ImageRequest::Builder(&LocalPlatformContext.current()).data(data).allow_jpeg_dct_scaling(true).build()
}

#[kompozable]
fn PhotoPage(item: MediaItem, leaving: MutableState<bool>, on_tap: Rc<dyn Fn()>, on_zoom: Rc<dyn Fn(bool)>, on_state: Rc<dyn Fn(ZoomableState)>) {
    let zoom = remember_zoomable_state(zoom_spec = ZoomSpec(max_zoom_factor = 8.0));
    let handed = zoom.clone();
    SideEffect(move || on_state(handed.clone()));
    // zoomed in or not (a drag down closes the viewer only when not)
    let zoomed_in = zoom.zoom_fraction().is_some_and(|f| f > 0.01);
    SideEffect(move || on_zoom(zoomed_in));
    // (closing zoomed in: back to the whole picture on the way)
    let (leaves, whole) = (leaving.get(), zoom.clone());
    LaunchedEffect(leaves, async move {
        if leaves && zoomed_in {
            whole.reset_zoom(animation_spec = Arc::new(tween(flight::MILLIS))).await;
        }
    });
    let failed = remember(|| mutable_state_of(false));
    let located = zoom.clone();
    let failed_set = failed.clone();
    // (an encrypted photo is opened in memory, on a worker)
    let sealed = crate::safe::is_sealed(&item);
    let bytes = remember(|| mutable_state_of(None::<Arc<[u8]>>));
    let (read, to, trouble) = (item.clone(), bytes.clone(), failed.clone());
    LaunchedEffect(item.id, async move {
        if sealed {
            let b = with_context_background(Dispatchers::IO, move || async move { crate::safe::content(&read) }).await;
            trouble.set(b.is_none());
            to.set(b.map(Arc::from));
        }
    });
    let model = match bytes.get() {
        Some(b) => Some(ImageData::Bytes(b)),
        None => (!sealed).then(|| ImageData::from(item.path.clone())),
    };
    // a photo (a big one above all) takes a moment to decode: its thumbnail meanwhile (the grid's is there at once, a
    // sharper one soon)
    let loaded = remember(|| mutable_state_of(false));
    if !loaded.get() && !failed.get() {
        Preview(item.clone());
    }
    let opened = remember(std::time::Instant::now);
    let shown = loaded.clone();
    if let Some(model) = model {
        AsyncImage(
            photo_request(model),
            None,
            modifier = Modifier
                .fill_max_size()
                .zoomable(zoom.clone(), on_click = Some(Rc::new(move |_| on_tap()) as Rc<dyn Fn(Offset)>)),
            content_scale = ContentScale::Inside,
            on_success = Some(Rc::new(move |s: &AsyncImagePainterState| {
                if !shown.get() {
                    shown.set(true);
                    crate::perf::took("opening a photo", opened);
                }
                if let Some(p) = s.painter() {
                    located.set_content_location(
                        ZoomableContentLocation.scaled_inside_and_center_aligned(Some(p.intrinsic_size())),
                    );
                }
            }) as StateListener),
            on_error = Some(Rc::new(move |_: &AsyncImagePainterState| failed_set.set(true)) as StateListener),
        );
    }
    if failed.get() {
        Box(
            modifier = Modifier.fill_max_size(),
            content_alignment = Alignment::Center,
            content = || Text(string_resource(Res::string::couldnt_open()), color = Color::White),
        );
    }
}

/// What plays a motion photo's video, at the top left under the viewer's bar.
#[kompozable]
fn MotionButton(on_click: Rc<dyn Fn()>) {
    Box(
        modifier = Modifier.window_insets_padding(WindowInsets::status_bars()).padding_sides(start = 12.dp(), top = 72.dp()),
        content = move || {
            let click = on_click.clone();
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(18.dp()))
                    .background(Color::Black.copy(alpha = 0.55))
                    .clickable(on_click = move || click())
                    .padding_hv(12.dp(), 8.dp()),
                vertical_alignment = Alignment::CenterVertically,
                horizontal_arrangement = Arrangement::spaced_by(6.dp()),
                content = || {
                    VectorIcon(crate::ui::icons::MotionPhotosOn(), None, tint = Color::White, modifier = Modifier.size(20.dp()));
                    Text(string_resource(Res::string::play()), color = Color::White, style = MaterialTheme::typography().label_large);
                },
            );
        },
    );
}

/// A motion photo's video over it, once; a tap ends it.
#[kompozable]
fn MotionClip(item: MediaItem, on_end: Rc<dyn Fn()>) {
    crate::player::own::use_own_engine();
    let player = kompoz::media_player::remember_video_player_state();
    let (opening, photo, end) = (player.clone(), item.clone(), on_end.clone());
    LaunchedEffect(item.id, async move {
        let ended = end.clone();
        opening.set_on_playback_ended(Some(Rc::new(move || ended())));
        match with_context_background(Dispatchers::IO, move || async move { crate::moving::video_of(&photo) }).await {
            Some(file) => opening.open_uri(file.to_string_lossy().to_string()),
            None => end(),
        }
    });
    let (failed, gone) = (player.error().is_some(), on_end.clone());
    LaunchedEffect(failed, async move {
        if failed {
            gone();
        }
    });
    // (the clock runs a moment before its frames show)
    let started = player.current_time() > 0.2;
    Box(
        modifier = Modifier.fill_max_size().background(Color::Black).clickable(on_click = move || on_end()),
        content = move || {
            kompoz::media_player::VideoPlayerSurface(
                player.clone(),
                modifier = Modifier.fill_max_size(),
            );
            // (the picture until then)
            if !started {
                Preview(item.clone());
            }
        },
    );
}

#[kompozable]
fn VideoPage(item: MediaItem, flying: MutableState<bool>, on_tap: Rc<dyn Fn()>, on_play: Rc<dyn Fn(MediaItem)>) {
    let play = item.clone();
    // its labels (Dolby Vision, HDR10, 4K60…), read from the file in the background
    let format = remember_keyed(item.id, || mutable_state_of(None::<sergi_index::video_format::VideoFormat>));
    let (path, found) = (item.path.clone(), format.clone());
    LaunchedEffect(item.id, async move {
        found.set(crate::player::own::format_of(path).await);
    });
    Box(
        modifier = Modifier.fill_max_size().clickable(on_click = move || on_tap()),
        content_alignment = Alignment::Center,
        content = move || {
            Preview(item.clone());
            if flying.get() {
                return; // (only the picture moves)
            }
            if let Some(f) = format.get() {
                VideoLabels(f);
            }
            let play = play.clone();
            FilledIconButton(
                on_click = move || on_play(play.clone()),
                modifier = Modifier.size(72.dp()),
                content = || {
                    crate::ui::tip::TipIcon(
                        crate::ui::icons::PlayArrow(),
                        Some(string_resource(Res::string::play())),
                        modifier = Modifier.size(40.dp()),
                    )
                },
            );
        },
    );
}

/// A video's labels at the top left, under the viewer's bar: its dynamic range, its size and rate.
#[kompozable]
fn VideoLabels(format: sergi_index::video_format::VideoFormat) {
    let labels: Vec<String> = format.hdr_label().map(str::to_string).into_iter().chain(format.quality_label()).collect();
    if labels.is_empty() {
        return;
    }
    Box(
        modifier = Modifier.fill_max_size().window_insets_padding(WindowInsets::status_bars()).padding_sides(start = 12.dp(), top = 72.dp()),
        content_alignment = Alignment::TopStart,
        content = move || {
            Row(
                horizontal_arrangement = Arrangement::spaced_by(6.dp()),
                content = || {
                    for l in labels.clone() {
                        Text(
                            l,
                            color = Color::White,
                            style = MaterialTheme::typography().label_medium,
                            modifier = Modifier
                                .clip(RoundedCornerShape(6.dp()))
                                .background(Color::Black.copy(alpha = 0.55))
                                .border(1.dp(), Color::White.copy(alpha = 0.35), std::sync::Arc::new(RoundedCornerShape(6.dp())))
                                .padding_hv(8.dp(), 3.dp()),
                        );
                    }
                },
            );
        },
    );
}

/// What a key does to the window's full screen (the new state), if anything: F11 takes it full screen and back,
/// Escape only back (else it is the viewer's own back).
fn fullscreen_key(key: Key, fullscreen: bool) -> Option<bool> {
    match key {
        Key::F11 => Some(!fullscreen),
        Key::Escape if fullscreen => Some(false),
        _ => None,
    }
}

/// The zoom for a wheel's turn: a notch (1) a quarter in or out, a touchpad's small steps their share of it.
fn wheel_zoom(dy: f32) -> f32 {
    1.25f32.powf(-dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f11_takes_the_viewer_full_screen_and_back_escape_only_back() {
        assert_eq!(fullscreen_key(Key::F11, false), Some(true));
        assert_eq!(fullscreen_key(Key::F11, true), Some(false));
        assert_eq!(fullscreen_key(Key::Escape, true), Some(false));
        // (Escape, not full screen: the viewer's own back)
        assert_eq!(fullscreen_key(Key::Escape, false), None);
        assert_eq!(fullscreen_key(Key::Spacebar, true), None);
    }

    #[test]
    fn the_files_name_under_the_date_its_time_smaller() {
        assert_eq!(name_line("/storage/emulated/0/DCIM/Camera/IMG_1234.jpg", None), "IMG_1234.jpg");
        assert_eq!(name_line("/home/k/Pictures/deniz.mp4", Some("Malta, Ħal Għargħur")), "deniz.mp4  |  Malta, Ħal Għargħur");
        assert!((DATE_SP * TIME_SHARE - 12.6).abs() < 1e-4);
    }

    #[test]
    fn a_notch_zooms_by_a_quarter_a_touchpad_by_its_share() {
        assert!((wheel_zoom(-1.0) - 1.25).abs() < 1e-4);
        assert!((wheel_zoom(1.0) - 0.8).abs() < 1e-4);
        let small = wheel_zoom(-0.1);
        assert!(small > 1.0 && small < 1.03);
    }
}
