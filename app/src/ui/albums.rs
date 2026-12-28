//! The albums' screen: the favorites, the videos and the trash on top, the memories, the people, then every folder
//! (the camera's first).

use crate::Res;
use crate::state::Library;
use crate::thumbs::{ThumbState, remember_thumbnail};
use crate::ui::filter::Filter;
use sergi_index::memories::{MemoryKind, memories};
use sergi_index::{Album, albums};
use sergi_index::konrul::{Device, KonrulStatus};
use kompoz::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

/// Opens a grid of the items a filter takes, under a title.
pub type OnAlbum = Rc<dyn Fn(Filter, String)>;

/// MediaStore's folder of what Konrul receives (Download/AirLink) is shown as "Konrul".
fn is_konrul(album: &Album, library: &Library) -> bool {
    library.items[album.cover].path.contains("/Download/AirLink/")
}

/// A shortcut card: what it opens, its name, icon, cover and count.
#[derive(Clone)]
struct Card {
    filter: Filter,
    title: String,
    icon: ImageVector,
    cover: Option<sergi_index::MediaItem>,
    count: usize,
}

#[kompozable]
pub fn AlbumsScreen(library: Library, on_album: OnAlbum) {
    // Konrul's devices read again every few seconds while the albums are shown (a computer comes online after
    // Sergi starts; the status read then would leave it out until the library is read again)
    let fresh = remember(|| mutable_state_of(None::<KonrulStatus>));
    let reading = fresh.clone();
    LaunchedEffect((), async move {
        loop {
            let now = with_context_background(Dispatchers::IO, || async { crate::platform::bridge().konrul_status() }).await;
            if now.is_some() && reading.get() != now {
                reading.set(now);
            }
            delay(5_000).await;
        }
    });
    let items = library.items.clone();
    let list: Rc<Vec<Album>> = remember_keyed(Arc::as_ptr(&items) as *const u8 as usize, || Rc::new(albums(&items)));
    let (trash, konrul) = (string_resource(Res::string::trash()), string_resource(Res::string::konrul_album()));
    // the kinds: where they came from (the camera, screenshots, screen recordings, downloads, the rest), the photos,
    // the videos, the favorites
    let newest = |keep: &dyn Fn(&sergi_index::MediaItem) -> bool| -> (Option<sergi_index::MediaItem>, usize) {
        let mut n = 0;
        let mut best: Option<&sergi_index::MediaItem> = None;
        for i in items.iter().filter(|i| !i.trashed && keep(i)) {
            n += 1;
            if best.is_none_or(|b| i.sort_time_ms() > b.sort_time_ms()) {
                best = Some(i);
            }
        }
        (best.cloned(), n)
    };
    use sergi_index::source::{Source, source_of};
    let mut cards = Vec::new();
    let mut kind = |filter: Filter, title: String, icon: ImageVector, always: bool| {
        let (c, n) = newest(&|i| filter.keeps(i));
        if always || n > 0 {
            cards.push(Card { filter, title, icon, cover: c, count: n });
        }
    };
    kind(Filter::From(Source::Camera), string_resource(Res::string::camera()), crate::ui::icons::CameraAlt(), false);
    kind(Filter::From(Source::Screenshot), string_resource(Res::string::screenshots()), crate::ui::icons::Screenshot(), false);
    kind(Filter::From(Source::ScreenRecording), string_resource(Res::string::screen_recordings()), crate::ui::icons::Videocam(), false);
    kind(Filter::From(Source::Download), string_resource(Res::string::downloads()), crate::ui::icons::Download(), false);
    kind(Filter::Photos, string_resource(Res::string::tab_photos()), crate::ui::icons::Image(), true);
    kind(Filter::Videos, string_resource(Res::string::videos()), crate::ui::icons::Videocam(), true);
    kind(Filter::Favorites, string_resource(Res::string::favorites()), crate::ui::icons::Favorite(), true);
    kind(Filter::From(Source::Other), string_resource(Res::string::other_kinds()), crate::ui::icons::Folder(), false);
    // the pinned albums, as cards too (a long press unpins)
    for b in crate::pins::pinned() {
        if let Some(a) = list.iter().find(|a| a.bucket_id == b) {
            let name = if is_konrul(a, &library) { konrul.clone() } else { a.name.clone() };
            let (c, n) = newest(&|i| i.bucket_id == b);
            cards.push(Card { filter: Filter::Album(b), title: name, icon: crate::ui::icons::PushPin(), cover: c, count: n });
        }
    }
    let shortcut_buckets: Vec<i64> = cards.iter().filter_map(|c| if let Filter::Album(b) = c.filter { Some(b) } else { None }).collect();
    // the other folders (Konrul's received under its own name; the camera's and the screenshots' are kinds above)
    let others: Vec<(Album, String)> = list
        .iter()
        .filter(|a| !shortcut_buckets.contains(&a.bucket_id) && !matches!(source_of(&items[a.cover].path), Source::Camera | Source::Screenshot))
        .map(|a| (a.clone(), if is_konrul(a, &library) { konrul.clone() } else { a.name.clone() }))
        .collect();
    let trashed = items.iter().filter(|i| i.trashed).count();
    // the memories: this day in the years before, the trips (named as places come in)
    let today = chrono::Local::now().date_naive();
    let show = crate::settings::get().memories;
    let memories: Rc<Vec<MemoryTile>> = remember_keyed((Arc::as_ptr(&items) as *const u8 as usize, crate::places::version(), today, show), || {
        Rc::new(if show { memory_tiles(&items, today) } else { Vec::new() })
    });
    LazyColumn(
        modifier = Modifier.fill_max_size(),
        content_padding = PaddingValues::new(0.dp(), 0.dp(), 0.dp(), 112.dp()),
        content = move |this: &mut LazyListScope| {
            this.item(content = || {
                Text(
                    string_resource(Res::string::kinds()),
                    style = MaterialTheme::typography().display_small,
                    modifier = Modifier.window_insets_padding(WindowInsets::status_bars()).padding_sides(start = 24.dp(), top = 64.dp(), end = 24.dp(), bottom = 16.dp()),
                );
            });
            // the cards, two a row
            for pair in cards.chunks(2) {
                let pair: Vec<Card> = pair.to_vec();
                let on = on_album.clone();
                this.item(content = move || {
                    let (pair, on) = (pair.clone(), on.clone());
                    Row(
                        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 6.dp()),
                        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                        content = move || {
                            for card in pair.clone() {
                                let on = on.clone();
                                Box(modifier = Modifier.weight(1.0), content = move || ShortcutCard(card.clone(), on.clone()));
                            }
                            if pair.len() == 1 {
                                Spacer(modifier = Modifier.weight(1.0));
                            }
                        },
                    );
                });
            }
            // the albums (folders), and "+" for a new one level with their title
            this.item(content = || {
                Row(
                    modifier = Modifier.fill_max_width().padding_sides(end = 16.dp()),
                    vertical_alignment = Alignment::CenterVertically,
                    content = || {
                        Box(modifier = Modifier.weight(1.0), content = || SectionTitle(string_resource(Res::string::tab_albums())));
                        Box(modifier = Modifier.padding_sides(top = 16.dp()), content = || crate::ui::filing::NewAlbumButton());
                    },
                );
            });
            if !others.is_empty() {
                let (others, library, on) = (others.clone(), library.clone(), on_album.clone());
                this.item(content = move || {
                    let (others, library, on) = (others.clone(), library.clone(), on.clone());
                    LazyRow(
                        content_padding = PaddingValues::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
                        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                        content = move |row: &mut LazyListScope| {
                            for (album, name) in others.clone() {
                                let (library, on) = (library.clone(), on.clone());
                                row.item(content = move || {
                                    let item = library.items[album.cover].clone();
                                    let (on, title, bucket) = (on.clone(), name.clone(), album.bucket_id);
                                    Box(
                                        modifier = Modifier.width(150.dp()),
                                        content = move || {
                                            let (on, title) = (on.clone(), title.clone());
                                            // (a long press pins it: it moves up among the cards)
                                            AlbumTile(
                                                item.clone(),
                                                title.clone(),
                                                album.count as i32,
                                                Rc::new(move || on(Filter::Album(bucket), title.clone())),
                                                on_long_click = Some(Rc::new(move || crate::pins::toggle(bucket)) as Rc<dyn Fn()>),
                                            );
                                        },
                                    );
                                });
                            }
                        },
                    );
                });
            }
            if !memories.is_empty() {
                this.item(content = || SectionTitle(string_resource(Res::string::memories())));
                let (memories, on) = (memories.clone(), on_album.clone());
                this.item(content = move || {
                    let (memories, on) = (memories.clone(), on.clone());
                    LazyRow(
                        content_padding = PaddingValues::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
                        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                        content = move |row: &mut LazyListScope| {
                            for m in memories.as_ref().clone() {
                                let on = on.clone();
                                row.item(content = move || {
                                    let (m, on) = (m.clone(), on.clone());
                                    let title = match &m.kind {
                                        MemoryKind::OnThisDay { years } => plural_string_resource_formatted(Res::plurals::years_ago(), *years, &[years]),
                                        MemoryKind::Trip { place, .. } => place.clone(),
                                    };
                                    Box(
                                        modifier = Modifier.width(150.dp()),
                                        content = move || {
                                            let (on, title, filter) = (on.clone(), title.clone(), m.filter);
                                            AlbumTile(m.cover.clone(), title.clone(), m.count as i32, Rc::new(move || on(filter, title.clone())));
                                        },
                                    );
                                });
                            }
                        },
                    );
                });
            }
            let people = crate::people::people();
            if !people.is_empty() {
                this.item(content = || SectionTitle(string_resource(Res::string::people())));
                let on = on_album.clone();
                this.item(content = move || crate::ui::people::PeopleRow(people.clone(), on.clone()));
            }
            // another device's photos and videos, through Konrul (API 5): those online now
            let devices = devices_online(fresh.get().as_ref(), library.konrul.as_ref());
            if !devices.is_empty() {
                this.item(content = || SectionTitle(string_resource(Res::string::remote_devices())));
                for d in devices {
                    this.item(content = move || {
                        let (id, name) = (d.id.clone(), d.name.clone());
                        let icon = if d.is_phone() { crate::ui::icons::PhoneAndroid() } else { crate::ui::icons::Computer() };
                        ListRow(icon, d.name.clone(), None, Rc::new(move || crate::ui::remote::open(id.clone(), name.clone())));
                    });
                }
            }
            // (the way to the hidden albums, if there are any; nothing of them told, not even how many)
            let hidden = { let s = crate::settings::get(); !s.hidden.is_empty() || !s.locked.is_empty() } || crate::safe::state().on;
            this.item(content = move || {
                Row(
                    modifier = Modifier.fill_max_width().padding_sides(end = 16.dp()),
                    vertical_alignment = Alignment::CenterVertically,
                    content = move || {
                        Box(modifier = Modifier.weight(1.0), content = || SectionTitle(string_resource(Res::string::more())));
                        if hidden {
                            // (level with the title, whose space above is larger than the one below)
                            FilledTonalIconButton(
                                on_click = crate::vault::enter,
                                modifier = Modifier.padding_sides(top = 16.dp()),
                                content = || crate::ui::tip::TipIcon(crate::ui::icons::Shield(), Some(string_resource(Res::string::settings_hidden()))),
                            );
                        }
                    },
                );
            });
            if !crate::people::available() {
                this.item(content = || crate::ui::people::PeopleModelsRow());
            }
            let dupes = crate::duplicates::groups().len();
            this.item(content = move || {
                ListRow(crate::ui::icons::ContentCopy(), string_resource(Res::string::duplicates()), Some(dupes), Rc::new(crate::ui::duplicates::open));
            });
            let (on, trash) = (on_album.clone(), trash.clone());
            this.item(content = move || {
                let (on, t) = (on.clone(), trash.clone());
                ListRow(crate::ui::icons::Delete(), trash.clone(), Some(trashed), Rc::new(move || on(Filter::Trash, t.clone())));
            });
        },
    );
}

