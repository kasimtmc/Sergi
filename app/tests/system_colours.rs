//! Sergi's system colours are the desktop's own (as Konrul's): KDE's accent, Android's colours. Its own process:
//! one UI thread.

use kompoz::prelude::*;

#[test]
fn the_system_colours_are_the_desktops_own_as_konruls_are() {
    use kompoz::graphics::material_color::palettes::DynamicTonalPalette;
    use std::cell::Cell;
    use std::rc::Rc;
    let accent = DynamicTonalPalette::from_seed(Color::new(233.0 / 255.0, 100.0 / 255.0, 58.0 / 255.0, 1.0));
    let expected = dynamic_dark_color_scheme_of(&accent).primary;
    let rule = kompoz::test::KompozTestRule::empty();
    let (seen, without): (Rc<Cell<Option<Color>>>, Rc<Cell<Option<Color>>>) = Default::default();
    let (s, w) = (seen.clone(), without.clone());
    rule.set_content(kompozable_lambda!(move || {
        w.set(Some(sergi::settings::system_scheme(true).primary));
        let s = s.clone();
        KompozitionLocalProvider(&[LocalDynamicTonalPalette.provides(Some(accent.clone()))], move || {
            s.set(Some(sergi::settings::system_scheme(true).primary));
        });
    }));
    rule.wait_for_idle();
    assert_eq!(seen.get(), Some(expected));
    assert_eq!(without.get(), Some(dark_color_scheme().primary));
}
