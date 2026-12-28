//! The hidden albums' area (`vault.rs`), over the other screens: the albums kept apart and their trash, the lock's
//! settings, which albums to hide; and the lock itself (the user's PIN, or the phone's lock).

use crate::Res;
use crate::platform::bridge;
use crate::safe::{self, Why, Work};
use crate::settings::{self, LockWith};
use crate::state::Library;
use crate::ui::albums::{AlbumTile, ListRow};
use crate::ui::filter::Filter;
use crate::ui::photos::{FilteredGrid, OnOpen};
use crate::ui::settings::{Heading, Item, Toggle};
use crate::vault::{self, Guard, Try};
use sergi_index::{Album, MediaItem, albums};
use kompoz::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
enum Page {
    /// The hidden albums, as the albums' screen shows the others.
    Albums,
    /// Their settings.
    Main,
    Grid { filter: Filter, title: String },
    /// A PIN made; then the album is hidden (asked for by hiding the first one).
    NewPin { then_hide: Option<i64>, then_encrypt: bool },
    /// Encrypting turned on: what it means, the recovery code.
    Encrypt,
    /// The recovery code typed, for a key the phone lost.
    Code,
}

/// `away`: the hidden albums' items; `all`: the whole library's (the albums to choose from).
#[kompozable]
pub fn HiddenArea(away: Library, all: Arc<[MediaItem]>, on_open: OnOpen) {
    let home = remember(|| if vault::for_settings() { Page::Main } else { Page::Albums });
    let page = remember(|| mutable_state_of(home.clone()));
    let columns = remember(|| mutable_state_of(settings::get().columns));
    let to = page.clone();
    let back: Rc<dyn Fn()> = Rc::new(move || match to.get() {
        now if now == home => vault::leave(),
        Page::Main | Page::Grid { .. } => to.set(home.clone()),
        _ => to.set(Page::Main),
    });
    let b = back.clone();
    BackHandler(on_back = move || b());
    let now = page.get();
    let title = match &now {
        Page::Grid { title, .. } => title.clone(),
        Page::NewPin { .. } => string_resource(Res::string::hidden_pin_new()),
        Page::Encrypt => string_resource(Res::string::safe_title()),
        Page::Code => string_resource(Res::string::safe_code()),
        Page::Albums => string_resource(Res::string::settings_hidden()),
        Page::Main => string_resource(Res::string::hidden_settings()),
    };
    let (gear, on_albums) = (page.clone(), now == Page::Albums);
    Scaffold(
        top_bar = move || {
            let (title, back, gear) = (title.clone(), back.clone(), gear.clone());
            TopAppBar(
                title = move || Text(title.clone()),
                actions = move || {
                    if on_albums {
                        let gear = gear.clone();
                        IconButton(
                            on_click = move || gear.set(Page::Main),
                            content = || crate::ui::tip::TipIcon(crate::ui::icons::Settings(), Some(string_resource(Res::string::hidden_settings()))),
                        );
                    }
                },
                navigation_icon = move || {
                    let back = back.clone();
                    IconButton(
                        on_click = move || back(),
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back()))),
                    );
                },
            );
        },
        content = move |padding: PaddingValues| {
            let (page, away, all, on_open, columns, now) = (page.clone(), away.clone(), all.clone(), on_open.clone(), columns.clone(), now.clone());
            Box(
                modifier = Modifier.padding_values(padding).fill_max_size(),
                content = move || match now.clone() {
                    Page::Albums => AlbumsPage(away.clone(), page.clone()),
                    Page::Main => MainPage(away.clone(), all.clone(), page.clone()),
                    Page::Grid { filter, .. } => FilteredGrid(away.clone(), filter, columns.clone(), on_open.clone()),
                    Page::NewPin { then_hide, then_encrypt } => {
                        let (page, all) = (page.clone(), all.clone());
                        NewPin(Rc::new(move || {
                            settings::change(|s| s.lock_with = LockWith::Own);
                            if let Some(bucket) = then_hide {
                                hide_album(bucket, &all);
                            }
                            page.set(if then_encrypt { Page::Encrypt } else { Page::Main });
                        }));
                    }
                    Page::Encrypt => {
                        let page = page.clone();
                        Encrypt(to_encrypt(&away.items), Rc::new(move || page.set(Page::Main)));
                    }
                    Page::Code => {
                        let page = page.clone();
                        EnterCode(Rc::new(move |code: &str| {
                            let ok = safe::recover(code);
                            if ok {
                                page.set(if vault::for_settings() { Page::Main } else { Page::Albums });
                            }
                            ok
                        }));
                    }
                },
            );
        },
    );
}

