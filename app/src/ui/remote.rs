//! Another device's photos and videos, through Konrul: a grid of them, newest first, a photo opened at a screen's size (SD) or whole (HD), a video
//! played from Konrul's stream, and "Save here" (into Pictures/Sergi).

use crate::Res;
use crate::konrul::RemoteItem;
use kompoz::prelude::*;
use std::rc::Rc;

/// The device looked through: its id and name.
fn open_state() -> &'static MutableState<Option<(String, String)>> {
    static OPEN: std::sync::OnceLock<MutableState<Option<(String, String)>>> = std::sync::OnceLock::new();
    OPEN.get_or_init(|| mutable_state_of(None))
}

pub fn open(device: String, name: String) {
    open_state().set(Some((device, name)));
}

pub fn opened() -> Option<(String, String)> {
    open_state().get()
}

fn close() {
    open_state().set(None);
}

/// What an error code tells the user.
fn why(code: &str) -> StringResource {
    match code {
        "not_shared" => Res::string::remote_not_shared(),
        "no_permission" => Res::string::remote_no_permission(),
        "device_offline" | "no_device" | "not_paired" | "timeout" => Res::string::remote_offline(),
        _ => Res::string::remote_failed(),
    }
}

#[derive(Clone, PartialEq)]
struct Loaded {
    items: Vec<RemoteItem>,
    next: Option<usize>,
    error: Option<String>,
    loading: bool,
}

#[kompozable]
pub fn RemoteScreen(device: String, name: String) {
    let viewing = remember(|| mutable_state_of(None::<usize>));
    let v = viewing.clone();
    BackHandler(on_back = move || if v.get().is_some() { v.set(None) } else { close() });
    LaunchedEffect((), async move { read_previews().await });
    let loaded = remember_keyed(device.clone(), || mutable_state_of(Loaded { items: Vec::new(), next: Some(0), error: None, loading: false }));
    // the next page, when asked for (the first at once)
    let want = remember_keyed(device.clone(), || mutable_state_of(0usize));
    let (dev, l) = (device.clone(), loaded.clone());
    let wanted = want.get();
    LaunchedEffect((device.clone(), wanted), async move {
        let now = l.get();
        let Some(offset) = now.next.filter(|o| *o == wanted) else { return };
        l.set(Loaded { loading: true, ..now });
        let d = dev.clone();
        let page = with_context_background(Dispatchers::IO, move || async move { crate::remote::page(&d, offset) }).await;
        let mut now = l.get();
        now.loading = false;
        match page {
            Ok(p) => {
                now.next = crate::konrul::next_offset(&p);
                now.items.extend(p.items);
            }
            Err(code) => now.error = Some(code),
        }
        l.set(now);
    });
    // (the cache of files gone from that device, or changed on it, swept once the screen opens)
    let swept = device.clone();
    LaunchedEffect(device.clone(), async move {
        with_context_background(Dispatchers::IO, move || async move { crate::remote::sweep(&swept) }).await;
    });
    let state = loaded.get();
    Scaffold(
        top_bar = {
            let name = name.clone();
            move || {
                let name = name.clone();
                Column(content = move || {
                    let name = name.clone();
                    TopAppBar(
                        title = {
                            let name = name.clone();
                            move || Text(name.clone(), max_lines = 1)
                        },
                        navigation_icon = || {
                            IconButton(on_click = close, content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back()))));
                        },
                        actions = || SaveCount(MaterialTheme::color_scheme().on_surface_variant),
                    );
                    SaveLine();
                });
            }
        },
        content = {
            let (device, state, want, viewing) = (device.clone(), state.clone(), want.clone(), viewing.clone());
            move |padding: PaddingValues| {
                let (device, state, want, viewing) = (device.clone(), state.clone(), want.clone(), viewing.clone());
                Box(
                    modifier = Modifier.padding_values(padding).fill_max_size(),
                    content_alignment = Alignment::Center,
                    content = move || {
                        if let Some(code) = state.error.clone().filter(|_| state.items.is_empty()) {
                            Text(
                                string_resource(why(&code)),
                                style = MaterialTheme::typography().body_large,
                                color = MaterialTheme::color_scheme().on_surface_variant,
                                text_align = TextAlign::Center,
                                modifier = Modifier.padding(32.dp()),
                            );
                            return;
                        }
                        if state.items.is_empty() {
                            if state.loading || state.next.is_some() {
                                IndeterminateCircularProgressIndicator();
                            } else {
                                Text(string_resource(Res::string::remote_empty()), color = MaterialTheme::color_scheme().on_surface_variant);
                            }
                            return;
                        }
                        let items = Rc::new(state.items.clone());
                        let next = state.next;
                        let (device, want, viewing) = (device.clone(), want.clone(), viewing.clone());
                        LazyVerticalGrid(
                            columns = GridCells::Adaptive(96.dp()),
                            modifier = Modifier.fill_max_size(),
                            horizontal_arrangement = Arrangement::spaced_by(2.dp()),
                            vertical_arrangement = Some(Arrangement::spaced_by(2.dp())),
                            content = move |this: &mut LazyGridScope| {
                                let (items, device, want, viewing) = (items.clone(), device.clone(), want.clone(), viewing.clone());
                                let count = items.len() as i32;
                                this.items(
                                    count,
                                    item_content = move |i: i32| {
                                        let i = i as usize;
                                        // (near the end: the next page)
                                        if let Some(n) = next
                                            && i + 24 >= items.len()
                                            && want.get() != n
                                        {
                                            want.set(n);
                                        }
                                        let v = viewing.clone();
                                        Box(
                                            modifier = Modifier.aspect_ratio(1.0).background(Color::White.copy(alpha = 0.06)).clickable(on_click = move || v.set(Some(i))),
                                            content = {
                                                let (device, item) = (device.clone(), items[i].clone());
                                                move || Thumb(device.clone(), item.clone())
                                            },
                                        );
                                    },
                                );
                            },
                        );
                    },
                );
            }
        },
    );
    if let Some(i) = viewing.get()
        && let Some(item) = state.items.get(i).cloned()
    {
        let v = viewing.clone();
        let close: Rc<dyn Fn()> = Rc::new(move || v.set(None));
        RemoteViewer(device.clone(), item, close.clone(), close);
    }
}

