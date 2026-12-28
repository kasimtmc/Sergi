//! The duplicates' screen: each group of the same photo, its best copy kept and the others marked to go (a tap
//! changes that), and one button that moves what is marked to the trash.

use crate::Res;
use crate::platform::bridge;
use crate::thumbs::{ThumbState, remember_thumbnail};
use sergi_index::MediaItem;
use kompoz::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

fn open_state() -> &'static MutableState<bool> {
    static OPEN: OnceLock<MutableState<bool>> = OnceLock::new();
    OPEN.get_or_init(|| mutable_state_of(false))
}

pub fn open() {
    open_state().set(true);
}

pub fn is_open() -> bool {
    open_state().get()
}

/// The groups as the library has them now: each group's items (those still there), its keeper first.
fn groups(items: &[MediaItem]) -> Vec<Vec<MediaItem>> {
    let by_id: HashMap<i64, &MediaItem> = items.iter().filter(|i| !i.trashed).map(|i| (i.id, i)).collect();
    crate::duplicates::groups()
        .into_iter()
        .filter_map(|g| {
            let mut g: Vec<MediaItem> = g.iter().filter_map(|id| by_id.get(id).map(|i| (*i).clone())).collect();
            if g.len() < 2 {
                return None;
            }
            let k = crate::duplicates::keeper(&g);
            g.swap(0, k);
            Some(g)
        })
        .collect()
}

#[kompozable]
pub fn DuplicatesScreen(items: Arc<[MediaItem]>) {
    BackHandler(on_back = || open_state().set(false));
    let groups = Rc::new(groups(&items));
    let progress = crate::duplicates::progress();
    // (what the user changed: a keeper marked to go, or a copy kept)
    let flipped = remember(|| mutable_state_of(HashSet::<i64>::new()));
    let goes = {
        let f = flipped.get();
        move |first: bool, id: i64| first == f.contains(&id)
    };
    let marked: Vec<MediaItem> = groups.iter().flat_map(|g| g.iter().enumerate().filter(|(n, i)| goes(*n == 0, i.id)).map(|(_, i)| i.clone())).collect();
    Scaffold(
        top_bar = || {
            TopAppBar(
                title = || Text(string_resource(Res::string::duplicates())),
                navigation_icon = || {
                    IconButton(
                        on_click = || open_state().set(false),
                        content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back()))),
                    );
                },
            );
        },
        bottom_bar = {
            let (marked, flipped) = (marked.clone(), flipped.clone());
            move || {
                if marked.is_empty() {
                    return;
                }
                let (m, f) = (marked.clone(), flipped.clone());
                Box(
                    modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::navigation_bars()).padding(16.dp()),
                    content = move || {
                        let (m, f) = (m.clone(), f.clone());
                        let n = m.len() as i32;
                        Button(
                            on_click = move || {
                                bridge().trash(&m, true);
                                f.set(HashSet::new());
                            },
                            modifier = Modifier.fill_max_width(),
                            content = move || Text(string_resource_formatted(Res::string::duplicates_trash(), &[&n])),
                        );
                    },
                );
            }
        },
        content = move |padding: PaddingValues| {
            let (groups, flipped) = (groups.clone(), flipped.clone());
            LazyColumn(
                modifier = Modifier.padding_values(padding).fill_max_size(),
                content = move |this: &mut LazyListScope| {
                    if progress.done < progress.total {
                        this.item(content = move || {
                            Column(
                                modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
                                content = move || {
                                    let share = progress.done as f32 / progress.total.max(1) as f32;
                                    LinearProgressIndicator(progress = move || share, modifier = Modifier.fill_max_width());
                                    Text(
                                        string_resource_formatted(Res::string::duplicates_looking(), &[&(progress.done as i32), &(progress.total as i32)]),
                                        style = MaterialTheme::typography().body_small,
                                        modifier = Modifier.padding_sides(top = 4.dp()),
                                    );
                                },
                            );
                        });
                    }
                    let note = if groups.is_empty() { Res::string::duplicates_none() } else { Res::string::duplicates_note() };
                    this.item(content = move || {
                        Text(
                            string_resource(note.clone()),
                            style = MaterialTheme::typography().body_medium,
                            color = MaterialTheme::color_scheme().on_surface_variant,
                            modifier = Modifier.padding_hv(16.dp(), 8.dp()),
                        );
                    });
                    for g in groups.iter().cloned() {
                        let f = flipped.clone();
                        this.item(content = move || Group(g.clone(), f.clone()));
                    }
                },
            );
        },
    );
}

/// One group: its pictures side by side, those to go dimmed with a mark, its keeper first.
#[kompozable]
fn Group(group: Vec<MediaItem>, flipped: MutableState<HashSet<i64>>) {
    let f = flipped.get();
    LazyRow(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 6.dp()),
        horizontal_arrangement = Arrangement::spaced_by(6.dp()),
        content_padding = PaddingValues::hv(16.dp(), 0.dp()),
        content = move |this: &mut LazyListScope| {
            for (n, item) in group.iter().cloned().enumerate() {
                let goes = (n == 0) == f.contains(&item.id);
                let flipped = flipped.clone();
                this.item(content = move || {
                    let thumb = remember_thumbnail(item.clone(), 256);
                    let (fl, id) = (flipped.clone(), item.id);
                    Column(
                        horizontal_alignment = Alignment::CenterHorizontally,
                        content = move || {
                            let fl = fl.clone();
                            Box(
                                modifier = Modifier
                                    .size(120.dp())
                                    .clip(RoundedCornerShape(8.dp()))
                                    .background(Color::from_argb(0xFF1E1E1E))
                                    .clickable(on_click = move || {
                                        let mut s = fl.get();
                                        if !s.remove(&id) {
                                            s.insert(id);
                                        }
                                        fl.set(s);
                                    }),
                                content = {
                                    let thumb = thumb.clone();
                                    move || {
                                        if let ThumbState::Ready(p) = thumb.clone() {
                                            AsyncImage(
                                                p.to_string_lossy().to_string(),
                                                None,
                                                modifier = Modifier.fill_max_size().alpha(if goes { 0.45 } else { 1.0 }),
                                                content_scale = ContentScale::Crop,
                                            );
                                        }
                                        if goes {
                                            VectorIcon(
                                                crate::ui::icons::Delete(),
                                                None,
                                                tint = Color::White,
                                                modifier = Modifier.align(Alignment::TopEnd).padding(6.dp()),
                                            );
                                        }
                                    }
                                },
                            );
                            let size = format!("{}×{} · {:.1} MB", item.width, item.height, item.size as f64 / 1_000_000.0);
                            Text(size, style = MaterialTheme::typography().label_small, modifier = Modifier.padding_sides(top = 2.dp()));
                        },
                    );
                });
            }
        },
    );
}
