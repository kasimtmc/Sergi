//! The editor's beautify tab: skin (smooth, lighten, warm), faces (slimmer, bigger eyes, smaller nose, a smile:
//! the faces found by the face finder, its small model downloaded when asked for) and body (a brush pushing it,
//! longer legs under a line). The preview shows the picture the edit starts from (no crop or turn), so touches land
//! where they look.

use super::Bases;
use super::tiles::{ACCENT, TileRow, ToolTile, tint};
use crate::Res;
use crate::platform::bridge;
use crate::watermark::draw::{fit, frame_of};
use sergi_ai::{Feature, Models};
use sergi_edit::History;
use sergi_edit::beauty::{FacePoints, Push, Touch};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::{PointerEventType, PointerInputScope};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Skin,
    Face,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyTool {
    Shape,
    Legs,
}

/// The faces of a base: not looked for yet, being looked for, found (none or some).
#[derive(Clone, Debug, PartialEq)]
pub enum Faces {
    Unknown,
    Finding(u32),
    Found(u32, Vec<FacePoints>),
}

#[derive(Clone)]
pub struct BeautyUi {
    pub section: MutableState<Section>,
    pub touch: MutableState<Touch>,
    pub body: MutableState<BodyTool>,
    /// The brush's radius, a fraction of the picture's shorter side.
    pub brush: MutableState<f32>,
    pub faces: MutableState<Faces>,
}

#[kompozable]
pub fn remember_beauty_ui() -> BeautyUi {
    BeautyUi {
        section: remember(|| mutable_state_of(Section::Skin)),
        touch: remember(|| mutable_state_of(Touch::Smooth)),
        body: remember(|| mutable_state_of(BodyTool::Shape)),
        brush: remember(|| mutable_state_of(0.12)),
        faces: remember(|| mutable_state_of(Faces::Unknown)),
    }
}

fn models() -> Models {
    Models::at(bridge().models_dir())
}

/// The faces found for `base`, if they have been.
fn found(ui: &BeautyUi, base: u32) -> Option<Vec<FacePoints>> {
    match ui.faces.get() {
        Faces::Found(b, f) if b == base => Some(f),
        _ => None,
    }
}