/// The hidden albums as tiles, two a row, and their trash.
#[kompozable]
fn AlbumsPage(away: Library, page: MutableState<Page>) {
    let items = away.items.clone();
    let list: Rc<Vec<Album>> = remember_keyed(Arc::as_ptr(&items) as *const u8 as usize, || Rc::new(albums(&items)));
    let trashed = items.iter().filter(|i| i.trashed).count();
    let trash = string_resource(Res::string::trash());
    let safe = safe::state();
    LazyColumn(
        modifier = Modifier.fill_max_size(),
        content_padding = PaddingValues::new(0.dp(), 0.dp(), 0.dp(), 48.dp()),
        content = move |this: &mut LazyListScope| {
            this.item(content = || JobCard());
            if safe.needs_code {
                let page = page.clone();
                this.item(content = move || CodeNeeded(page.clone()));
            }
            // (encrypted ones may still be on their way)
            if list.is_empty() && trashed == 0 && !safe.on {
                this.item(content = || Info(string_resource(Res::string::hidden_none())));
            }
            for pair in list.chunks(2) {
                let pair: Vec<(MediaItem, Album)> = pair.iter().map(|a| (items[a.cover].clone(), a.clone())).collect();
                let page = page.clone();
                this.item(content = move || {
                    let (pair, page) = (pair.clone(), page.clone());
                    Row(
                        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
                        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                        content = move || {
                            for (cover, album) in pair.clone() {
                                let page = page.clone();
                                Box(
                                    modifier = Modifier.weight(1.0),
                                    content = move || {
                                        let (page, title, filter) = (page.clone(), album.name.clone(), Filter::Album(album.bucket_id));
                                        let open = Rc::new(move || page.set(Page::Grid { filter, title: title.clone() }));
                                        AlbumTile(cover.clone(), album.name.clone(), album.count as i32, open);
                                    },
                                );
                            }
                            if pair.len() == 1 {
                                Spacer(modifier = Modifier.weight(1.0));
                            }
                        },
                    );
                });
            }
            if trashed > 0 {
                let (page, trash) = (page.clone(), trash.clone());
                this.item(content = move || {
                    let (page, title) = (page.clone(), trash.clone());
                    let open = Rc::new(move || page.set(Page::Grid { filter: Filter::Trash, title: title.clone() }));
                    Box(modifier = Modifier.padding_sides(top = 16.dp()), content = {
                        let trash = trash.clone();
                        move || ListRow(crate::ui::icons::Delete(), trash.clone(), Some(trashed), open.clone())
                    });
                });
            }
        },
    );
}

/// The recovery code is asked for.
#[kompozable]
fn CodeNeeded(page: MutableState<Page>) {
    Item(
        string_resource(Res::string::safe_code()),
        string_resource(Res::string::safe_needs_code()),
        Some(Rc::new(move || page.set(Page::Code))),
    );
}

/// The area's settings: the lock, the files' encryption, which albums to hide.
#[kompozable]
fn MainPage(away: Library, all: Arc<[MediaItem]>, page: MutableState<Page>) {
    let s = settings::get();
    let guard = vault::guard();
    Column(
        modifier = Modifier.fill_max_size().vertical_scroll(&remember_scroll_state()).window_insets_padding(WindowInsets::navigation_bars()),
        content = move || {
            JobCard();
            Heading(string_resource(Res::string::hidden_lock_heading()));
            LockSettings(guard, page.clone());
            if safe::offered() {
                FileSettings(guard, away.items.clone(), page.clone());
            }
            Heading(string_resource(Res::string::hidden_choose()));
            Info(string_resource(if safe::state().on { Res::string::settings_hidden_info_safe() } else { Res::string::settings_hidden_info() }));
            let list: Rc<Vec<Album>> = remember_keyed(Arc::as_ptr(&all) as *const u8 as usize, || Rc::new(albums(&all)));
            for album in list.iter() {
                let (bucket, count, page, all) = (album.bucket_id, album.count as i32, page.clone(), all.clone());
                Toggle(
                    album.name.clone(),
                    plural_string_resource_formatted(Res::plurals::item_count(), count, &[&count]),
                    s.hidden.contains(&bucket) || all.iter().any(|i| i.bucket_id == bucket && safe::is_sealed(i)),
                    Rc::new(move |hide| {
                        if hide && guard == Guard::Missing {
                            // (the lock is on: a password first)
                            page.set(Page::NewPin { then_hide: Some(bucket), then_encrypt: false });
                            return;
                        }
                        if hide {
                            hide_album(bucket, &all);
                        } else if safe::state().items.iter().any(|i| i.bucket_id == bucket) {
                            // (its files first go back to their folder)
                            safe::unhide(bucket);
                        } else {
                            settings::change(|s| s.hidden.retain(|b| *b != bucket));
                        }
                    }),
                );
            }
            Spacer(modifier = Modifier.height(24.dp()));
        },
    );
}

