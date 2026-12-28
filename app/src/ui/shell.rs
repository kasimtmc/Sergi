//! The screens and how they lead to one another: the tabs (all, photos, videos, moving pictures, albums) with the bottom bar; an album's
//! grid (or the favorites', the videos', the trash's) over them; back goes back.

use crate::Res;
use crate::thumbs::{ThumbState, remember_thumbnail};
use sergi_index::MediaItem;
use kompoz::ui::draw::DrawScope;
use crate::state::Library;
use crate::ui::albums::AlbumsScreen;
use crate::ui::filter::Filter;
use crate::ui::photos::{FilteredGrid, OnOpen};
use kompoz::prelude::*;
use kompoz::ui::draw::{BlurType, BlurredEdgeTreatment};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    Tabs,
    Grid { filter: Filter, title: String },
    Search,
    Settings,
}

/// The screens over `library` (the hidden albums not in it).
#[kompozable]
pub fn Shell(library: Library, on_open: OnOpen) {
    let tab = remember_saveable(|| mutable_state_of(0i32));
    let stack = remember(|| mutable_state_of(Vec::<Screen>::new()));
    // the grids' columns: the settings' until a pinch changes them, again the settings' when those change
    let columns = crate::settings::get().columns;
    let photo_columns = remember_saveable(|| mutable_state_of(columns));
    let album_columns = remember_saveable(|| mutable_state_of(columns));
    let applied = remember_saveable(|| mutable_state_of(columns));
    let (photo_set, album_set) = (photo_columns.clone(), album_columns.clone());
    LaunchedEffect(columns, async move {
        if applied.get() != columns {
            applied.set(columns);
            photo_set.set(columns);
            album_set.set(columns);
        }
    });
    // a wide window: the columns its width fits, until a pinch or Ctrl+wheel changes them (then the user's, until the
    // settings' columns change)
    let width = crate::ui::window_width_dp();
    let wide = sergi_index::wide::is_wide(width);
    let fits = sergi_index::wide::columns_for(width);
    let auto = remember(|| mutable_state_of(0u32));
    let (photo_fit, album_fit) = (photo_columns.clone(), album_columns.clone());
    LaunchedEffect((wide, fits, columns), async move {
        if !wide {
            // (back to narrow: the columns the width gave go back to the settings')
            for c in [&photo_fit, &album_fit] {
                if auto.get() != 0 && c.get() == auto.get() {
                    c.set(columns);
                }
            }
            auto.set(0);
            return;
        }
        for c in [&photo_fit, &album_fit] {
            if c.get() == auto.get() || c.get() == columns {
                c.set(fits);
            }
        }
        auto.set(fits);
    });
    BackHandler(enabled = !stack.get().is_empty(), on_back = || {
        let mut s = stack.get();
        s.pop();
        stack.set(s);
    });
    let top = stack.get().last().cloned();
    let settings_open = top == Some(Screen::Settings);
    // (the settings are over the home screen, as glass: the home screen stays under them, its place kept)
    match top {
        Some(Screen::Search) => {
            let back = stack.clone();
            crate::ui::search::SearchScreen(
                library.clone(),
                photo_columns.clone(),
                on_open.clone(),
                Rc::new(move || {
                    let mut s = back.get();
                    s.pop();
                    back.set(s);
                }),
            );
        }
        Some(Screen::Grid { filter, title }) => {
            let back = stack.clone();
            let trashed: Rc<Vec<sergi_index::MediaItem>> =
                Rc::new(if filter == Filter::Trash { library.items.iter().filter(|i| i.trashed).cloned().collect() } else { Vec::new() });
            // (the album's newest picture blurred as its ground, as the home screen's; the bars clear over it)
            let newest: Option<MediaItem> = library
                .items
                .iter()
                .filter(|i| (filter == Filter::Trash || !i.trashed) && filter.keeps(i))
                .max_by_key(|i| i.sort_time_ms())
                .cloned();
            let ground = crate::ui::glass::screen_ground_here(MaterialTheme::color_scheme().background);
            let into = crate::dragging::drop_folder(&library.items, if let Filter::Album(b) = filter { Some(b) } else { None });
            Box(modifier = Modifier.fill_max_size().background(ground), content = move || {
                PhotoGround(newest.clone());
                let (back, trashed, library, album_columns, on_open, title) =
                    (back.clone(), trashed.clone(), library.clone(), album_columns.clone(), on_open.clone(), title.clone());
                Scaffold(
                    container_color = Color::Transparent,
                    top_bar = move || {
                        let back = back.clone();
                        let trashed = trashed.clone();
                        TopAppBar(
                            colors = TopAppBarDefaults.top_app_bar_colors(container_color = Color::Transparent, scrolled_container_color = Color::Transparent),
                            title = move || Text(title.clone()),
                            actions = move || {
                                if !trashed.is_empty() {
                                    let all = trashed.clone();
                                    TextButton(
                                        on_click = move || crate::platform::bridge().delete_forever(&all),
                                        content = || Text(string_resource(Res::string::empty_trash())),
                                    );
                                }
                            },
                            navigation_icon = move || {
                                let back = back.clone();
                                IconButton(
                                    on_click = move || {
                                        let mut s = back.get();
                                        s.pop();
                                        back.set(s);
                                    },
                                    content = || {
                                        crate::ui::tip::TipIcon(
                                            crate::ui::icons::ArrowBack(),
                                            Some(string_resource(Res::string::back())),
                                        )
                                    },
                                );
                            },
                        );
                    },
                    content = move |padding: PaddingValues| {
                        Box(
                            modifier = Modifier.padding_values(padding),
                            content = || FilteredGrid(library.clone(), filter, album_columns.clone(), on_open.clone()),
                        );
                    },
                );
                // photos and videos dropped from another app: into this album, if it is one
                crate::ui::drop::DropZone(into.clone());
            });
        }
        _ => {
            let open_album: Rc<dyn Fn(Filter, String)> = {
                let stack = stack.clone();
                Rc::new(move |filter, title| {
                    let mut s = stack.get();
                    s.push(Screen::Grid { filter, title });
                    stack.set(s);
                })
            };
            let search_stack = stack.clone();
            let open_search: Rc<dyn Fn()> = Rc::new(move || {
                let mut st = search_stack.get();
                st.push(Screen::Search);
                search_stack.set(st);
            });
            // the tab's title and counts, at the top of its grid (scrolling with it)
            let now = TABS[(tab.get().max(0) as usize).min(TABS.len() - 1)];
            if now == Tab::Moving {
                let _ = crate::moving::version();
            }
            let header: Option<Rc<dyn Fn()>> = now.filter().map(|filter| {
                let counts = library.items.iter().filter(|i| filter.keeps(i)).fold((0, 0), |(p, v), i| {
                    if i.kind == sergi_index::MediaKind::Video { (p, v + 1) } else { (p + 1, v) }
                });
                Rc::new(move || GridHeader(now, counts)) as Rc<dyn Fn()>
            });
            let settings_stack = stack.clone();
            let open_settings: Rc<dyn Fn()> = Rc::new(move || {
                let mut st = settings_stack.get();
                st.push(Screen::Settings);
                settings_stack.set(st);
            });
            let tab_bar = tab.clone();
            let selecting = remember(|| mutable_state_of(false));
            let newest: Option<MediaItem> =
                library.items.iter().filter(|i| !i.trashed && now.filter().unwrap_or(Filter::All).keeps(i)).max_by_key(|i| i.sort_time_ms()).cloned();
            // (the theme's glows under it all on the phone; the window's glass in their place on a desktop)
            let ground = if crate::ui::glass::pictures_here() { Modifier.draw_behind(glow(&MaterialTheme::color_scheme())) } else { Modifier };
            Row(modifier = Modifier.fill_max_size().then(ground), content = move || {
            let (library, photo_columns, on_open, header, selecting, open_search, open_settings, open_album, tab_bar, newest) = (
                library.clone(), photo_columns.clone(), on_open.clone(), header.clone(), selecting.clone(), open_search.clone(),
                open_settings.clone(), open_album.clone(), tab_bar.clone(), newest.clone(),
            );
            Box(
                modifier = Modifier.weight(1.0).fill_max_height(),
                content = move || {
                    // the newest picture of the tab, blurred to its colours, as the ground (the theme's glows
                    // without one)
                    PhotoGround(newest.clone());
                    if let Some(filter) = now.filter() {
                        // (each tab's grid its own: its place, its selection)
                        key(&format!("{now:?}"), || FilteredGrid(
                            library.clone(),
                            filter,
                            photo_columns.clone(),
                            on_open.clone(),
                            header = header.clone(),
                            bottom = 96.dp(),
                            selecting = Some(selecting.clone()),
                        ));
                        // the top frosted as the grid passes under it (as iOS's): blurred most at the edge, less
                        // further down, the theme's surface fading out with it
                        TopFrost();
                        // search and settings, over the grid's top
                        let (search, settings) = (open_search.clone(), open_settings.clone());
                        Row(
                            modifier = Modifier.align(Alignment::TopEnd).window_insets_padding(WindowInsets::status_bars()).padding(8.dp()),
                            content = move || {
                                let (search, settings) = (search.clone(), settings.clone());
                                IconButton(
                                    on_click = move || search(),
                                    content = || crate::ui::tip::TipIcon(crate::ui::icons::Search(), Some(string_resource(Res::string::search()))),
                                );
                                IconButton(
                                    on_click = move || settings(),
                                    content = || crate::ui::tip::TipIcon(crate::ui::icons::Settings(), Some(string_resource(Res::string::settings()))),
                                );
                            },
                        );
                    } else {
                        AlbumsScreen(library.clone(), open_album.clone());
                    }
                    // photos and videos dropped from another app: into Pictures/Sergi
                    crate::ui::drop::DropZone(crate::remote::save_dir());
                    // the tabs: a pill floating over the bottom (a selection's bar in its place)
                    if now != Tab::Albums && selecting.get() {
                        return;
                    }
                    let t = tab_bar.clone();
                    Box(
                        modifier = Modifier.align(Alignment::BottomCenter).window_insets_padding(WindowInsets::navigation_bars()).padding_sides(bottom = 16.dp()),
                        content = move || TabPill(t.clone()),
                    );
                },
            );
            });
        }
    }
    if settings_open {
        let back = stack.clone();
        crate::ui::settings::SettingsScreen(Rc::new(move || {
            let mut s = back.get();
            s.pop();
            back.set(s);
        }));
    }
}

