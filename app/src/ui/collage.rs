//! The collage screen: selected photos put together into one new photo. The collage on top (a cell's photo dragged
//! and pinched in it, a tapped cell chosen to swap or change; laid freely, photos moved, scaled and turned), its
//! layout, ratio, border and ground under it; saved beside the first photo.

use crate::Res;
use crate::collage::{self as draw, cell_at, frame};
use crate::layers::draw::{self as ldraw, Look};
use crate::platform::{bridge, log};
use crate::ui::editor::tiles::{self, ACCENT};
use sergi_edit::collage::{Background, Collage, Layout, RATIOS, Template};
use sergi_index::MediaItem;
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::PointerInputScope;
use std::cell::Cell as StdCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The photos' longest side on screen.
const PREVIEW_SIDE: u32 = 1024;
/// A saved collage's longer side.
const SAVE_LONG: f32 = 3600.0;
/// The grounds' colours (ARGB).
const COLORS: [u32; 10] =
    [0xFFFFFFFF, 0xFF000000, 0xFFF4EDE1, 0xFF2B2B2B, 0xFFF8C8D4, 0xFFBFD7EA, 0xFFCFE8CF, 0xFFFFE8A3, 0xFF7A1F2B, 0xFF1F3A5F];
const TILE: Color = Color::from_argb(0xFF262A27);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Layout,
    Ratio,
    Border,
    Background,
}

const SECTIONS: [Section; 4] = [Section::Layout, Section::Ratio, Section::Border, Section::Background];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saving {
    No,
    Busy,
    Failed,
}

/// What drawing needs besides pictures: letters (for the layers' code).
#[derive(Clone)]
struct Kit {
    measurer: Rc<TextMeasurer>,
    fonts: crate::watermark::Fonts,
}

impl PartialEq for Kit {
    fn eq(&self, o: &Kit) -> bool {
        Rc::ptr_eq(&self.measurer, &o.measurer)
    }
}

fn open_state() -> &'static MutableState<Option<Vec<MediaItem>>> {
    static OPEN: std::sync::OnceLock<MutableState<Option<Vec<MediaItem>>>> = std::sync::OnceLock::new();
    OPEN.get_or_init(|| mutable_state_of(None))
}

/// Opens the screen with these photos.
pub fn open(items: Vec<MediaItem>) {
    open_state().set(Some(items));
}

/// The photos it is open with (a state).
pub fn opened() -> Option<Vec<MediaItem>> {
    open_state().get()
}

pub fn close() {
    open_state().set(None);
}

/// Whether these can make a collage: 2 to 9 photos.
pub fn can_make(items: &[MediaItem]) -> bool {
    (2..=9).contains(&items.len()) && items.iter().all(|i| i.kind == sergi_index::MediaKind::Image)
}

fn preview_image(path: &str) -> Option<ImageBitmap> {
    crate::layers::bitmap(path, PREVIEW_SIDE)
}

fn file_name() -> String {
    chrono::Local::now().format("Collage_%Y%m%d_%H%M%S.jpg").to_string()
}

