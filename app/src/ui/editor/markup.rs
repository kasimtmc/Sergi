//! The editor's drawing tab: a finger draws a stroke over the picture (the preview shows it as it goes: the same
//! drawing as saving), each stroke one undo step; the eraser takes away the strokes it touches. Under it: the
//! pens, the shapes, the colours and the line's size, in one row that opens one of them at a time.

use super::tiles::{ACCENT, tint};
use crate::Res;
use crate::watermark::draw::{fit, frame_of};
use sergi_edit::markup::{Pen, Shape, Stroke};
use sergi_edit::{History, Watermark};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;
use kompoz::ui::input::{PointerEventType, PointerInputScope};
use std::rc::Rc;
use std::sync::Arc;

/// The colours to draw in (ARGB).
const COLORS: [u32; 12] = [
    0xFFFF3B30, 0xFFFF9500, 0xFFFFCC00, 0xFF34C759, 0xFF00C7BE, 0xFF0A84FF, 0xFF5E5CE6, 0xFFFF2D92, 0xFFFFFFFF, 0xFF8E8E93,
    0xFF000000, 0xFFA2845E,
];

/// A line's size: a fraction of the picture's shorter side, from the slider's 0..=1.
fn width_of(v: f32) -> f32 {
    0.003 + v * 0.07
}

fn slider_of(width: f32) -> f32 {
    ((width - 0.003) / 0.07).clamp(0.0, 1.0)
}

/// The tab's own state: what the next stroke is drawn with.
#[derive(Clone)]
pub struct MarkupUi {
    pub pen: MutableState<Pen>,
    pub shape: MutableState<Shape>,
    pub color: MutableState<u32>,
    pub width: MutableState<f32>,
    pub opacity: MutableState<f32>,
    pub erasing: MutableState<bool>,
}

#[kompozable]
pub fn remember_markup_ui() -> MarkupUi {
    MarkupUi {
        pen: remember(|| mutable_state_of(Pen::Pen)),
        shape: remember(|| mutable_state_of(Shape::Free)),
        color: remember(|| mutable_state_of(COLORS[0])),
        width: remember(|| mutable_state_of(0.012)),
        opacity: remember(|| mutable_state_of(1.0)),
        erasing: remember(|| mutable_state_of(false)),
    }
}

/// Where the photo is in a space of `size` (the preview's way of fitting it): left, top, width, height.
fn photo_rect(picture: (u32, u32), wm: Option<&Watermark>, size: Size) -> (f32, f32, f32, f32) {
    let f = frame_of(wm, picture.0 as f32, picture.1 as f32);
    let (k, dx, dy) = fit(&f, size);
    (dx + f.x * k, dy + f.y * k, f.w * k, f.h * k)
}