/// Whether this phone's Konrul makes the lighter copy of a computer's video, read into [`previews`].
async fn read_previews() {
    let offered = with_context_background(Dispatchers::IO, || async {
        crate::konrul::call("status", crate::konrul::params(|_| {})).is_ok_and(|s| crate::konrul::offers(&s, "files.stream.preview"))
    })
    .await;
    previews().set(offered);
}

/// A video asked for again in the other quality (by the player's SD/HD, from a thread): opened on the UI's thread,
/// where opening is listened to. Always there: the player may have come from [`RemoteOne`], gone by then.
#[kompozable]
pub fn RemoteReopen() {
    let again = reopen().get();
    LaunchedEffect(again.as_ref().map(|p| p.source.clone()), async move {
        if let Some(p) = again {
            reopen().set(None);
            playing().set(Some(p.clone()));
            crate::platform::open_keeping_origin(crate::platform::OpenRequest::Video { source: p.source, title: p.item.name });
        }
    });
}

/// One photo or video of another device that another app asked Sergi to show (Raf's, by its path there): as the
/// grid's viewer shows it, SD first. `on_handed`: a video given to the player (this screen goes, the player stays).
#[kompozable]
pub fn RemoteOne(device: String, item: RemoteItem, on_close: Rc<dyn Fn()>, on_handed: Rc<dyn Fn()>) {
    // (what Konrul can do read first: a video's SD needs it)
    let ready = remember_keyed(item.key(), || mutable_state_of(false));
    let r = ready.clone();
    LaunchedEffect(item.key(), async move {
        read_previews().await;
        r.set(true);
    });
    if ready.get() {
        RemoteViewer(device, item, on_close, on_handed);
    } else {
        Box(modifier = Modifier.fill_max_size().background(Color::Black), content_alignment = Alignment::Center, content = || {
            IndeterminateCircularProgressIndicator(color = Color::White)
        });
    }
}