#[kompozable]
pub fn CollageScreen(items: Vec<MediaItem>, library: Arc<[MediaItem]>, on_close: Rc<dyn Fn()>) {
    let first = items.first().cloned();
    let start: Vec<String> = items.iter().map(|i| i.path.clone()).collect();
    let collage = remember(|| mutable_state_of(Collage::new(start.clone())));
    // (the photos' items, for their thumbnails: the selected ones, then those picked into cells)
    let media = remember(|| mutable_state_of(items.clone()));
    let section = remember(|| mutable_state_of(Section::Layout));
    let chosen = remember(|| mutable_state_of(None::<usize>));
    let swapping = remember(|| mutable_state_of(false));
    let picking = remember(|| mutable_state_of(false));
    let saving = remember(|| mutable_state_of(Saving::No));
    let kit = Kit { measurer: kompoz::ui::text::remember_text_measurer(), fonts: crate::watermark::remember_fonts() };
    let scope = remember_coroutine_scope();
    {
        let (p, close) = (picking.clone(), on_close.clone());
        BackHandler(on_back = move || if p.get() { p.set(false) } else { close() });
    }
    let save: Rc<dyn Fn()> = {
        let (collage, saving, close, kit) = (collage.clone(), saving.clone(), on_close.clone(), kit.clone());
        Rc::new(move || {
            let Some(first) = first.clone() else { return };
            if saving.get() == Saving::Busy {
                return;
            }
            saving.set(Saving::Busy);
            let c = collage.get();
            let (saving, close, kit) = (saving.clone(), close.clone(), kit.clone());
            scope.launch(async move {
                let side = draw::read_side(c.photos.len());
                let paths = c.photos.clone();
                with_context_background(Dispatchers::IO, move || async move {
                    for p in paths {
                        if let Some(img) = crate::layers::read(&p, side) {
                            crate::layers::keep(&p, side, img);
                        }
                    }
                })
                .await;
                let bitmap = {
                    let images = |p: &str| crate::layers::bitmap(p, side);
                    let look = Look { measurer: &kit.measurer, fonts: &kit.fonts, images: &images };
                    draw::render(&c, &look, SAVE_LONG, side)
                };
                crate::layers::forget(side);
                let Some(bitmap) = bitmap else {
                    saving.set(Saving::Failed);
                    return;
                };
                let dir = bridge().cache_dir().join("edit");
                let _ = std::fs::create_dir_all(&dir);
                let tmp = dir.join("collage.jpg");
                let src = PathBuf::from(&first.path);
                let quality = crate::settings::get().quality;
                let paths = c.photos.clone();
                let written = with_context_background(Dispatchers::IO, {
                    let tmp = tmp.clone();
                    move || async move {
                        // (the photos' colour profile where they all have the same one)
                        let mut profiles = paths.iter().map(|p| sergi_edit::color_profile(std::path::Path::new(p)));
                        let one = profiles.next().flatten();
                        let profile = if profiles.all(|p| p == one) { one } else { None };
                        crate::ui::editor::save::write(&bitmap, &src, profile, &tmp, quality)
                    }
                })
                .await;
                if written && bridge().save_copy(&first, &tmp, &file_name()).is_some() {
                    close();
                } else {
                    log("collage: it couldn't be saved");
                    saving.set(Saving::Failed);
                }
            });
        })
    };
    Column(
        modifier = Modifier.fill_max_size().background(Color::Black),
        content = move || {
            if picking.get() {
                let (collage, media, chosen, picking) = (collage.clone(), media.clone(), chosen.clone(), picking.clone());
                PickPage(
                    library.clone(),
                    Rc::new(move |item: MediaItem| {
                        if let Some(i) = chosen.get() {
                            collage.set(collage.get().replaced(i, &item.path));
                            let mut m = media.get();
                            if !m.iter().any(|x| x.path == item.path) {
                                m.push(item);
                                media.set(m);
                            }
                        }
                        picking.set(false);
                    }),
                    {
                        let p = picking.clone();
                        Rc::new(move || p.set(false))
                    },
                );
                return;
            }
            TopBar(on_close.clone(), save.clone(), saving.get() == Saving::Busy);
            Box(
                modifier = Modifier.fill_max_width().weight(1.0),
                content_alignment = Alignment::Center,
                content = || {
                    CollageCanvas(collage.clone(), chosen.clone(), swapping.clone(), kit.clone());
                    if saving.get() == Saving::Busy {
                        IndeterminateCircularProgressIndicator();
                    }
                },
            );
            InfoRow(collage.clone(), chosen.clone(), swapping.clone(), picking.clone(), saving.get() == Saving::Failed);
            match section.get() {
                Section::Layout => LayoutTools(collage.clone(), chosen.clone()),
                Section::Ratio => RatioTools(collage.clone()),
                Section::Border => BorderTools(collage.clone()),
                Section::Background => BackgroundTools(collage.clone(), media.clone()),
            }
            let names: Vec<String> = SECTIONS
                .iter()
                .map(|s| {
                    string_resource(match s {
                        Section::Layout => Res::string::collage_layout(),
                        Section::Ratio => Res::string::collage_ratio(),
                        Section::Border => Res::string::collage_border(),
                        Section::Background => Res::string::collage_background(),
                    })
                })
                .collect();
            let at = SECTIONS.iter().position(|s| *s == section.get()).unwrap_or(0);
            let sec = section.clone();
            tiles::SectionStrip(names, at, Rc::new(move |i| sec.set(SECTIONS[i])));
        },
    );
}

