//! The video editor's texts: drawn over the preview where and while they show (moved by a finger, the chosen one
//! picked by a tap), and the tools for the chosen one (its words, colour, size, plate, times).

use crate::Res;
use crate::ui::editor::crop::fitted;
use crate::ui::slider::ValueSlider;
use sergi_edit::video::{VideoEdit, VideoText};
use kompoz::prelude::*;
use kompoz::ui::input::{PointerInputChange, PointerInputScope};
use std::rc::Rc;
use std::sync::Arc;

/// The texts over a `w` × `h` picture (as shown: turned and cropped) fitted in the space the preview has, those
/// showing at `at` (ms of the edit); while `editing`, the chosen one always, ringed, and every one moved by a finger.
#[kompozable]
pub fn TextsOver(
    edit: VideoEdit,
    at: f32,
    chosen: MutableState<Option<usize>>,
    editing: bool,
    w: f32,
    h: f32,
    modifier: Modifier,
    change: Rc<dyn Fn(VideoEdit)>,
) {
    let size = remember(|| mutable_state_of((1.0f32, 1.0f32)));
    // (while a text is dragged: where it is, the edit changed once at the drag's end)
    let live = remember(|| mutable_state_of(None::<(usize, f32, f32)>));
    let density = LocalDensity.current();
    let resized = size.clone();
    let (bw, bh) = size.get();
    let (x0, y0, dw, dh) = fitted(w, h, bw, bh, 0.0);
    let pick = chosen.get();
    let shown: Vec<(usize, VideoText)> = edit
        .texts
        .iter()
        .enumerate()
        .filter(|(i, t)| (at >= t.from && at < t.to) || (editing && pick == Some(*i)))
        .map(|(i, t)| (i, t.clone()))
        .collect();
    Box(
        modifier = modifier.fill_max_size().on_size_changed(move |s: IntSize| resized.set((s.width as f32, s.height as f32))),
        content = move || {
            for (i, t) in shown.clone() {
                let (x, y) = match live.get() {
                    Some((j, x, y)) if j == i => (x, y),
                    _ => (t.x, t.y),
                };
                let (cx, cy) = ((x0 + x * dw).round() as i32, (y0 + y * dh).round() as i32);
                let style = TextStyle {
                    color: Color::from_argb(t.color),
                    font_size: (t.size * dh / density.density / density.font_scale).sp(),
                    font_weight: Some(if t.bold { FontWeight::Bold } else { FontWeight::Normal }),
                    background: t.plate.map_or(Color::Transparent, Color::from_argb),
                    text_align: TextAlign::Center,
                    ..TextStyle::Default
                };
                let ringed = editing && pick == Some(i);
                let (lv, lv2, lv3, e, c, ch) = (live.clone(), live.clone(), live.clone(), edit.clone(), change.clone(), chosen.clone());
                let drag = move |s: PointerInputScope| {
                    let (lv, lv2, lv3, e, c, ch) = (lv.clone(), lv2.clone(), lv3.clone(), e.clone(), c.clone(), ch.clone());
                    async move {
                        s.detect_drag_gestures(move |p: &PointerInputChange, d: Offset| {
                            p.consume();
                            if let Some((j, x, y)) = lv.get() {
                                lv.set(Some((j, (x + d.x / dw).clamp(0.0, 1.0), (y + d.y / dh).clamp(0.0, 1.0))));
                            }
                        })
                        .on_drag_start(move |_: Offset| {
                            ch.set(Some(i));
                            lv2.set(Some((i, e.texts[i].x, e.texts[i].y)));
                        })
                        .on_drag_end(move || {
                            if let Some((j, x, y)) = lv3.get() {
                                let mut n = e.clone();
                                n.texts[j].x = x;
                                n.texts[j].y = y;
                                lv3.set(None);
                                c(n);
                            }
                        })
                        .await
                    }
                };
                let tap = chosen.clone();
                // (a point at the text's centre, the text laid round it)
                Box(
                    modifier = Modifier
                        .offset_px(move |_: &Density| IntOffset::new(cx, cy))
                        .size(0.dp())
                        .wrap_content_size_with(Alignment::Center, true),
                    content = move || {
                        let m = Modifier.border(if ringed { 1.dp() } else { 0.dp() }, if ringed { Color::White } else { Color::Transparent }, Arc::new(RectangleShape));
                        let m = if editing { m.pointer_input(i as i32, drag.clone()).clickable(on_click = { let tap = tap.clone(); move || tap.set(Some(i)) }) } else { m };
                        Text(t.text.clone(), style = style.clone(), modifier = m.padding_hv(4.dp(), 0.dp()));
                    },
                );
            }
        },
    );
}

/// The chosen text's words, colour and size, above the editor's tiles.
#[kompozable]
pub fn TextTools(edit: VideoEdit, i: usize, change: Rc<dyn Fn(VideoEdit)>) {
    let Some(t) = edit.texts.get(i).cloned() else { return };
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 4.dp()),
        vertical_arrangement = Arrangement::spaced_by(8.dp()),
        content = move || {
            let (e, c) = (edit.clone(), change.clone());
            crate::ui::field::Field(
                t.text.clone(),
                Rc::new(move |v: String| {
                    let mut n = e.clone();
                    n.texts[i].text = v;
                    c(n);
                }),
                crate::ui::field::Around { placeholder: Some(string_resource(Res::string::layer_text_hint())), ..Default::default() },
                true,
                modifier = Modifier.fill_max_width(),
            );
            let (e, c) = (edit.clone(), change.clone());
            crate::ui::editor::layers::ColorRow(
                t.color,
                Rc::new(move |color: u32| {
                    let mut n = e.clone();
                    n.texts[i].color = color;
                    c(n);
                }),
            );
            let (e, c) = (edit.clone(), change.clone());
            let live = remember_keyed((i, t.size.to_bits()), || mutable_state_of(t.size));
            let (l1, l2) = (live.clone(), live.clone());
            ValueSlider(
                live.get(),
                on_value_change = move |v| l1.set(v),
                value_range = 0.03..=0.25,
                on_value_change_finished = Some(Rc::new(move || {
                    let mut n = e.clone();
                    n.texts[i].size = l2.get();
                    c(n);
                })),
            );
        },
    );
}
