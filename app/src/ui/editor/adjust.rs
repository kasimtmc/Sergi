//! The Adjust tab: light, colours, details; each one's tools in a row, one slider for the chosen one (its drag shown
//! live, one undo step), or the curves' and the colours' own panels (`grade.rs`).

use crate::Res;
use sergi_edit::{History, Tool};
use kompoz::prelude::*;
use crate::ui::slider::ValueSlider;

pub(crate) fn icon(t: Tool) -> ImageVector {
    match t {
        Tool::Exposure => crate::ui::icons::Exposure(),
        Tool::Contrast => crate::ui::icons::Contrast(),
        Tool::Highlights => crate::ui::icons::WbSunny(),
        Tool::Shadows => crate::ui::icons::Gradient(),
        Tool::Temperature => crate::ui::icons::Thermostat(),
        Tool::Tint => crate::ui::icons::InvertColors(),
        Tool::Saturation => crate::ui::icons::Opacity(),
        Tool::Sharpness => crate::ui::icons::Details(),
        Tool::Vignette => crate::ui::icons::Vignette(),
        Tool::Brightness => crate::ui::icons::Brightness6(),
        Tool::Lightness => crate::ui::icons::LightMode(),
        Tool::Whites => crate::ui::icons::BrightnessHigh(),
        Tool::Blacks => crate::ui::icons::DarkMode(),
        Tool::Vibrance => crate::ui::icons::AutoAwesome(),
        Tool::Posterize => crate::ui::icons::FilterNone(),
        Tool::Fade => crate::ui::icons::Cloud(),
        Tool::Clarity => crate::ui::icons::Diamond(),
        Tool::Grain => crate::ui::icons::Grain(),
        Tool::Denoise => crate::ui::icons::Deblur(),
        Tool::Sketch => crate::ui::icons::Draw(),
        Tool::Dispersion => crate::ui::icons::Looks(),
        Tool::Noise => crate::ui::icons::Texture(),
    }
}

pub(crate) fn label(t: Tool) -> StringResource {
    match t {
        Tool::Exposure => Res::string::tool_exposure(),
        Tool::Contrast => Res::string::tool_contrast(),
        Tool::Highlights => Res::string::tool_highlights(),
        Tool::Shadows => Res::string::tool_shadows(),
        Tool::Temperature => Res::string::tool_temperature(),
        Tool::Tint => Res::string::tool_tint(),
        Tool::Saturation => Res::string::tool_saturation(),
        Tool::Sharpness => Res::string::tool_sharpness(),
        Tool::Vignette => Res::string::tool_vignette(),
        Tool::Brightness => Res::string::tool_brightness(),
        Tool::Lightness => Res::string::tool_lightness(),
        Tool::Whites => Res::string::tool_whites(),
        Tool::Blacks => Res::string::tool_blacks(),
        Tool::Vibrance => Res::string::tool_vibrance(),
        Tool::Posterize => Res::string::tool_posterize(),
        Tool::Fade => Res::string::tool_fade(),
        Tool::Clarity => Res::string::tool_clarity(),
        Tool::Grain => Res::string::tool_grain(),
        Tool::Denoise => Res::string::tool_denoise(),
        Tool::Sketch => Res::string::tool_sketch(),
        Tool::Dispersion => Res::string::tool_dispersion(),
        Tool::Noise => Res::string::tool_noise(),
    }
}

/// What can be chosen in the tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Tool(Tool),
    Curve,
    Hsl,
}

/// A section's tools.
fn picks(section: usize) -> Vec<Pick> {
    match section {
        0 => Tool::TONE.map(Pick::Tool).to_vec(),
        1 => {
            let mut v = Tool::COLOR.map(Pick::Tool).to_vec();
            v.insert(2, Pick::Curve);
            v.insert(3, Pick::Hsl);
            v
        }
        _ => Tool::DETAIL.map(Pick::Tool).to_vec(),
    }
}