#[kompozable]
fn TopBar(on_close: Rc<dyn Fn()>, on_save: Rc<dyn Fn()>, busy: bool) {
    Row(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(8.dp(), 8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let close = on_close.clone();
            IconButton(
                on_click = move || close(),
                content = || crate::ui::tip::TipIcon(crate::ui::icons::Close(), Some(string_resource(Res::string::back())), tint = Color::White),
            );
            Text(string_resource(Res::string::collage()), color = Color::White, style = MaterialTheme::typography().title_medium);
            Spacer(modifier = Modifier.weight(1.0));
            let save = on_save.clone();
            TextButton(
                on_click = move || save(),
                enabled = !busy,
                content = move || {
                    Text(
                        string_resource(Res::string::save()),
                        color = if busy { Color::White.copy(alpha = 0.4) } else { Color::White },
                        style = MaterialTheme::typography().title_medium,
                    )
                },
            );
        },
    );
}

/// The row under the collage (always there, so the collage keeps its size): a chosen cell's actions, a hint, or a
/// failed save.
#[kompozable]
fn InfoRow(collage: MutableState<Collage>, chosen: MutableState<Option<usize>>, swapping: MutableState<bool>, picking: MutableState<bool>, failed: bool) {
    let free = collage.get().layout == Layout::Free;
    Row(
        modifier = Modifier.fill_max_width().height(48.dp()).padding_hv(12.dp(), 0.dp()),
        vertical_alignment = Alignment::CenterVertically,
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            if failed {
                Text(string_resource(Res::string::save_failed()), color = MaterialTheme::color_scheme().error);
            } else if swapping.get() {
                Text(string_resource(Res::string::collage_swap_hint()), color = ACCENT);
                Spacer(modifier = Modifier.weight(1.0));
                let s = swapping.clone();
                TextButton(on_click = move || s.set(false), content = || Text(string_resource(Res::string::cancel()), color = Color::White));
            } else if free {
                Text(
                    string_resource(Res::string::collage_free_hint()),
                    color = Color::White.copy(alpha = 0.7),
                    style = MaterialTheme::typography().body_small,
                );
            } else if chosen.get().is_some() {
                let (s, p) = (swapping.clone(), picking.clone());
                AssistChip(
                    on_click = move || s.set(true),
                    label = || Text(string_resource(Res::string::collage_swap()), color = Color::White),
                    leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::SwapHoriz(), None, tint = Color::White))),
                );
                AssistChip(
                    on_click = move || p.set(true),
                    label = || Text(string_resource(Res::string::collage_replace()), color = Color::White),
                    leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::AddPhotoAlternate(), None, tint = Color::White))),
                );
            }
        },
    );
}

