//! The Watermark tab: the designs by category, each a small sample of the photo drawn with it; the chosen one's
//! pencil opens its settings (a page with the preview over them). Drawn by `crate::watermark`.

use super::tiles::ACCENT;
use crate::Res;
use crate::watermark::designs::{self, Category};
use crate::watermark::draw::{Scene, picture_fitted};
use sergi_edit::layers::Layer;
use crate::watermark::{Fonts, Info, Lines, lines};
use ::image::RgbaImage;
use sergi_edit::History;
use sergi_edit::watermark::{Align, Badge, DateFormat, Font, Place, Settings, Theme, Watermark};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::draw::DrawScope;
use std::rc::Rc;
use std::sync::Arc;

/// A switch of the settings: its name, whether it is on, how it is set.
type Toggled = (StringResource, bool, fn(&mut Settings, bool));

/// What drawing a watermark needs besides the picture.
#[derive(Clone)]
pub struct Ctx {
    pub info: Info,
    pub months: Vec<String>,
    pub fonts: Fonts,
    pub measurer: Rc<TextMeasurer>,
}

impl Ctx {
    pub fn lines(&self, s: &Settings) -> Lines {
        lines(&self.info, s, &self.months)
    }
}

#[kompozable]
pub fn remember_ctx(item: sergi_index::MediaItem) -> Ctx {
    let info = remember_keyed(item.id, || crate::watermark::info_of(&item));
    Ctx {
        info,
        months: string_array_resource(Res::array::months()),
        fonts: crate::watermark::remember_fonts(),
        measurer: kompoz::ui::text::remember_text_measurer(),
    }
}

fn category_name(c: Category) -> StringResource {
    match c {
        Category::Strip => Res::string::wm_cat_strip(),
        Category::Classic => Res::string::wm_cat_classic(),
        Category::Border => Res::string::wm_cat_border(),
        Category::Film => Res::string::wm_cat_film(),
        Category::Over => Res::string::wm_cat_over(),
        Category::Instant => Res::string::wm_cat_instant(),
        Category::Postcard => Res::string::wm_cat_postcard(),
        Category::Minimal => Res::string::wm_cat_minimal(),
        Category::Seasons => Res::string::wm_cat_seasons(),
    }
}

/// The longest side of a layer's picture in the preview.
pub const PREVIEW_LAYER_SIDE: u32 = 1600;

/// The picture with its layers and watermark, fitted in the space it is given.
#[kompozable]
pub fn PicturePreview(img: Arc<RgbaImage>, wm: Option<Watermark>, layers: Vec<Layer>, strokes: Vec<sergi_edit::markup::Stroke>, ctx: Ctx) {
    let scene = remember_keyed(super::Same(img.clone()), || Scene::of(&img));
    let Some(scene) = scene else { return };
    let lines = wm.as_ref().map(|w| ctx.lines(&w.settings)).unwrap_or_default();
    let _ = crate::layers::version(); // (drawn again as the layers' pictures come in)
    Canvas(
        Modifier.fill_max_size().padding(16.dp()),
        on_draw = move |scope: &mut DrawScope| {
            let images = |p: &str| crate::layers::bitmap(p, PREVIEW_LAYER_SIDE);
            picture_fitted(scope, &ctx.measurer, &ctx.fonts, &scene, &lines, wm.as_ref(), &layers, &strokes, &images)
        },
    );
}

/// Sets the watermark's settings: as a step of its own, or live (a slider being dragged, text being typed).
fn change(history: &MutableState<History>, live: bool, edit: impl FnOnce(&mut Settings)) {
    let mut h = history.get();
    let mut s = h.shown().clone();
    if let Some(wm) = s.watermark.as_mut() {
        edit(&mut wm.settings);
        if live { h.set_live(s) } else { h.push(s) }
        history.set(h);
    }
}

