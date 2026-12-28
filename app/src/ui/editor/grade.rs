//! The Adjust tab's two bigger tools: tone curves (points dragged on a graph) and hue, saturation and lightness for each
//! colour.

use super::tiles::ACCENT;
use crate::Res;
use crate::ui::slider::ValueSlider;
use sergi_edit::grade::HUES;
use sergi_edit::{EditStack, History};
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;
use kompoz::ui::input::{PointerEventType, PointerInputScope};
use std::rc::Rc;
use std::sync::Arc;

fn live(history: &MutableState<History>, f: impl FnOnce(&mut EditStack)) {
    let mut h = history.get();
    let mut s = h.shown().clone();
    f(&mut s);
    h.set_live(s);
    history.set(h);
}

fn commit(history: &MutableState<History>) {
    let mut h = history.get();
    h.commit_live();
    history.set(h);
}

const INKS: [Color; 4] =
    [Color::White, Color::from_argb(0xFFFF6B6B), Color::from_argb(0xFF66D19E), Color::from_argb(0xFF7AB8FF)];

#[kompozable]
pub fn CurvePanel(history: MutableState<History>) {
    let channel = remember(|| mutable_state_of(0usize));
    let c = channel.get();
    let curve = history.get().shown().curves.0[c].clone();
    let changed = !curve.is_identity() || curve.0.len() > 2;
    let pad = LocalDensity.current().to_px(12.dp());
    Column(
        modifier = Modifier.fill_max_width(),
        vertical_arrangement = Arrangement::spaced_by(4.dp()),
        content = move || {
            let (ch, h) = (channel.clone(), history.clone());
            Row(
                modifier = Modifier.fill_max_width().horizontal_scroll(&remember_scroll_state()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                vertical_alignment = Alignment::CenterVertically,
                content = move || {
                    let names = [Res::string::curve_all(), Res::string::curve_red(), Res::string::curve_green(), Res::string::curve_blue()];
                    for (i, name) in names.into_iter().enumerate() {
                        let c2 = ch.clone();
                        FilterChip(selected = ch.get() == i, on_click = move || c2.set(i), label = move || Text(string_resource(name.clone()), color = INKS[i]));
                    }
                    let h = h.clone();
                    IconButton(
                        on_click = move || {
                            live(&h, |s| s.curves.0[c] = Default::default());
                            commit(&h);
                        },
                        enabled = changed,
                        content = move || {
                            let tint = Color::White.copy(alpha = if changed { 1.0 } else { 0.3 });
                            crate::ui::tip::TipIcon(crate::ui::icons::Restore(), Some(string_resource(Res::string::reset())), tint = tint)
                        },
                    );
                },
            );
            let hist = history.clone();
            let gesture = move |scope: PointerInputScope| {
                let hist = hist.clone();
                async move {
                    scope
                        .await_each_gesture(move |s| {
                            let hist = hist.clone();
                            async move {
                                let down = s.await_pointer_event().await;
                                if down.r#type != PointerEventType::Press {
                                    return;
                                }
                                let Some(first) = down.changes.first() else { return };
                                first.consume();
                                let size = s.size();
                                let (w, h) = ((size.width as f32 - 2.0 * pad).max(1.0), (size.height as f32 - 2.0 * pad).max(1.0));
                                let at = |p: Offset| ((p.x - pad) / w, 1.0 - (p.y - pad) / h);
                                let before = hist.get().shown().curves.0[c].clone();
                                let (x, y) = at(first.position);
                                // the point under the finger, else a new one on the curve there
                                let near = (0..before.0.len())
                                    .map(|i| (i, ((before.0[i].0 - x) * w).hypot((before.0[i].1 - y) * h)))
                                    .filter(|(_, d)| *d < pad * 2.0)
                                    .min_by(|a, b| a.1.total_cmp(&b.1));
                                let mut curve = before.clone();
                                let i = match near {
                                    Some((i, _)) => i,
                                    None => curve.add(x.clamp(0.0, 1.0)),
                                };
                                live(&hist, |s| s.curves.0[c] = curve.clone());
                                loop {
                                    let e = s.await_pointer_event().await;
                                    let Some(p) = e.changes.first() else { break };
                                    match e.r#type {
                                        PointerEventType::Move => {
                                            p.consume();
                                            let (x, y) = at(p.position);
                                            let mut now = curve.clone();
                                            // (well above or below the graph: taken away)
                                            if (-0.25..=1.25).contains(&y) { now.move_to(i, x, y) } else { now.remove(i) }
                                            live(&hist, |s| s.curves.0[c] = now);
                                        }
                                        PointerEventType::Release => break,
                                        _ if !p.pressed => break,
                                        _ => {}
                                    }
                                }
                                commit(&hist);
                            }
                        })
                        .await;
                }
            };
            let drawn = curve.clone();
            Canvas(
                modifier = Modifier
                    .fill_max_width()
                    .height(170.dp())
                    .clip(RoundedCornerShape(12.dp()))
                    .background(Color::from_argb(0xFF1C1F1D))
                    .pointer_input(c as i32, gesture),
                on_draw = move |s: &mut DrawScope| {
                    let (w, h) = (s.size().width - 2.0 * pad, s.size().height - 2.0 * pad);
                    let at = |x: f32, y: f32| Offset::new(pad + x * w, pad + (1.0 - y) * h);
                    let faint = Color::White.copy(alpha = 0.15);
                    for i in 0..=4 {
                        let k = i as f32 / 4.0;
                        named_args!(s.draw_line(faint, at(k, 0.0), at(k, 1.0), stroke_width = 1.0));
                        named_args!(s.draw_line(faint, at(0.0, k), at(1.0, k), stroke_width = 1.0));
                    }
                    named_args!(s.draw_line(faint, at(0.0, 0.0), at(1.0, 1.0), stroke_width = 2.0));
                    for i in 0..96 {
                        let (a, b) = (i as f32 / 96.0, (i + 1) as f32 / 96.0);
                        named_args!(s.draw_line(INKS[c], at(a, drawn.at(a)), at(b, drawn.at(b)), stroke_width = pad / 5.0, cap = StrokeCap::Round));
                    }
                    for (x, y) in &drawn.0 {
                        named_args!(s.draw_circle(ACCENT, radius = pad / 2.0, center = at(*x, *y)));
                    }
                },
            );
            Text(
                string_resource(Res::string::curve_hint()),
                color = Color::White.copy(alpha = 0.6),
                style = MaterialTheme::typography().label_small,
                modifier = Modifier.padding_sides(bottom = 4.dp()),
            );
        },
    );
}