/// A cell's picture, fetched into the cache.
#[kompozable]
fn Thumb(device: String, item: RemoteItem) {
    // (one in the cache shown at once: a cell scrolled back to is composed anew)
    let (d0, i0) = (device.clone(), item.clone());
    let path = remember_keyed(item.key(), move || {
        mutable_state_of(crate::remote::cached_thumb(&d0, &i0, 256).map(|f| Some(f.to_string_lossy().to_string())))
    });
    let (p, d, it) = (path.clone(), device.clone(), item.clone());
    LaunchedEffect(item.key(), async move {
        if p.get().is_some() {
            return;
        }
        // (the thumbnails' own queue, newest first: not the background workers, which the page needs)
        let got = crate::remote::thumb_later(&d, &it, 256).await;
        p.set(Some(got.map(|f| f.to_string_lossy().to_string())));
    });
    match path.get() {
        Some(Some(file)) => AsyncImage(file, None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop),
        Some(None) if item.video => {}
        Some(None) => VectorIcon(crate::ui::icons::BrokenImage(), None, tint = MaterialTheme::color_scheme().on_surface_variant),
        None => {}
    }
    if item.video {
        Box(
            modifier = Modifier.fill_max_size().padding(6.dp()),
            content_alignment = Alignment::BottomEnd,
            content = || VectorIcon(crate::ui::icons::PlayCircle(), None, tint = Color::White, modifier = Modifier.size(20.dp())),
        );
    }
}

