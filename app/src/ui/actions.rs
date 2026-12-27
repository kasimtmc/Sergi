//! What can be done with items: the selection's bar under a grid, the viewer's bar. Each change goes through the
//! system's confirmation; the library is read again after it.

use crate::Res;
use crate::platform::bridge;
use sergi_index::MediaItem;
use kompoz::prelude::*;
use kompoz::ui::draw::BlurType;
use std::rc::Rc;

#[kompozable]
fn Action(icon: ImageVector, label: String, on_click: Rc<dyn Fn()>, #[default(Color::Unspecified)] tint: Color, #[default(Modifier)] modifier: Modifier) {
    let tint = if tint == Color::Unspecified { LocalContentColor.current() } else { tint };
    Column(
        modifier = modifier.clickable(on_click = move || on_click()).padding_hv(4.dp(), 6.dp()),
        horizontal_alignment = Alignment::CenterHorizontally,
        content = move || {
            VectorIcon(icon.clone(), None, tint = tint);
            Text(label.clone(), style = MaterialTheme::typography().label_small, color = tint, text_align = TextAlign::Center, max_lines = 3);
        },
    );
}

/// The bar a selection shows: how many, and share / favorite / delete (in the trash: restore / delete forever).
#[kompozable]
pub fn SelectionBar(
    items: Vec<MediaItem>,
    in_trash: bool,
    konrul: Option<sergi_index::konrul::KonrulStatus>,
    on_done: Rc<dyn Fn()>,
    #[default(Modifier)] modifier: Modifier,
) {
    let n = items.len() as i32;
    let picking = remember(|| mutable_state_of(false));
    if picking.get()
        && let Some(status) = konrul.clone()
    {
        let (p, d) = (picking.clone(), on_done.clone());
        crate::ui::send::DeviceSheet(status, items.clone(), Rc::new(move || {
            p.set(false);
            d();
        }));
    }
    let items = Rc::new(items);
    let deleting = remember(|| mutable_state_of(false));
    DeleteSealed(items.clone(), deleting.clone(), on_done.clone());
    // into an album: moved (false) or copied (true)
    let filing = remember(|| mutable_state_of(None::<bool>));
    if let Some(keep) = filing.get() {
        let f = filing.clone();
        crate::ui::filing::AlbumSheet(items.clone(), keep, Rc::new(move || f.set(None)), on_done.clone());
    }
    // frosted, as the viewer's bar: the grid passes blurred under it
    let veil = MaterialTheme::color_scheme().surface_container;
    Surface(
        modifier = modifier.fill_max_width().blur_spec(BlurRadiusSpec::uniform(16.dp()), blur_type = BlurType::Morph),
        color = veil.copy(alpha = 0.6),
        content = move || {
            // how many on a line of its own, so the actions have the whole width under it
            Column(modifier = Modifier.fill_max_width().padding_hv(8.dp(), 4.dp()), content = || {
            Row(
                modifier = Modifier.fill_max_width(),
                vertical_alignment = Alignment::CenterVertically,
                content = || {
                    let done = on_done.clone();
                    IconButton(
                        on_click = move || done(),
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::Close(), Some(string_resource(Res::string::select_close()))),
                    );
                    Text(
                        plural_string_resource_formatted(Res::plurals::selected_count(), n, &[&n]),
                        max_lines = 1,
                        modifier = Modifier.weight(1.0),
                    );
                },
            );
            Row(
                modifier = Modifier.fill_max_width(),
                horizontal_arrangement = Arrangement::SpaceEvenly,
                vertical_alignment = Alignment::Top,
                content = || {
                    let (a, b, c, d) = (items.clone(), items.clone(), items.clone(), on_done.clone());
                    if items.iter().any(crate::safe::is_sealed) {
                        let (d2, sealed) = (d.clone(), deleting.clone());
                        Action(crate::ui::icons::LockOpen(), string_resource(Res::string::safe_take_out()), Rc::new(move || if crate::safe::take_out(&a) { d2() }), modifier = Modifier.weight(1.0));
                        // (not for a selection with other files in it: those would stay)
                        if items.iter().all(crate::safe::is_sealed) {
                            Action(crate::ui::icons::DeleteForever(), string_resource(Res::string::delete_forever()), Rc::new(move || sealed.set(true)), modifier = Modifier.weight(1.0));
                        }
                    } else if in_trash {
                        let d2 = d.clone();
                        Action(crate::ui::icons::Restore(), string_resource(Res::string::restore()), Rc::new(move || {
                            bridge().trash(&a, false);
                            let d = d.clone();
                            crate::platform::after_confirmation(move |ok| if ok { d() });
                        }), modifier = Modifier.weight(1.0));
                        Action(crate::ui::icons::DeleteForever(), string_resource(Res::string::delete_forever()), Rc::new(move || {
                            bridge().delete_forever(&b);
                            let d2 = d2.clone();
                            crate::platform::after_confirmation(move |ok| if ok { d2() });
                        }), modifier = Modifier.weight(1.0));
                    } else {
                        let all_favorite = items.iter().all(|i| i.favorite);
                        let (d2, d3) = (d.clone(), d.clone());
                        if bridge().has(crate::platform::Feature::Share) {
                            let a = a.clone();
                            Action(crate::ui::icons::Share(), string_resource(Res::string::share()), Rc::new(move || bridge().share(&a)), modifier = Modifier.weight(1.0));
                        }
                        if crate::ui::collage::can_make(&items) {
                            let (it, d) = (items.clone(), d.clone());
                            Action(crate::ui::icons::AutoAwesomeMosaic(), string_resource(Res::string::collage()), Rc::new(move || {
                                crate::ui::collage::open(it.as_ref().clone());
                                d();
                            }), modifier = Modifier.weight(1.0));
                        }
                        if crate::ui::send::can_send(&konrul) {
                            let (it, st, p) = (items.clone(), konrul.clone(), picking.clone());
                            Action(crate::ui::icons::Send(), string_resource(Res::string::send_to_device()), Rc::new(move || {
                                let p = p.clone();
                                crate::ui::send::send(&st, &it, &move || p.set(true));
                            }), modifier = Modifier.weight(1.0));
                        }
                        Action(
                            if all_favorite { crate::ui::icons::Favorite() } else { crate::ui::icons::FavoriteBorder() },
                            string_resource(Res::string::favorite()),
                            Rc::new(move || {
                                bridge().set_favorite(&b, !all_favorite);
                                let d2 = d2.clone();
                                crate::platform::after_confirmation(move |ok| if ok { d2() });
                            }), modifier = Modifier.weight(1.0));
                        if crate::ui::filing::can_file(&items) {
                            let (f1, f2) = (filing.clone(), filing.clone());
                            Action(crate::ui::icons::DriveFileMove(), string_resource(Res::string::album_move()), Rc::new(move || f1.set(Some(false))), modifier = Modifier.weight(1.0));
                            Action(crate::ui::icons::FileCopy(), string_resource(Res::string::album_copy()), Rc::new(move || f2.set(Some(true))), modifier = Modifier.weight(1.0));
                        }
                        // (into the locked album, or out of it when all of them are in it)
                        let (it, d4) = (items.clone(), d.clone());
                        if items.iter().all(crate::locked::is_locked) {
                            Action(crate::ui::icons::LockOpen(), string_resource(Res::string::locked_take_out()), Rc::new(move || {
                                crate::locked::unlock(&it);
                                d4();
                            }), modifier = Modifier.weight(1.0));
                        } else {
                            let name = string_resource(Res::string::locked_album());
                            Action(crate::ui::icons::Lock(), string_resource(Res::string::locked_move()), Rc::new(move || {
                                crate::locked::lock(&it, &name);
                                d4();
                            }), modifier = Modifier.weight(1.0));
                        }
                        Action(crate::ui::icons::Delete(), string_resource(Res::string::delete()), Rc::new(move || {
                            bridge().trash(&c, true);
                            let d3 = d3.clone();
                            crate::platform::after_confirmation(move |ok| if ok { d3() });
                        }), modifier = Modifier.weight(1.0));
                        let _ = d;
                    }
                },
            );
            });
        },
    );
}