/// The lock on or off (off after saying what that means), the user's own PIN or the phone's lock.
#[kompozable]
fn LockSettings(guard: Guard, page: MutableState<Page>) {
    let s = settings::get();
    let turning_off = remember(|| mutable_state_of(false));
    // what went wrong with the phone's lock
    let trouble = remember(|| mutable_state_of(None::<String>));
    let off = turning_off.clone();
    Toggle(
        string_resource(Res::string::hidden_lock()),
        string_resource(Res::string::hidden_lock_info()),
        s.lock,
        Rc::new(move |on| if on { settings::change(|s| s.lock = true) } else { off.set(true) }),
    );
    if turning_off.get() {
        let (a, b, c) = (turning_off.clone(), turning_off.clone(), turning_off.clone());
        AlertDialog(
            on_dismiss_request = move || a.set(false),
            modifier = crate::ui::glass::dialog(),
            container_color = Color::Transparent,
            tonal_elevation = 0.dp(),
            title = Some(Rc::new(|| Text(string_resource(Res::string::hidden_lock_off_title())))),
            text = Some(Rc::new(|| Text(string_resource(if cfg!(target_os = "android") { Res::string::hidden_lock_off_body() } else { Res::string::hidden_lock_off_body_desktop() })))),
            confirm_button = move || {
                let b = b.clone();
                TextButton(
                    on_click = move || {
                        settings::change(|s| s.lock = false);
                        b.set(false);
                    },
                    content = || Text(string_resource(Res::string::hidden_lock_off())),
                );
            },
            dismiss_button = Some(Rc::new(move || {
                let c = c.clone();
                TextButton(on_click = move || c.set(false), content = || Text(string_resource(Res::string::cancel())));
            })),
        );
    }
    if !s.lock {
        return;
    }
    let (none, failed, prompt) = (
        string_resource(Res::string::hidden_phone_none()),
        string_resource(Res::string::hidden_phone_failed()),
        string_resource(Res::string::hidden_phone()),
    );
    let (to, tell, asker) = (page.clone(), trouble.clone(), crate::lock::remember_asker());
    let pick: Rc<dyn Fn(LockWith)> = Rc::new(move |with| {
        tell.set(None);
        match with {
            _ if with == settings::get().lock_with => {}
            LockWith::Own if vault::has_pin() => settings::change(|s| s.lock_with = LockWith::Own),
            LockWith::Own => to.set(Page::NewPin { then_hide: None, then_encrypt: false }),
            LockWith::Phone if !crate::lock::ready() => tell.set(Some(none.clone())),
            // (tried once before it is relied on)
            LockWith::Phone => {
                let (tell, failed) = (tell.clone(), failed.clone());
                asker.ask(&prompt, move |ok| if ok { settings::change(|s| s.lock_with = LockWith::Phone) } else { tell.set(Some(failed)) });
            }
        }
    });
    // (where the system has no lock of its own to offer, Sergi's PIN is the only one)
    if bridge().has(crate::platform::Feature::PhoneLock) {
        SingleChoiceSegmentedButtonRow(
            modifier = Modifier.fill_max_width().padding_hv(16.dp(), 4.dp()),
            content = move |row| {
                for (i, with, name) in [(0, LockWith::Own, Res::string::hidden_own()), (1, LockWith::Phone, Res::string::hidden_phone())] {
                    let pick = pick.clone();
                    row.SegmentedButton(
                        s.lock_with == with,
                        move || pick(with),
                        SegmentedButtonDefaults.item_shape(i, 2),
                        icon = Some(Rc::new(|| {}) as Rc<dyn Fn()>),
                        label = move || Text(string_resource(name.clone()), text_align = TextAlign::Center),
                    );
                }
            },
        );
    }
    if let Some(t) = trouble.get() {
        Text(t, color = MaterialTheme::color_scheme().error, modifier = Modifier.padding_hv(16.dp(), 8.dp()));
    }
    if guard == Guard::Missing {
        Text(string_resource(Res::string::hidden_missing()), color = MaterialTheme::color_scheme().error, modifier = Modifier.padding_hv(16.dp(), 8.dp()));
    }
    if s.lock_with == LockWith::Phone && guard == Guard::Phone {
        Info(string_resource(Res::string::hidden_phone_info()));
    } else {
        let make = if vault::has_pin() { Res::string::hidden_pin_change() } else { Res::string::hidden_pin_create() };
        Item(
            string_resource(make),
            string_resource(if safe::state().on { Res::string::hidden_own_info_safe() } else if cfg!(target_os = "android") { Res::string::hidden_own_info() } else { Res::string::hidden_own_info_desktop() }),
            Some(Rc::new(move || page.set(Page::NewPin { then_hide: None, then_encrypt: false }))),
        );
    }
}