/// The collage, its chosen cell or photo outlined; touches move what is under them.
#[kompozable]
fn CollageCanvas(collage: MutableState<Collage>, chosen: MutableState<Option<usize>>, swapping: MutableState<bool>, kit: Kit) {
    let c = collage.get();
    let _ = crate::layers::version();
    // (the space it was last drawn in: touches are in it)
    let area = remember(|| Rc::new(StdCell::new(Size::new(1.0, 1.0))));
    // what a gesture moves: found where it starts, kept while it goes on
    let grab = remember(|| Rc::new(StdCell::new((None::<usize>, Instant::now()))));
    let tap = {
        let (collage, chosen, swapping, kit, area) = (collage.clone(), chosen.clone(), swapping.clone(), kit.clone(), area.clone());
        move |s: PointerInputScope| {
            let (collage, chosen, swapping, kit, area) = (collage.clone(), chosen.clone(), swapping.clone(), kit.clone(), area.clone());
            async move {
                s.detect_tap_gestures()
                    .on_tap(move |p: Offset| {
                        let c = collage.get();
                        let (x, y, w, h) = frame(&c, area.get());
                        match c.layout {
                            Layout::Grid(_) => {
                                let hit = cell_at(&c, x, y, w, h, p.x, p.y);
                                if swapping.get() {
                                    if let (Some(a), Some(b)) = (chosen.get(), hit)
                                        && a != b
                                    {
                                        collage.set(c.swapped(a, b));
                                        chosen.set(Some(b));
                                    }
                                    swapping.set(false);
                                    return;
                                }
                                chosen.set(if hit == chosen.get() { None } else { hit });
                            }
                            Layout::Free => {
                                let images = |path: &str| preview_image(path);
                                let look = Look { measurer: &kit.measurer, fonts: &kit.fonts, images: &images };
                                match ldraw::hit(&look, &c.free, x, y, w, h, p.x, p.y) {
                                    Some(i) => {
                                        // (to the front)
                                        let mut c2 = c.clone();
                                        let l = c2.free.remove(i);
                                        c2.free.push(l);
                                        chosen.set(Some(c2.free.len() - 1));
                                        collage.set(c2);
                                    }
                                    None => chosen.set(None),
                                }
                            }
                        }
                    })
                    .await;
            }
        }
    };
    let pinch = {
        let (collage, chosen, kit, area, grab) = (collage.clone(), chosen.clone(), kit.clone(), area.clone(), grab.clone());
        move |s: PointerInputScope| {
            let (collage, chosen, kit, area, grab) = (collage.clone(), chosen.clone(), kit.clone(), area.clone(), grab.clone());
            async move {
                s.detect_transform_gestures(move |centroid: Offset, pan: Offset, zoom: f32, turn: f32| {
                    let c = collage.get();
                    let (x, y, w, h) = frame(&c, area.get());
                    let now = Instant::now();
                    let (held, at) = grab.get();
                    let fresh = held.is_none() || now.duration_since(at) > Duration::from_millis(250);
                    match c.layout {
                        Layout::Grid(_) => {
                            let i = if fresh { cell_at(&c, x, y, w, h, centroid.x, centroid.y) } else { held };
                            grab.set((i, now));
                            let Some(i) = i else { return };
                            let Some(&(l, t, r, b)) = draw::cells(&c, x, y, w, h).get(i) else { return };
                            let Some(shot) = c.shots.get(i).copied() else { return };
                            let Some(img) = c.photos.get(shot.photo).and_then(|p| preview_image(p)) else { return };
                            let mut c2 = c.clone();
                            c2.shots[i] = shot.moved(pan.x, pan.y, zoom, img.width() as f32, img.height() as f32, r - l, b - t);
                            collage.set(c2);
                        }
                        Layout::Free => {
                            let i = if fresh {
                                let images = |path: &str| preview_image(path);
                                let look = Look { measurer: &kit.measurer, fonts: &kit.fonts, images: &images };
                                ldraw::hit(&look, &c.free, x, y, w, h, centroid.x, centroid.y).or(chosen.get())
                            } else {
                                held
                            };
                            grab.set((i, now));
                            let Some(i) = i.filter(|i| *i < c.free.len()) else { return };
                            let mut c2 = c.clone();
                            c2.free[i] = c2.free[i].moved(pan.x / w.max(1.0), pan.y / h.max(1.0)).transformed(zoom, turn);
                            chosen.set(Some(i));
                            collage.set(c2);
                        }
                    }
                })
                .await;
            }
        }
    };
    let picked = chosen.get();
    Canvas(
        Modifier.fill_max_size().padding(16.dp()).pointer_input(0u8, tap).pointer_input(1u8, pinch),
        on_draw = move |scope: &mut DrawScope| {
            area.set(scope.size());
            let (x, y, w, h) = frame(&c, scope.size());
            let images = |p: &str| preview_image(p);
            let look = Look { measurer: &kit.measurer, fonts: &kit.fonts, images: &images };
            draw::draw(scope, &look, &c, PREVIEW_SIDE, x, y, w, h);
            let Some(i) = picked else { return };
            match c.layout {
                Layout::Grid(_) => {
                    if let Some(&(l, t, r, b)) = draw::cells(&c, x, y, w, h).get(i) {
                        named_args!(scope.draw_rect(ACCENT, top_left = Offset::new(l, t), size = Size::new(r - l, b - t), style = Stroke(4.0).into()));
                    }
                }
                Layout::Free => {
                    let Some(l) = c.free.get(i) else { return };
                    let lw = l.width * w;
                    let Some(lh) = ldraw::height(&look, l, lw) else { return };
                    let (cx, cy) = (x + l.x * w, y + l.y * h);
                    scope.rotate_with(l.turn, Offset::new(cx, cy), |s| {
                        named_args!(s.draw_rect(
                            ACCENT,
                            top_left = Offset::new(cx - lw / 2.0 - 3.0, cy - lh / 2.0 - 3.0),
                            size = Size::new(lw + 6.0, lh + 6.0),
                            style = Stroke(3.0).into(),
                        ));
                    });
                }
            }
        },
    );
}

