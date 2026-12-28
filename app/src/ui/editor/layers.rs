//! The Layers tab: photos blended over the picture, stickers (our shapes, emoji, a photo cut out by the AI) and
//! texts. A tap on the preview picks a layer, a drag moves it, two fingers scale and turn it; the chosen one's
//! settings are under the preview. Pages of their own pick a photo, a shape, an emoji, a text.

use super::tiles::{TileRow, ToolTile, tint};
use super::watermark::{Ctx, PREVIEW_LAYER_SIDE};
use crate::Res;
use crate::stickers::Kind;
use crate::layers::{draw as ldraw, shapes};
use crate::thumbs::{ThumbState, remember_thumbnail};
use crate::watermark::draw::{fit, frame_of};
use sergi_edit::History;
use sergi_edit::Watermark;
use sergi_edit::layers::{Blend, Content, Layer, TextFace};
use sergi_index::{MediaItem, MediaKind};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::draw::DrawScope;
use kompoz::foundation::text::{KeyboardAction, KeyboardActionScope};
use kompoz::ui::input::PointerInputScope;
use std::rc::Rc;
use std::sync::Arc;

/// A tool that adds a layer: its name, icon, colour, and the page it opens.
type AddTool = (StringResource, fn() -> ImageVector, Color, Page);
/// A chosen layer's action: its icon, name, and which it is.
type LayerAction = (fn() -> ImageVector, StringResource, u8);

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    None,
    /// A photo to lay over the picture (`cut`: to cut out as a sticker).
    Photo { cut: bool },
    Shapes,
    Emoji,
    Signature,
}

/// The tab's own state: the chosen layer, the page open, a cut-out being made.
#[derive(Clone)]
pub struct LayerUi {
    pub chosen: MutableState<Option<usize>>,
    pub page: MutableState<Page>,
    pub busy: MutableState<bool>,
    pub error: MutableState<Option<StringResource>>,
    /// Counts each move of a gesture: a pause after the last one makes it one undo step.
    pub moves: MutableState<u64>,
    /// The text layer being written, its keyboard up.
    pub typing: MutableState<Option<usize>>,
}

#[kompozable]
pub fn remember_layer_ui() -> LayerUi {
    LayerUi {
        chosen: remember(|| mutable_state_of(None)),
        page: remember(|| mutable_state_of(Page::None)),
        busy: remember(|| mutable_state_of(false)),
        error: remember(|| mutable_state_of(None)),
        moves: remember(|| mutable_state_of(0)),
        typing: remember(|| mutable_state_of(None)),
    }
}

const EMOJI: [&str; 64] = [
    "😀", "😂", "😍", "🥰", "😎", "🤩", "😜", "🤔", "😴", "😭", "😡", "🥳", "😇", "🤗", "😱", "🙈", "❤️", "🧡", "💛", "💚",
    "💙", "💜", "🖤", "💔", "✨", "🔥", "⭐", "🌟", "⚡", "☀️", "🌙", "🌈", "☁️", "❄️", "🌸", "🌹", "🌻", "🍀", "🍁", "🌊",
    "🎉", "🎂", "🎁", "🎈", "🎵", "📷", "✈️", "🚗", "🏖️", "⛰️", "🏠", "⚽", "🏆", "👑", "💎", "👍", "👏", "🙏", "💪", "👀",
    "🐶", "🐱", "🦋", "🍕",
];

/// Adds `layer` on top, as one step, and chooses it.
fn add(history: &MutableState<History>, ui: &LayerUi, layer: Layer) {
    let mut h = history.get();
    h.commit_live();
    let mut s = h.current().clone();
    s.layers.push(layer);
    let n = s.layers.len() - 1;
    h.push(s);
    history.set(h);
    ui.chosen.set(Some(n));
}

/// Changes layer `i`: a step of its own, or live (a gesture, a slider).
fn change(history: &MutableState<History>, i: usize, live: bool, edit: impl FnOnce(&mut Layer)) {
    let mut h = history.get();
    let mut s = h.shown().clone();
    let Some(l) = s.layers.get_mut(i) else { return };
    edit(l);
    if live { h.set_live(s) } else { h.push(s) }
    history.set(h);
}

/// A new text layer (its placeholder written), chosen and being written.
fn add_text(history: &MutableState<History>, ui: &LayerUi, placeholder: String) {
    add(history, ui, Layer::new(Content::Text { text: placeholder, face: TextFace::Sans, font: None, color: 0xFFFFFFFF, plate: Some(0xCC000000), bold: true }, 0.5));
    ui.typing.set(ui.chosen.get());
}

fn commit(history: &MutableState<History>) {
    let mut h = history.get();
    h.commit_live();
    history.set(h);
}

