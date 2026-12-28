//! The app's root: the library read (again on every change), the permission asked for, the screens.

use crate::platform::{self, OpenRequest, Permission, bridge};
use crate::state::Library;
use crate::Res;
use crate::ui::editor::Editor;
use crate::ui::player::PlayerScreen;
use crate::ui::shell::Shell;
use crate::ui::single_viewer::SingleViewer;
use crate::ui::viewer::Viewer;
use crate::vault::Area;
use std::rc::Rc;
use kompoz::prelude::*;
use std::sync::Arc;

#[kompozable]
pub fn Root() {
    crate::perf::started();
    let version = remember(|| mutable_state_of(0u64));
    let library = remember(|| mutable_state_of(Library::default()));
    platform::LibraryWatch();
    platform::SecondLaunches();
    DisposableEffect((), || {
        platform::set_on_media_changed(move || version.set(version.get() + 1));
        crate::thumbs::trim_cache();
        on_dispose(|| {})
    });
    // Read again on each change; a burst of changes (a camera's) restarts the wait, so it is read once.
    LaunchedEffect(version.get(), async {
        if version.get() > 0 {
            delay(300).await;
        } else {
            // The first read: the library as the last run left it shows at once (reading 20 000 items from the
            // system takes ~0.6 s), the system's own replaces it a moment later.
            let kept = with_context_background(Dispatchers::IO, || async {
                let b = bridge();
                let permission = b.permission();
                if permission == Permission::None {
                    return None;
                }
                let t = std::time::Instant::now();
                let text = std::fs::read_to_string(b.cache_dir().join("library.tsv")).ok()?;
                let items = sergi_index::media_from_rows(&text);
                crate::perf::took(&format!("reading the kept library ({} items)", items.len()), t);
                (!items.is_empty()).then_some((items, permission))
            })
            .await;
            if let Some((items, permission)) = kept {
                library.set(Library { items: Arc::from(items), permission, loaded: true, konrul: None });
            }
        }
        let (items, permission, konrul) = with_context_background(Dispatchers::IO, || async {
            let b = bridge();
            let permission = b.permission();
            let t = std::time::Instant::now();
            let items = b.query_media(true);
            crate::moving::look(&items);
            crate::perf::took(&format!("reading the library ({} items)", items.len()), t);
            // kept for the next start (none kept without permission)
            let kept = b.cache_dir().join("library.tsv");
            if permission == Permission::None {
                let _ = std::fs::remove_file(&kept);
            } else {
                let tmp = kept.with_extension("part");
                if std::fs::write(&tmp, sergi_index::media_to_rows(&items)).is_ok() {
                    let _ = std::fs::rename(&tmp, &kept);
                }
            }
            (items, permission, b.konrul_status())
        })
        .await;
        let items: Arc<[sergi_index::MediaItem]> = Arc::from(items);
        crate::search::update(items.clone());
        crate::duplicates::update(items.clone());
        crate::texts::update(items.clone());
        crate::people::update(items.clone());
        crate::places::update(items.clone());
        crate::moving::update(items.clone());
        library.set(Library { items, permission, loaded: true, konrul });
    });
    // A send through Konrul while it runs (and a few seconds after).
    let transfer = remember(|| mutable_state_of(None::<sergi_index::konrul::Transfer>));
    DisposableEffect((), || {
        platform::set_on_transfer_changed(move |id| {
            if let Some(t) = bridge().konrul_transfer(&id) {
                transfer.set(Some(t));
            }
        });
        on_dispose(|| {})
    });
    // (on Linux a send through Konrul's API: its row read until it ends)
    let sent = crate::konrul::sent().get();
    let following = transfer.clone();
    LaunchedEffect(sent.clone(), async move {
        let Some(id) = sent else { return };
        loop {
            let i = id.clone();
            let t = with_context_background(Dispatchers::IO, move || async move { bridge().konrul_transfer(&i) }).await;
            let done = t.as_ref().is_some_and(|t| t.is_finished());
            if t.is_some() {
                following.set(t);
            }
            if done {
                break;
            }
            delay(300).await;
        }
    });
    let viewing = remember(|| mutable_state_of(None::<(Arc<[i64]>, usize)>));
    // A video playing in Sergi's player: its source (a path or fd://N) and its name.
    let playing = remember(|| mutable_state_of(None::<(String, String)>));
    // A photo open in the editor.
    let editing = editing_state().clone();
    // The photos another app opened that aren't in the library (one, or several to page through).
    let opened_file = remember(|| mutable_state_of(None::<Arc<[std::path::PathBuf]>>));
    // (the photo on its way couldn't be read)
    let opened_failed = remember(|| mutable_state_of(false));
    // Another device's photo or video another app asked for (Raf's, by its path there).
    let remote_one = remember(|| mutable_state_of(None::<(String, crate::konrul::RemoteItem)>));
    let remote = remote_one.clone();
    let items_now = library.clone();
    DisposableEffect((), || {
        // (files that are all the library's open in its viewer, with what it offers; else on their own)
        let (viewing_files, opened, failed) = (viewing.clone(), opened_file.clone(), opened_failed.clone());
        let (opened2, failed2) = (opened.clone(), failed.clone());
        let show_files = move |paths: Vec<std::path::PathBuf>| {
            failed.set(false);
            let items = items_now.get().items.clone();
            let ids: Option<Vec<i64>> =
                paths.iter().map(|p| items.iter().find(|i| !i.trashed && std::path::Path::new(&i.path) == p).map(|i| i.id)).collect();
            match ids {
                Some(ids) if !ids.is_empty() => viewing_files.set(Some((Arc::from(ids), 0))),
                _ => opened.set(Some(Arc::from(paths))),
            }
        };
        // (another app's open comes to the front: a player or an editor open over the rest closes, else the new
        // screen would be under it, and back would close it first)
        platform::set_on_open(move |request| {
            editing.set(None);
            crate::ui::collage::close();
            crate::vault::leave();
            // (a video comes from it too: it goes as the player takes it)
            if !matches!(request, OpenRequest::Video { .. }) {
                remote.set(None);
            }
            match request {
                OpenRequest::Remote { device, item } => {
                    playing.set(None);
                    viewing.set(None);
                    opened2.set(None);
                    remote.set(Some((device, item)));
                }
                OpenRequest::Media(id) => {
                    playing.set(None);
                    viewing.set(Some((Arc::from(vec![id]), 0)))
                }
                OpenRequest::File { path, .. } => {
                    playing.set(None);
                    show_files(vec![path])
                }
                OpenRequest::Files(paths) => {
                    playing.set(None);
                    show_files(paths)
                }
                OpenRequest::Video { source, title } => playing.set(Some((source, title))),
                // (over what was open: the photo before isn't shown while the next comes)
                OpenRequest::Coming => {
                    playing.set(None);
                    viewing.set(None);
                    failed2.set(false);
                    opened2.set(Some(Arc::from(Vec::new())));
                }
                // (only the last photo asked for is told about; it may come before its Coming did, Sergi just started)
                OpenRequest::Failed => {
                    playing.set(None);
                    viewing.set(None);
                    failed2.set(true);
                    opened2.set(Some(Arc::from(Vec::new())));
                }
            }
        });
        // (Android: the activity closed, the process stays: a request coming meanwhile waits for the next screen's)
        on_dispose(platform::clear_on_open)
    });
    BackHandler(enabled = opened_file.get().is_some(), on_back = || closed(&opened_file));
    BackHandler(enabled = remote_one.get().is_some(), on_back = || closed(&remote_one));
    // another app's picture of another device asked for through Konrul (a computer's connection; on Android one Konrul
    // kept while Sergi was closed, its receiver bringing the others): shown here, on the UI's thread
    let asked = crate::konrul::asked().get();
    LaunchedEffect(asked.as_ref().map(|(d, i)| (d.clone(), i.path.clone())), async move {
        if let Some((device, item)) = asked {
            crate::konrul::asked().set(None);
            platform::open_from_outside(OpenRequest::Remote { device, item });
        }
    });
    LaunchedEffect((), async { crate::konrul::listen() });
    crate::ui::remote::RemoteReopen();
    let lib = library.get();
    // the library in two: the screens', and the hidden albums' area's (each with its own trash)
    let crate::settings::Settings { hidden, locked, .. } = crate::settings::get();
    let locked_name = string_resource(Res::string::locked_album());
    let safe = crate::safe::state();
    let (shown, kept_away): (Arc<[sergi_index::MediaItem]>, Arc<[sergi_index::MediaItem]>) =
        remember_keyed((Arc::as_ptr(&lib.items) as *const u8 as usize, hidden.clone(), locked.clone(), locked_name.clone(), safe.version), || {
            if hidden.is_empty() && locked.is_empty() {
                return (lib.items.clone(), safe.items.clone());
            }
            let (shown, mut away) = crate::locked::split(&lib.items, &hidden, &locked, &locked_name);
            away.extend(safe.items.iter().cloned());
            (Arc::from(shown), Arc::from(away))
        });
    crate::ui::filing::set_shown(shown.clone());
    // all of it, the encrypted ones too (while their area is open)
    let whole: Arc<[sergi_index::MediaItem]> = remember_keyed((Arc::as_ptr(&lib.items) as *const u8 as usize, safe.version), || {
        if safe.items.is_empty() { lib.items.clone() } else { lib.items.iter().chain(safe.items.iter()).cloned().collect() }
    });
    // files encrypted or put back: the library is read again
    let safe_version = safe.version;
    LaunchedEffect(safe_version, async move {
        if safe_version > 0 {
            platform::media_changed();
        }
    });
    let shown_lib = Library { items: shown.clone(), ..lib.clone() };
    // The hidden albums lock as the app leaves the screen.
    LifecycleEventEffect(LifecycleEvent::OnStop, on_event = || {
        crate::safe::set_in_front(false);
        crate::vault::app_stopped();
    });
    LifecycleEventEffect(LifecycleEvent::OnResume, on_event = || crate::safe::set_in_front(true));
    let area = crate::vault::area();
    crate::lock::Watch();
    crate::ui::hidden::KeepSecret();
    // Opens the viewer on a grid's items (its order: indices into `items`).
    let open_in = {
        let viewing = viewing.clone();
        move |items: Arc<[sergi_index::MediaItem]>| -> crate::ui::photos::OnOpen {
            let viewing = viewing.clone();
            Rc::new(move |order: Rc<[usize]>, at: usize| {
                let ids: Arc<[i64]> = order.iter().map(|&i| items[i].id).collect();
                viewing.set(Some((ids, at)));
            })
        }
    };
    let open_hidden = open_in(kept_away.clone());
    // a model downloaded or deleted: search's and the texts' indexes start (or stop) with it
    let models_version = crate::downloads::downloads().version;
    let index_items = lib.items.clone();
    LaunchedEffect(models_version, async move {
        if models_version > 0 {
            crate::search::update(index_items.clone());
            crate::texts::update(index_items.clone());
            crate::people::update(index_items.clone());
        }
    });
    // The player and the editor open over the rest, which stays as it was (the grid's place, the viewer's page).
    if let Some(paths) = opened_file.get() {
        let close = opened_file.clone();
        SingleViewer(paths, opened_failed.get(), Rc::new(move || closed(&close)));
    } else if lib.loaded && lib.permission == Permission::None {
        PermissionScreen();
    } else {
        Column(
            modifier = Modifier.fill_max_size(),
            content = || {
                // (above everything, the empty screen too: the way out of a partial access with nothing picked)
                if lib.permission == Permission::Partial {
                    PartialBar();
                }
                if !lib.loaded {
                    return; // (nothing until the first read: no flash of "empty")
                }
                // (nor all of it encrypted: the way to the hidden albums is in there)
                if lib.items.is_empty() && !crate::safe::state().on {
                    // (all of it in the trash still shows the tabs: the trash is in Albums)
                    EmptyScreen();
                    return;
                }
                let open = open_in(shown_lib.items.clone());
                Box(modifier = Modifier.weight(1.0), content = || Shell(shown_lib.clone(), open.clone()));
            },
        );
        if matches!(area, Area::Open | Area::Locked) {
            let (away, all, open) = (Library { items: kept_away.clone(), ..lib.clone() }, whole.clone(), open_hidden.clone());
            Over(Rc::new(move || crate::ui::hidden::HiddenArea(away.clone(), all.clone(), open.clone())));
        }
        if let Some((ids, at)) = viewing.get() {
            let close = viewing.clone();
            let play = playing.clone();
            Viewer(
                Library { items: whole.clone(), ..lib.clone() },
                ids,
                at,
                Rc::new(move || closed(&close)),
                Rc::new(move |item: sergi_index::MediaItem| {
                    let name = item.path.rsplit('/').next().unwrap_or_default().to_string();
                    let source = if crate::safe::is_sealed(&item) { crate::safe::play(&item) } else { Some(item.path.clone()) };
                    if let Some(source) = source {
                        play.set(Some((source, name)));
                    }
                }),
                {
                    let edit = editing.clone();
                    Rc::new(move |item: sergi_index::MediaItem| edit.set(Some(item)))
                },
            );
        }
        // (over everything, at the bottom: over the viewer's bar too when it is open)
        if let Some(t) = transfer.get() {
            let hide = transfer.clone();
            let above = if viewing.get().is_some() { 72.dp() } else { 80.dp() };
            Box(
                modifier = Modifier.fill_max_size().window_insets_padding(WindowInsets::navigation_bars()).padding_sides(bottom = above),
                content_alignment = Alignment::BottomCenter,
                content = move || crate::ui::transfer_bar::TransferBar(t.clone(), Rc::new({
                    let hide = hide.clone();
                    move || hide.set(None)
                })),
            );
        }
    }
    // another device's photos (from the albums); the player opens over it
    if let Some((device, name)) = crate::ui::remote::opened() {
        Over(Rc::new(move || crate::ui::remote::RemoteScreen(device.clone(), name.clone())));
    }
    // another device's photo or video another app asked for: over the grid of another device's photos too
    if let Some((device, item)) = remote_one.get() {
        let (close, handed) = (remote_one.clone(), remote_one.clone());
        Over(Rc::new(move || {
            let (close, handed) = (close.clone(), handed.clone());
            crate::ui::remote::RemoteOne(device.clone(), item.clone(), Rc::new(move || closed(&close)), Rc::new(move || handed.set(None)));
        }));
    }
    if let Some((source, title)) = playing.get() {
        let close = playing.clone();
        Over(Rc::new(move || {
            let close = close.clone();
            // (the editor and the player are always dark, whatever the system's theme)
            // (keyed by the video: another one gets a player of its own, its zoom, loop and volume fresh)
            key(&source, || MaterialTheme(color_scheme = crate::settings::dark_scheme(), content = || PlayerScreen(source.clone(), title.clone(), Rc::new({
                let close = close.clone();
                move || closed(&close)
            }))));
        }));
    }
    if let Some(item) = editing.get() {
        let close = editing.clone();
        let shown = shown.clone();
        Over(Rc::new(move || {
            let close = close.clone();
            let items = shown.clone();
            let on_close: Rc<dyn Fn()> = Rc::new({
                let close = close.clone();
                move || close.set(None)
            });
            // (a video: its own editor)
            if item.kind == sergi_index::MediaKind::Video {
                crate::ui::video_editor::VideoEditor(item.clone(), items.clone(), on_close);
            } else {
                MaterialTheme(color_scheme = crate::settings::dark_scheme(), content = || Editor(item.clone(), items.clone(), on_close.clone()));
            }
        }));
    }
    if let Some(chosen) = crate::ui::collage::opened() {
        let lib = shown.clone();
        Over(Rc::new(move || {
            let (chosen, lib) = (chosen.clone(), lib.clone());
            MaterialTheme(
                color_scheme = crate::settings::dark_scheme(),
                content = move || crate::ui::collage::CollageScreen(chosen.clone(), lib.clone(), Rc::new(crate::ui::collage::close)),
            );
        }));
    }
    // Sergi's own question before a change it can't take back (Linux: where Android's system asks)
    if platform::asked().is_some() {
        crate::ui::confirm::ConfirmDialog();
    }
    // a new album being filled (from the albums' "+")
    if let Some(name) = crate::ui::filing::filling() {
        let lib = shown.clone();
        Over(Rc::new(move || crate::ui::filing::FillAlbumScreen(lib.clone(), name.clone())));
    }
    // the duplicates' screen (from the albums)
    if crate::ui::duplicates::is_open() {
        let lib = shown.clone();
        Over(Rc::new(move || crate::ui::duplicates::DuplicatesScreen(lib.clone())));
    }
    // the AI models' screen, over everything (the editor's AI tab and search open it)
    if crate::ui::models::is_open() {
        Over(Rc::new(|| crate::ui::models::ModelsScreen()));
    }
    // the hidden albums' lock, over everything that was opened from them
    if matches!(area, Area::Asking | Area::Locked) {
        let (viewing, playing, editing) = (viewing.clone(), playing.clone(), editing.clone());
        let give_up: Rc<dyn Fn()> = Rc::new(move || {
            viewing.set(None);
            playing.set(None);
            editing.set(None);
            crate::ui::collage::close();
            crate::vault::leave();
        });
        Over(Rc::new(move || crate::ui::hidden::LockScreen(give_up.clone())));
    }
}