/// One item, over the grid: a photo shown at a screen's size (SD) or whole (HD), a video handed to the player.
#[kompozable]
fn RemoteViewer(device: String, item: RemoteItem, on_close: Rc<dyn Fn()>, on_handed: Rc<dyn Fn()>) {
    let file = remember_keyed(item.key(), || mutable_state_of(None::<Option<String>>));
    // (the whole photo coming for HD: how much of it, while the preview stays on the screen)
    let share = remember_keyed(item.key(), || mutable_state_of(None::<f32>));
    let note = remember_keyed(item.key(), || mutable_state_of(None::<String>));
    let hd = !item.video && hd_chosen().get();
    let (f, s, n) = (file.clone(), share.clone(), note.clone());
    let (d, it, done) = (device.clone(), item.clone(), on_handed.clone());
    let failed = string_resource(Res::string::remote_failed());
    LaunchedEffect((item.key(), hd), async move {
        if it.video {
            let (d2, i2) = (d.clone(), it.clone());
            let low = !hd_chosen().get() && previews().get();
            match with_context_background(Dispatchers::IO, move || async move { crate::remote::stream(&d2, &i2, low) }).await {
                Ok(url) => {
                    playing().set(Some(Playing { device: d.clone(), item: it.clone(), source: url.clone() }));
                    // (the player closing leaves Sergi if another app asked for the video)
                    crate::platform::open_keeping_origin(crate::platform::OpenRequest::Video { source: url, title: it.name.clone() });
                    done();
                }
                Err(code) => n.set(Some(string_resource(why(&code)))),
            }
            return;
        }
        if hd {
            s.set(Some(0.0));
            let s2 = s.clone();
            // (this effect cancelled, its viewer left or SD chosen: the download stops at its next piece)
            let stop = StopOnDrop::default();
            let stopped = stop.0.clone();
            let got = with_context_background(Dispatchers::IO, move || async move { crate::remote::whole(&d, &it, &move |x| s2.set(Some(x)), &stopped) }).await;
            drop(stop);
            s.set(None);
            match got {
                Some(p) => f.set(Some(Some(p.to_string_lossy().to_string()))),
                // (the preview, if there is one, stays)
                None if f.get().is_some() => n.set(Some(failed)),
                None => f.set(Some(None)),
            }
            return;
        }
        let got = with_context_background(Dispatchers::IO, move || async move { crate::remote::thumb(&d, &it, crate::remote::PREVIEW) }).await;
        f.set(Some(got.map(|p| p.to_string_lossy().to_string())));
    });
    Box(
        modifier = Modifier.fill_max_size().background(Color::Black).pointer_input((), |s: kompoz::ui::input::PointerInputScope| async move { s.detect_tap_gestures().await }),
        content_alignment = Alignment::Center,
        content = {
            let (device, item, on_close) = (device.clone(), item.clone(), on_close.clone());
            move || {
                match file.get() {
                    Some(Some(path)) => {
                        // (zoomed as in Sergi's viewer: two fingers, a double tap, the wheel; the whole photo of HD fresh; SD,
                        // smaller than the screen, made as large as it fits)
                        let request = crate::ui::viewer::photo_request(path.clone().into());
                        key(&path, || {
                            let zoom = remember_zoomable_state(zoom_spec = ZoomSpec(max_zoom_factor = 8.0));
                            AsyncImage(request.clone(), None, modifier = Modifier.fill_max_size().zoomable(zoom), content_scale = ContentScale::Fit);
                        });
                        if let Some(x) = share.get() {
                            Box(modifier = Modifier.fill_max_size(), content_alignment = Alignment::BottomCenter, content = move || {
                                LinearProgressIndicator(progress = move || x, modifier = Modifier.fill_max_width().padding(32.dp()).window_insets_padding(WindowInsets::navigation_bars()));
                            });
                        }
                    }
                    Some(None) => Text(string_resource(Res::string::remote_failed()), color = Color::White),
                    None => {
                        // (the small picture while the bigger one comes)
                        Box(modifier = Modifier.fill_max_size(), content_alignment = Alignment::Center, content = {
                            let (device, item) = (device.clone(), item.clone());
                            move || Thumb(device.clone(), item.clone())
                        });
                        match share.get() {
                            Some(x) => LinearProgressIndicator(progress = move || x, modifier = Modifier.fill_max_width().padding(32.dp())),
                            None if !item.video => IndeterminateCircularProgressIndicator(color = Color::White),
                            None => {}
                        }
                    }
                }
                if let Some(text) = note.get() {
                    Text(
                        text,
                        color = Color::White,
                        text_align = TextAlign::Center,
                        modifier = Modifier.padding(32.dp()).clip(RoundedCornerShape(12.dp())).background(Color::Black.copy(alpha = 0.7)).padding_hv(16.dp(), 10.dp()),
                    );
                }
                // its bar: back, its name, save here
                let (device, item, on_close, note) = (device.clone(), item.clone(), on_close.clone(), note.clone());
                Box(modifier = Modifier.fill_max_size(), content_alignment = Alignment::TopCenter, content = move || {
                    let (device, item, on_close, note) = (device.clone(), item.clone(), on_close.clone(), note.clone());
                    Column(modifier = Modifier.fill_max_width().background(Color::Black.copy(alpha = 0.4)).window_insets_padding(WindowInsets::status_bars()), content = move || {
                    let (device, item, on_close, note) = (device.clone(), item.clone(), on_close.clone(), note.clone());
                    Row(
                        modifier = Modifier.fill_max_width().padding_hv(4.dp(), 4.dp()),
                        vertical_alignment = Alignment::CenterVertically,
                        content = move || {
                            let close = on_close.clone();
                            IconButton(on_click = move || close(), content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White));
                            Text(item.name.clone(), color = Color::White, max_lines = 1, modifier = Modifier.weight(1.0));
                            SaveCount(Color::White.copy(alpha = 0.8));
                            let (device, item, note) = (device.clone(), item.clone(), note.clone());
                            // (in the background: its progress shows in the bars, the screens stay free)
                            let failed = string_resource(Res::string::remote_failed());
                            IconButton(
                                on_click = move || {
                                    let (d, i, n, failed) = (device.clone(), item.clone(), note.clone(), failed.clone());
                                    std::thread::spawn(move || {
                                        if crate::remote::save_here(&d, &[i]).is_err() {
                                            n.set(Some(failed));
                                            std::thread::sleep(std::time::Duration::from_secs(3));
                                            n.set(None);
                                        }
                                    });
                                },
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Download(), Some(string_resource(Res::string::remote_save())), tint = Color::White),
                            );
                        },
                    );
                    SaveLine();
                    if !item.video {
                        Box(modifier = Modifier.fill_max_width(), content_alignment = Alignment::TopEnd, content = || QualitySwitch(Rc::new(|_| {})));
                    }
                    });
                });
            }
        },
    );
}

/// Whether another device's photos are shown whole (HD) or at a screen's size (SD), and its videos played as they are
/// or made smaller there; kept while Sergi runs.
fn hd_chosen() -> &'static MutableState<bool> {
    static HD: std::sync::OnceLock<MutableState<bool>> = std::sync::OnceLock::new();
    HD.get_or_init(|| mutable_state_of(false))
}

/// The video of another device in the player now, and the address it plays from.
#[derive(Clone, PartialEq)]
struct Playing {
    device: String,
    item: RemoteItem,
    source: String,
}

fn playing() -> &'static MutableState<Option<Playing>> {
    static PLAYING: std::sync::OnceLock<MutableState<Option<Playing>>> = std::sync::OnceLock::new();
    PLAYING.get_or_init(|| mutable_state_of(None))
}