/// A memory as the albums show it: its cover, what it is, how many it holds, the grid it opens.
#[derive(Clone)]
struct MemoryTile {
    cover: sergi_index::MediaItem,
    kind: MemoryKind,
    count: usize,
    filter: Filter,
}

/// The library's memories as of `today`, each opening its days (a trip: from its first day to its last).
fn memory_tiles(items: &[sergi_index::MediaItem], today: chrono::NaiveDate) -> Vec<MemoryTile> {
    let tz = chrono::Local;
    let start = |d: chrono::NaiveDate| {
        d.and_hms_opt(0, 0, 0).and_then(|t| t.and_local_timezone(tz).earliest()).map_or(0, |t| t.timestamp_millis())
    };
    // (abroad a trip is the country's, at home the division's: Malta's towns make one trip)
    let mut countries: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for i in items.iter().filter(|i| !i.trashed) {
        if let Some(p) = crate::places::place_of(i.id) {
            *countries.entry(p.country).or_default() += 1;
        }
    }
    let home = countries.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c);
    let place = |i: &sergi_index::MediaItem| {
        crate::places::place_of(i.id).map(|p| {
            if home.as_ref() == Some(&p.country) {
                crate::places::label(&p)
            } else {
                crate::places::label(&sergi_index::places::Place { country: p.country, division: None })
            }
        })
    };
    memories(items, today, &tz, &place)
        .into_iter()
        .filter_map(|m| {
            let first = *m.items.first()?;
            let (from, to) = match &m.kind {
                MemoryKind::OnThisDay { .. } => {
                    let d = chrono::DateTime::from_timestamp_millis(items[first].sort_time_ms())?.with_timezone(&tz).date_naive();
                    (d, d)
                }
                MemoryKind::Trip { from, to, .. } => (*from, *to),
            };
            let filter = Filter::Between(start(from), start(to.succ_opt()?));
            let count = items.iter().filter(|i| filter.keeps(i)).count();
            Some(MemoryTile { cover: items[first].clone(), kind: m.kind, count, filter })
        })
        .collect()
}