/// The home screen's tabs, in the bar's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    All,
    Photos,
    Videos,
    Moving,
    Albums,
}

const TABS: [Tab; 5] = [Tab::All, Tab::Photos, Tab::Videos, Tab::Moving, Tab::Albums];

impl Tab {
    /// What its grid shows (the albums have none).
    fn filter(self) -> Option<Filter> {
        match self {
            Tab::All => Some(Filter::All),
            Tab::Photos => Some(Filter::Photos),
            Tab::Videos => Some(Filter::Videos),
            Tab::Moving => Some(Filter::Moving),
            Tab::Albums => None,
        }
    }

    fn icon(self) -> ImageVector {
        match self {
            Tab::All => crate::ui::icons::GridView(),
            Tab::Photos => crate::ui::icons::Image(),
            Tab::Videos => crate::ui::icons::Videocam(),
            Tab::Moving => crate::ui::icons::GifBox(),
            Tab::Albums => crate::ui::icons::PhotoAlbum(),
        }
    }
}

#[kompozable]
fn tab_name(tab: Tab) -> String {
    string_resource(match tab {
        Tab::All => Res::string::tab_all(),
        Tab::Photos => Res::string::tab_photos(),
        Tab::Videos => Res::string::videos(),
        Tab::Moving => Res::string::tab_moving(),
        Tab::Albums => Res::string::tab_albums(),
    })
}

