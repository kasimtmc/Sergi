//! Putting items in an album: moved or copied into one there is, or into a new one (a folder in Pictures, named
//! here: an empty album can't be, so it is made with the items in it).

use crate::Res;
use crate::platform::bridge;
use sergi_index::MediaItem;
use sergi_index::filing::{album_dir, album_name};
use kompoz::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

thread_local! {
    /// The library the screens show (the hidden albums left out): the albums offered.
    static SHOWN: RefCell<Arc<[MediaItem]>> = RefCell::new(Arc::from(Vec::new()));
}

/// The root tells what the screens show.
pub fn set_shown(items: Arc<[MediaItem]>) {
    SHOWN.with(|s| *s.borrow_mut() = items);
}

/// Whether these can be put in an album: where albums can be made, none in the trash, the locked album or encrypted.
pub fn can_file(items: &[MediaItem]) -> bool {
    bridge().albums_root().is_some()
        && !items.is_empty()
        && items.iter().all(|i| !i.trashed && !i.offline && !crate::locked::is_locked(i) && !crate::safe::is_sealed(i))
}

/// Moves (or copies, `keep`) the items into `dir`; `on_done` once it went.
fn file(items: &[MediaItem], dir: PathBuf, keep: bool, on_done: Rc<dyn Fn()>) {
    bridge().put_in_album(items, &dir, keep);
    crate::platform::after_confirmation(move |ok| if ok { on_done() });
}

/// The albums to choose from (their folder, name, how many), the one of the items asked about last.
fn choices(konrul: &str) -> Vec<(PathBuf, String, usize)> {
    let shown = SHOWN.with(|s| s.borrow().clone());
    sergi_index::albums(&shown)
        .into_iter()
        .filter_map(|a| {
            let dir = album_dir(&shown, a.bucket_id)?;
            // (Konrul's received files, Download/AirLink: named as the albums name it)
            let name = if dir.ends_with("Download/AirLink") { konrul.to_string() } else { a.name };
            Some((dir, name, a.count))
        })
        .collect()
}

/// The sheet: "New album" first, then the albums there are. `on_close` when it is left, `on_done` once the items went.
#[kompozable]
pub fn AlbumSheet(items: Rc<Vec<MediaItem>>, keep: bool, on_close: Rc<dyn Fn()>, on_done: Rc<dyn Fn()>) {
    let naming = remember(|| mutable_state_of(false));
    if naming.get() {
        let (n, close, done, items) = (naming.clone(), on_close.clone(), on_done.clone(), items.clone());
        NewAlbumDialog(Rc::new(move || n.set(false)), Rc::new(move |name: String| {
            let Some(root) = bridge().albums_root() else { return };
            close();
            file(&items, root.join(name), keep, done.clone());
        }));
        return;
    }
    let konrul = string_resource(Res::string::konrul_album());
    let list = remember(|| Rc::new(choices(&konrul)));
    let dismiss = on_close.clone();
    crate::ui::glass::GlassSheet(
        dismiss,
        content = move || {
            let (list, items, close, done, naming) = (list.clone(), items.clone(), on_close.clone(), on_done.clone(), naming.clone());
            LazyColumn(
                modifier = Modifier.fill_max_width().padding_sides(bottom = 24.dp()),
                content = move |this: &mut LazyListScope| {
                    this.item(content = move || {
                        Text(
                            string_resource(if keep { Res::string::album_copy() } else { Res::string::album_move() }),
                            style = MaterialTheme::typography().title_medium,
                            modifier = Modifier.padding_hv(24.dp(), 8.dp()),
                        );
                    });
                    let n = naming.clone();
                    this.item(content = move || {
                        let n = n.clone();
                        ContentListItem(
                            leading_content = Some(Rc::new(|| VectorIcon(crate::ui::icons::Add(), None)) as Rc<dyn Fn()>),
                            modifier = Modifier.clickable(on_click = move || n.set(true)),
                            colors = ListItemDefaults.colors(container_color = Color::Transparent),
                            content = || Text(string_resource(Res::string::album_new())),
                        );
                    });
                    for (dir, name, count) in list.iter().cloned() {
                        let (items, close, done) = (items.clone(), close.clone(), done.clone());
                        this.item(content = move || {
                            let (items, close, done, dir) = (items.clone(), close.clone(), done.clone(), dir.clone());
                            let c = count as i32;
                            ContentListItem(
                                supporting_content = Some(Rc::new(move || Text(plural_string_resource_formatted(Res::plurals::item_count(), c, &[&c]))) as Rc<dyn Fn()>),
                                leading_content = Some(Rc::new(|| VectorIcon(crate::ui::icons::PhotoAlbum(), None)) as Rc<dyn Fn()>),
                                colors = ListItemDefaults.colors(container_color = Color::Transparent),
                                modifier = Modifier.clickable(on_click = move || {
                                    close();
                                    file(&items, dir.clone(), keep, done.clone());
                                }),
                                content = { let n = name.clone(); move || Text(n.clone(), max_lines = 1) },
                            );
                        });
                    }
                },
            );
        },
    );
}