#[kompozable]
fn SectionTitle(text: String) {
    Text(
        text,
        style = MaterialTheme::typography().headline_small,
        modifier = Modifier.padding_sides(start = 24.dp(), top = 28.dp(), end = 24.dp(), bottom = 12.dp()),
    );
}

/// Frosted glass by the theme (`ui/glass.rs`): what passes under a card blurred, under a veil of the theme's surface.
pub(crate) trait Glass {
    fn glass(self, corner: Dp) -> Modifier;
}

impl Glass for Modifier {
    fn glass(self, corner: Dp) -> Modifier {
        crate::ui::glass::card(self, corner)
    }
}

/// A shortcut: its cover in a rounded square, its name, its icon and count.
#[kompozable]
fn ShortcutCard(card: Card, on_album: OnAlbum) {
    let colors = MaterialTheme::color_scheme();
    let (filter, title) = (card.filter, card.title.clone());
    Row(
        modifier = Modifier
            .fill_max_width()
            .glass(18.dp())
            .combined_clickable(
                on_long_click = if let Filter::Album(b) = filter
                    && crate::pins::pinned().contains(&b)
                {
                    Some(Rc::new(move || crate::pins::toggle(b)) as Rc<dyn Fn()>)
                } else {
                    None
                },
                on_click = move || on_album(filter, title.clone()),
            )
            .padding(10.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Box(
                modifier = Modifier.size(56.dp()).clip(RoundedCornerShape(12.dp())).background(colors.on_surface.copy(alpha = 0.08)),
                content = {
                    let cover = card.cover.clone();
                    move || {
                        if let Some(c) = cover.clone() {
                            Cover(c, 256);
                        }
                    }
                },
            );
            Column(
                modifier = Modifier.weight(1.0).padding_sides(start = 12.dp()),
                content = {
                    let card = card.clone();
                    move || {
                        Text(card.title.clone(), style = MaterialTheme::typography().title_medium, max_lines = 2);
                        let icon = card.icon.clone();
                        let count = card.count;
                        Row(
                            vertical_alignment = Alignment::CenterVertically,
                            content = move || {
                                VectorIcon(icon.clone(), None, tint = colors.on_surface_variant, modifier = Modifier.size(16.dp()));
                                Text(
                                    count.to_string(),
                                    style = MaterialTheme::typography().body_medium,
                                    color = colors.on_surface_variant,
                                    modifier = Modifier.padding_sides(start = 4.dp()),
                                );
                            },
                        );
                    }
                },
            );
        },
    );
}

