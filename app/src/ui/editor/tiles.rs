//! The editor's look: its tools as pills (a coloured icon and its name) and its sections as a
//! strip of names, the chosen one in a pill of the accent colour.

use kompoz::prelude::*;
use std::rc::Rc;

/// The editor's accent (the chosen section's pill, a chosen tile's ring).
pub const ACCENT: Color = Color::from_argb(0xFFFFC233);
/// A tile's box.
const TILE: Color = Color::from_argb(0xFF262A27);
const TILE_ON: Color = Color::from_argb(0xFF3A3F3B);

/// The tools' icon colours (each tool its own, as a palette of them).
pub mod tint {
    use kompoz::prelude::Color;
    pub const CYAN: Color = Color::from_argb(0xFF4DD0E1);
    pub const GREEN: Color = Color::from_argb(0xFF66D19E);
    pub const RED: Color = Color::from_argb(0xFFFF7A7A);
    pub const TEAL: Color = Color::from_argb(0xFF4FC3A1);
    pub const ORANGE: Color = Color::from_argb(0xFFFFA94D);
    pub const PURPLE: Color = Color::from_argb(0xFFB388FF);
    pub const PINK: Color = Color::from_argb(0xFFFF7EB3);
    pub const YELLOW: Color = Color::from_argb(0xFFFFD54F);
    pub const BLUE: Color = Color::from_argb(0xFF7AB8FF);
    pub const GREY: Color = Color::from_argb(0xFFB0B5B1);
}

/// A tool as a small pill: its icon (in `color`) and its name on one line; `selected` a ring of the accent, `enabled`
/// false dimmed, `marked` (in use) a dot after its name, `icon_turn` its icon turned (degrees). (A pill, not a tile
/// with its name under it: the editor's rows stay low, so the photo has the room.)
#[kompozable]
pub fn ToolTile(
    icon: ImageVector,
    label: String,
    color: Color,
    on_click: Rc<dyn Fn()>,
    #[default(false)] selected: bool,
    #[default(true)] enabled: bool,
    #[default(false)] marked: bool,
    #[default(0.0)] icon_turn: f32,
) {
    let shape = RoundedCornerShape(50.dp());
    let mut b = Modifier.height(40.dp()).clip(shape.clone()).background(if selected { TILE_ON } else { TILE });
    if selected {
        b = b.border(2.dp(), ACCENT, std::sync::Arc::new(shape.clone()));
    }
    let alpha = if enabled { 1.0 } else { 0.4 };
    Row(
        modifier = b.clickable(enabled = enabled, on_click = move || on_click()).padding_hv(14.dp(), 0.dp()),
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            VectorIcon(icon.clone(), None, tint = color.copy(alpha = alpha), modifier = Modifier.size(20.dp()).rotate(icon_turn));
            Text(label.clone(), color = Color::White.copy(alpha = alpha), style = MaterialTheme::typography().label_large, max_lines = 1, soft_wrap = false);
            // (a tool in use: a dot after its name)
            if marked {
                Box(modifier = Modifier.size(6.dp()).clip(CircleShape).background(ACCENT));
            }
        },
    );
}

/// The sections: their names in a row, the chosen one in an accent pill.
#[kompozable]
pub fn SectionStrip(names: Vec<String>, chosen: usize, on_choose: Rc<dyn Fn(usize)>) {
    // (sideways scrolling where they don't all fit)
    Row(
        modifier = Modifier
            .fill_max_width()
            .window_insets_padding(WindowInsets::navigation_bars())
            .horizontal_scroll(&remember_scroll_state())
            .padding_hv(8.dp(), 10.dp()),
        horizontal_arrangement = Arrangement::spaced_by(4.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            for (i, name) in names.iter().enumerate() {
                let on_choose = on_choose.clone();
                let on = i == chosen;
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(50.dp()))
                        .background(if on { ACCENT } else { Color::Transparent })
                        .clickable(on_click = move || on_choose(i))
                        .padding_hv(18.dp(), 8.dp()),
                    content = {
                        let name = name.clone();
                        move || {
                            Text(
                                name.clone(),
                                color = if on { Color::Black } else { Color::White.copy(alpha = 0.75) },
                                style = MaterialTheme::typography().title_medium,
                                max_lines = 1,
                                soft_wrap = false,
                            )
                        }
                    },
                );
            }
        },
    );
}

/// Tiles in a row: in the middle where they fit, else scrolling sideways.
#[kompozable]
pub fn TileRow(content: Rc<dyn Fn(&mut LazyListScope)>) {
    LazyRow(
        modifier = Modifier.fill_max_width(),
        horizontal_arrangement = Arrangement::spaced_by_aligned(8.dp(), Alignment::CenterHorizontally),
        content_padding = PaddingValues::new(16.dp(), 0.dp(), 16.dp(), 0.dp()),
        content = move |this: &mut LazyListScope| content(this),
    );
}

/// A button of a row of choices (as the drawing tab's): what is chosen inside it, ringed while its choices are open.
#[kompozable]
pub fn ChoicePill(on: bool, on_click: Rc<dyn Fn()>, content: Rc<dyn Fn()>) {
    let shape = RoundedCornerShape(50.dp());
    Row(
        modifier = Modifier
            .height(40.dp())
            .clip(shape.clone())
            .background(if on { ACCENT.copy(alpha = 0.25) } else { TILE })
            .border(if on { 2.dp() } else { 0.dp() }, if on { ACCENT } else { Color::Transparent }, std::sync::Arc::new(shape))
            .clickable(on_click = move || on_click())
            .padding_hv(14.dp(), 0.dp()),
        horizontal_arrangement = Arrangement::spaced_by(8.dp()),
        vertical_alignment = Alignment::CenterVertically,
        content = move || content(),
    );
}

/// The choices a [`ChoicePill`] opened, over its row, with a chevron that closes them.
#[kompozable]
pub fn OpenedRow(close: Rc<dyn Fn()>, content: Rc<dyn Fn()>) {
    Row(
        modifier = Modifier.fill_max_width(),
        vertical_alignment = Alignment::CenterVertically,
        content = move || {
            let content = content.clone();
            Box(modifier = Modifier.weight(1.0), content = move || content());
            let close = close.clone();
            IconButton(
                on_click = move || close(),
                content = || {
                    crate::ui::tip::TipIcon(
                        crate::ui::icons::KeyboardArrowRight(),
                        Some(string_resource(crate::Res::string::markup_close())),
                        tint = Color::White,
                        modifier = Modifier.rotate(90.0),
                    )
                },
            );
        },
    );
}