/// Whether this phone's Konrul makes the lighter copy of a computer's video (`files.stream.preview`); read as another
/// device's pictures open. Without it a video plays as it is, with no SD or HD.
fn previews() -> &'static MutableState<bool> {
    static PREVIEWS: std::sync::OnceLock<MutableState<bool>> = std::sync::OnceLock::new();
    PREVIEWS.get_or_init(|| mutable_state_of(false))
}

/// The video [`PlayerQuality`] asked for in the other quality, until [`RemoteScreen`] opens it (opening is listened
/// to on the UI's thread only).
fn reopen() -> &'static MutableState<Option<Playing>> {
    static REOPEN: std::sync::OnceLock<MutableState<Option<Playing>>> = std::sync::OnceLock::new();
    REOPEN.get_or_init(|| mutable_state_of(None))
}

/// The lighter copy the player plays (`source`) opened again from `at_ms` (it can't seek); Konrul stops the one
/// before as the player lets it go.
pub fn reopen_live(source: &str, at_ms: i64) {
    if let Some(now) = playing().get().filter(|p| p.source == source) {
        reopen().set(Some(Playing { source: crate::remote::live_from(source, at_ms), ..now }));
    }
}

/// SD or HD in the player's bar, when it plays another device's video: the other one asked for, then played from
/// where it was (`at`: the position now).
#[kompozable]
pub fn PlayerQuality(source: String, at: Rc<dyn Fn() -> i64>) {
    if !previews().get() {
        return;
    }
    let Some(now) = playing().get().filter(|p| p.source == source) else { return };
    QualitySwitch(Rc::new(move |hd: bool| {
        let (now, at_ms) = (now.clone(), at());
        std::thread::spawn(move || {
            let Ok(url) = crate::remote::stream(&now.device, &now.item, !hd) else { return };
            // (the lighter copy is made from where it starts; the original is opened and then seeked)
            let url = if hd {
                crate::remote::start_from(&url, at_ms);
                url
            } else {
                crate::remote::live_from(&url, at_ms)
            };
            if url != now.source {
                reopen().set(Some(Playing { source: url, ..now }));
            }
        });
    }));
}

/// SD or HD: under the viewer's bar (under "Save here"), and in the player's.
#[kompozable]
fn QualitySwitch(on_pick: Rc<dyn Fn(bool)>) {
    Row(
        modifier = Modifier.padding_hv(12.dp(), 6.dp()).clip(RoundedCornerShape(50.dp())).background(Color::Black.copy(alpha = 0.5)).padding(2.dp()),
        content = || {
            for (label, on, tip) in [("SD", false, Res::string::remote_sd()), ("HD", true, Res::string::remote_hd())] {
                let picked = hd_chosen().get() == on;
                let pick = on_pick.clone();
                crate::ui::tip::Tip(string_resource(tip), move || {
                    let pick = pick.clone();
                    Box(
                        modifier = Modifier
                            .clip(RoundedCornerShape(50.dp()))
                            .background(if picked { Color::White } else { Color::Transparent })
                            .clickable(on_click = move || {
                                if hd_chosen().get() != on {
                                    hd_chosen().set(on);
                                    pick(on);
                                }
                            })
                            .padding_hv(12.dp(), 4.dp()),
                        content = move || Text(label, color = if picked { Color::Black } else { Color::White }, style = MaterialTheme::typography().label_medium),
                    );
                });
            }
        },
    );
}

/// The saves under way, as "file/files" (nothing when none runs).
#[kompozable]
fn SaveCount(color: Color) {
    if let Some(p) = crate::remote::summary(&crate::remote::saves().get()) {
        Text(format!("{}/{}", p.file, p.files), color = color, style = MaterialTheme::typography().label_small, modifier = Modifier.padding_hv(8.dp(), 0.dp()));
    }
}

/// The saves under way, as a thin line under a bar.
#[kompozable]
fn SaveLine() {
    match crate::remote::summary(&crate::remote::saves().get()) {
        Some(p) => match p.fraction {
            Some(f) => LinearProgressIndicator(progress = move || f, modifier = Modifier.fill_max_width().height(2.dp())),
            None => IndeterminateLinearProgressIndicator(modifier = Modifier.fill_max_width().height(2.dp())),
        },
        None => {}
    }
}

/// Set as it is dropped: the flag a background download checks, set as the effect that started it is cancelled.
#[derive(Default)]
struct StopOnDrop(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}