/// The preview's layer of touches: taps choose, drags move, pinches scale and turn the chosen layer; its outline.
#[kompozable]
pub fn LayersOverlay(history: MutableState<History>, ui: LayerUi, picture: (u32, u32), wm: Option<Watermark>, ctx: Ctx) {
    let layers = history.get().shown().layers.clone();
    let chosen = ui.chosen.get().filter(|i| *i < layers.len());
    let _ = crate::layers::version();
    let (pw, ph) = (picture.0 as f32, picture.1 as f32);
    let f = frame_of(wm.as_ref(), pw, ph);
    // a pause after a gesture's last move: it becomes one step
    let moves = ui.moves.get();
    let h = history.clone();
    LaunchedEffect(moves, async move {
        if moves > 0 {
            delay(350).await;
            commit(&h);
        }
    });
    let (taps, pinches) = {
        let (h1, h2, ui1, ui2, ctx1, ctx2) = (history.clone(), history.clone(), ui.clone(), ui.clone(), ctx.clone(), ctx.clone());
        let tap = move |s: PointerInputScope| {
            let (h, ui, ctx) = (h1.clone(), ui1.clone(), ctx1.clone());
            async move {
                let size = s.size();
                let (k, dx, dy) = fit(&f, Size::new(size.width as f32, size.height as f32));
                let (h2, ui2, ctx2) = (h.clone(), ui.clone(), ctx.clone());
                s.detect_tap_gestures()
                    .on_double_tap(move |p: Offset| {
                        let images = |path: &str| crate::layers::bitmap(path, PREVIEW_LAYER_SIDE);
                        let look = ldraw::Look { measurer: &ctx2.measurer, fonts: &ctx2.fonts, images: &images };
                        let layers = h2.get().shown().layers.clone();
                        let (x, y) = (dx + f.x * k, dy + f.y * k);
                        let hit = ldraw::hit(&look, &layers, x, y, f.w * k, f.h * k, p.x, p.y);
                        ui2.chosen.set(hit);
                        if hit.is_some_and(|i| matches!(layers[i].content, Content::Text { .. })) {
                            ui2.typing.set(hit);
                        }
                    })
                    .on_tap(move |p: Offset| {
                        let images = |path: &str| crate::layers::bitmap(path, PREVIEW_LAYER_SIDE);
                        let look = ldraw::Look { measurer: &ctx.measurer, fonts: &ctx.fonts, images: &images };
                        let layers = h.get().shown().layers.clone();
                        let (x, y) = (dx + f.x * k, dy + f.y * k);
                        let hit = ldraw::hit(&look, &layers, x, y, f.w * k, f.h * k, p.x, p.y);
                        // (a tap off the text being written ends the writing)
                        if ui.typing.get().is_some() && ui.typing.get() != hit {
                            commit(&h);
                            ui.typing.set(None);
                        }
                        ui.chosen.set(hit);
                    })
                    .await;
            }
        };
        let pinch = move |s: PointerInputScope| {
            let (h, ui, _ctx) = (h2.clone(), ui2.clone(), ctx2.clone());
            async move {
                let size = s.size();
                let (k, _, _) = fit(&f, Size::new(size.width as f32, size.height as f32));
                s.detect_transform_gestures(move |_, pan: Offset, zoom: f32, turn: f32| {
                    let Some(i) = ui.chosen.get() else { return };
                    change(&h, i, true, |l| *l = l.moved(pan.x / (f.w * k), pan.y / (f.h * k)).transformed(zoom, turn));
                    ui.moves.set(ui.moves.get() + 1);
                })
                .await;
            }
        };
        (tap, pinch)
    };
    let area = remember(|| mutable_state_of(IntSize::new(0, 0)));
    let typing = ui.typing.get().filter(|t| Some(*t) == chosen);
    let (field_layers, field_ctx, field_h, field_ui, field_area) = (layers.clone(), ctx.clone(), history.clone(), ui.clone(), area.clone());
    let sized = area.clone();
    Canvas(
        Modifier
            .fill_max_size()
            .padding(16.dp())
            .on_size_changed(move |s: IntSize| sized.set(s))
            .pointer_input(picture, taps)
            .pointer_input((picture, 1), pinches),
        on_draw = move |scope: &mut DrawScope| {
            let Some(i) = chosen else { return };
            // (the text being written: its own cursor in place of the outline)
            if Some(i) == typing {
                return;
            }
            let Some(l) = layers.get(i) else { return };
            let (k, dx, dy) = fit(&f, scope.size());
            let images = |path: &str| crate::layers::bitmap(path, PREVIEW_LAYER_SIDE);
            let look = ldraw::Look { measurer: &ctx.measurer, fonts: &ctx.fonts, images: &images };
            let (w, h) = (f.w * k, f.h * k);
            let lw = l.width * w;
            let Some(lh) = ldraw::height(&look, l, lw) else { return };
            let (cx, cy) = (dx + f.x * k + l.x * w, dy + f.y * k + l.y * h);
            let outline = Color::from_argb(0xFFFFC233);
            scope.rotate_with(l.turn, Offset::new(cx, cy), |s| {
                named_args!(s.draw_rect(
                    outline,
                    top_left = Offset::new(cx - lw / 2.0 - 4.0, cy - lh / 2.0 - 4.0),
                    size = Size::new(lw + 8.0, lh + 8.0),
                    style = Stroke(3.0).into(),
                ));
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let c = Offset::new(cx + x * (lw / 2.0 + 4.0), cy + y * (lh / 2.0 + 4.0));
                    named_args!(s.draw_circle(Color::White, radius = 9.0, center = c));
                    named_args!(s.draw_circle(outline, radius = 6.0, center = c));
                }
            });
        },
    );
    if let Some(i) = typing
        && let Some(l) = field_layers.get(i).cloned()
    {
        // (in a box of its own: the editor centres what it holds, the field is placed from the top left)
        let area = field_area.get();
        Box(modifier = Modifier.fill_max_size(), content = move || {
            InPlaceText(field_h.clone(), field_ui.clone(), i, l.clone(), f, area, field_ctx.clone());
        });
    }
}