/// Hides an album; its files are encrypted too, if that is on.
fn hide_album(bucket: i64, all: &[MediaItem]) {
    settings::change(|s| {
        if !s.hidden.contains(&bucket) {
            s.hidden.push(bucket);
        }
    });
    if safe::state().on {
        safe::seal(all.iter().filter(|i| i.bucket_id == bucket).cloned().collect());
    }
}

fn to_encrypt(items: &[MediaItem]) -> Vec<MediaItem> {
    items.iter().filter(|i| safe::can_seal(i)).cloned().collect()
}

/// The job that runs, or how the last one ended.
#[kompozable]
fn JobCard() {
    let s = safe::state();
    if let Some(job) = s.job {
        let (done, total) = (job.done as i32, job.total as i32);
        let text = match job.work {
            Work::Sealing => Res::string::safe_sealing(),
            Work::TakingOut => Res::string::safe_taking_out(),
            Work::Deleting => Res::string::safe_deleting(),
        };
        let part = done as f32 / total.max(1) as f32;
        Column(
            modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
            vertical_arrangement = Arrangement::spaced_by(8.dp()),
            content = move || {
                Text(string_resource_formatted(text.clone(), &[&done, &total]), style = MaterialTheme::typography().title_medium);
                LinearProgressIndicator(progress = move || part, modifier = Modifier.fill_max_width());
                if job.work != Work::Deleting {
                    TextButton(on_click = safe::stop, content = || Text(string_resource(Res::string::safe_stop())));
                }
            },
        );
    } else if let Some(r) = s.report {
        let (done, left) = (r.done as i32, r.left as i32);
        let what = match r.work {
            Work::Sealing => Res::string::safe_sealed(),
            Work::TakingOut => Res::string::safe_took_out(),
            Work::Deleting => Res::string::safe_deleted(),
        };
        let mut text = string_resource_formatted(what, &[&done]);
        if left > 0 {
            text = format!("{text} {}", string_resource_formatted(Res::string::safe_left(), &[&left]));
        }
        let why = r.why.map(|w| match w {
            Why::NoSpace => Res::string::safe_no_space(),
            Why::NeedsLocation => Res::string::safe_needs_location(),
            Why::Declined => Res::string::safe_declined(),
            Why::Stopped => Res::string::safe_stopped(),
        });
        if let Some(why) = why {
            text = format!("{text} {}", string_resource(why));
        }
        Info(text);
    }
}