/// A row of the "more" list: icon, name, count (if told), a chevron.
#[kompozable]
pub(crate) fn ListRow(icon: ImageVector, label: String, count: Option<usize>, on_click: Rc<dyn Fn()>) {
    let colors = MaterialTheme::color_scheme();
    Row(
        modifier = Modifier
            .fill_max_width()
            // (8 dp between two rows)
            .padding_hv(16.dp(), 4.dp())
            .glass(18.dp())
            .clickable(on_click = move || on_click())
            .padding_hv(16.dp(), 18.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            VectorIcon(icon.clone(), None, modifier = Modifier.size(24.dp()));
            Text(label.clone(), style = MaterialTheme::typography().title_medium, modifier = Modifier.weight(1.0).padding_sides(start = 16.dp()));
            if let Some(n) = count {
                Text(n.to_string(), style = MaterialTheme::typography().body_large, color = colors.on_surface_variant);
            }
            VectorIcon(crate::ui::icons::KeyboardArrowRight(), None, tint = colors.on_surface_variant);
        },
    );
}

/// An item's thumbnail filling its box (a broken picture if it couldn't be made).
#[kompozable]
fn Cover(item: sergi_index::MediaItem, size: u32) {
    let thumb = remember_thumbnail(item, size);
    match thumb {
        ThumbState::Ready(path) => AsyncImage(path.to_string_lossy().to_string(), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop),
        ThumbState::Failed => Box(
            modifier = Modifier.fill_max_size(),
            content_alignment = Alignment::Center,
            content = || VectorIcon(crate::ui::icons::BrokenImage(), None, tint = MaterialTheme::color_scheme().on_surface_variant),
        ),
        ThumbState::Pending | ThumbState::Bytes(_) => {}
    }
}

