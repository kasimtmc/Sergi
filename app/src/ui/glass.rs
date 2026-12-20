//! Frosted glass by the theme: what passes under a menu, a sheet, a card or the settings is blurred, under a veil
//! of the theme's surface (dark on a dark theme, light on a light one), its content sharp over it. The editors keep
//! dark glass whatever the theme, as they are dark.

use kompoz::prelude::*;
use std::rc::Rc;
use kompoz::ui::draw::BlurType;
use kompoz::ui::draw::modifiers::BlurredEdgeTreatment;

/// What the glass is over, so how much it veils.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// A menu or a sheet: a few rows, the blur showing through.
    Panel,
    /// A whole screen of text over the grid (the settings): more veil, so the text reads over any photo.
    Screen,
    /// The viewer's bars over the photo: a light veil, the photo still seen through it.
    Bar,
}

/// The veil over the blur: the theme's surface, its colour kept, its alpha by the theme and the pane (a light veil
/// needs more of it to keep dark text readable over a bright photo).
pub fn veil(surface: Color, pane: Pane) -> Color {
    let dark = surface.luminance() < 0.5;
    let alpha = match (pane, dark) {
        (Pane::Panel, true) => 0.55,
        (Pane::Panel, false) => 0.62,
        (Pane::Screen, true) => 0.68,
        (Pane::Screen, false) => 0.75,
        (Pane::Bar, true) => 0.35,
        (Pane::Bar, false) => 0.45,
    };
    Color::new_in(surface.red(), surface.green(), surface.blue(), alpha, surface.color_space())
}

/// How much a pane blurs what is under it.
pub fn radius(pane: Pane) -> Dp {
    match pane {
        Pane::Panel => 24.dp(),
        Pane::Screen => 32.dp(),
        Pane::Bar => 16.dp(),
    }
}

/// A menu's corners.
pub const MENU_CORNER: f32 = 16.0;
/// A sheet's top corners (Material's).
pub const SHEET_CORNER: f32 = 28.0;

/// The editors' own dark surface: they are dark whatever the theme, their sheets' content drawn white.
pub const EDITOR_SURFACE: Color = Color::from_argb(0xFF161816);

fn frosted(modifier: Modifier, shape: impl Shape + Clone + 'static, pane: Pane) -> Modifier {
    frosted_on(modifier, shape, pane, MaterialTheme::color_scheme().surface)
}

fn frosted_on(modifier: Modifier, shape: impl Shape + Clone + 'static, pane: Pane, surface: Color) -> Modifier {
    modifier
        .clip(shape.clone())
        .blur_spec_with(BlurRadiusSpec::uniform(radius(pane)), BlurredEdgeTreatment(shape), 1.0, BlurType::Morph)
        .background(veil(surface, pane))
}

/// A card's glass (the albums' shortcuts, the devices and More rows), rounded by `corner`.
pub fn card(modifier: Modifier, corner: Dp) -> Modifier {
    frosted(modifier, RoundedCornerShape(corner), Pane::Panel)
}

/// A dropdown menu's glass: give it with `container_color = Color::Transparent` and no elevation.
#[kompozable]
pub fn menu() -> Modifier {
    frosted(Modifier, RoundedCornerShape(MENU_CORNER.dp()), Pane::Panel)
}

/// A dialog's corners (Material's).
pub const DIALOG_CORNER: f32 = 28.0;

/// An alert dialog's glass: give it with `container_color = Color::Transparent` and no elevation.
#[kompozable]
pub fn dialog() -> Modifier {
    frosted(Modifier, RoundedCornerShape(DIALOG_CORNER.dp()), Pane::Panel)
}

/// A bottom sheet's shape: its top corners round.
pub fn sheet_shape() -> RoundedCornerShape {
    let (round, square) = (|| CornerSize::dp(SHEET_CORNER.dp()), || CornerSize::dp(0.dp()));
    RoundedCornerShape { top_start: round(), top_end: round(), bottom_end: square(), bottom_start: square() }
}