/// A template drawn small: its cells as light boxes.
#[kompozable]
fn TemplateTile(template: Option<Template>, selected: bool, on_click: Rc<dyn Fn()>) {
    let shape = RoundedCornerShape(12.dp());
    let mut m = Modifier.size(64.dp()).clip(shape.clone()).background(TILE);
    if selected {
        m = m.border(2.dp(), ACCENT, Arc::new(shape.clone()));
    }
    Box(
        modifier = m.clickable(on_click = move || on_click()),
        content = move || {
            let t = template.clone();
            Canvas(Modifier.fill_max_size().padding(12.dp()), on_draw = move |s: &mut DrawScope| {
                let (w, h) = (s.size().width, s.size().height);
                let light = Color::White.copy(alpha = if selected { 0.95 } else { 0.7 });
                match &t {
                    Some(t) => {
                        for c in t.cells() {
                            named_args!(s.draw_round_rect(
                                light,
                                top_left = Offset::new(c.x * w + 1.5, c.y * h + 1.5),
                                size = Size::new(c.w * w - 3.0, c.h * h - 3.0),
                                corner_radius = CornerRadius::new(2.0, 2.0),
                            ));
                        }
                    }
                    // (laid freely: a few turned photos)
                    None => {
                        for (dx, dy, turn) in [(0.3f32, 0.35f32, -12.0f32), (0.68, 0.4, 9.0), (0.48, 0.68, -4.0)] {
                            let (cx, cy, side) = (dx * w, dy * h, w * 0.42);
                            s.rotate_with(turn, Offset::new(cx, cy), |s| {
                                named_args!(s.draw_rect(TILE, top_left = Offset::new(cx - side / 2.0 - 2.0, cy - side / 2.0 - 2.0), size = Size::new(side + 4.0, side + 4.0)));
                                named_args!(s.draw_rect(light, top_left = Offset::new(cx - side / 2.0, cy - side / 2.0), size = Size::new(side, side)));
                            });
                        }
                    }
                }
            });
        },
    );
}

#[kompozable]
fn LayoutTools(collage: MutableState<Collage>, chosen: MutableState<Option<usize>>) {
    let c = collage.get();
    let templates = c.templates();
    let layout = c.layout;
    Box(
        modifier = Modifier.fill_max_width().padding_hv(12.dp(), 12.dp()),
        content = move || {
            let (collage, chosen, templates) = (collage.clone(), chosen.clone(), templates.clone());
            tiles::TileRow(Rc::new(move |row: &mut LazyListScope| {
                for (i, t) in templates.iter().enumerate() {
                    let (collage, chosen, t) = (collage.clone(), chosen.clone(), t.clone());
                    row.item(content = move || {
                        let (collage, chosen) = (collage.clone(), chosen.clone());
                        TemplateTile(
                            Some(t.clone()),
                            layout == Layout::Grid(i),
                            Rc::new(move || {
                                chosen.set(None);
                                collage.set(collage.get().with_template(i));
                            }),
                        );
                    });
                }
                let (collage, chosen) = (collage.clone(), chosen.clone());
                row.item(content = move || {
                    let (collage, chosen) = (collage.clone(), chosen.clone());
                    TemplateTile(
                        Option::<Template>::None,
                        layout == Layout::Free,
                        Rc::new(move || {
                            chosen.set(None);
                            let mut c = collage.get();
                            c.layout = Layout::Free;
                            collage.set(c);
                        }),
                    );
                });
            }));
        },
    );
}

#[kompozable]
fn RatioTools(collage: MutableState<Collage>) {
    let at = collage.get().ratio;
    Row(
        modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(12.dp(), 16.dp()),
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            for (i, (w, h)) in RATIOS.iter().enumerate() {
                let c = collage.clone();
                let label = format!("{w}:{h}");
                FilterChip(
                    selected = i == at,
                    on_click = move || {
                        let mut x = c.get();
                        x.ratio = i;
                        c.set(x);
                    },
                    label = move || Text(label.clone()),
                );
            }
        },
    );
}