/// The files encrypted too, or not; what isn't yet; the recovery code asked for if the phone lost the key.
#[kompozable]
fn FileSettings(guard: Guard, away: Arc<[MediaItem]>, page: MutableState<Page>) {
    let s = safe::state();
    let turning_off = remember(|| mutable_state_of(false));
    let (off, to) = (turning_off.clone(), page.clone());
    Toggle(
        string_resource(Res::string::safe_title()),
        string_resource(Res::string::safe_info()),
        s.on,
        Rc::new(move |on| match on {
            _ if safe::state().job.is_some() => {}
            false => off.set(true),
            true if guard == Guard::Missing => to.set(Page::NewPin { then_hide: None, then_encrypt: true }),
            true => to.set(Page::Encrypt),
        }),
    );
    if turning_off.get() && vault::area() == vault::Area::Open {
        let (a, b, c) = (turning_off.clone(), turning_off.clone(), turning_off.clone());
        AlertDialog(
            on_dismiss_request = move || a.set(false),
            modifier = crate::ui::glass::dialog(),
            container_color = Color::Transparent,
            tonal_elevation = 0.dp(),
            title = Some(Rc::new(|| Text(string_resource(Res::string::safe_off_title())))),
            text = Some(Rc::new(|| Text(string_resource(Res::string::safe_off_body())))),
            confirm_button = move || {
                let b = b.clone();
                TextButton(
                    on_click = move || {
                        b.set(false);
                        safe::turn_off();
                    },
                    content = || Text(string_resource(Res::string::safe_off())),
                );
            },
            dismiss_button = Some(Rc::new(move || {
                let c = c.clone();
                TextButton(on_click = move || c.set(false), content = || Text(string_resource(Res::string::cancel())));
            })),
        );
    }
    if !s.on {
        return;
    }
    if s.needs_code {
        CodeNeeded(page);
        return;
    }
    if s.unreadable > 0 {
        let n = s.unreadable as i32;
        Text(
            string_resource_formatted(Res::string::safe_unreadable(), &[&n]),
            color = MaterialTheme::color_scheme().error,
            modifier = Modifier.padding_hv(16.dp(), 8.dp()),
        );
    }
    if s.job.is_some() {
        return;
    }
    let open: Rc<Vec<MediaItem>> = Rc::new(to_encrypt(&away));
    let others = away.iter().filter(|i| !safe::is_sealed(i) && !safe::can_seal(i)).count() as i32;
    if !open.is_empty() {
        let n = open.len() as i32;
        Item(
            string_resource_formatted(Res::string::safe_open_files(), &[&n]),
            string_resource(Res::string::safe_open_files_info()),
            Some(Rc::new(move || {
                safe::seal(open.as_ref().clone());
            })),
        );
    }
    if others > 0 {
        Info(string_resource_formatted(Res::string::safe_cannot(), &[&others]));
    }
}

/// Before encrypting starts: what it means, and the recovery code, whose last group is typed to show it was kept.
#[kompozable]
fn Encrypt(files: Vec<MediaItem>, on_done: Rc<dyn Fn()>) {
    let code = remember(|| sergi_vault::new_code().unwrap_or_default());
    let typed = remember(|| mutable_state_of(String::new()));
    let failed = remember(|| mutable_state_of(false));
    let clipboard = LocalClipboardManager.current();
    let files = Rc::new(files);
    Column(
        modifier = Modifier
            .fill_max_size()
            .vertical_scroll(&remember_scroll_state())
            .window_insets_padding(WindowInsets::navigation_bars())
            .padding(16.dp()),
        vertical_arrangement = Arrangement::spaced_by(16.dp()),
        content = move || {
            Text(string_resource(Res::string::safe_on_body()));
            Text(string_resource(Res::string::safe_on_warning()), color = MaterialTheme::color_scheme().error);
            Text(string_resource(Res::string::safe_code()), style = MaterialTheme::typography().title_medium);
            Text(string_resource(Res::string::safe_code_info()));
            Text(code.clone(), style = MaterialTheme::typography().title_large);
            let (copied, clipboard) = (code.clone(), clipboard.clone());
            OutlinedButton(
                on_click = move || clipboard.set_text(copied.as_str().into()),
                content = || Text(string_resource(Res::string::safe_code_copy())),
            );
            let set = typed.clone();
            crate::ui::field::Field(
                typed.get(),
                Rc::new(move |v: String| set.set(v)),
                crate::ui::field::Around { label: Some(string_resource(Res::string::safe_code_last())), ..Default::default() },
                true,
                modifier = Modifier.fill_max_width(),
            );
            // (read as a whole code: the same letters may be typed several ways)
            let last = code.len().saturating_sub(5);
            let same = !code.is_empty()
                && sergi_vault::normal_code(&format!("{}{}", &code[..last], typed.get())) == sergi_vault::normal_code(&code);
            let (code, files, failed2, on_done) = (code.clone(), files.clone(), failed.clone(), on_done.clone());
            Button(
                on_click = move || {
                    if safe::turn_on(&code) {
                        safe::seal(files.as_ref().clone());
                        on_done();
                    } else {
                        failed2.set(true);
                    }
                },
                enabled = same,
                modifier = Modifier.fill_max_width(),
                content = || Text(string_resource(Res::string::safe_on())),
            );
            if failed.get() {
                Text(string_resource(Res::string::safe_on_failed()), color = MaterialTheme::color_scheme().error);
            }
        },
    );
}