/// The text being written, written where it stands on the picture: a field of the layer's own font and size over
/// it, its letters left to the layer (which redraws with each one), only its cursor and selection showing.
#[kompozable]
fn InPlaceText(history: MutableState<History>, ui: LayerUi, i: usize, layer: Layer, f: crate::watermark::draw::Frame, area: IntSize, ctx: Ctx) {
    let Content::Text { text, face, font, bold, .. } = layer.content.clone() else { return };
    let density = LocalDensity.current();
    let images = |path: &str| crate::layers::bitmap(path, PREVIEW_LAYER_SIDE);
    let look = ldraw::Look { measurer: &ctx.measurer, fonts: &ctx.fonts, images: &images };
    let (k, dx, dy) = fit(&f, Size::new(area.width as f32, area.height as f32));
    let (w, h) = (f.w * k, f.h * k);
    let lw = layer.width * w;
    let (Some(lh), Some(px)) = (ldraw::height(&look, &layer, lw), ldraw::text_px(&look, &layer, lw)) else { return };
    let family = ldraw::family(&look, face, font.as_deref());
    // (the picture's place in the overlay, 16 dp in from its edges)
    let pad = density.to_px(16.dp());
    let (cx, cy) = (pad + dx + f.x * k + layer.x * w, pad + dy + f.y * k + layer.y * h);
    let (left, top) = ((cx - lw / 2.0).round() as i32, (cy - lh / 2.0).round() as i32);
    let dp = |v: f32| Dp(v / density.density);
    // (the placeholder a new text starts with: an empty field, written over)
    let placeholder = string_resource(Res::string::layer_text());
    let field = if text == placeholder { String::new() } else { text.clone() };
    let focus = remember(FocusRequester::new);
    let fr = focus.clone();
    LaunchedEffect(i, async move {
        fr.request_focus();
    });
    let done: KeyboardAction = {
        let (h, ui) = (history.clone(), ui.clone());
        Rc::new(move |_: &dyn KeyboardActionScope| {
            commit(&h);
            ui.typing.set(None);
        })
    };
    let style = TextStyle {
        color: Color::Transparent,
        font_size: (px / density.density / density.font_scale).sp(),
        font_weight: Some(if bold { FontWeight::Bold } else { FontWeight::Normal }),
        font_family: Some(family),
        text_align: TextAlign::Center,
        ..TextStyle::Default
    };
    Box(
        modifier = Modifier
            .offset_px(move |_: &Density| IntOffset::new(left, top))
            .size_dp(DpSize::new(dp(lw), dp(lh)))
            .rotate(layer.turn),
        content_alignment = Alignment::Center,
        content = move || {
            let h = history.clone();
            let placeholder = placeholder.clone();
            BasicTextFieldString(
                field.clone(),
                move |v: String| {
                    let v = if v.is_empty() { placeholder.clone() } else { v };
                    change(&h, i, true, |l| {
                        if let Content::Text { text, .. } = &mut l.content {
                            *text = v.clone();
                        }
                    })
                },
                modifier = Modifier.fill_max_width().focus_requester(&focus),
                text_style = style.clone(),
                single_line = true,
                keyboard_options = KeyboardOptions(ime_action = ImeAction::Done),
                keyboard_actions = KeyboardActions(on_done = Some(done.clone())),
                cursor_brush = SolidColor(Color::from_argb(0xFFFFC233)),
            );
        },
    );
}

fn blend_name(b: Blend) -> StringResource {
    match b {
        Blend::Normal => Res::string::blend_normal(),
        Blend::Multiply => Res::string::blend_multiply(),
        Blend::Screen => Res::string::blend_screen(),
        Blend::Overlay => Res::string::blend_overlay(),
        Blend::SoftLight => Res::string::blend_soft_light(),
        Blend::Lighten => Res::string::blend_lighten(),
        Blend::Darken => Res::string::blend_darken(),
        Blend::Difference => Res::string::blend_difference(),
    }
}