/// Looks for the faces of the edit's base (once for each), its model being here.
#[kompozable]
pub fn FindFaces(history: MutableState<History>, bases: MutableState<Bases>, ui: BeautyUi) {
    let base = history.get().current().base;
    let _ = crate::downloads::downloads(); // (looked for again once the model comes)
    let ready = models().has(Feature::Beauty);
    let img = bases.get().full(base);
    let faces = ui.faces.get();
    let have = matches!(&faces, Faces::Found(b, _) if *b == base);
    let faces = ui.faces.clone();
    // (keyed by what asks for a search, not by the search's own state: marking it as running would cancel it)
    LaunchedEffect((base, ready, have, img.is_some()), async move {
        if !ready || have {
            return;
        }
        let Some(img) = img.clone() else { return };
        faces.set(Faces::Finding(base));
        let found = with_context_background(Dispatchers::Default, move || async move {
            let (w, h) = (img.width() as f32, img.height() as f32);
            sergi_ai::face::detect(&models(), &img)
                .map(|all| {
                    all.into_iter()
                        .map(|f| FacePoints {
                            rect: [f.rect[0] / w, f.rect[1] / h, f.rect[2] / w, f.rect[3] / h],
                            points: f.points.map(|p| [p[0] / w, p[1] / h]),
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_else(|e| {
                    crate::platform::log(&format!("beauty: the face search failed: {e}"));
                    Vec::new()
                })
        })
        .await;
        crate::platform::log(&format!("beauty: {} faces", found.len()));
        faces.set(Faces::Found(base, found));
    });
}

/// Sets a slider's value: live while dragged, a step when let go.
fn set(history: &MutableState<History>, ui: &BeautyUi, t: Touch, v: f32, live: bool) {
    let mut h = history.get();
    let mut s = h.shown().clone();
    s.beauty = s.beauty.clone().with(t, v);
    if let Some(f) = found(ui, s.base) {
        s.beauty.faces = f;
    }
    if live { h.set_live(s) } else { h.push(s) }
    history.set(h);
}

/// Where the picture is in a space of `size`: left, top, width, height.
fn picture_rect(picture: (u32, u32), size: Size) -> (f32, f32, f32, f32) {
    let f = frame_of(None, picture.0 as f32, picture.1 as f32);
    let (k, dx, dy) = fit(&f, size);
    (dx, dy, f.width * k, f.height * k)
}

/// The body's touches over the preview: the brush pushes, the legs' line moves.
#[kompozable]
pub fn BeautyOverlay(history: MutableState<History>, ui: BeautyUi, picture: (u32, u32)) {
    let tool = ui.body.get();
    let gesture = {
        let (history, ui) = (history.clone(), ui.clone());
        move |scope: PointerInputScope| {
            let (history, ui) = (history.clone(), ui.clone());
            async move {
                scope
                    .await_each_gesture(move |s| {
                        let (history, ui) = (history.clone(), ui.clone());
                        async move {
                            let down = s.await_pointer_event().await;
                            if down.r#type != PointerEventType::Press {
                                return;
                            }
                            let Some(first) = down.changes.first() else { return };
                            first.consume();
                            let size = s.size();
                            let (x, y, w, h) = picture_rect(picture, Size::new(size.width as f32, size.height as f32));
                            if w < 1.0 || h < 1.0 {
                                return;
                            }
                            let base = history.get().shown().clone();
                            // a point on the screen as a point of the picture before the legs were made longer
                            let at = |p: Offset| ((p.x - x) / w, base.beauty.unstretch((p.y - y) / h));
                            let (radius, tool) = (ui.brush.get(), ui.body.get());
                            let mut pushes = base.beauty.pushes.clone();
                            let mut last = first.position;
                            let show = |stack: sergi_edit::EditStack| {
                                let mut hist = history.get();
                                hist.set_live(stack);
                                history.set(hist);
                            };
                            let mut step = |p: Offset| {
                                let mut now = base.clone();
                                match tool {
                                    BodyTool::Legs => now.beauty.legs_from = at(p).1.clamp(0.2, 0.95),
                                    BodyTool::Shape => {
                                        let (a, b) = (at(last), at(p));
                                        if (b.0 - a.0).abs() + (b.1 - a.1).abs() < 1e-4 {
                                            return;
                                        }
                                        pushes.push(Push { at: a, by: (b.0 - a.0, b.1 - a.1), radius });
                                        now.beauty.pushes = pushes.clone();
                                        last = p;
                                    }
                                }
                                show(now);
                            };
                            step(first.position);
                            loop {
                                let e = s.await_pointer_event().await;
                                let Some(c) = e.changes.first() else { break };
                                match e.r#type {
                                    PointerEventType::Move => {
                                        c.consume();
                                        step(c.position);
                                    }
                                    PointerEventType::Release => break,
                                    _ if !c.pressed => break,
                                    _ => {}
                                }
                            }
                            let mut hist = history.get();
                            hist.commit_live();
                            history.set(hist);
                        }
                    })
                    .await;
            }
        }
    };
    let beauty = history.get().shown().beauty.clone();
    Canvas(
        Modifier.fill_max_size().padding(16.dp()).pointer_input((picture, tool == BodyTool::Legs), gesture),
        on_draw = move |scope: &mut DrawScope| {
            if tool != BodyTool::Legs {
                return;
            }
            // the line the legs are stretched under (where it is now on the longer picture)
            let (x, y, w, h) = picture_rect(picture, scope.size());
            let k = 1.0 + beauty.legs.clamp(0.0, 1.0) * (1.0 - beauty.legs_from) * 0.35;
            let ly = y + beauty.legs_from / k * h;
            named_args!(scope.draw_rect(Color::Black.copy(alpha = 0.35), top_left = Offset::new(x, ly - 2.0), size = Size::new(w, 4.0)));
            named_args!(scope.draw_rect(ACCENT, top_left = Offset::new(x, ly - 1.5), size = Size::new(w, 3.0)));
            named_args!(scope.draw_circle(ACCENT, radius = 12.0, center = Offset::new(x + w / 2.0, ly)));
        },
    );
}

fn touch_name(t: Touch) -> StringResource {
    match t {
        Touch::Smooth => Res::string::beauty_smooth(),
        Touch::Brighten => Res::string::beauty_brighten(),
        Touch::Warm => Res::string::beauty_warm(),
        Touch::Slim => Res::string::beauty_slim(),
        Touch::Eyes => Res::string::beauty_eyes(),
        Touch::Nose => Res::string::beauty_nose(),
        Touch::Smile => Res::string::beauty_smile(),
        Touch::Legs => Res::string::beauty_legs(),
    }
}

fn touch_icon(t: Touch) -> (ImageVector, Color) {
    match t {
        Touch::Smooth => (crate::ui::icons::FaceRetouchingNatural(), tint::PINK),
        Touch::Brighten => (crate::ui::icons::Brightness5(), tint::YELLOW),
        Touch::Warm => (crate::ui::icons::WbSunny(), tint::ORANGE),
        Touch::Slim => (crate::ui::icons::Compress(), tint::CYAN),
        Touch::Eyes => (crate::ui::icons::RemoveRedEye(), tint::BLUE),
        Touch::Nose => (crate::ui::icons::Spa(), tint::GREEN),
        Touch::Smile => (crate::ui::icons::Mood(), tint::YELLOW),
        Touch::Legs => (crate::ui::icons::Height(), tint::PURPLE),
    }
}

#[kompozable]
pub fn BeautyTools(history: MutableState<History>, ui: BeautyUi) {
    let section = ui.section.get();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            // the sections
            let sec = ui.section.clone();
            Row(
                modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()),
                horizontal_arrangement = Arrangement::spaced_by(18.dp()),
                content = move || {
                    for (s, name) in [
                        (Section::Skin, Res::string::beauty_skin()),
                        (Section::Face, Res::string::beauty_face()),
                        (Section::Body, Res::string::beauty_body()),
                    ] {
                        let sec2 = sec.clone();
                        Text(
                            string_resource(name),
                            color = if sec.get() == s { Color::White } else { Color::White.copy(alpha = 0.55) },
                            style = MaterialTheme::typography().title_small,
                            modifier = Modifier.clickable(on_click = move || sec2.set(s)).padding_hv(2.dp(), 6.dp()),
                        );
                    }
                },
            );
            match section {
                Section::Skin => Sliders(history.clone(), ui.clone(), Touch::SKIN.to_vec()),
                Section::Face => FaceTools(history.clone(), ui.clone()),
                Section::Body => BodyTools(history.clone(), ui.clone()),
            }
        },
    );
}