/// Asks the new album's name; `on_name` with it once it is one a folder can have.
#[kompozable]
fn NewAlbumDialog(on_cancel: Rc<dyn Fn()>, on_name: Rc<dyn Fn(String)>) {
    let text = remember(|| mutable_state_of(String::new()));
    let (c1, c2, t) = (on_cancel.clone(), on_cancel.clone(), text.clone());
    AlertDialog(
        on_dismiss_request = move || c1(),
        modifier = crate::ui::glass::dialog(),
        container_color = Color::Transparent,
        tonal_elevation = 0.dp(),
        title = Some(Rc::new(|| Text(string_resource(Res::string::album_new())))),
        text = Some(Rc::new(move || {
            let set = t.clone();
            crate::ui::field::Field(
                t.get(),
                Rc::new(move |it| set.set(it)),
                crate::ui::field::Around { placeholder: Some(string_resource(Res::string::album_name_hint())), ..Default::default() },
                false,
            );
        })),
        confirm_button = move || {
            let (text, on_name) = (text.clone(), on_name.clone());
            let name = album_name(&text.get());
            TextButton(
                on_click = move || {
                    if let Some(n) = name.clone() {
                        on_name(n);
                    }
                },
                enabled = album_name(&text.get()).is_some(),
                content = || Text(string_resource(Res::string::album_create())),
            );
        },
        dismiss_button = Some(Rc::new(move || {
            let c = c2.clone();
            TextButton(on_click = move || c(), content = || Text(string_resource(Res::string::cancel())));
        })),
    );
}

/// The albums' "+": asking the new album's name, then (once named) choosing what goes in it.
fn new_album_state() -> &'static (MutableState<bool>, MutableState<Option<String>>) {
    static STATE: std::sync::OnceLock<(MutableState<bool>, MutableState<Option<String>>)> = std::sync::OnceLock::new();
    STATE.get_or_init(|| (mutable_state_of(false), mutable_state_of(None)))
}

/// The albums' "+": asks the new album's name.
pub fn new_album() {
    new_album_state().0.set(true);
}

/// The new album being filled, if one is: its name.
pub fn filling() -> Option<String> {
    new_album_state().1.get()
}

/// The albums' "+" and the name it asks (shown by the albums' screen).
#[kompozable]
pub fn NewAlbumButton() {
    if bridge().albums_root().is_none() {
        return;
    }
    FilledTonalIconButton(
        on_click = new_album,
        content = || crate::ui::tip::TipIcon(crate::ui::icons::Add(), Some(string_resource(Res::string::album_new()))),
    );
    if new_album_state().0.get() {
        NewAlbumDialog(Rc::new(|| new_album_state().0.set(false)), Rc::new(|name: String| {
            new_album_state().0.set(false);
            new_album_state().1.set(Some(name));
        }));
    }
}

/// Choosing what goes in the new album `name`: any of the library's items, then moved or copied there.
#[kompozable]
pub fn FillAlbumScreen(items: Arc<[MediaItem]>, name: String) {
    let close = || new_album_state().1.set(None);
    BackHandler(on_back = close);
    let columns = remember(|| mutable_state_of(4u32));
    let selection = remember(|| mutable_state_of(sergi_index::Selection::default()));
    let key = Arc::as_ptr(&items) as *const u8 as usize;
    let entries = remember_keyed(key, || {
        let fits = |i: &MediaItem| can_file(std::slice::from_ref(i));
        Rc::new(sergi_index::day_entries(&sergi_index::group_by_day_where(&items, &chrono::Local, fits)))
    });
    let chosen: Vec<MediaItem> = {
        let s = selection.get();
        items.iter().filter(|i| s.contains(i.id)).cloned().collect()
    };
    let n = chosen.len() as i32;
    // a tap chooses (the viewer isn't opened from here)
    let (sel, its) = (selection.clone(), items.clone());
    let tap: Rc<dyn Fn(usize)> = Rc::new(move |x: usize| {
        let mut s = sel.get();
        if s.is_active() { s.toggle(its[x].id) } else { s.start(its[x].id) }
        sel.set(s);
    });
    let title = name.clone();
    Scaffold(
        top_bar = move || {
            let (title, sub) = (title.clone(), string_resource(Res::string::album_choose()));
            TopAppBar(
                title = move || {
                    Column(content = {
                        let (title, sub) = (title.clone(), sub.clone());
                        move || {
                            Text(title.clone(), max_lines = 1);
                            Text(sub.clone(), style = MaterialTheme::typography().body_small, color = MaterialTheme::color_scheme().on_surface_variant);
                        }
                    });
                },
                navigation_icon = || {
                    IconButton(on_click = close, content = || crate::ui::tip::TipIcon(crate::ui::icons::Close(), Some(string_resource(Res::string::cancel()))));
                },
            );
        },
        bottom_bar = {
            let (chosen, name) = (Rc::new(chosen), name.clone());
            move || {
                let (chosen, name) = (chosen.clone(), name.clone());
                Row(
                    modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::navigation_bars()).padding_hv(16.dp(), 8.dp()),
                    horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                    vertical_alignment = Alignment::CenterVertically,
                    content = move || {
                        Text(plural_string_resource_formatted(Res::plurals::selected_count(), n, &[&n]), modifier = Modifier.weight(1.0), max_lines = 1);
                        for keep in [true, false] {
                            let (chosen, name) = (chosen.clone(), name.clone());
                            let go = move || {
                                let Some(root) = bridge().albums_root() else { return };
                                file(&chosen, root.join(&name), keep, Rc::new(|| {}));
                                new_album_state().1.set(None);
                            };
                            let label = string_resource(if keep { Res::string::album_copy_here() } else { Res::string::album_move_here() });
                            if keep {
                                OutlinedButton(on_click = go, enabled = n > 0, content = move || Text(label.clone()));
                            } else {
                                Button(on_click = go, enabled = n > 0, content = move || Text(label.clone()));
                            }
                        }
                    },
                );
            }
        },
        content = move |padding: PaddingValues| {
            Box(
                modifier = Modifier.fill_max_size().padding_values(padding),
                content = {
                    let (items, entries, columns, selection, tap) = (items.clone(), entries.clone(), columns.clone(), selection.clone(), tap.clone());
                    move || crate::ui::grid::MediaGrid(items.clone(), entries.clone(), columns.clone(), selection.clone(), tap.clone())
                },
            );
        },
    );
}