/// The tab under the preview: what can be added, or the chosen layer's settings.
#[kompozable]
pub fn LayersTools(history: MutableState<History>, ui: LayerUi) {
    let layers = history.get().shown().layers.clone();
    let chosen = ui.chosen.get().filter(|i| *i < layers.len());
    Column(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            if ui.busy.get() {
                IndeterminateLinearProgressIndicator(modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()));
            }
            if let Some(e) = ui.error.get() {
                Text(string_resource(e), color = MaterialTheme::color_scheme().error, modifier = Modifier.padding_hv(16.dp(), 0.dp()));
            }
            let typing = ui.typing.get().filter(|t| Some(*t) == chosen);
            match chosen.and_then(|i| layers.get(i).cloned().map(|l| (i, l))) {
                Some(_) if typing.is_some() => Typing(history.clone(), ui.clone()),
                Some((i, l)) => LayerPanel(history.clone(), ui.clone(), i, l),
                None => {
                    let (ui, history) = (ui.clone(), history.clone());
                    TileRow(Rc::new(move |row: &mut LazyListScope| {
                        let items: [AddTool; 6] = [
                            (Res::string::layer_photo(), || crate::ui::icons::AddPhotoAlternate(), tint::CYAN, Page::Photo { cut: false }),
                            (Res::string::layer_sticker(), || crate::ui::icons::Interests(), tint::PINK, Page::Shapes),
                            (Res::string::layer_emoji(), || crate::ui::icons::EmojiEmotions(), tint::YELLOW, Page::Emoji),
                            (Res::string::layer_cutout(), || crate::ui::icons::ContentCut(), tint::GREEN, Page::Photo { cut: true }),
                            (Res::string::layer_text(), || crate::ui::icons::TextFields(), tint::PURPLE, Page::None),
                            (Res::string::signature(), || crate::ui::icons::Draw(), tint::BLUE, Page::Signature),
                        ];
                        for (label, icon, color, page) in items {
                            let (ui, h) = (ui.clone(), history.clone());
                            row.item(content = move || {
                                let (ui, page, h) = (ui.clone(), page.clone(), h.clone());
                                let text = string_resource(Res::string::layer_text());
                                ToolTile(icon(), string_resource(label.clone()), color, Rc::new(move || {
                                    if page == Page::None {
                                        // a text: on the picture at once, written where it is
                                        add_text(&h, &ui, text.clone());
                                    } else {
                                        ui.page.set(page.clone())
                                    }
                                }));
                            });
                        }
                    }));
                }
            }
        },
    );
}

/// The chosen layer's settings: how see-through, its own (blend and fade, colour, text), and order and removal.
#[kompozable]
fn LayerPanel(history: MutableState<History>, ui: LayerUi, i: usize, layer: Layer) {
    let open = remember(|| mutable_state_of(None::<Setting>));
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()),
        vertical_arrangement = Arrangement::spaced_by(6.dp()),
        content = move || {
            // the actions: done, to the front, to the back, a copy, away
            let row_actions: [LayerAction; 5] = [
                (|| crate::ui::icons::Check(), Res::string::done(), 0),
                (|| crate::ui::icons::FlipToFront(), Res::string::layer_front(), 1),
                (|| crate::ui::icons::FlipToBack(), Res::string::layer_back(), 2),
                (|| crate::ui::icons::ContentCopy(), Res::string::layer_copy(), 3),
                (|| crate::ui::icons::Delete(), Res::string::layer_delete(), 4),
            ];
            let (h, u) = (history.clone(), ui.clone());
            Row(
                modifier = Modifier.fill_max_width(),
                horizontal_arrangement = Arrangement::SpaceBetween,
                content = move || {
                    for (icon, label, what) in row_actions {
                        let (h, u) = (h.clone(), u.clone());
                        IconButton(
                            on_click = move || {
                                commit(&h);
                                let mut x = h.get();
                                let mut s = x.current().clone();
                                match what {
                                    0 => {
                                        u.chosen.set(None);
                                        return;
                                    }
                                    1 if i + 1 < s.layers.len() => {
                                        let l = s.layers.remove(i);
                                        s.layers.push(l);
                                        u.chosen.set(Some(s.layers.len() - 1));
                                    }
                                    2 if i > 0 => {
                                        let l = s.layers.remove(i);
                                        s.layers.insert(0, l);
                                        u.chosen.set(Some(0));
                                    }
                                    3 => {
                                        let l = s.layers[i].moved(0.04, 0.04);
                                        s.layers.push(l);
                                        u.chosen.set(Some(s.layers.len() - 1));
                                    }
                                    4 => {
                                        s.layers.remove(i);
                                        u.chosen.set(None);
                                    }
                                    _ => return,
                                }
                                x.push(s);
                                h.set(x);
                            },
                            content = move || crate::ui::tip::TipIcon(icon(), Some(string_resource(label.clone())), tint = Color::White),
                        );
                    }
                },
            );
            // its settings: one row of them, each opening its own choices over it (the photo keeps the room)
            let shown = settings(&layer.content);
            if open.get().is_some_and(|c| !shown.contains(&c)) {
                open.set(None);
            }
            if let Some(c) = open.get() {
                let (h, l, o) = (history.clone(), layer.clone(), open.clone());
                super::tiles::OpenedRow(Rc::new(move || o.set(None)), Rc::new(move || SettingChoices(h.clone(), i, l.clone(), c)));
            }
            let (h, u, l, o) = (history.clone(), ui.clone(), layer.clone(), open.clone());
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    for c in shown.clone() {
                        let (l, o2) = (l.clone(), o.clone());
                        super::tiles::ChoicePill(
                            o.get() == Some(c),
                            Rc::new(move || o2.set(if o2.get() == Some(c) { None } else { Some(c) })),
                            Rc::new(move || SettingShown(l.clone(), c)),
                        );
                    }
                    // (the ones turned on or off at a tap)
                    if matches!(l.content, Content::Shape { .. } | Content::Cutout { .. }) {
                        let (h, on) = (h.clone(), l.edge);
                        FilterChip(
                            selected = on,
                            on_click = move || change(&h, i, false, |l| l.edge = !l.edge),
                            label = || Text(string_resource(Res::string::layer_edge())),
                        );
                    }
                    if let Content::Text { plate, bold, .. } = l.content.clone() {
                        let u = u.clone();
                        AssistChip(
                            on_click = move || u.typing.set(Some(i)),
                            label = || Text(string_resource(Res::string::layer_edit_text())),
                            leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::Edit(), None)) as Rc<dyn Fn()>),
                        );
                        let h1 = h.clone();
                        FilterChip(
                            selected = bold,
                            on_click = move || {
                                change(&h1, i, false, |l| {
                                    if let Content::Text { bold, .. } = &mut l.content {
                                        *bold = !*bold;
                                    }
                                })
                            },
                            label = || Text(string_resource(Res::string::layer_bold())),
                        );
                        let h2 = h.clone();
                        FilterChip(
                            selected = plate.is_some(),
                            on_click = move || {
                                change(&h2, i, false, |l| {
                                    if let Content::Text { plate, color, .. } = &mut l.content {
                                        *plate = if plate.is_some() { None } else { Some(if *color == 0xFFFFFFFF { 0xCC000000 } else { 0xE6FFFFFF }) };
                                    }
                                })
                            },
                            label = || Text(string_resource(Res::string::layer_plate())),
                        );
                    }
                },
            );
        },
    );
}

