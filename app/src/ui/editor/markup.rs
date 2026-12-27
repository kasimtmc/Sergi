//! The editor's drawing tab: a finger draws a stroke over the picture (the preview shows it as it goes: the same
//! drawing as saving), each stroke one undo step; the eraser takes away the strokes it touches. Under it: the
//! pens, the shapes, the colours and the line's size.

use super::tiles::{ACCENT, TileRow, ToolTile, tint};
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

#[kompozable]
pub fn MarkupTools(ui: MarkupUi) {
    let (pen, erasing) = (ui.pen.get(), ui.erasing.get());
    Column(
        modifier = Modifier.fill_max_width().padding_hv(0.dp(), 8.dp()),
        vertical_arrangement = Arrangement::spaced_by(6.dp()),
        content = move || {
            let u = ui.clone();
            Box(
                modifier = Modifier.padding_hv(12.dp(), 0.dp()),
                content = move || {
                    let u = u.clone();
                    TileRow(Rc::new(move |row: &mut LazyListScope| {
                        for p in Pen::ALL {
                            let u = u.clone();
                            row.item(content = move || {
                                let u2 = u.clone();
                                ToolTile(
                                    pen_icon(p),
                                    string_resource(pen_name(p)),
                                    pen_tint(p),
                                    Rc::new(move || {
                                        u2.pen.set(p);
                                        u2.erasing.set(false);
                                    }),
                                    selected = !u.erasing.get() && u.pen.get() == p,
                                );
                            });
                        }
                        let u = u.clone();
                        row.item(content = move || {
                            let u2 = u.clone();
                            ToolTile(
                                crate::ui::icons::CleaningServices(),
                                string_resource(Res::string::pen_eraser()),
                                tint::GREY,
                                Rc::new(move || u2.erasing.set(true)),
                                selected = u.erasing.get(),
                            );
                        });
                    }));
                },
            );
            if erasing {
                return;
            }
            // the shapes
            let shape = ui.shape.clone();
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(12.dp(), 0.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    for sh in Shape::ALL {
                        let s2 = shape.clone();
                        FilterChip(selected = shape.get() == sh, on_click = move || s2.set(sh), label = move || Text(string_resource(shape_name(sh))));
                    }
                },
            );
            // the colours (a mosaic and a blur have none)
            if !pen.hides() {
                let color = ui.color.clone();
                Row(
                    modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()).padding_hv(12.dp(), 2.dp()),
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
            let (width, opacity) = (ui.width.clone(), ui.opacity.clone());
            Column(
                modifier = Modifier.fill_max_width().padding_hv(16.dp(), 0.dp()),
                content = move || {
                    let w = width.clone();
                    SliderRow(string_resource(Res::string::markup_width()), slider_of(width.get()), Rc::new(move |v| w.set(width_of(v))));
                    if !pen.hides() {
                        let o = opacity.clone();
                        SliderRow(string_resource(Res::string::markup_opacity()), opacity.get(), Rc::new(move |v| o.set(v.max(0.05))));
                    }
                },
            );
        },
    );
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