/// Asks before encrypted items are deleted: there is no trash for them, and the system doesn't ask.
#[kompozable]
fn DeleteSealed(items: Rc<Vec<MediaItem>>, asking: MutableState<bool>, on_done: Rc<dyn Fn()>) {
    if !asking.get() || crate::vault::area() != crate::vault::Area::Open {
        return;
    }
    let n = items.len() as i32;
    let (a, b, c) = (asking.clone(), asking.clone(), asking.clone());
    AlertDialog(
        on_dismiss_request = move || a.set(false),
        modifier = crate::ui::glass::dialog(),
        container_color = Color::Transparent,
        tonal_elevation = 0.dp(),
        title = Some(Rc::new(move || Text(plural_string_resource_formatted(Res::plurals::safe_delete_title(), n, &[&n])))),
        text = Some(Rc::new(|| Text(string_resource(Res::string::safe_delete_body())))),
        confirm_button = move || {
            let (b, items, on_done) = (b.clone(), items.clone(), on_done.clone());
            TextButton(
                on_click = move || {
                    b.set(false);
                    if crate::safe::delete(&items) {
                        on_done();
                    }
                },
                content = || Text(string_resource(Res::string::delete_forever())),
            );
        },
        dismiss_button = Some(Rc::new(move || {
            let c = c.clone();
            TextButton(on_click = move || c.set(false), content = || Text(string_resource(Res::string::cancel())));
        })),
    );
}