/// A border slider: its name, value, the most it goes to, and how it is set.
type BorderRow = (StringResource, f32, f32, fn(&mut Collage, f32));

#[kompozable]
fn BorderTools(collage: MutableState<Collage>) {
    let c = collage.get();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 4.dp()),
        content = move || {
            let rows: [BorderRow; 3] = [
                (Res::string::collage_margin(), c.margin, 0.1, |c, v| c.margin = v),
                (Res::string::collage_spacing(), c.spacing, 0.1, |c, v| c.spacing = v),
                (Res::string::collage_corners(), c.radius, 0.1, |c, v| c.radius = v),
            ];
            for (name, value, most, set) in rows {
                let (collage, name) = (collage.clone(), name.clone());
                Row(
                    modifier = Modifier.fill_max_width(),
                    vertical_alignment = Alignment::CenterVertically,
                    content = move || {
                        Text(string_resource(name.clone()), color = Color::White, modifier = Modifier.width(96.dp()));
                        let collage = collage.clone();
                        ValueSlider(
                            value / most,
                            on_value_change = move |v: f32| {
                                let mut x = collage.get();
                                set(&mut x, v * most);
                                collage.set(x);
                            },
                            value_range = 0.0..=1.0,
                            modifier = Modifier.weight(1.0),
                            label = crate::ui::slider::percent(),
                        );
                    },
                );
            }
        },
    );
}

#[kompozable]
fn BackgroundTools(collage: MutableState<Collage>, media: MutableState<Vec<MediaItem>>) {
    let c = collage.get();
    let ground = c.background;
    let photos = c.photos.clone();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(12.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            let col = collage.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(10.dp()),
                content = move || {
                    for argb in COLORS {
                        let c = col.clone();
                        let mut m = Modifier.size(40.dp()).clip(CircleShape).background(Color::from_argb(argb));
                        m = m.border(
                            if ground == Background::Color(argb) { 3.dp() } else { 1.dp() },
                            if ground == Background::Color(argb) { ACCENT } else { Color::White.copy(alpha = 0.3) },
                            Arc::new(CircleShape),
                        );
                        Box(modifier = m.clickable(on_click = move || {
                            let mut x = c.get();
                            x.background = Background::Color(argb);
                            c.set(x);
                        }));
                    }
                },
            );
            Text(string_resource(Res::string::collage_blurred()), color = Color::White.copy(alpha = 0.7), style = MaterialTheme::typography().label_large);
            let (col, media, photos) = (collage.clone(), media.get(), photos.clone());
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for (i, path) in photos.iter().enumerate() {
                        let Some(item) = media.iter().find(|m| m.path == *path).cloned() else { continue };
                        let c = col.clone();
                        let shape = RoundedCornerShape(8.dp());
                        let mut m = Modifier.size(48.dp()).clip(shape.clone()).background(TILE);
                        if ground == Background::Blur(i) {
                            m = m.border(3.dp(), ACCENT, Arc::new(shape.clone()));
                        }
                        let thumb = crate::thumbs::remember_thumbnail(item, 128);
                        Box(
                            modifier = m.clickable(on_click = move || {
                                let mut x = c.get();
                                x.background = Background::Blur(i);
                                c.set(x);
                            }),
                            content = move || {
                                if let crate::thumbs::ThumbState::Ready(p) = thumb.clone() {
                                    AsyncImage(p.to_string_lossy().to_string(), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop);
                                }
                            },
                        );
                    }
                },
            );
        },
    );
}

/// A photo to put in the chosen cell.
#[kompozable]
fn PickPage(library: Arc<[MediaItem]>, on_pick: Rc<dyn Fn(MediaItem)>, on_back: Rc<dyn Fn()>) {
    Row(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(8.dp(), 8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let back = on_back.clone();
            IconButton(
                on_click = move || back(),
                content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White),
            );
            Text(string_resource(Res::string::collage_pick()), color = Color::White, style = MaterialTheme::typography().title_medium);
        },
    );
    crate::ui::editor::layers::PhotoGrid(library, on_pick);
}