#[kompozable]
pub(crate) fn AlbumTile(cover: sergi_index::MediaItem, name: String, count: i32, on_click: Rc<dyn Fn()>, #[default(None)] on_long_click: Option<Rc<dyn Fn()>>) {
    let thumb = remember_thumbnail(cover, 512);
    Column(
        modifier = Modifier.combined_clickable(on_long_click = on_long_click, on_click = move || on_click()),
        content = move || {
            Box(
                modifier = Modifier
                    .fill_max_width()
                    .aspect_ratio(1.0)
                    .clip(RoundedCornerShape(12.dp()))
                    .background(MaterialTheme::color_scheme().surface_container_high),
                content = || match thumb.clone() {
                    ThumbState::Ready(path) => AsyncImage(
                        path.to_string_lossy().to_string(),
                        None,
                        modifier = Modifier.fill_max_size(),
                        content_scale = ContentScale::Crop,
                    ),
                    // (a cover that couldn't be made: a broken picture, as the grid shows)
                    ThumbState::Failed => Box(
                        modifier = Modifier.fill_max_size(),
                        content_alignment = Alignment::Center,
                        content = || VectorIcon(crate::ui::icons::BrokenImage(), None, tint = MaterialTheme::color_scheme().on_surface_variant),
                    ),
                    ThumbState::Bytes(b) => AsyncImage(
                        kompoz::coil::ImageData::Bytes(b),
                        None,
                        modifier = Modifier.fill_max_size(),
                        content_scale = ContentScale::Crop,
                    ),
                    ThumbState::Pending => {}
                },
            );
            Text(name.clone(), style = MaterialTheme::typography().title_small, max_lines = 1,
                modifier = Modifier.padding_sides(top = 6.dp()));
            Text(
                plural_string_resource_formatted(Res::plurals::item_count(), count, &[&count]),
                style = MaterialTheme::typography().body_small,
                color = MaterialTheme::color_scheme().on_surface_variant,
            );
        },
    );
}

/// Another device's pictures can be looked through: those online in Konrul's newest status (read again while the
/// albums are shown: a computer comes online after Sergi starts), else in the one read as it started.
fn devices_online(fresh: Option<&KonrulStatus>, at_start: Option<&KonrulStatus>) -> Vec<Device> {
    fresh
        .or(at_start)
        .filter(|a| a.api_version >= crate::konrul::API_VERSION)
        .map(|a| a.devices.iter().filter(|d| d.online).cloned().collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(online: bool) -> KonrulStatus {
        KonrulStatus {
            api_version: crate::konrul::API_VERSION,
            fling_target: None,
            devices: vec![Device { id: "pc".into(), name: "cachyPC".into(), platform: "linux".into(), online, takes_fling: false }],
        }
    }

    #[test]
    fn a_computer_that_came_online_after_the_start_is_listed() {
        let (offline, online) = (status(false), status(true));
        assert!(devices_online(None, Some(&offline)).is_empty());
        assert_eq!(devices_online(Some(&online), Some(&offline)).len(), 1);
        assert_eq!(devices_online(None, Some(&online))[0].name, "cachyPC");
        // (an older Konrul: none)
        let old = KonrulStatus { api_version: 4, ..online.clone() };
        assert!(devices_online(Some(&old), None).is_empty());
    }
}