/// A layer's settings that open their choices over the row.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Setting {
    Opacity,
    Blend,
    Feather,
    Color,
    Font,
}

/// The settings a layer of `content` has: how see-through and how it mixes, always; a photo's fade, a shape's and a
/// text's colour, a text's font.
fn settings(content: &Content) -> Vec<Setting> {
    let mut all = vec![Setting::Opacity, Setting::Blend];
    match content {
        Content::Photo { .. } => all.push(Setting::Feather),
        Content::Shape { .. } => all.push(Setting::Color),
        Content::Text { .. } => all.extend([Setting::Color, Setting::Font]),
        _ => {}
    }
    all
}

const FACES: [(TextFace, fn() -> StringResource); 4] = [
    (TextFace::Sans, Res::string::wm_font_sans),
    (TextFace::Condensed, Res::string::wm_font_condensed),
    (TextFace::Serif, Res::string::wm_font_serif),
    (TextFace::Mono, Res::string::wm_font_mono),
];

/// What a setting's button shows: its value.
#[kompozable]
fn SettingShown(layer: Layer, c: Setting) {
    let white = Color::White;
    match (c, layer.content.clone()) {
        (Setting::Opacity, _) => {
            VectorIcon(crate::ui::icons::Opacity(), None, tint = white, modifier = Modifier.size(20.dp()));
            Text(format!("{:.0}", layer.opacity * 100.0), color = white);
        }
        (Setting::Blend, _) => Text(string_resource(blend_name(layer.blend)), color = white),
        (Setting::Feather, Content::Photo { feather, .. }) => {
            Text(string_resource(Res::string::layer_feather()), color = white);
            Text(format!("{:.0}", feather * 100.0), color = white.copy(alpha = 0.7));
        }
        (Setting::Color, Content::Shape { color, .. } | Content::Text { color, .. }) => Box(
            modifier = Modifier
                .size(22.dp())
                .clip(CircleShape)
                .background(Color::from_argb(color))
                .border(1.dp(), Color::White.copy(alpha = 0.5), Arc::new(CircleShape)),
        ),
        (Setting::Font, Content::Text { face, .. }) => {
            let name = FACES.iter().find(|(f, _)| *f == face).map_or(FACES[0].1, |(_, n)| *n);
            VectorIcon(crate::ui::icons::FontDownload(), None, tint = white, modifier = Modifier.size(20.dp()));
            Text(string_resource(name()), color = white);
        }
        _ => {}
    }
}