/// The viewer's bar for the item on screen: share, edit, favorite, delete and more (details, Konrul, read text, set
/// as, open with); in the trash: restore, delete forever.
#[kompozable]
pub fn ViewerBar(
    item: MediaItem,
    konrul: Option<sergi_index::konrul::KonrulStatus>,
    on_edit: Rc<dyn Fn(MediaItem)>,
    on_info: Rc<dyn Fn()>,
    #[default(Modifier)] modifier: Modifier,
) {
    let one = Rc::new(vec![item.clone()]);
    let picking = remember(|| mutable_state_of(false));
    let menu = remember(|| mutable_state_of(false));
    let deleting = remember(|| mutable_state_of(false));
    let reading = remember(|| mutable_state_of(false));
    DeleteSealed(one.clone(), deleting.clone(), Rc::new(|| {}));
    let filing = remember(|| mutable_state_of(None::<bool>));
    if let Some(keep) = filing.get() {
        let f = filing.clone();
        crate::ui::filing::AlbumSheet(one.clone(), keep, Rc::new(move || f.set(None)), Rc::new(|| {}));
    }
    if reading.get() {
        let r = reading.clone();
        crate::ui::text_sheet::TextSheet(item.clone(), Rc::new(move || r.set(false)));
    }
    if picking.get()
        && let Some(status) = konrul.clone()
    {
        let p = picking.clone();
        crate::ui::send::DeviceSheet(status, vec![item.clone()], Rc::new(move || p.set(false)));
    }
    let ink = MaterialTheme::color_scheme().on_surface;
    Row(
        modifier = modifier
            .fill_max_width()
            // (frosted: the picture behind it lightly blurred, the bar's own icons and text sharp over it)
            .then(crate::ui::glass::bar())
            .window_insets_padding(WindowInsets::navigation_bars())
            .padding_hv(8.dp(), 10.dp()),
        horizontal_arrangement = Arrangement::SpaceEvenly,
        content = move || {
            let (a, b, c) = (one.clone(), one.clone(), one.clone());
            if crate::safe::is_sealed(&item) {
                let (info, ask) = (on_info.clone(), deleting.clone());
                Action(crate::ui::icons::LockOpen(), string_resource(Res::string::safe_take_out()), Rc::new(move || { crate::safe::take_out(&a); }), tint = ink);
                Action(crate::ui::icons::Info(), string_resource(Res::string::info()), Rc::new(move || info()), tint = ink);
                Action(crate::ui::icons::DeleteForever(), string_resource(Res::string::delete_forever()), Rc::new(move || ask.set(true)), tint = ink);
                return;
            }
            if item.trashed {
                Action(crate::ui::icons::Restore(), string_resource(Res::string::restore()), Rc::new(move || bridge().trash(&a, false)), tint = ink);
                Action(crate::ui::icons::DeleteForever(), string_resource(Res::string::delete_forever()), Rc::new(move || bridge().delete_forever(&b)), tint = ink);
                return;
            }
            let fav = item.favorite;
            if bridge().has(crate::platform::Feature::Share) {
                let a = a.clone();
                Action(crate::ui::icons::Share(), string_resource(Res::string::share()), Rc::new(move || bridge().share(&a)), tint = ink);
            }
            if item.kind != sergi_index::MediaKind::Video || bridge().has(crate::platform::Feature::VideoEditing) {
                let (edit, it) = (on_edit.clone(), item.clone());
                Action(crate::ui::icons::Edit(), string_resource(Res::string::edit()), Rc::new(move || edit(it.clone())), tint = ink);
            }
            Action(
                if fav { crate::ui::icons::Favorite() } else { crate::ui::icons::FavoriteBorder() },
                string_resource(if fav { Res::string::unfavorite() } else { Res::string::favorite() }),
                Rc::new(move || bridge().set_favorite(&b, !fav)),
                tint = ink,
            );
            Action(crate::ui::icons::Delete(), string_resource(Res::string::delete()), Rc::new(move || bridge().trash(&c, true)), tint = ink);
            // more: details, Konrul, set as, open with
            let (m, info, it, st, p, rd) = (menu.clone(), on_info.clone(), item.clone(), konrul.clone(), picking.clone(), reading.clone());
            let fl = filing.clone();
            Box(content = move || {
                let m1 = m.clone();
                Action(crate::ui::icons::MoreHoriz(), string_resource(Res::string::more_actions()), Rc::new(move || m1.set(true)), tint = ink);
                let (m2, m3, m4, m5, m6) = (m.clone(), m.clone(), m.clone(), m.clone(), m.clone());
                let (info, it, st, p, rd) = (info.clone(), it.clone(), st.clone(), p.clone(), rd.clone());
                let (m7, m8, m9, fl) = (m.clone(), m.clone(), m.clone(), fl.clone());
                DropdownMenu(
                    expanded = m.get(),
                    on_dismiss_request = move || m2.set(false),
                    modifier = crate::ui::glass::menu(),
                    container_color = Color::Transparent,
                    shadow_elevation = 0.dp(),
                    tonal_elevation = 0.dp(),
                    content = move || {
                        let info = info.clone();
                        let m3 = m3.clone();
                        DropdownMenuItem(
                            text = || Text(string_resource(Res::string::info())),
                            leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::Info(), None)) as Rc<dyn Fn()>),
                            on_click = move || {
                                m3.set(false);
                                info();
                            },
                        );
                        if crate::ui::send::can_send(&st) {
                            let (it, st, p, m4) = (it.clone(), st.clone(), p.clone(), m4.clone());
                            DropdownMenuItem(
                                text = || Text(string_resource(Res::string::send_to_device())),
                                leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::Send(), None)) as Rc<dyn Fn()>),
                                on_click = move || {
                                    m4.set(false);
                                    let p = p.clone();
                                    crate::ui::send::send(&st, std::slice::from_ref(&it), &move || p.set(true));
                                },
                            );
                        }
                        if it.kind == sergi_index::MediaKind::Image {
                            let (rd, m7) = (rd.clone(), m7.clone());
                            DropdownMenuItem(
                                text = || Text(string_resource(Res::string::text_read())),
                                leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::DocumentScanner(), None)) as Rc<dyn Fn()>),
                                on_click = move || {
                                    m7.set(false);
                                    rd.set(true);
                                },
                            );
                        }
                        if it.kind == sergi_index::MediaKind::Image && bridge().has(crate::platform::Feature::SetAs) {
                            let (it, m5) = (it.clone(), m5.clone());
                            DropdownMenuItem(
                                text = || Text(string_resource(Res::string::set_as())),
                                leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::Wallpaper(), None)) as Rc<dyn Fn()>),
                                on_click = move || {
                                    m5.set(false);
                                    bridge().set_as(&it);
                                },
                            );
                        }
                        if crate::ui::filing::can_file(std::slice::from_ref(&it)) {
                            for keep in [false, true] {
                                let (f, m) = (fl.clone(), m9.clone());
                                DropdownMenuItem(
                                    text = move || Text(string_resource(if keep { Res::string::album_copy() } else { Res::string::album_move() })),
                                    leading_icon = Some(Rc::new(move || VectorIcon(if keep { crate::ui::icons::FileCopy() } else { crate::ui::icons::DriveFileMove() }, None)) as Rc<dyn Fn()>),
                                    on_click = move || {
                                        m.set(false);
                                        f.set(Some(keep));
                                    },
                                );
                            }
                        }
                        {
                            let (it, m8) = (it.clone(), m8.clone());
                            let locked = crate::locked::is_locked(&it);
                            let name = string_resource(Res::string::locked_album());
                            DropdownMenuItem(
                                text = move || Text(string_resource(if locked { Res::string::locked_take_out() } else { Res::string::locked_move() })),
                                leading_icon = Some(Rc::new(move || VectorIcon(if locked { crate::ui::icons::LockOpen() } else { crate::ui::icons::Lock() }, None)) as Rc<dyn Fn()>),
                                on_click = move || {
                                    m8.set(false);
                                    if locked {
                                        crate::locked::unlock(std::slice::from_ref(&it));
                                    } else {
                                        crate::locked::lock(std::slice::from_ref(&it), &name);
                                    }
                                },
                            );
                        }
                        let (it, m6) = (it.clone(), m6.clone());
                        DropdownMenuItem(
                            text = || Text(string_resource(Res::string::open_with())),
                            leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::OpenInNew(), None)) as Rc<dyn Fn()>),
                            on_click = move || {
                                m6.set(false);
                                bridge().open_external(&it);
                            },
                        );
                    },
                );
            });
        },
    );
}