/// A modal bottom sheet of glass. The glass is inside the sheet, under its handle and content, so it moves with
/// the sheet as it slides and is dragged (the sheet's own modifier stays where the sheet starts); it reaches down
/// behind the navigation bar, the content kept above it. Over an editor (`editor`) the glass is dark whatever the
/// theme and the content drawn white, as the editors are.
#[kompozable]
pub fn GlassSheet(
    on_dismiss_request: Rc<dyn Fn()>,
    #[default(None)] sheet_state: Option<SheetState>,
    #[default(false)] editor: bool,
    content: impl Fn() + 'static,
) {
    let surface = if editor { EDITOR_SURFACE } else { MaterialTheme::color_scheme().surface };
    let content = Rc::new(content);
    ModalBottomSheet(
        on_dismiss_request = move || on_dismiss_request(),
        sheet_state = sheet_state,
        container_color = Color::Transparent,
        content_color = if editor { Some(Color::White) } else { None },
        tonal_elevation = 0.dp(),
        drag_handle = None,
        content_window_insets = || WindowInsets(),
        content = move || {
            let content = content.clone();
            Column(
                modifier = frosted_on(Modifier.fill_max_width(), sheet_shape(), Pane::Panel, surface),
                horizontal_alignment = Alignment::CenterHorizontally,
                content = move || {
                    BottomSheetDefaults.DragHandle();
                    let content = content.clone();
                    Column(
                        modifier = Modifier.fill_max_width().window_insets_padding(WindowInsets::navigation_bars()),
                        content = move || content(),
                    );
                },
            );
        },
    );
}

/// The viewer's bars: the photo under them lightly blurred, under the theme's veil.
#[kompozable]
pub fn bar() -> Modifier {
    let surface = MaterialTheme::color_scheme().surface;
    Modifier.blur_spec(BlurRadiusSpec::uniform(radius(Pane::Bar)), blur_type = BlurType::Morph).background(veil(surface, Pane::Bar))
}

/// A whole screen of glass over what is under it (the settings over the grid).
#[kompozable]
pub fn screen() -> Modifier {
    frosted(Modifier, RectangleShape, Pane::Screen)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Color = Color::from_argb(0xFF1A1C1A);
    const LIGHT: Color = Color::from_argb(0xFFF8FAF6);

    #[test]
    fn a_dark_theme_gets_dark_glass_and_a_light_one_light_glass() {
        for pane in [Pane::Panel, Pane::Screen] {
            let (d, l) = (veil(DARK, pane), veil(LIGHT, pane));
            assert_eq!((d.red(), d.green(), d.blue()), (DARK.red(), DARK.green(), DARK.blue()));
            assert_eq!((l.red(), l.green(), l.blue()), (LIGHT.red(), LIGHT.green(), LIGHT.blue()));
            assert!(d.luminance() < 0.5 && l.luminance() > 0.5);
            // (see-through: the blur shows)
            assert!(d.alpha() < 1.0 && l.alpha() < 1.0);
        }
    }

    #[test]
    fn a_light_veil_is_thicker_and_a_screen_thicker_than_a_panel() {
        assert!(veil(LIGHT, Pane::Panel).alpha() > veil(DARK, Pane::Panel).alpha());
        assert!(veil(LIGHT, Pane::Screen).alpha() > veil(DARK, Pane::Screen).alpha());
        assert!(veil(DARK, Pane::Screen).alpha() > veil(DARK, Pane::Panel).alpha());
        assert!(veil(LIGHT, Pane::Screen).alpha() > veil(LIGHT, Pane::Panel).alpha());
        assert!(radius(Pane::Screen) > radius(Pane::Panel));
    }

    #[test]
    fn the_viewers_bars_are_the_lightest_glass_by_the_theme() {
        let (d, l) = (veil(DARK, Pane::Bar), veil(LIGHT, Pane::Bar));
        assert!(d.luminance() < 0.5 && l.luminance() > 0.5);
        assert!(l.alpha() > d.alpha());
        assert!(d.alpha() < veil(DARK, Pane::Panel).alpha() && l.alpha() < veil(LIGHT, Pane::Panel).alpha());
        assert!(radius(Pane::Bar) < radius(Pane::Panel));
    }

    #[test]
    fn a_sheet_is_round_only_at_its_top() {
        let s = sheet_shape();
        assert_eq!((s.top_start, s.top_end), (CornerSize::dp(SHEET_CORNER.dp()), CornerSize::dp(SHEET_CORNER.dp())));
        assert_eq!((s.bottom_start, s.bottom_end), (CornerSize::dp(0.dp()), CornerSize::dp(0.dp())));
    }
}