/// A screen over the others: it fills the window and takes every touch (nothing under it scrolls or opens), and on a
/// desktop the keys (they would reach what is under it).
#[kompozable]
fn Over(content: Rc<dyn Fn()>) {
    let layer = remember_layer();
    let focus = remember(FocusRequester::new);
    let f = focus.clone();
    LaunchedEffect((), async move {
        if !cfg!(target_os = "android") {
            f.request_focus();
        }
    });
    Box(
        modifier = Modifier
            .fill_max_size()
            .background(Color::Black)
            .pointer_input((), |s: kompoz::ui::input::PointerInputScope| async move { s.detect_tap_gestures().await })
            .focus_requester(&focus)
            .focusable(),
        content = move || {
            let content = content.clone();
            KompozitionLocalProvider(&[LocalLayer.provides(layer)], move || content());
        },
    );
}

/// The screen a grid is on: 0 for the home screens, else the screen over them it is in.
#[allow(non_upper_case_globals)]
pub static LocalLayer: KompozitionLocal<u64> = KompozitionLocal::new(|| 0);

fn layers() -> &'static MutableState<Vec<u64>> {
    static LAYERS: std::sync::OnceLock<MutableState<Vec<u64>>> = std::sync::OnceLock::new();
    LAYERS.get_or_init(|| mutable_state_of(Vec::new()))
}