/// Tiles of `touches`, the chosen one's slider over them.
#[kompozable]
fn Sliders(history: MutableState<History>, ui: BeautyUi, touches: Vec<Touch>) {
    let chosen = if touches.contains(&ui.touch.get()) { ui.touch.get() } else { touches[0] };
    let value = history.get().shown().beauty.get(chosen);
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()),
        content = move || {
            // (one line: the name, the slider with its value on its thumb)
            let (h1, h2, u1, u2) = (history.clone(), history.clone(), ui.clone(), ui.clone());
            Row(
                modifier = Modifier.fill_max_width(),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    Text(string_resource(touch_name(chosen)), color = Color::White, modifier = Modifier.width(88.dp()), max_lines = 1);
                    let (h1, h2, u1, u2) = (h1.clone(), h2.clone(), u1.clone(), u2.clone());
                    ValueSlider(
                        value,
                        on_value_change = move |v: f32| set(&h1, &u1, chosen, v, true),
                        value_range = 0.0..=1.0,
                        on_value_change_finished = Some(Rc::new(move || {
                            let mut h = h2.get();
                            h.commit_live();
                            h2.set(h);
                            let _ = &u2;
                        })),
                        modifier = Modifier.weight(1.0),
                        label = crate::ui::slider::percent(),
                    );
                },
            );
            let (touches, ui, history) = (touches.clone(), ui.clone(), history.clone());
            TileRow(Rc::new(move |row: &mut LazyListScope| {
                for t in touches.clone() {
                    let (ui, history) = (ui.clone(), history.clone());
                    row.item(content = move || {
                        let (icon, color) = touch_icon(t);
                        let u = ui.clone();
                        ToolTile(
                            icon,
                            string_resource(touch_name(t)),
                            color,
                            Rc::new(move || u.touch.set(t)),
                            selected = t == chosen,
                            marked = history.get().shown().beauty.get(t) > 0.0,
                        );
                    });
                }
            }));
        },
    );
}