/// Takes the touches over the preview: draws a stroke, or erases.
#[kompozable]
pub fn MarkupOverlay(history: MutableState<History>, ui: MarkupUi, picture: (u32, u32), wm: Option<Watermark>) {
    let gesture = move |scope: PointerInputScope| {
        let (history, ui, wm) = (history.clone(), ui.clone(), wm.clone());
        async move {
            scope
                .await_each_gesture(move |s| {
                    let (history, ui, wm) = (history.clone(), ui.clone(), wm.clone());
                    async move {
                        let down = s.await_pointer_event().await;
                        if down.r#type != PointerEventType::Press {
                            return;
                        }
                        let Some(first) = down.changes.first() else { return };
                        first.consume();
                        let size = s.size();
                        let (x, y, w, h) = photo_rect(picture, wm.as_ref(), Size::new(size.width as f32, size.height as f32));
                        if w < 1.0 || h < 1.0 {
                            return;
                        }
                        let frac = |p: Offset| ((p.x - x) / w, (p.y - y) / h);
                        let base = history.get().shown().clone();
                        let erasing = ui.erasing.get();
                        let mut stroke =
                            Stroke::new(ui.pen.get(), ui.shape.get(), ui.color.get(), ui.width.get(), ui.opacity.get(), frac(first.position));
                        // what is left after erasing where the finger has been
                        let mut kept = base.strokes.clone();
                        let show = |stack: sergi_edit::EditStack| {
                            let mut hist = history.get();
                            hist.set_live(stack);
                            history.set(hist);
                        };
                        let mut step = |at: Offset| {
                            let mut now = base.clone();
                            if erasing {
                                kept.retain(|st| !st.touches(at.x - x, at.y - y, w, h, 14.0));
                                now.strokes = kept.clone();
                            } else {
                                stroke.to(frac(at));
                                now.strokes.push(stroke.clone());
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
    };
    Box(modifier = Modifier.fill_max_size().padding(16.dp()).pointer_input(picture, gesture));
}

fn pen_name(p: Pen) -> StringResource {
    match p {
        Pen::Pen => Res::string::pen_pen(),
        Pen::Marker => Res::string::pen_marker(),
        Pen::Neon => Res::string::pen_neon(),
        Pen::Mosaic => Res::string::pen_mosaic(),
        Pen::Blur => Res::string::pen_blur(),
    }
}

fn pen_icon(p: Pen) -> ImageVector {
    match p {
        Pen::Pen => crate::ui::icons::Brush(),
        Pen::Marker => crate::ui::icons::Highlight(),
        Pen::Neon => crate::ui::icons::FlashOn(),
        Pen::Mosaic => crate::ui::icons::GridOn(),
        Pen::Blur => crate::ui::icons::BlurOn(),
    }
}

fn pen_tint(p: Pen) -> Color {
    match p {
        Pen::Pen => tint::RED,
        Pen::Marker => tint::YELLOW,
        Pen::Neon => tint::PINK,
        Pen::Mosaic => tint::BLUE,
        Pen::Blur => tint::CYAN,
    }
}

fn shape_name(s: Shape) -> StringResource {
    match s {
        Shape::Free => Res::string::shape_free(),
        Shape::Line => Res::string::shape_line(),
        Shape::Arrow => Res::string::shape_arrow(),
        Shape::Rect => Res::string::shape_rect(),
        Shape::Ellipse => Res::string::shape_ellipse(),
    }
}

/// What the drawing tab's row can open: one at a time, over the row.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Choice {
    Pen,
    Shape,
    Color,
    Width,
    Opacity,
}

/// The choice opened after tapping `tapped` while `open` was: the same one again closes it.
fn toggled(open: Option<Choice>, tapped: Choice) -> Option<Choice> {
    if open == Some(tapped) { None } else { Some(tapped) }
}

/// The choices shown in the row: the shape, colour and opacity not for the eraser; a mosaic and a blur have no colour
/// or opacity.
fn choices(pen: Pen, erasing: bool) -> Vec<Choice> {
    if erasing {
        return vec![Choice::Pen, Choice::Width];
    }
    let mut all = vec![Choice::Pen, Choice::Shape];
    if !pen.hides() {
        all.push(Choice::Color);
    }
    all.push(Choice::Width);
    if !pen.hides() {
        all.push(Choice::Opacity);
    }
    all
}

/// The drawing tab's tools in a single row, each showing what is chosen (the pen, the shape, the colour, the size, the
/// opacity); tapping one opens its own choices over the row (the photo keeps the room the five rows took).
#[kompozable]
pub fn MarkupTools(ui: MarkupUi) {
    let open = remember(|| mutable_state_of(None::<Choice>));
    let (pen, erasing) = (ui.pen.get(), ui.erasing.get());
    // (a choice gone from the row with the pen, the eraser say, closes)
    let shown = choices(pen, erasing);
    if open.get().is_some_and(|c| !shown.contains(&c)) {
        open.set(None);
    }
    Column(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            if let Some(choice) = open.get() {
                let (u, o) = (ui.clone(), open.clone());
                Row(
                    modifier = Modifier.fill_max_width().padding_hv(12.dp(), 0.dp()),
                    vertical_alignment = Alignment::CenterVertically,
                    content = move || {
                        let u = u.clone();
                        Box(modifier = Modifier.weight(1.0), content = move || Opened(u.clone(), choice));
                        let o = o.clone();
                        IconButton(
                            on_click = move || o.set(None),
                            content = || {
                                crate::ui::tip::TipIcon(
                                    crate::ui::icons::KeyboardArrowRight(),
                                    Some(string_resource(Res::string::markup_close())),
                                    tint = Color::White,
                                    modifier = Modifier.rotate(90.0),
                                )
                            },
                        );
                    },
                );
            }
            let (u, o, shown) = (ui.clone(), open.clone(), shown.clone());
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(12.dp(), 0.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    for c in shown.clone() {
                        let (u, o2) = (u.clone(), o.clone());
                        let on = o.get() == Some(c);
                        Row(
                            modifier = Modifier
                                .height(44.dp())
                                .clip(RoundedCornerShape(50.dp()))
                                .background(if on { ACCENT.copy(alpha = 0.25) } else { Color::White.copy(alpha = 0.08) })
                                .border(if on { 2.dp() } else { 0.dp() }, if on { ACCENT } else { Color::Transparent }, Arc::new(RoundedCornerShape(50.dp())))
                                .clickable(on_click = move || o2.set(toggled(o2.get(), c)))
                                .padding_hv(14.dp(), 0.dp()),
                            horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                            vertical_alignment = Alignment::CenterVertically,
                            content = move || Chosen(u.clone(), c),
                        );
                    }
                },
            );
        },
    );
}

/// What a button of the row shows: what is chosen.
#[kompozable]
fn Chosen(ui: MarkupUi, c: Choice) {
    let white = Color::White;
    match c {
        Choice::Pen if ui.erasing.get() => {
            VectorIcon(crate::ui::icons::CleaningServices(), None, tint = tint::GREY, modifier = Modifier.size(22.dp()));
            Text(string_resource(Res::string::pen_eraser()), color = white);
        }
        Choice::Pen => {
            let p = ui.pen.get();
            VectorIcon(pen_icon(p), None, tint = pen_tint(p), modifier = Modifier.size(22.dp()));
            Text(string_resource(pen_name(p)), color = white);
        }
        Choice::Shape => Text(string_resource(shape_name(ui.shape.get())), color = white),
        Choice::Color => Box(
            modifier = Modifier
                .size(24.dp())
                .clip(CircleShape)
                .background(Color::from_argb(ui.color.get()))
                .border(1.dp(), Color::White.copy(alpha = 0.5), Arc::new(CircleShape)),
        ),
        Choice::Width => {
            // (a dot as large as the line, and its number)
            let v = slider_of(ui.width.get());
            Box(modifier = Modifier.size(20.dp()), content_alignment = Alignment::Center, content = move || {
                Box(modifier = Modifier.size((4.0 + v * 16.0).dp()).clip(CircleShape).background(Color::White));
            });
            Text(format!("{:.0}", v * 100.0), color = white);
        }
        Choice::Opacity => {
            VectorIcon(crate::ui::icons::Opacity(), Some(string_resource(Res::string::markup_opacity())), tint = white, modifier = Modifier.size(22.dp()));
            Text(format!("{:.0}", ui.opacity.get() * 100.0), color = white);
        }
    }
}

/// A choice opened over the row.
#[kompozable]
fn Opened(ui: MarkupUi, c: Choice) {
    match c {
        Choice::Pen => {
            let u = ui.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for p in Pen::ALL {
                        let u2 = u.clone();
                        FilterChip(
                            selected = !u.erasing.get() && u.pen.get() == p,
                            on_click = move || {
                                u2.pen.set(p);
                                u2.erasing.set(false);
                            },
                            label = move || Text(string_resource(pen_name(p))),
                            leading_icon = Some(Rc::new(move || VectorIcon(pen_icon(p), None, tint = pen_tint(p), modifier = Modifier.size(18.dp())))),
                        );
                    }
                    let u2 = u.clone();
                    FilterChip(
                        selected = u.erasing.get(),
                        on_click = move || u2.erasing.set(true),
                        label = || Text(string_resource(Res::string::pen_eraser())),
                        leading_icon = Some(Rc::new(|| VectorIcon(crate::ui::icons::CleaningServices(), None, tint = tint::GREY, modifier = Modifier.size(18.dp())))),
                    );
                },
            );
        }
        Choice::Shape => {
            let shape = ui.shape.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for sh in Shape::ALL {
                        let s2 = shape.clone();
                        FilterChip(selected = shape.get() == sh, on_click = move || s2.set(sh), label = move || Text(string_resource(shape_name(sh))));
                    }
                },
            );
        }
        Choice::Color => {
            let color = ui.color.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(0.dp(), 2.dp()),
                horizontal_arrangement = Arrangement::spaced_by(10.dp()),
                content = move || {
                    for argb in COLORS {
                        let c = color.clone();
                        let on = color.get() == argb;
                        Box(
                            modifier = Modifier
                                .size(32.dp())
                                .clip(CircleShape)
                                .background(Color::from_argb(argb))
                                .border(if on { 3.dp() } else { 1.dp() }, if on { ACCENT } else { Color::White.copy(alpha = 0.3) }, Arc::new(CircleShape))
                                .clickable(on_click = move || c.set(argb)),
                        );
                    }
                },
            );
        }
        Choice::Width => {
            let w = ui.width.clone();
            SliderRow(string_resource(Res::string::markup_width()), slider_of(ui.width.get()), Rc::new(move |v| w.set(width_of(v))));
        }
        Choice::Opacity => {
            let o = ui.opacity.clone();
            SliderRow(string_resource(Res::string::markup_opacity()), ui.opacity.get(), Rc::new(move |v| o.set(v.max(0.05))));
        }
    }
}

