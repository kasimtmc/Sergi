//! A watermark: which design frames the photo and how (its settings). Only data: the app draws it over the
//! rendered picture (with KompozR), so the preview and the saved photo come from one drawing.

/// Where a design that writes over the photo puts its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Place {
    Top,
    Middle,
    #[default]
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Align {
    Start,
    #[default]
    Center,
    End,
}

/// How the time is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DateFormat {
    /// 2026.10.10 12:06
    #[default]
    Dots,
    /// 10 Eki 2026 12:06 (the month's name in the app's language)
    Words,
    /// 10/10/2026
    Slashes,
    /// '26 10 10 (the stamp of old film cameras)
    Stamp,
}

/// The letters: the design's own, or one the user picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Font {
    #[default]
    Design,
    Sans,
    Condensed,
    Serif,
    Mono,
}

/// The colours: the design's own, light, dark, or the photo's own (its main colour).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    #[default]
    Design,
    Light,
    Dark,
    Photo,
}

/// The little mark beside the text: none, the design's badge, or the custom text as a signature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Badge {
    None,
    #[default]
    Design,
    Signature,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub place: Place,
    pub align: Align,
    /// 0 small, 1 medium, 2 large.
    pub size: u8,
    pub show_model: bool,
    pub show_exposure: bool,
    pub show_time: bool,
    pub show_place: bool,
    /// The place as coordinates (40°27'1"N 35°8'12"E) rather than its name.
    pub coordinates: bool,
    /// Written in place of the model where set (or as the signature).
    pub custom_text: String,
    pub date_format: DateFormat,
    pub font: Font,
    /// A downloaded family (Google Fonts) written in place of `font`, by its name.
    pub custom_font: Option<String>,
    pub theme: Theme,
    /// 0 thin, 1 normal, 2 wide: the frame around the photo, where the design has one.
    pub border: u8,
    /// 0..=1, of what is drawn over the photo.
    pub opacity: f32,
    pub badge: Badge,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            place: Place::Bottom,
            align: Align::Center,
            size: 1,
            show_model: true,
            show_exposure: true,
            show_time: true,
            show_place: false,
            coordinates: false,
            custom_text: String::new(),
            date_format: DateFormat::Dots,
            font: Font::Design,
            custom_font: None,
            theme: Theme::Design,
            border: 1,
            opacity: 1.0,
            badge: Badge::Design,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Watermark {
    /// The design's number (the app's table of designs).
    pub design: u16,
    pub settings: Settings,
}

impl Watermark {
    pub fn new(design: u16) -> Watermark {
        Watermark { design, settings: Settings::default() }
    }
}