/// The recovery code typed; `open` says whether it was right.
#[kompozable]
fn EnterCode(open: Rc<dyn Fn(&str) -> bool>) {
    let typed = remember(|| mutable_state_of(String::new()));
    let wrong = remember(|| mutable_state_of(false));
    Column(
        modifier = Modifier.fill_max_size().vertical_scroll(&remember_scroll_state()).padding(16.dp()),
        vertical_arrangement = Arrangement::spaced_by(16.dp()),
        content = move || {
            Text(string_resource(Res::string::safe_code_enter()));
            let (set, w) = (typed.clone(), wrong.clone());
            crate::ui::field::Field(
                typed.get(),
                Rc::new(move |v: String| {
                    w.set(false);
                    set.set(v);
                }),
                crate::ui::field::Around { label: Some(string_resource(Res::string::safe_code())), ..Default::default() },
                true,
                modifier = Modifier.fill_max_width(),
            );
            if wrong.get() {
                Text(string_resource(Res::string::safe_code_wrong()), color = MaterialTheme::color_scheme().error);
            }
            let (code, wrong, open) = (typed.get(), wrong.clone(), open.clone());
            Button(
                enabled = sergi_vault::normal_code(&code).is_some(),
                on_click = move || wrong.set(!open(&code)),
                modifier = Modifier.fill_max_width(),
                content = || Text(string_resource(Res::string::hidden_unlock())),
            );
        },
    );
}

#[kompozable]
fn Info(text: String) {
    Text(
        text,
        style = MaterialTheme::typography().body_medium,
        color = MaterialTheme::color_scheme().on_surface_variant,
        modifier = Modifier.padding_hv(16.dp(), 8.dp()),
    );
}

/// A new PIN, entered twice; `on_done` once it is kept.
#[kompozable]
fn NewPin(on_done: Rc<dyn Fn()>) {
    let first = remember(|| mutable_state_of(None::<String>));
    let error = remember(|| mutable_state_of(None::<String>));
    let (differ, failed) = (string_resource(Res::string::hidden_pin_differ()), string_resource(Res::string::save_failed()));
    let title = if first.get().is_none() { Res::string::hidden_pin_new() } else { Res::string::hidden_pin_again() };
    let (f, e) = (first.clone(), error.clone());
    PinPad(
        string_resource(title),
        error.get().unwrap_or_else(|| string_resource(Res::string::hidden_pin_new_info())),
        error.get().is_some(),
        Rc::new(move |pin: String| {
            e.set(None);
            match f.get() {
                None => f.set(Some(pin)),
                Some(before) if before != pin => {
                    f.set(None);
                    e.set(Some(differ.clone()));
                }
                Some(_) if vault::set_pin(&pin) => on_done(),
                Some(_) => e.set(Some(failed.clone())),
            }
        }),
    );
}

/// While the hidden albums are open or asked for: no screenshots or recordings of the window, no picture of it among
/// the recent apps.
#[kompozable]
pub fn KeepSecret() {
    if vault::area() != vault::Area::Closed {
        Box(modifier = Modifier.secure_window());
    }
}