/// A screen over the others, for as long as it is shown: the last one shown is on top, the one the keys are for.
#[kompozable]
pub fn remember_layer() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = remember(|| NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    DisposableEffect(id, move || {
        let mut all = layers().peek();
        all.push(id);
        layers().set(all);
        on_dispose(move || {
            let mut all = layers().peek();
            all.retain(|l| *l != id);
            layers().set(all);
        })
    });
    id
}

/// Whether nothing is shown over this screen.
pub fn on_top(layer: u64) -> bool {
    layers().get().last().copied().unwrap_or(0) == layer
}

#[kompozable]
fn PermissionScreen() {
    Column(
        modifier = Modifier.fill_max_size().padding(32.dp()),
        vertical_arrangement = Arrangement::spaced_by_aligned(16.dp(), Alignment::CenterVertically),
        horizontal_alignment = Alignment::CenterHorizontally,
        content = move || {
            Text(string_resource(Res::string::permission_title()), style = MaterialTheme::typography().headline_small);
            Text(string_resource(Res::string::permission_body()), text_align = TextAlign::Center);
            Button(
                on_click = || bridge().request_permission(),
                content = || Text(string_resource(Res::string::permission_allow())),
            );
        },
    );
}

#[kompozable]
fn EmptyScreen() {
    Box(
        modifier = Modifier.fill_max_size(),
        content_alignment = Alignment::Center,
        content = || Text(string_resource(Res::string::empty_library())),
    );
}

/// Android 14's partial access: only the photos the user picked are seen.
#[kompozable]
fn PartialBar() {
    Row(
        modifier = Modifier.fill_max_width().background(MaterialTheme::color_scheme().secondary_container).padding_hv(16.dp(), 8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = || {
            Text(string_resource(Res::string::permission_partial()), modifier = Modifier.weight(1.0));
            TextButton(
                on_click = || bridge().request_permission(),
                content = || Text(string_resource(Res::string::permission_partial_action())),
            );
        },
    );
}

fn editing_state() -> &'static MutableState<Option<sergi_index::MediaItem>> {
    static EDITING: std::sync::OnceLock<MutableState<Option<sergi_index::MediaItem>>> = std::sync::OnceLock::new();
    EDITING.get_or_init(|| mutable_state_of(None))
}

/// Opens the photo in the editor (the grid's menu).
pub fn edit(item: sergi_index::MediaItem) {
    editing_state().set(Some(item));
}

/// A screen closed (the viewer, a file's, the player); what another app opened leaves Sergi as it closes, back to
/// that app.
fn closed<T: Clone + 'static>(screen: &MutableState<Option<T>>) {
    screen.set(None);
    if platform::close_leaves() {
        platform::bridge().leave();
    }
}
