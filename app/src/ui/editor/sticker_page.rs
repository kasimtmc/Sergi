//! The stickers' page and the emoji page: our own (shapes; the system's emoji), each downloaded pack of that kind (its
//! groups, a search by name), and the packs of that kind there are (downloaded when asked, removed, each with its
//! author and licence).

use crate::Res;
use crate::stickers::{self, Get, Kind, List, Pack, Sticker};
use kompoz::prelude::*;
use std::rc::Rc;

/// Which tab is open: our shapes, a pack by its id, or the packs' list.
#[derive(Clone, Debug, PartialEq)]
enum Tab {
    Ours,
    Pack(String),
    Packs,
}

/// A Unicode emoji group in the app's language (as the packs name them).
fn group_name(g: &str) -> String {
    let r = match g {
        "Smileys & Emotion" | "smileys-emotion" => Res::string::sg_smileys(),
        "People & Body" | "people-body" => Res::string::sg_people(),
        "Animals & Nature" | "animals-nature" => Res::string::sg_animals(),
        "Food & Drink" | "food-drink" => Res::string::sg_food(),
        "Travel & Places" | "travel-places" => Res::string::sg_travel(),
        "Activities" | "activities" => Res::string::sg_activities(),
        "Objects" | "objects" => Res::string::sg_objects(),
        "Symbols" | "symbols" => Res::string::sg_symbols(),
        "Flags" | "flags" => Res::string::sg_flags(),
        "" => Res::string::sg_other(),
        _ => return g.replace('-', " "),
    };
    string_resource(r)
}

/// The page of a kind: `ours` (named `ours_name`) first, then the downloaded packs of that kind, then the list.
#[kompozable]
pub fn StickerPage(kind: Kind, ours_name: StringResource, ours: Rc<dyn Fn()>, on_sticker: Rc<dyn Fn(String)>) {
    let _ = stickers::version();
    let tab = remember(|| mutable_state_of(Tab::Ours));
    let packs = stickers::downloaded(kind);
    Column(
        modifier = Modifier.fill_max_size(),
        content = move || {
            // the tabs: ours, each downloaded pack, the packs
            let t = tab.clone();
            let packs = packs.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(12.dp(), 6.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    let mut tabs = vec![(Tab::Ours, string_resource(ours_name.clone()))];
                    for id in &packs {
                        let name = stickers::credit(id).split(" · ").next().unwrap_or(id).to_string();
                        tabs.push((Tab::Pack(id.clone()), name));
                    }
                    tabs.push((Tab::Packs, string_resource(Res::string::sticker_packs())));
                    for (which, label) in tabs {
                        let t = t.clone();
                        let on = t.get() == which;
                        FilterChip(selected = on, on_click = move || t.set(which.clone()), label = move || Text(label.clone()));
                    }
                },
            );
            match tab.get() {
                Tab::Ours => ours(),
                Tab::Pack(id) => PackGrid(kind, id, on_sticker.clone()),
                Tab::Packs => PackList(kind),
            }
        },
    );
}