/// A tab's title and how many (photos, videos) it has.
#[kompozable]
fn GridHeader(tab: Tab, counts: (usize, usize)) {
    Column(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_sides(start = 24.dp(), top = 64.dp(), end = 24.dp(), bottom = 8.dp()),
        content = move || {
            Text(tab_name(tab), style = MaterialTheme::typography().display_small);
            let (photos, videos) = counts;
            let n = (photos + videos) as i32;
            Text(
                if tab == Tab::All {
                    string_resource_formatted(Res::string::photos_counts(), &[&photos, &videos])
                } else {
                    plural_string_resource_formatted(Res::plurals::item_count(), n, &[&n])
                },
                style = MaterialTheme::typography().body_large,
                color = MaterialTheme::color_scheme().on_surface_variant,
                text_align = TextAlign::Center,
                modifier = Modifier.fill_max_width().padding_sides(top = 40.dp(), bottom = 8.dp()),
            );
        },
    );
}

/// The home screen's ground: the theme's background with soft glows of its colours spread over it (as frosted glass
/// over coloured lights), so the header, the gaps and the glass bars have something to show through.
fn glow(colors: &ColorScheme) -> impl Fn(&mut DrawScope<'_>) + 'static {
    let base = colors.background;
    // (where each glow sits, as fractions of the screen, how far it reaches, its colour and strength)
    let lights = [
        (0.70, 0.12, 0.55, colors.primary, 0.75),
        (0.05, 0.05, 0.45, colors.tertiary, 0.70),
        (0.20, 0.60, 0.55, colors.secondary, 0.55),
        (0.95, 0.90, 0.50, colors.tertiary_container, 0.60),
    ];
    move |s: &mut DrawScope<'_>| {
        s.draw_rect(base);
        let size = s.size();
        let reach = size.width.max(size.height);
        for (x, y, r, color, strength) in lights {
            let center = Offset::new(size.width * x, size.height * y);
            let brush = Brush::radial_gradient_stops(
                &[(0.0, named_args!(color.copy(alpha = strength))), (0.45, named_args!(color.copy(alpha = strength * 0.45))), (1.0, named_args!(color.copy(alpha = 0.0)))],
                center,
                reach * r,
                TileMode::Clamp,
            );
            named_args!(s.draw_rect(brush, size = size));
        }
    }
}