#[cfg(test)]
mod row_tests {
    use super::*;

    #[test]
    fn tapping_a_choice_opens_it_and_tapping_it_again_closes_it() {
        assert_eq!(toggled(None, Choice::Color), Some(Choice::Color));
        assert_eq!(toggled(Some(Choice::Color), Choice::Width), Some(Choice::Width));
        assert_eq!(toggled(Some(Choice::Width), Choice::Width), None);
    }

    #[test]
    fn the_row_shows_only_what_the_pen_uses() {
        assert_eq!(choices(Pen::Pen, false), vec![Choice::Pen, Choice::Shape, Choice::Color, Choice::Width, Choice::Opacity]);
        assert_eq!(choices(Pen::Mosaic, false), vec![Choice::Pen, Choice::Shape, Choice::Width]);
        assert_eq!(choices(Pen::Pen, true), vec![Choice::Pen, Choice::Width]);
    }
}

#[kompozable]
fn SliderRow(name: String, value: f32, on_change: Rc<dyn Fn(f32)>) {
    Row(
        modifier = Modifier.fill_max_width(),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Text(name.clone(), color = Color::White, modifier = Modifier.width(88.dp()));
            let f = on_change.clone();
            ValueSlider(value, on_value_change = move |v: f32| f(v), value_range = 0.0..=1.0, modifier = Modifier.weight(1.0), label = crate::ui::slider::percent(),);
        },
    );
}