#[kompozable]
fn FaceTools(history: MutableState<History>, ui: BeautyUi) {
    let downloads = crate::downloads::downloads();
    let ready = models().has(Feature::Beauty);
    let base = history.get().current().base;
    let message = |text: String| Text(text, color = Color::White.copy(alpha = 0.75), modifier = Modifier.padding_hv(16.dp(), 8.dp()));
    if !ready {
        Column(
            modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()),
            vertical_arrangement = Arrangement::spaced_by(8.dp()),
            content = move || {
                Text(string_resource(Res::string::beauty_needs_model()), color = Color::White.copy(alpha = 0.75));
                match downloads.jobs.get(&Feature::Beauty) {
                    Some(crate::downloads::Download::Running { .. }) => IndeterminateLinearProgressIndicator(modifier = Modifier.fill_max_width()),
                    _ => {
                        Button(
                            on_click = || crate::downloads::start(Feature::Beauty),
                            content = || Text(string_resource(Res::string::beauty_download())),
                        );
                    }
                }
            },
        );
        return;
    }
    match ui.faces.get() {
        Faces::Found(b, f) if b == base => {
            if f.is_empty() {
                message(string_resource(Res::string::beauty_no_faces()));
            } else {
                Sliders(history.clone(), ui.clone(), Touch::FACE.to_vec());
            }
        }
        _ => {
            Row(
                modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
                vertical_alignment = Alignment::CenterVertically,
                horizontal_arrangement = Arrangement::spaced_by(12.dp()),
                content = || {
                    IndeterminateCircularProgressIndicator(modifier = Modifier.size(20.dp()));
                    Text(string_resource(Res::string::beauty_finding()), color = Color::White.copy(alpha = 0.75));
                },
            );
        }
    }
}

#[kompozable]
fn BodyTools(history: MutableState<History>, ui: BeautyUi) {
    let tool = ui.body.get();
    let shown = history.get().shown().beauty.clone();
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()),
        vertical_arrangement = Arrangement::spaced_by(4.dp()),
        content = move || {
            match tool {
                BodyTool::Shape => {
                    Text(string_resource(Res::string::beauty_shape_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    let (b, h) = (ui.brush.clone(), history.clone());
                    Row(
                        modifier = Modifier.fill_max_width(),
                        vertical_alignment = Alignment::CenterVertically,
                        content = move || {
                            Text(string_resource(Res::string::markup_width()), color = Color::White, modifier = Modifier.width(80.dp()));
                            let b2 = b.clone();
                            ValueSlider(
                                ((b.get() - 0.03) / 0.22).clamp(0.0, 1.0),
                                on_value_change = move |v: f32| b2.set(0.03 + v * 0.22),
                                value_range = 0.0..=1.0,
                                modifier = Modifier.weight(1.0),
                                label = crate::ui::slider::percent(),
                            );
                            let h2 = h.clone();
                            TextButton(
                                on_click = move || {
                                    let mut x = h2.get();
                                    let mut s = x.current().clone();
                                    s.beauty.pushes.clear();
                                    x.push(s);
                                    h2.set(x);
                                },
                                enabled = !shown.pushes.is_empty(),
                                content = || Text(string_resource(Res::string::beauty_reset())),
                            );
                        },
                    );
                }
                BodyTool::Legs => {
                    Text(string_resource(Res::string::beauty_legs_hint()), color = Color::White.copy(alpha = 0.75), style = MaterialTheme::typography().body_small);
                    let (h1, h2, u) = (history.clone(), history.clone(), ui.clone());
                    ValueSlider(
                        shown.legs,
                        on_value_change = move |v: f32| set(&h1, &u, Touch::Legs, v, true),
                        value_range = 0.0..=1.0,
                        label = crate::ui::slider::percent(),
                        on_value_change_finished = Some(Rc::new(move || {
                            let mut h = h2.get();
                            h.commit_live();
                            h2.set(h);
                        })),
                    );
                }
            }
            let (ui, pushes, legs) = (ui.clone(), !shown.pushes.is_empty(), shown.legs > 0.0);
            TileRow(Rc::new(move |row: &mut LazyListScope| {
                for (t, name, icon, color, marked) in [
                    (BodyTool::Shape, Res::string::beauty_shape(), crate::ui::icons::PanTool(), tint::TEAL, pushes),
                    (BodyTool::Legs, Res::string::beauty_legs(), crate::ui::icons::Height(), tint::PURPLE, legs),
                ] {
                    let ui = ui.clone();
                    row.item(content = move || {
                        let u = ui.clone();
                        ToolTile(icon.clone(), string_resource(name.clone()), color, Rc::new(move || u.body.set(t)), selected = ui.body.get() == t, marked = marked);
                    });
                }
            }));
        },
    );
}