/// A picture's colours as the screen's ground: its small thumbnail stretched over it and blurred until only its
/// colours are left, under a veil of the theme's background so the texts over it stay readable. A picture that is
/// mostly white (paper, snow, a bright sky) would leave a washed-out ground, so it gives way to our own: a warm glow.
#[kompozable]
pub(crate) fn PhotoGround(item: Option<MediaItem>) {
    // (a desktop window has its glass under the screens, no pictures)
    if !crate::ui::glass::pictures_here() {
        return;
    }
    let colors = MaterialTheme::color_scheme();
    let dark = colors.background.luminance() < 0.5;
    // (the picture's colours switched off in the settings: always our own)
    if !crate::settings::get().photo_ground {
        OwnGround(dark);
        return;
    }
    let Some(item) = item else { return };
    let veil = colors.background;
    let thumb = remember_thumbnail(item, 128);
    let ThumbState::Ready(path) = thumb else { return };
    let pale = remember_keyed(path.clone(), || too_light(&path));
    if pale {
        OwnGround(dark);
        return;
    }
    Box(
        modifier = Modifier.fill_max_size(),
        content = move || {
            AsyncImage(
                path.to_string_lossy().to_string(),
                None,
                modifier = Modifier.fill_max_size().blur(90.dp(), edge_treatment = BlurredEdgeTreatment::Rectangle),
                content_scale = ContentScale::Crop,
            );
            Box(modifier = Modifier.fill_max_size().background(veil.copy(alpha = 0.45)));
        },
    );
}