/// A setting's choices, opened over the row.
#[kompozable]
fn SettingChoices(history: MutableState<History>, i: usize, layer: Layer, c: Setting) {
    match (c, layer.content.clone()) {
        (Setting::Opacity, _) => {
            let (h1, h2) = (history.clone(), history.clone());
            ValueSlider(
                layer.opacity,
                on_value_change = move |v: f32| change(&h1, i, true, |l| l.opacity = v),
                value_range = 0.05..=1.0,
                label = crate::ui::slider::percent(),
                on_value_change_finished = Some(Rc::new(move || commit(&h2)) as Rc<dyn Fn()>),
            );
        }
        (Setting::Blend, _) => {
            let (h, blend) = (history.clone(), layer.blend);
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for b in Blend::ALL {
                        let h = h.clone();
                        FilterChip(selected = b == blend, on_click = move || change(&h, i, false, |l| l.blend = b), label = move || Text(string_resource(blend_name(b))));
                    }
                },
            );
        }
        (Setting::Feather, Content::Photo { feather, .. }) => {
            let (h1, h2) = (history.clone(), history.clone());
            ValueSlider(
                feather,
                on_value_change = move |v: f32| {
                    change(&h1, i, true, |l| {
                        if let Content::Photo { feather, .. } = &mut l.content {
                            *feather = v;
                        }
                    })
                },
                on_value_change_finished = Some(Rc::new(move || commit(&h2)) as Rc<dyn Fn()>),
                label = crate::ui::slider::percent(),
            );
        }
        (Setting::Color, Content::Shape { color, .. } | Content::Text { color, .. }) => ColorRow(color, {
            let h = history.clone();
            Rc::new(move |c| {
                change(&h, i, false, |l| match &mut l.content {
                    Content::Shape { color, .. } | Content::Text { color, .. } => *color = c,
                    _ => {}
                })
            })
        }),
        (Setting::Font, Content::Text { face, .. }) => {
            let h = history.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for (f, name) in FACES {
                        let h3 = h.clone();
                        FilterChip(
                            selected = f == face,
                            on_click = move || {
                                change(&h3, i, false, |l| {
                                    if let Content::Text { face, font, .. } = &mut l.content {
                                        *face = f;
                                        *font = None;
                                    }
                                })
                            },
                            label = move || Text(string_resource(name())),
                        );
                    }
                },
            );
        }
        _ => {}
    }
}

#[cfg(test)]
mod setting_tests {
    use super::*;

    #[test]
    fn a_layer_shows_only_the_settings_it_has() {
        let text = Content::Text { text: String::new(), face: TextFace::Sans, font: None, color: 0, plate: None, bold: false };
        assert_eq!(settings(&text), vec![Setting::Opacity, Setting::Blend, Setting::Color, Setting::Font]);
    }
}

/// The colours, the current one ringed.
#[kompozable]
pub(crate) fn ColorRow(current: u32, on_pick: Rc<dyn Fn(u32)>) {
    Row(
        modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
        horizontal_arrangement = Arrangement::spaced_by(10.dp()),
        content = move || {
            for c in shapes::COLORS {
                let pick = on_pick.clone();
                let on = c == current;
                Box(
                    modifier = Modifier
                        .size(32.dp())
                        .clip(CircleShape)
                        .background(Color::from_argb(c))
                        .border(if on { 3.dp() } else { 1.dp() }, if on { super::tiles::ACCENT } else { Color::White.copy(alpha = 0.3) }, Arc::new(CircleShape))
                        .clickable(on_click = move || pick(c)),
                );
            }
        },
    );
}

/// The page open over the editor, if any (a photo, a shape, an emoji, a text).
#[kompozable]
pub fn LayersPage(history: MutableState<History>, ui: LayerUi, items: Arc<[MediaItem]>, ctx: Ctx, scope: CoroutineScope) {
    let page = ui.page.get();
    let close = {
        let ui = ui.clone();
        Rc::new(move || ui.page.set(Page::None))
    };
    let back = close.clone();
    BackHandler(on_back = move || back());
    let title = string_resource(match &page {
        Page::Photo { cut: false } => Res::string::layer_photo(),
        Page::Photo { cut: true } => Res::string::layer_cutout(),
        Page::Shapes => Res::string::layer_sticker(),
        Page::Emoji => Res::string::layer_emoji(),
        Page::Signature => Res::string::signature(),
        Page::None => Res::string::layer_text(),
    });
    Column(
        modifier = Modifier.fill_max_size().background(Color::Black),
        content = move || {
            Row(
                modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::status_bars()).padding_hv(4.dp(), 4.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = {
                    let (close, title) = (close.clone(), title.clone());
                    move || {
                        let close = close.clone();
                        IconButton(
                            on_click = move || close(),
                            content = || crate::ui::tip::TipIcon(crate::ui::icons::ArrowBack(), Some(string_resource(Res::string::back())), tint = Color::White),
                        );
                        Text(title.clone(), color = Color::White, style = MaterialTheme::typography().title_large);
                    }
                },
            );
            PageBody(history.clone(), ui.clone(), items.clone(), scope.clone(), page.clone());
        },
    );
}

/// Whether a page opens as a sheet over the editor (the sticker, emoji and signature pickers: the picture stays in
/// sight) rather than a page of its own (the photo pickers, which need the whole screen).
pub fn in_sheet(page: &Page) -> bool {
    matches!(page, Page::Shapes | Page::Emoji | Page::Signature)
}

