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

/// A right-click menu's corners: rounded as the Yurt line's surfaces (Raf's menus the same).
pub const CONTEXT_MENU_CORNER: f32 = 12.0;

/// A right-click menu's glass, its shape and its edge (a thin line, so the glass ends crisply on the photos behind
/// it): give them with `container_color = Color::Transparent` and no elevation.
#[kompozable]
pub fn context_menu() -> (Modifier, std::sync::Arc<dyn Shape>, Option<BorderStroke>) {
    let shape = RoundedCornerShape(CONTEXT_MENU_CORNER.dp());
    let edge = named_args!(MaterialTheme::color_scheme().outline_variant.copy(alpha = 0.7));
    let glass = frosted(Modifier, shape.clone(), Pane::Panel);
    let shape: std::sync::Arc<dyn Shape> = std::sync::Arc::new(shape);
    (glass, shape, Some(BorderStroke(1.dp(), edge)))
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

/// The window's own surface: the theme's background (a little white on a light theme, a little black on a dark one,
/// the wallpaper's colour where the theme takes it) over the window's glass, the Yurt design line's strengths: 75 % on
/// a light theme and 65 % on a dark one while the system blurs behind the window, 92 % where it doesn't.
pub fn window_veil(background: Color, blurred: bool) -> Color {
    let dark = background.luminance() < 0.5;
    let alpha = match (blurred, dark) {
        (false, _) => 0.92,
        (true, true) => 0.65,
        (true, false) => 0.75,
    };
    named_args!(background.copy(alpha = alpha))
}

/// Whether pictures lie under the screens (Sergi's own blurred ground, a photo's colours, the home screen's glows):
/// on the phone; a desktop window has the Yurt design line's glass under them instead, nothing else.
pub fn ground_pictures(android: bool) -> bool {
    android
}

/// A screen's own ground: the theme's background on the phone (the pictures drawn over it), clear on a desktop so
/// the window's glass shows through.
pub fn screen_ground(background: Color, android: bool) -> Color {
    if android { background } else { Color::Transparent }
}

/// [`ground_pictures`] on this platform.
pub fn pictures_here() -> bool {
    ground_pictures(cfg!(target_os = "android"))
}

/// [`screen_ground`] on this platform.
pub fn screen_ground_here(background: Color) -> Color {
    screen_ground(background, cfg!(target_os = "android"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Color = Color::from_argb(0xFF1A1C1A);

    #[test]
    fn the_window_is_the_themes_colour_over_the_glass_at_the_yurt_lines_strengths() {
        let light = Color::from_argb(0xFFF8F9F4);
        for bg in [DARK, light] {
            for blurred in [false, true] {
                let veil = window_veil(bg, blurred);
                assert_eq!((veil.red(), veil.green(), veil.blue()), (bg.red(), bg.green(), bg.blue()));
            }
        }
        let alpha = |bg, blurred| (window_veil(bg, blurred).alpha() * 100.0).round();
        assert_eq!((alpha(light, true), alpha(DARK, true)), (75.0, 65.0));
        assert_eq!((alpha(light, false), alpha(DARK, false)), (92.0, 92.0));
    }

    #[test]
    fn only_the_phone_has_pictures_under_its_screens_the_desktop_has_the_glass() {
        assert!(ground_pictures(true));
        assert!(!ground_pictures(false));
        let bg = Color::from_argb(0xFFF8F9F4);
        assert_eq!(screen_ground(bg, true), bg);
        assert_eq!(screen_ground(bg, false), Color::Transparent);
    }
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