/// A downloaded pack's stickers: its groups as chips, a search by name, the grid; its credit under it.
#[kompozable]
fn PackGrid(kind: Kind, id: String, on_sticker: Rc<dyn Fn(String)>) {
    let all: Rc<Vec<Sticker>> = remember_keyed(id.clone(), || Rc::new(stickers::stickers(&id)));
    let groups: Rc<Vec<String>> = remember_keyed(id.clone(), || {
        let mut g: Vec<String> = Vec::new();
        for s in all.iter() {
            if !g.contains(&s.group) {
                g.push(s.group.clone());
            }
        }
        Rc::new(g)
    });
    let group = remember_keyed(id.clone(), || mutable_state_of(None::<String>));
    let query = remember_keyed(id.clone(), || mutable_state_of(String::new()));
    let credit = stickers::credit(&id);
    Column(
        modifier = Modifier.fill_max_size(),
        content = move || {
            let q = query.clone();
            StringOutlinedTextField(
                q.get(),
                move |v: String| q.set(v),
                modifier = Modifier.fill_max_width().padding_hv(12.dp(), 2.dp()),
                placeholder = Some(Rc::new(move || {
                    Text(string_resource(if kind == Kind::Emoji { Res::string::emoji_search() } else { Res::string::sticker_search() }))
                }) as Rc<dyn Fn()>),
                leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::Search(), None)) as Rc<dyn Fn()>),
                single_line = true,
            );
            let (g, groups) = (group.clone(), groups.clone());
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(12.dp(), 4.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    let g0 = g.clone();
                    FilterChip(selected = g.get().is_none(), on_click = move || g0.set(None), label = || Text(string_resource(Res::string::gf_all())));
                    for name in groups.as_ref().clone() {
                        let g1 = g.clone();
                        let on = g.get().as_deref() == Some(name.as_str());
                        let label = group_name(&name);
                        FilterChip(selected = on, on_click = move || g1.set(Some(name.clone())), label = move || Text(label.clone()));
                    }
                },
            );
            let needle = query.get().to_lowercase();
            let shown: Vec<Sticker> = all
                .iter()
                .filter(|s| group.get().is_none_or(|g| s.group == g))
                .filter(|s| needle.is_empty() || s.name.to_lowercase().contains(&needle))
                .cloned()
                .collect();
            let pick = on_sticker.clone();
            LazyVerticalGrid(
                columns = GridCells::Fixed(5),
                modifier = Modifier.fill_max_width().weight(1.0).padding_hv(8.dp(), 0.dp()),
                content = move |grid: &mut LazyGridScope| {
                    for s in shown.clone() {
                        let pick = pick.clone();
                        grid.item(content = move || {
                            let (s, pick) = (s.clone(), pick.clone());
                            Box(
                                modifier = Modifier.aspect_ratio(1.0).padding(4.dp()).clickable(on_click = move || {
                                    if let Some(p) = stickers::keep(&s) {
                                        pick(p);
                                    }
                                }),
                                content = {
                                    let path = s.path.clone();
                                    move || AsyncImage(path.clone(), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Fit)
                                },
                            );
                        });
                    }
                },
            );
            Text(credit.clone(), color = Color::White.copy(alpha = 0.5), style = MaterialTheme::typography().body_small, modifier = Modifier.padding_hv(12.dp(), 6.dp()));
        },
    );
}

/// The packs of a kind there are: each with its author, licence, size, and a button to download (or remove) it.
#[kompozable]
fn PackList(kind: Kind) {
    let _ = stickers::version();
    match stickers::list() {
        List::Loading => Box(modifier = Modifier.fill_max_size(), content_alignment = Alignment::Center, content = || IndeterminateCircularProgressIndicator()),
        List::Failed => Box(
            modifier = Modifier.fill_max_size(),
            content_alignment = Alignment::Center,
            content = || Text(string_resource(Res::string::sticker_list_failed()), color = Color::White),
        ),
        List::Ready(all) if !all.iter().any(|p| p.kind == kind) => Box(
            modifier = Modifier.fill_max_size(),
            content_alignment = Alignment::Center,
            content = || Text(string_resource(Res::string::sticker_none()), color = Color::White.copy(alpha = 0.7)),
        ),
        List::Ready(all) => {
            let packs: Vec<Pack> = all.iter().filter(|p| p.kind == kind).cloned().collect();
            LazyColumn(
                modifier = Modifier.fill_max_size(),
                content = move |this: &mut LazyListScope| {
                    for p in packs.clone() {
                        this.item(content = move || PackRow(p.clone()));
                    }
                },
            );
        }
    }
}

#[kompozable]
fn PackRow(pack: Pack) {
    let _ = stickers::version(); // (drawn again as its download goes)
    let state = stickers::get_state(&pack.id);
    Row(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 12.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Column(
                modifier = Modifier.weight(1.0),
                content = {
                    let pack = pack.clone();
                    move || {
                        Text(pack.name.clone(), color = Color::White, style = MaterialTheme::typography().title_medium);
                        Text(
                            format!("{} · {} · {} · {:.0} MB", pack.author, pack.license, pack.count, pack.bytes as f64 / 1e6),
                            color = Color::White.copy(alpha = 0.6),
                            style = MaterialTheme::typography().body_small,
                        );
                    }
                },
            );
            let id = pack.id.clone();
            match state {
                Get::Busy => IndeterminateCircularProgressIndicator(modifier = Modifier.size(24.dp())),
                Get::Done => TextButton(on_click = move || stickers::remove(&id), content = || Text(string_resource(Res::string::layer_delete()))),
                Get::Failed => TextButton(on_click = move || stickers::get(&id), content = || Text(string_resource(Res::string::sticker_retry()))),
                Get::No => TextButton(on_click = move || stickers::get(&id), content = || Text(string_resource(Res::string::gf_download()))),
            }
        },
    );
}
