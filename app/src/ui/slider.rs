//! Sergi's slider (KompozR's `StateSlider` with a look of its own): a thin line up to the value over a row of
//! dots, a round thumb; or, where the value isn't written elsewhere, a pill-shaped thumb with the value on it.

use crate::ui::editor::tiles::ACCENT;
use kompoz::prelude::*;
use kompoz::ui::draw::DrawScope;
use std::ops::RangeInclusive;
use std::rc::Rc;

/// What the value is written as on a thumb.
pub type Label = Rc<dyn Fn(f32) -> String>;

/// The value as a percentage of its range's end (0.4 → "40").
pub fn percent() -> Option<Label> {
    Some(Rc::new(|v: f32| format!("{:.0}", v * 100.0)))
}

const DOTS: i32 = 11;
const INK: Color = Color::from_argb(0xFF24261F);

#[kompozable]
#[allow(clippy::too_many_arguments)]
pub fn ValueSlider(
    value: f32,
    on_value_change: impl Fn(f32) + 'static,
    #[default(Modifier)] modifier: Modifier,
    #[default(0.0..=1.0)] value_range: RangeInclusive<f32>,
    #[default(0)] steps: i32,
    #[default(None)] on_value_change_finished: Option<Rc<dyn Fn()>>,
    // the value written on the thumb (none: a round thumb, the value shown elsewhere)
    #[default(None)] label: Option<Label>,
    // its colour (the editor's accent by default; the player's is its theme's)
    #[default(ACCENT)] color: Color,
    // a round thumb's size
    #[default(18.dp())] thumb: Dp,
) {
    let range = value_range.clone();
    let state = remember_keyed((steps, value_range), move || SliderState::new(value, steps, range));
    state.set_value(value);
    let thumb: Rc<dyn Fn(SliderState)> = Rc::new(move |st: SliderState| match &label {
        Some(l) => {
            let text = l(st.value());
            Box(
                modifier = Modifier.width(52.dp()).height(36.dp()).clip(RoundedCornerShape(18.dp())).background(color),
                content_alignment = Alignment::Center,
                content = move || Text(text.clone(), color = INK, style = MaterialTheme::typography().label_large),
            );
        }
        None => Box(modifier = Modifier.size(thumb).clip(CircleShape).background(color)),
    });
    let track: Rc<dyn Fn(SliderState)> = Rc::new(move |st: SliderState| {
        let fraction = st.coerced_value_as_fraction();
        let dots = if st.steps() > 0 { st.steps() + 2 } else { DOTS };
        Canvas(Modifier.fill_max_width().height(36.dp()), on_draw = move |s: &mut DrawScope| {
            let (w, h) = (s.size().width, s.size().height);
            let (cy, x) = (h / 2.0, fraction * w);
            let thick = 6.0 * s.density().density.max(1.0);
            named_args!(s.draw_round_rect(
                color,
                top_left = Offset::new(0.0, cy - thick / 2.0),
                size = Size::new(x.max(thick), thick),
                corner_radius = CornerRadius::new(thick / 2.0, thick / 2.0),
            ));
            let r = 1.6 * s.density().density.max(1.0);
            for i in 0..dots {
                let dx = i as f32 / (dots - 1) as f32 * w;
                let on = dx < x;
                let color = if on { INK.copy(alpha = 0.7) } else { Color::White.copy(alpha = 0.6) };
                named_args!(s.draw_circle(color, radius = r, center = Offset::new(dx, cy)));
            }
        });
    });
    StateSlider(
        state = state,
        on_value_change = on_value_change,
        modifier = modifier,
        on_value_change_finished = on_value_change_finished,
        thumb = Some(thumb),
        track = Some(track),
    );
}