#[kompozable]
pub fn WatermarkTools(history: MutableState<History>, source: Option<Arc<RgbaImage>>, ctx: Ctx, editing: MutableState<bool>) {
    // the samples' photo: small
    let small: Option<Scene> = remember_keyed(source.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize), || {
        source.as_ref().and_then(|s| Scene::of(&sergi_edit::render(s, &sergi_edit::EditStack::default(), Some(320))))
    });
    let current = history.get().shown().watermark.clone();
    let chosen_category = current.as_ref().and_then(|w| designs::design(w.design)).map(|d| d.category).unwrap_or(Category::Strip);
    let category = remember(|| mutable_state_of(chosen_category));
    Column(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 8.dp()),
        content = move || {
            // the categories
            let cat = category.clone();
            LazyRow(
                modifier = Modifier.fill_max_width(),
                content_padding = PaddingValues::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
                horizontal_arrangement = Arrangement::spaced_by(18.dp()),
                content = move |row: &mut LazyListScope| {
                    for c in Category::ALL {
                        let cat = cat.clone();
                        row.item(content = move || {
                            let on = cat.get() == c;
                            let cat2 = cat.clone();
                            Text(
                                string_resource(category_name(c)),
                                color = if on { Color::White } else { Color::White.copy(alpha = 0.55) },
                                style = MaterialTheme::typography().title_small,
                                modifier = Modifier.clickable(on_click = move || cat2.set(c)).padding_hv(2.dp(), 6.dp()),
                            );
                        });
                    }
                },
            );
            Spacer(modifier = Modifier.height(8.dp()));
            // none, then the category's designs
            let (history, small, ctx, editing, current) = (history.clone(), small.clone(), ctx.clone(), editing.clone(), current.clone());
            let shown: Vec<u16> = designs::of(category.get());
            LazyRow(
                modifier = Modifier.fill_max_width(),
                content_padding = PaddingValues::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
                horizontal_arrangement = Arrangement::spaced_by(10.dp()),
                content = move |row: &mut LazyListScope| {
                    let h = history.clone();
                    let none_on = current.is_none();
                    row.item(content = move || {
                        let h = h.clone();
                        Box(
                            modifier = Modifier
                                .width(84.dp())
                                .height(64.dp())
                                .clip(RoundedCornerShape(12.dp()))
                                .background(Color::from_argb(0xFF2A2A2A))
                                .border(if none_on { 2.dp() } else { 0.dp() }, ACCENT, Arc::new(RoundedCornerShape(12.dp())))
                                .clickable(on_click = move || {
                                    let mut x = h.get();
                                    let mut s = x.current().clone();
                                    s.watermark = None;
                                    x.push(s);
                                    h.set(x);
                                }),
                            content_alignment = Alignment::Center,
                            content = || VectorIcon(crate::ui::icons::Block(), Some(string_resource(Res::string::wm_none())), tint = Color::White.copy(alpha = 0.7)),
                        );
                    });
                    for n in shown.clone() {
                        let (history, small, ctx, editing) = (history.clone(), small.clone(), ctx.clone(), editing.clone());
                        let settings = current.as_ref().map(|w| w.settings.clone()).unwrap_or_default();
                        let on = current.as_ref().is_some_and(|w| w.design == n);
                        row.item(content = move || {
                            Sample(small.clone(), n, settings.clone(), on, ctx.clone(), history.clone(), editing.clone());
                        });
                    }
                },
            );
        },
    );
}

#[kompozable]
fn Sample(small: Option<Scene>, n: u16, settings: Settings, on: bool, ctx: Ctx, history: MutableState<History>, editing: MutableState<bool>) {
    let wm = Watermark { design: n, settings: settings.clone() };
    let lines = ctx.lines(&settings);
    let h = history.clone();
    Box(
        modifier = Modifier
            .width(84.dp())
            .height(64.dp())
            .clip(RoundedCornerShape(12.dp()))
            .background(Color::from_argb(0xFF2A2A2A))
            .border(if on { 2.dp() } else { 0.dp() }, ACCENT, Arc::new(RoundedCornerShape(12.dp())))
            .clickable(on_click = move || {
                if on {
                    editing.set(true);
                    return;
                }
                let mut x = h.get();
                let mut s = x.current().clone();
                s.watermark = Some(Watermark { design: n, settings: settings.clone() });
                x.push(s);
                h.set(x);
            }),
        content = move || {
            if let Some(scene) = small.clone() {
                let (ctx, lines, wm) = (ctx.clone(), lines.clone(), wm.clone());
                Canvas(
                    Modifier.fill_max_size().padding(3.dp()),
                    on_draw = move |scope: &mut DrawScope| picture_fitted(scope, &ctx.measurer, &ctx.fonts, &scene, &lines, Some(&wm), &[], &[], &|_: &str| None),
                );
            }
            // the chosen one's pencil: its settings
            if on {
                Box(
                    modifier = Modifier.align(Alignment::TopEnd).padding(3.dp()).size(20.dp()).clip(CircleShape).background(Color::Black.copy(alpha = 0.55)),
                    content_alignment = Alignment::Center,
                    content = || VectorIcon(crate::ui::icons::Edit(), Some(string_resource(Res::string::wm_settings())), tint = Color::White, modifier = Modifier.size(13.dp())),
                );
            }
        },
    );
}