/// The lock: the PIN's pad, or the phone's prompt (shown by itself once, then by its button). `give_up`: back to
/// Sergi's other screens.
#[kompozable]
pub fn LockScreen(give_up: Rc<dyn Fn()>) {
    let g = give_up.clone();
    BackHandler(on_back = move || g());
    Scaffold(
        top_bar = move || {
            let give_up = give_up.clone();
            TopAppBar(
                title = || Text(string_resource(Res::string::settings_hidden())),
                navigation_icon = move || {
                    let give_up = give_up.clone();
                    IconButton(
                        on_click = move || give_up(),
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back()))),
                    );
                },
            );
        },
        content = |padding: PaddingValues| {
            Box(
                modifier = Modifier.padding_values(padding).fill_max_size(),
                content_alignment = Alignment::Center,
                content = || {
                    let forgot = remember(|| mutable_state_of(false));
                    if settings::get().lock_with == LockWith::Phone {
                        PhoneLock();
                    } else if forgot.get() {
                        // (the recovery code opens it, and the PIN is gone: a new one is asked for)
                        EnterCode(Rc::new(|code: &str| {
                            let ok = safe::is_code(code);
                            if ok {
                                vault::forget_pin();
                                vault::unlocked();
                            }
                            ok
                        }));
                    } else {
                        EnterPin();
                        if safe::state().on {
                            TextButton(
                                on_click = move || forgot.set(true),
                                modifier = Modifier.align(Alignment::BottomCenter).padding_sides(bottom = 24.dp()),
                                content = || Text(string_resource(Res::string::safe_forgot())),
                            );
                        }
                    }
                },
            );
        },
    );
}

#[kompozable]
fn PhoneLock() {
    let title = string_resource(Res::string::hidden_unlock());
    let asker = crate::lock::remember_asker();
    let ask: Rc<dyn Fn()> = Rc::new(move || asker.ask(&title, |ok| if ok { vault::unlocked() }));
    // by itself once the app is in front (a cancelled prompt doesn't come back by itself)
    let asked = remember(|| mutable_state_of(false));
    let by_itself = ask.clone();
    LifecycleEventEffect(LifecycleEvent::OnResume, on_event = move || {
        if !asked.get() {
            asked.set(true);
            by_itself();
        }
    });
    Column(
        horizontal_alignment = Alignment::CenterHorizontally,
        vertical_arrangement = Arrangement::spaced_by(16.dp()),
        content = move || {
            let ask = ask.clone();
            VectorIcon(crate::ui::icons::Lock(), None, modifier = Modifier.size(48.dp()));
            Text(string_resource(Res::string::hidden_locked()), style = MaterialTheme::typography().title_medium);
            Button(on_click = move || ask(), content = || Text(string_resource(Res::string::hidden_unlock())));
        },
    );
}

#[kompozable]
fn EnterPin() {
    let wrong = remember(|| mutable_state_of(false));
    let wait = remember(|| mutable_state_of(vault::wait_seconds()));
    let w = wait.clone();
    let waiting = wait.get() > 0;
    LaunchedEffect(waiting, async move {
        while w.get() > 0 {
            delay(500).await;
            w.set(vault::wait_seconds());
        }
    });
    let left = wait.get() as i32;
    let text = if left > 0 {
        string_resource_formatted(Res::string::hidden_pin_wait(), &[&left])
    } else if wrong.get() {
        string_resource(Res::string::hidden_pin_wrong())
    } else {
        String::new()
    };
    PinPad(
        string_resource(Res::string::hidden_pin_enter()),
        text,
        true,
        Rc::new(move |pin: String| match vault::try_pin(&pin) {
            Try::Right => vault::unlocked(),
            t => {
                wrong.set(t == Try::Wrong);
                wait.set(vault::wait_seconds());
            }
        }),
        enabled = !waiting,
    );
}

/// A key of the PIN pad, pressed on it or typed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PinKey {
    Digit(char),
    Erase,
    Ok,
}

/// The PIN after a key, and whether it is given (OK with four to eight digits: the pad empties).
fn pin_key(pin: &str, key: PinKey) -> (String, bool) {
    let mut p = pin.to_string();
    match key {
        PinKey::Digit(d) if p.len() < *vault::PIN_LENGTH.end() => p.push(d),
        PinKey::Digit(_) => {}
        PinKey::Erase => {
            p.pop();
        }
        PinKey::Ok if vault::PIN_LENGTH.contains(&p.len()) => return (String::new(), true),
        PinKey::Ok => {}
    }
    (p, false)
}