/// A picker in a sheet over the editor: its title, then the page's own content, 60 % of the screen high.
#[kompozable]
pub fn LayersSheet(history: MutableState<History>, ui: LayerUi, items: Arc<[MediaItem]>, scope: CoroutineScope) {
    let page = ui.page.get();
    let close = {
        let ui = ui.clone();
        Rc::new(move || ui.page.set(Page::None))
    };
    let title = string_resource(match &page {
        Page::Shapes => Res::string::layer_sticker(),
        Page::Emoji => Res::string::layer_emoji(),
        _ => Res::string::signature(),
    });
    let state = remember_bottom_sheet_state(SheetValue::Hidden, enabled_values = kompoz::runtime::kt::set_of([SheetValue::Hidden, SheetValue::Expanded]));
    crate::ui::glass::GlassSheet(
        close,
        sheet_state = Some(state),
        editor = true,
        content = move || {
            Column(
                modifier = Modifier.fill_max_width().fill_max_height(0.6),
                content = {
                    let (history, ui, items, scope, page, title) = (history.clone(), ui.clone(), items.clone(), scope.clone(), page.clone(), title.clone());
                    move || {
                        Text(title.clone(), color = Color::White, style = MaterialTheme::typography().title_large, modifier = Modifier.padding_hv(20.dp(), 4.dp()));
                        PageBody(history.clone(), ui.clone(), items.clone(), scope.clone(), page.clone());
                    }
                },
            );
        },
    );
}

/// A page's content: what it offers, each pick put on the picture as a layer (the page closed).
#[kompozable]
fn PageBody(history: MutableState<History>, ui: LayerUi, items: Arc<[MediaItem]>, scope: CoroutineScope, page: Page) {
    match page.clone() {
        Page::Photo { cut } => PhotoGrid(items.clone(), {
            let (h, ui, scope) = (history.clone(), ui.clone(), scope.clone());
            Rc::new(move |item: MediaItem| {
                ui.page.set(Page::None);
                if cut {
                    cut_out(&scope, &h, &ui, item);
                } else {
                    add(&h, &ui, Layer::new(Content::Photo { path: item.path.clone(), feather: 0.0 }, 0.6));
                }
            })
        }),
        Page::Shapes => super::sticker_page::StickerPage(
            Kind::Sticker,
            Res::string::sticker_ours(),
            {
                let (h, ui) = (history.clone(), ui.clone());
                Rc::new(move || {
                    let (h, ui) = (h.clone(), ui.clone());
                    ShapeGrid(Rc::new(move |n: u16| {
                        ui.page.set(Page::None);
                        add(&h, &ui, Layer::new(Content::Shape { shape: n, color: 0xFFD7263D }, 0.25).edged());
                    }))
                })
            },
            {
                let (h, ui) = (history.clone(), ui.clone());
                Rc::new(move |path: String| {
                    ui.page.set(Page::None);
                    add(&h, &ui, Layer::new(Content::Cutout { path }, 0.28).edged());
                })
            },
        ),
        Page::Emoji => super::sticker_page::StickerPage(
            Kind::Emoji,
            Res::string::emoji_system(),
            {
                let (h, ui) = (history.clone(), ui.clone());
                Rc::new(move || {
                    let (h, ui) = (h.clone(), ui.clone());
                    EmojiGrid(Rc::new(move |e: String| {
                        ui.page.set(Page::None);
                        add(&h, &ui, Layer::new(Content::Emoji(e), 0.22));
                    }))
                })
            },
            {
                let (h, ui) = (history.clone(), ui.clone());
                Rc::new(move |path: String| {
                    ui.page.set(Page::None);
                    add(&h, &ui, Layer::new(Content::Cutout { path }, 0.22));
                })
            },
        ),
        Page::Signature => super::signature::SignaturePage({
            let (h, ui) = (history.clone(), ui.clone());
            Rc::new(move |path: String| {
                ui.page.set(Page::None);
                add(&h, &ui, Layer::new(Content::Cutout { path }, 0.4));
            })
        }),
        Page::None => {}
    }
}

/// The library's photos, newest first, to pick one.
#[kompozable]
pub(crate) fn PhotoGrid(items: Arc<[MediaItem]>, on_pick: Rc<dyn Fn(MediaItem)>) {
    MediaGrid(items, MediaKind::Image, on_pick);
}

/// The library's photos or videos (`kind`), newest first, to pick one.
#[kompozable]
pub(crate) fn MediaGrid(items: Arc<[MediaItem]>, kind: MediaKind, on_pick: Rc<dyn Fn(MediaItem)>) {
    let photos: Rc<Vec<MediaItem>> = remember_keyed((Arc::as_ptr(&items) as *const u8 as usize, kind), || {
        let mut v: Vec<MediaItem> = items.iter().filter(|i| !i.trashed && !i.offline && i.kind == kind).cloned().collect();
        v.sort_by_key(|i| std::cmp::Reverse(i.sort_time_ms()));
        Rc::new(v)
    });
    LazyVerticalGrid(
        columns = GridCells::Fixed(4),
        modifier = Modifier.fill_max_size(),
        horizontal_arrangement = Arrangement::spaced_by(2.dp()),
        vertical_arrangement = Arrangement::spaced_by(2.dp()),
        content = move |grid: &mut LazyGridScope| {
            for item in photos.as_ref().clone() {
                let pick = on_pick.clone();
                grid.item(content = move || {
                    let (item, pick) = (item.clone(), pick.clone());
                    let thumb = remember_thumbnail(item.clone(), 256);
                    Box(
                        modifier = Modifier.aspect_ratio(1.0).background(Color::from_argb(0xFF1E1E1E)).clickable(on_click = move || pick(item.clone())),
                        content = move || {
                            if let ThumbState::Ready(p) = thumb.clone() {
                                AsyncImage(p.to_string_lossy().to_string(), None, modifier = Modifier.fill_max_size(), content_scale = ContentScale::Crop);
                            }
                        },
                    );
                });
            }
        },
    );
}