#[kompozable]
pub fn AdjustTools(history: MutableState<History>) {
    let section = remember(|| mutable_state_of(0usize));
    let pick = remember(|| mutable_state_of(Pick::Tool(Tool::Exposure)));
    Column(
        modifier = Modifier.fill_max_width().padding_hv(16.dp(), 8.dp()),
        content = move || {
            match pick.get() {
                Pick::Tool(t) => ToolSlider(history.clone(), t),
                Pick::Curve => super::grade::CurvePanel(history.clone()),
                Pick::Hsl => super::grade::HslPanel(history.clone()),
            }
            let (sec, p) = (section.clone(), pick.clone());
            Row(
                modifier = Modifier.fill_max_width().padding_sides(bottom = 8.dp()),
                horizontal_arrangement = Arrangement::spaced_by(8.dp()),
                content = move || {
                    let names = [Res::string::adjust_light(), Res::string::adjust_colors(), Res::string::adjust_details()];
                    for (i, name) in names.into_iter().enumerate() {
                        let (s2, p) = (sec.clone(), p.clone());
                        FilterChip(
                            selected = sec.get() == i,
                            on_click = move || {
                                s2.set(i);
                                p.set(picks(i)[0]);
                            },
                            label = move || Text(string_resource(name.clone())),
                        );
                    }
                },
            );
            let (pick, history, now) = (pick.clone(), history.clone(), section.get());
            // (each section's row starts at its first tool)
            key(&now, || {
                let (pick, history) = (pick.clone(), history.clone());
                super::tiles::TileRow(std::rc::Rc::new(move |this: &mut LazyListScope| {
                    for x in picks(now) {
                        let (pick, history) = (pick.clone(), history.clone());
                        this.item(content = move || {
                            let h = history.get();
                            let s = h.shown();
                            let (icon, name, used) = match x {
                                Pick::Tool(t) => (icon(t), label(t), s.adjust.get(t) != 0.0),
                                Pick::Curve => (crate::ui::icons::ShowChart(), Res::string::tool_curve(), !s.curves.is_identity()),
                                Pick::Hsl => (crate::ui::icons::Palette(), Res::string::tool_hsl(), !s.hsl.is_identity()),
                            };
                            let p = pick.clone();
                            super::tiles::ToolTile(
                                icon,
                                string_resource(name),
                                Color::White,
                                std::rc::Rc::new(move || p.set(x)),
                                selected = pick.get() == x,
                                marked = used,
                            );
                        });
                    }
                }));
            });
        },
    );
}

#[kompozable]
fn ToolSlider(history: MutableState<History>, t: Tool) {
    let value = history.get().shown().adjust.get(t);
    let (h1, h2) = (history.clone(), history.clone());
    // (one line: the name, the slider with its value on its thumb)
    Row(
        modifier = Modifier.fill_max_width(),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            Text(string_resource(label(t)), color = Color::White, modifier = Modifier.width(88.dp()), max_lines = 1);
            let (h1, h2) = (h1.clone(), h2.clone());
            let shown: crate::ui::slider::Label =
                if t.one_way() { std::rc::Rc::new(|v: f32| format!("{:.0}", v * 100.0)) } else { std::rc::Rc::new(|v: f32| format!("{:+.0}", v * 100.0)) };
            ValueSlider(
        value,
        on_value_change = move |v| {
            let mut h = h1.get();
            let mut s = h.shown().clone();
            s.adjust = s.adjust.with(t, v);
            h.set_live(s);
            h1.set(h);
        },
        value_range = if t.one_way() { 0.0..=1.0 } else { -1.0..=1.0 },
        on_value_change_finished = Some(std::rc::Rc::new(move || {
            let mut h = h2.get();
            h.commit_live();
            h2.set(h);
        })),
        modifier = Modifier.weight(1.0),
        label = Some(shown),
    );
        },
    );
}