/// Whether a picture is mostly white and pale tones: bright on average, or more than half of it near white.
fn too_light(path: &std::path::Path) -> bool {
    let Ok(img) = ::image::open(path) else { return false };
    let img = img.thumbnail(48, 48).to_rgb8();
    let n = (img.width() * img.height()).max(1) as f32;
    let (mut sum, mut white) = (0.0, 0.0);
    for p in img.pixels() {
        let l = (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0;
        sum += l;
        if l > 0.85 {
            white += 1.0;
        }
    }
    sum / n > 0.72 || white / n > 0.5
}

/// Our own ground: a picture of ours, small and blurred so only its colours are left, under a veil of the theme's
/// background: on a dark theme faint mauve, teal and warm brown glows in the dark, on a light one pale sky, sea green
/// and a warm sand.
#[kompozable]
pub(crate) fn OwnGround(dark: bool) {
    // (a desktop window has its glass under the screens, no pictures)
    if !crate::ui::glass::pictures_here() {
        return;
    }
    let veil = MaterialTheme::color_scheme().background;
    let photo = if dark { Res::drawable::ground_night() } else { Res::drawable::ground_day() };
    Box(
        modifier = Modifier.fill_max_size(),
        content = move || {
            Image(painter_resource(photo.clone()), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop);
            Box(modifier = Modifier.fill_max_size().background(veil.copy(alpha = 0.3)));
        },
    );
}

/// The frosted band over the home screen's top (the status bar and the buttons): what passes under it is blurred,
/// progressively less towards its bottom, under a veil of the theme's surface that fades out the same way.
#[kompozable]
fn TopFrost() {
    let surface = MaterialTheme::color_scheme().surface;
    Box(
        modifier = Modifier
            .fill_max_width()
            .blur_spec(
                // (strong behind the buttons, then easing out over a soft fringe below them: no line where it ends)
                BlurRadiusSpec::vertical_gradient_stops(&[
                    BlurStop::new(0.0, 28.dp()),
                    BlurStop::new(0.45, 20.dp()),
                    BlurStop::new(0.65, 10.dp()),
                    BlurStop::new(0.82, 3.dp()),
                    BlurStop::new(1.0, 0.dp()),
                ]),
                blur_type = BlurType::Morph,
            )
            .background_brush_with(Brush::vertical_gradient(&[0.85, 0.7, 0.5, 0.3, 0.14, 0.05, 0.0].map(|a| surface.copy(alpha = a)), 0.0, f32::INFINITY, TileMode::Clamp), RectangleShape, 1.0)
            .window_insets_padding(WindowInsets::status_bars())
            .height(88.dp()), // (the buttons' bottom at 56 dp: 8 dp over them, 48 dp of them; then the fringe)
    );
}

/// The tabs as icons in a pill of frosted glass: what is behind it is blurred, its icons are sharp.
#[kompozable]
fn TabPill(tab: MutableState<i32>) {
    let colors = MaterialTheme::color_scheme();
    let shape = RoundedCornerShape(50.dp());
    Row(
        modifier = Modifier
            .blur(24.dp(), edge_treatment = BlurredEdgeTreatment(shape.clone()), blur_type = BlurType::Morph)
            .clip(shape)
            .background(colors.surface_container_highest.copy(alpha = 0.55))
            .padding_hv(16.dp(), 6.dp()),
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            for (i, each) in TABS.into_iter().enumerate() {
                let t = tab.clone();
                let on = tab.get() == i as i32;
                // (the tab shown: its icon on a disc of the theme's colour, the others dimmed)
                let disc = if on { colors.secondary_container } else { Color::Transparent };
                Box(modifier = Modifier.clip(CircleShape).background(disc), content = move || {
                    let t = t.clone();
                    IconButton(
                        on_click = move || t.set(i as i32),
                        content = move || {
                            crate::ui::tip::TipIcon(
                                each.icon(),
                                Some(tab_name(each)),
                                tint = if on { colors.on_secondary_container } else { colors.on_surface.copy(alpha = 0.45) },
                                modifier = Modifier.size(28.dp()),
                            )
                        },
                    );
                });
            }
        },
    );
}