/// What each of [`HUES`] looks like.
const SWATCHES: [u32; 8] = [0xFFE5484D, 0xFFF08C2E, 0xFFF2D13A, 0xFF4CBF5B, 0xFF3CC8C8, 0xFF3D7BF0, 0xFF8A55E6, 0xFFE04FC0];

#[kompozable]
pub fn HslPanel(history: MutableState<History>) {
    let chosen = remember(|| mutable_state_of(0usize));
    let c = chosen.get();
    let hsl = history.get().shown().hsl;
    Column(
        modifier = Modifier.fill_max_width(),
        content = move || {
            let chosen = chosen.clone();
            Row(
                modifier = Modifier.fill_max_width().padding_hv(0.dp(), 4.dp()),
                horizontal_arrangement = Arrangement::SpaceBetween,
                content = move || {
                    for i in 0..HUES.len() {
                        let (on, ch) = (c == i, chosen.clone());
                        let used = hsl.0[i] != [0.0; 3];
                        Box(
                            modifier = Modifier
                                .size(32.dp())
                                .clip(CircleShape)
                                .background(Color::from_argb(SWATCHES[i]))
                                .border(if on { 3.dp() } else { 0.dp() }, if on { Color::White } else { Color::Transparent }, Arc::new(CircleShape))
                                .clickable(on_click = move || ch.set(i)),
                            content_alignment = Alignment::Center,
                            content = move || {
                                if used {
                                    Box(modifier = Modifier.size(8.dp()).clip(CircleShape).background(Color::Black));
                                }
                            },
                        );
                    }
                },
            );
            let names = [Res::string::hsl_hue(), Res::string::hsl_saturation(), Res::string::hsl_lightness()];
            for (k, name) in names.into_iter().enumerate() {
                let h = history.clone();
                Row(
                    modifier = Modifier.fill_max_width(),
                    vertical_alignment = Alignment::CenterVertically,
                    content = move || {
                        let (h1, h2) = (h.clone(), h.clone());
                        Text(string_resource(name.clone()), color = Color::White, modifier = Modifier.width(108.dp()));
                        ValueSlider(
                            hsl.0[c][k],
                            on_value_change = move |v: f32| live(&h1, |s| s.hsl.0[c][k] = if v.abs() < 0.02 { 0.0 } else { v }),
                            value_range = -1.0..=1.0,
                            modifier = Modifier.weight(1.0),
                            label = crate::ui::slider::percent(),
                            on_value_change_finished = Some(Rc::new(move || commit(&h2)) as Rc<dyn Fn()>),
                        );
                    },
                );
            }
        },
    );
}