/// Digits typed on the app's own pad (no keyboard app sees them) or a computer's keyboard (digits, Backspace,
/// Enter), shown as dots; OK from four digits on.
#[kompozable]
fn PinPad(title: String, info: String, is_error: bool, on_ok: Rc<dyn Fn(String)>, #[default(true)] enabled: bool) {
    let pin = remember(|| mutable_state_of(String::new()));
    let focus = remember(FocusRequester::new);
    let f = focus.clone();
    LaunchedEffect((), async move {
        if !cfg!(target_os = "android") {
            f.request_focus();
        }
    });
    // (the pad's buttons and the keyboard alike)
    let press: Rc<dyn Fn(PinKey)> = {
        let (pin, on_ok) = (pin.clone(), on_ok.clone());
        Rc::new(move |key| {
            let before = pin.get();
            let (p, given) = pin_key(&before, key);
            pin.set(p);
            if given {
                on_ok(before);
            }
        })
    };
    let keys = {
        let press = press.clone();
        move |e: &KeyEvent| -> bool {
            if !enabled || e.r#type != KeyEventType::KeyDown {
                return false;
            }
            let key = match e.key {
                Key::Backspace => PinKey::Erase,
                Key::Enter | Key::NumPadEnter => PinKey::Ok,
                _ => match char::from_u32(e.utf16_code_point as u32) {
                    Some(d) if d.is_ascii_digit() => PinKey::Digit(d),
                    _ => return false,
                },
            };
            press(key);
            true
        }
    };
    let colors = MaterialTheme::color_scheme();
    Column(
        modifier = Modifier
            .fill_max_size()
            .focus_requester(&focus)
            .on_key_event(keys)
            .focusable()
            .vertical_scroll(&remember_scroll_state())
            .padding(16.dp()),
        horizontal_alignment = Alignment::CenterHorizontally,
        vertical_arrangement = Arrangement::spaced_by_aligned(12.dp(), Alignment::CenterVertically),
        content = move || {
            Text(title.clone(), style = MaterialTheme::typography().title_large);
            Text(
                info.clone(),
                color = if is_error { colors.error } else { colors.on_surface_variant },
                text_align = TextAlign::Center,
            );
            let typed = pin.get().len();
            Row(
                modifier = Modifier.height(32.dp()),
                horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    for i in 0..typed.max(*vault::PIN_LENGTH.start()) {
                        let color = if i < typed { colors.primary } else { colors.surface_container_highest };
                        Box(modifier = Modifier.size(14.dp()).clip(RoundedCornerShape(7.dp())).background(color));
                    }
                },
            );
            for row in ["123", "456", "789", "<0>"] {
                let press = press.clone();
                Row(
                    horizontal_arrangement = Arrangement::spaced_by(20.dp()),
                    content = move || {
                        for key in row.chars() {
                            let press = press.clone();
                            let size = Modifier.size(68.dp());
                            match key {
                                '<' => IconButton(
                                    on_click = move || press(PinKey::Erase),
                                    enabled = enabled && typed > 0,
                                    modifier = size,
                                    content = || crate::ui::tip::TipIcon(crate::ui::icons::Backspace(), Some(string_resource(Res::string::hidden_erase()))),
                                ),
                                '>' => FilledIconButton(
                                    on_click = move || press(PinKey::Ok),
                                    enabled = enabled && vault::PIN_LENGTH.contains(&typed),
                                    modifier = size,
                                    content = || crate::ui::tip::TipIcon(crate::ui::icons::Check(), Some(string_resource(Res::string::hidden_ok()))),
                                ),
                                digit => FilledTonalIconButton(
                                    on_click = move || press(PinKey::Digit(digit)),
                                    enabled = enabled,
                                    modifier = size,
                                    content = move || Text(digit.to_string(), style = MaterialTheme::typography().headline_small),
                                ),
                            }
                        }
                    },
                );
            }
        },
    );
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    #[test]
    fn typed_digits_erase_and_enter() {
        let mut p = String::new();
        for d in "1234567".chars() {
            p = pin_key(&p, PinKey::Digit(d)).0;
        }
        assert_eq!(p, "1234567");
        // (no more than the longest PIN)
        p = pin_key(&p, PinKey::Digit('8')).0;
        p = pin_key(&p, PinKey::Digit('9')).0;
        assert_eq!(p, "12345678");
        let (p, ok) = pin_key(&p, PinKey::Erase);
        assert_eq!((p.as_str(), ok), ("1234567", false));
        assert_eq!(pin_key("123", PinKey::Ok), ("123".to_string(), false));
        assert_eq!(pin_key("1234", PinKey::Ok), (String::new(), true));
        assert_eq!(pin_key("", PinKey::Erase), (String::new(), false));
    }
}