/// A row of choices, the chosen one filled.
#[kompozable]
fn Choices(labels: Vec<String>, chosen: usize, on_choose: Rc<dyn Fn(usize)>) {
    Row(
        modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            for (i, label) in labels.iter().enumerate() {
                let (label, on_choose) = (label.clone(), on_choose.clone());
                FilterChip(selected = i == chosen, on_click = move || on_choose(i), label = move || Text(label.clone()));
            }
        },
    );
}

#[kompozable]
fn Group(title: String, content: Rc<dyn Fn()>) {
    Column(
        modifier = Modifier
            .fill_max_width()
            .padding_hv(16.dp(), 6.dp())
            .clip(RoundedCornerShape(20.dp()))
            .background(Color::from_argb(0xFF232323))
            .padding_hv(16.dp(), 14.dp()),
        vertical_arrangement = Arrangement::spaced_by(10.dp()),
        content = move || {
            Text(title.clone(), color = Color::White, style = MaterialTheme::typography().title_medium);
            content();
        },
    );
}

#[kompozable]
fn Toggle(label: String, checked: bool, on_change: Rc<dyn Fn(bool)>) {
    Row(
        modifier = Modifier.fill_max_width(),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Text(label.clone(), color = Color::White, style = MaterialTheme::typography().body_large, modifier = Modifier.weight(1.0));
            let c = on_change.clone();
            Switch(checked, Some(Rc::new(move |v| c(v)) as Rc<dyn Fn(bool)>));
        },
    );
}

/// The settings page: the preview on top, the settings under it. Leaving it keeps what was set as one step.
#[kompozable]
pub fn WatermarkSettings(history: MutableState<History>, picture: Option<Arc<RgbaImage>>, ctx: Ctx, editing: MutableState<bool>) {
    let Some(wm) = history.get().shown().watermark.clone() else {
        editing.set(false);
        return;
    };
    let s = wm.settings.clone();
    let layers = history.get().shown().layers.clone();
    let strokes = history.get().shown().strokes.clone();
    let picking = remember(|| mutable_state_of(false));
    if picking.get() {
        let (h, p1, p2) = (history.clone(), picking.clone(), picking.clone());
        super::font_picker::FontPicker(
            s.custom_font.clone(),
            Rc::new(move |name: String| {
                change(&h, false, |s| s.custom_font = Some(name.clone()));
                p1.set(false);
            }),
            Rc::new(move || p2.set(false)),
        );
        return;
    }
    let close = {
        let (history, editing) = (history.clone(), editing.clone());
        Rc::new(move || {
            let mut h = history.get();
            h.commit_live();
            history.set(h);
            editing.set(false);
        })
    };
    let back = close.clone();
    BackHandler(on_back = move || back());
    Column(
        modifier = Modifier.fill_max_size().background(Color::Black),
        content = move || {
            Row(
                modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(4.dp(), 4.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = {
                    let close = close.clone();
                    move || {
                        let close = close.clone();
                        IconButton(
                            on_click = move || close(),
                            content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White),
                        );
                        Text(string_resource(Res::string::wm_settings()), color = Color::White, style = MaterialTheme::typography().title_large);
                    }
                },
            );
            Box(
                modifier = Modifier.fill_max_width().weight(0.42),
                content_alignment = Alignment::Center,
                content = {
                    let (picture, wm, ctx, layers, strokes) = (picture.clone(), wm.clone(), ctx.clone(), layers.clone(), strokes.clone());
                    move || {
                        if let Some(img) = picture.clone() {
                            PicturePreview(img, Some(wm.clone()), layers.clone(), strokes.clone(), ctx.clone());
                        }
                    }
                },
            );
            let (h, s) = (history.clone(), s.clone());
            Column(
                modifier = Modifier.fill_max_width().weight(0.58).vertical_scroll(&remember_scroll_state()).window_insets_padding(WindowInsets::navigation_bars()),
                content = {
                    let picking = picking.clone();
                    move || SettingsList(h.clone(), s.clone(), picking.clone())
                },
            );
        },
    );
}