#[kompozable]
pub(crate) fn ShapeGrid(on_pick: Rc<dyn Fn(u16)>) {
    LazyVerticalGrid(
        columns = GridCells::Fixed(4),
        modifier = Modifier.fill_max_size().padding(12.dp()),
        horizontal_arrangement = Arrangement::spaced_by(12.dp()),
        vertical_arrangement = Arrangement::spaced_by(12.dp()),
        content = move |grid: &mut LazyGridScope| {
            for n in 0..shapes::COUNT {
                let pick = on_pick.clone();
                grid.item(content = move || {
                    let pick = pick.clone();
                    Box(
                        modifier = Modifier.aspect_ratio(1.0).clip(RoundedCornerShape(16.dp())).background(Color::from_argb(0xFF262A27)).clickable(on_click = move || pick(n)).padding(14.dp()),
                        content = move || {
                            Canvas(Modifier.fill_max_size(), on_draw = move |s: &mut DrawScope| {
                                let size = s.size();
                                let path = shapes::path(n);
                                s.scale_with(size.width, size.height, Offset::Zero, |s| named_args!(s.draw_path(&path, Color::from_argb(shapes::COLORS[(n as usize + 2) % shapes::COLORS.len()]))));
                            });
                        },
                    );
                });
            }
        },
    );
}

#[kompozable]
fn EmojiGrid(on_pick: Rc<dyn Fn(String)>) {
    LazyVerticalGrid(
        columns = GridCells::Fixed(6),
        modifier = Modifier.fill_max_size().padding(8.dp()),
        content = move |grid: &mut LazyGridScope| {
            for e in EMOJI {
                let pick = on_pick.clone();
                grid.item(content = move || {
                    let pick = pick.clone();
                    Box(
                        modifier = Modifier.aspect_ratio(1.0).clickable(on_click = move || pick(e.to_string())),
                        content_alignment = Alignment::Center,
                        content = move || Text(e.to_string(), font_size = 34.sp()),
                    );
                });
            }
        },
    );
}

/// `img` without its see-through margins; none if nothing is on it.
pub(super) fn trimmed(img: &::image::RgbaImage) -> Option<::image::RgbaImage> {
    let (w, h) = img.dimensions();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 16 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    (x1 > x0 && y1 > y0).then(|| ::image::imageops::crop_imm(img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image())
}

/// The photo's subject cut out by the AI (its background gone), kept as a sticker file, laid over the picture.
fn cut_out(scope: &CoroutineScope, history: &MutableState<History>, ui: &LayerUi, item: MediaItem) {
    let models = sergi_ai::Models::at(crate::platform::bridge().models_dir());
    if !models.has(sergi_ai::Feature::Background) {
        ui.error.set(Some(Res::string::layer_cutout_needs_model()));
        return;
    }
    ui.busy.set(true);
    ui.error.set(None);
    let (h, ui) = (history.clone(), ui.clone());
    scope.launch(async move {
        let path = item.path.clone();
        let made = with_context_background(Dispatchers::Default, move || async move {
            let img = crate::layers::read(&path, 1600)?;
            let matte = sergi_ai::background::matte(&models, &img).ok()?;
            let cut = sergi_ai::background::cut_out(&img, &matte);
            // (only what is left of it: its see-through margins cropped)
            let cropped = trimmed(&cut)?;
            let dir = crate::platform::bridge().data_dir().join("stickers");
            let _ = std::fs::create_dir_all(&dir);
            let file = dir.join(format!("{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()));
            cropped.save(&file).ok()?;
            Some(file.to_string_lossy().to_string())
        })
        .await;
        ui.busy.set(false);
        match made {
            Some(path) => add(&h, &ui, Layer::new(Content::Cutout { path }, 0.45).edged()),
            None => ui.error.set(Some(Res::string::layer_cutout_failed())),
        }
    });
}

/// A text layer being written: its text in a field over the keyboard, the picture's text following each key.
#[kompozable]
fn Typing(history: MutableState<History>, ui: LayerUi) {
    // (the writing itself is on the picture; here only its end, above the keyboard)
    Row(
        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::ime()).padding_hv(12.dp(), 4.dp()),
        horizontal_arrangement = Arrangement::End,
        content = move || {
            let (h, ui) = (history.clone(), ui.clone());
            TextButton(
                on_click = move || {
                    commit(&h);
                    ui.typing.set(None);
                },
                content = || Text(string_resource(Res::string::done()), color = Color::White),
            );
        },
    );
}