#[kompozable]
fn SettingsList(history: MutableState<History>, s: Settings, picking: MutableState<bool>) {
    let h = history.clone();
    let set = move |live: bool, f: Rc<dyn Fn(&mut Settings)>| change(&h, live, |s| f(s));
    let set = Rc::new(set);
    // layout: where and how it is aligned
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_layout()),
            Rc::new(move || {
                let (set1, set2) = (set.clone(), set.clone());
                let places = [Place::Top, Place::Middle, Place::Bottom];
                IconChoices(
                    vec![
                        (crate::ui::icons::VerticalAlignTop(), string_resource(Res::string::wm_place_top())),
                        (crate::ui::icons::VerticalAlignCenter(), string_resource(Res::string::wm_place_middle())),
                        (crate::ui::icons::VerticalAlignBottom(), string_resource(Res::string::wm_place_bottom())),
                    ],
                    places.iter().position(|p| *p == s.place).unwrap_or(2),
                    Rc::new(move |i| set1(false, Rc::new(move |s: &mut Settings| s.place = places[i]))),
                );
                let aligns = [Align::Start, Align::Center, Align::End];
                IconChoices(
                    vec![
                        (crate::ui::icons::FormatAlignLeft(), string_resource(Res::string::wm_align_left())),
                        (crate::ui::icons::FormatAlignCenter(), string_resource(Res::string::wm_align_center())),
                        (crate::ui::icons::FormatAlignRight(), string_resource(Res::string::wm_align_right())),
                    ],
                    aligns.iter().position(|a| *a == s.align).unwrap_or(1),
                    Rc::new(move |i| set2(false, Rc::new(move |s: &mut Settings| s.align = aligns[i]))),
                );
            }),
        );
    }
    // the badge
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_badge()),
            Rc::new(move || {
                let set = set.clone();
                let badges = [Badge::None, Badge::Design, Badge::Signature];
                Choices(
                    vec![
                        string_resource(Res::string::wm_badge_none()),
                        string_resource(Res::string::wm_badge_ours()),
                        string_resource(Res::string::wm_badge_signature()),
                    ],
                    badges.iter().position(|b| *b == s.badge).unwrap_or(1),
                    Rc::new(move |i| set(false, Rc::new(move |s: &mut Settings| s.badge = badges[i]))),
                );
            }),
        );
    }
    // sizes: content, border, opacity
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_size()),
            Rc::new(move || {
                let (a, b, c, d, e, f) = (set.clone(), set.clone(), set.clone(), set.clone(), set.clone(), set.clone());
                ValueSlider(
                    s.size as f32,
                    on_value_change = move |v: f32| a(true, Rc::new(move |s: &mut Settings| s.size = v.round() as u8)),
                    value_range = 0.0..=2.0,
                    steps = 1,
                    on_value_change_finished = Some(Rc::new(move || b(false, Rc::new(|_: &mut Settings| {}))) as Rc<dyn Fn()>),
                );
                Text(string_resource(Res::string::wm_border()), color = Color::White, style = MaterialTheme::typography().title_small);
                ValueSlider(
                    s.border as f32,
                    on_value_change = move |v: f32| c(true, Rc::new(move |s: &mut Settings| s.border = v.round() as u8)),
                    value_range = 0.0..=2.0,
                    steps = 1,
                    on_value_change_finished = Some(Rc::new(move || d(false, Rc::new(|_: &mut Settings| {}))) as Rc<dyn Fn()>),
                );
                Text(string_resource(Res::string::wm_opacity()), color = Color::White, style = MaterialTheme::typography().title_small);
                ValueSlider(
                    s.opacity,
                    on_value_change = move |v: f32| e(true, Rc::new(move |s: &mut Settings| s.opacity = v)),
                    value_range = 0.2..=1.0,
                    label = crate::ui::slider::percent(),
                    on_value_change_finished = Some(Rc::new(move || f(false, Rc::new(|_: &mut Settings| {}))) as Rc<dyn Fn()>),
                );
            }),
        );
    }
    // the texts
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_texts()),
            Rc::new(move || {
                let t = set.clone();
                crate::ui::field::Field(
                    s.custom_text.clone(),
                    Rc::new(move |v: String| t(true, Rc::new(move |s: &mut Settings| s.custom_text = v.clone()))),
                    crate::ui::field::Around {
                        label: Some(string_resource(Res::string::wm_custom_text())),
                        placeholder: Some(string_resource(Res::string::wm_custom_hint())),
                        search: false,
                    },
                    true,
                    modifier = Modifier.fill_max_width(),
                );
                let toggles: [Toggled; 5] = [
                    (Res::string::wm_show_model(), s.show_model, |s, v| s.show_model = v),
                    (Res::string::wm_show_exposure(), s.show_exposure, |s, v| s.show_exposure = v),
                    (Res::string::wm_show_time(), s.show_time, |s, v| s.show_time = v),
                    (Res::string::wm_show_place(), s.show_place, |s, v| s.show_place = v),
                    (Res::string::wm_coordinates(), s.coordinates, |s, v| s.coordinates = v),
                ];
                for (label, on, apply) in toggles {
                    let set = set.clone();
                    Toggle(string_resource(label), on, Rc::new(move |v| set(false, Rc::new(move |s: &mut Settings| apply(s, v)))));
                }
            }),
        );
    }
    // date format, font, colours
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_date_format()),
            Rc::new(move || {
                let set = set.clone();
                let formats = [DateFormat::Dots, DateFormat::Words, DateFormat::Slashes, DateFormat::Stamp];
                Choices(
                    vec!["2026.10.10".into(), "10 Eki 2026".into(), "10/10/2026".into(), "'26 10 10".into()],
                    formats.iter().position(|f| *f == s.date_format).unwrap_or(0),
                    Rc::new(move |i| set(false, Rc::new(move |s: &mut Settings| s.date_format = formats[i]))),
                );
            }),
        );
    }
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_font()),
            Rc::new(move || {
                let set = set.clone();
                let fonts = [Font::Design, Font::Sans, Font::Condensed, Font::Serif, Font::Mono];
                let custom = s.custom_font.clone();
                let set2 = set.clone();
                Choices(
                    vec![
                        string_resource(Res::string::wm_font_design()),
                        string_resource(Res::string::wm_font_sans()),
                        string_resource(Res::string::wm_font_condensed()),
                        string_resource(Res::string::wm_font_serif()),
                        string_resource(Res::string::wm_font_mono()),
                    ],
                    if custom.is_some() { usize::MAX } else { fonts.iter().position(|f| *f == s.font).unwrap_or(0) },
                    Rc::new(move |i| {
                        set(false, Rc::new(move |s: &mut Settings| {
                            s.font = fonts[i];
                            s.custom_font = None;
                        }))
                    }),
                );
                // a Google font: the one in use (tap: none), and the page to pick one
                let picking = picking.clone();
                Row(
                    horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                    content = move || {
                        if let Some(name) = custom.clone() {
                            let set2 = set2.clone();
                            FilterChip(
                                selected = true,
                                on_click = move || set2(false, Rc::new(|s: &mut Settings| s.custom_font = None)),
                                label = move || Text(name.clone()),
                            );
                        }
                        let p = picking.clone();
                        AssistChip(
                            on_click = move || p.set(true),
                            label = || Text(string_resource(Res::string::wm_google_fonts())),
                            leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::FontDownload(), None)) as Rc<dyn Fn()>),
                        );
                    },
                );
            }),
        );
    }
    {
        let (set, s) = (set.clone(), s.clone());
        Group(
            string_resource(Res::string::wm_colors()),
            Rc::new(move || {
                let set = set.clone();
                let themes = [Theme::Design, Theme::Light, Theme::Dark, Theme::Photo];
                Choices(
                    vec![
                        string_resource(Res::string::wm_theme_design()),
                        string_resource(Res::string::wm_theme_light()),
                        string_resource(Res::string::wm_theme_dark()),
                        string_resource(Res::string::wm_theme_photo()),
                    ],
                    themes.iter().position(|t| *t == s.theme).unwrap_or(0),
                    Rc::new(move |i| set(false, Rc::new(move |s: &mut Settings| s.theme = themes[i]))),
                );
            }),
        );
    }
    Spacer(modifier = Modifier.height(24.dp()));
}

/// Choices shown as icons in a joined row, the chosen one lit, each telling what it is in a tooltip.
#[kompozable]
fn IconChoices(icons: Vec<(ImageVector, String)>, chosen: usize, on_choose: Rc<dyn Fn(usize)>) {
    Row(
        modifier = Modifier.clip(RoundedCornerShape(14.dp())).background(Color::from_argb(0xFF2E2E2E)),
        content = move || {
            for (i, icon) in icons.iter().enumerate() {
                let (icon, on_choose) = (icon.clone(), on_choose.clone());
                let on = i == chosen;
                Box(
                    modifier = Modifier
                        .width(56.dp()).height(44.dp())
                        .background(if on { Color::from_argb(0xFF24406B) } else { Color::Transparent })
                        .clickable(on_click = move || on_choose(i)),
                    content_alignment = Alignment::Center,
                    content = move || {
                        let (icon, name) = icon.clone();
                        crate::ui::tip::TipIcon(icon, Some(name), tint = if on { Color::from_argb(0xFF6FA8FF) } else { Color::White.copy(alpha = 0.8) })
                    },
                );
            }
        },
    );
}
