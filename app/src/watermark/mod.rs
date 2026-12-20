//! Watermarks: frames and captions that say how a photo was taken, drawn with KompozR over the edited picture. The
//! preview (a Canvas), the strip's samples and the saved photo (drawn off screen) all go through [`draw::draw`].

pub mod designs;
pub mod draw;

use crate::Res;
use sergi_edit::watermark::{DateFormat, Settings};
use sergi_index::MediaItem;
use kompoz::prelude::*;
use std::sync::OnceLock;

/// What the photo says of how it was taken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// "Xiaomi 14 Ultra" (the phone's name as sold where it was taken on this phone).
    pub model: Option<String>,
    pub focal_35mm: Option<u32>,
    pub focal_mm: Option<f32>,
    pub f_number: Option<f32>,
    /// "1/640"
    pub shutter: Option<String>,
    pub iso: Option<u32>,
    pub taken: Option<chrono::NaiveDateTime>,
    pub gps: Option<(f64, f64)>,
    /// "Türkiye, Çorum"
    pub place: Option<String>,
}

/// This device's model code and its name as sold, asked once.
fn device_name() -> Option<&'static (String, String)> {
    static NAME: OnceLock<Option<(String, String)>> = OnceLock::new();
    NAME.get_or_init(|| crate::platform::bridge().device_name()).as_ref()
}

/// What `item` says (its EXIF, its time, its place's name).
pub fn info_of(item: &MediaItem) -> Info {
    let exif = sergi_index::read_exif(std::path::Path::new(&item.path)).unwrap_or_default();
    let model = exif.camera.map(|c| match device_name() {
        Some((code, sold)) if c.eq_ignore_ascii_case(code) || code.ends_with(&c) => sold.clone(),
        _ => c,
    });
    let taken = chrono::DateTime::from_timestamp_millis(item.sort_time_ms()).map(|t| t.with_timezone(&chrono::Local).naive_local());
    Info {
        model,
        focal_35mm: exif.focal_35mm,
        focal_mm: exif.focal_mm,
        f_number: exif.f_number,
        shutter: exif.exposure,
        iso: exif.iso,
        taken,
        gps: exif.gps,
        place: crate::places::place_of(item.id).map(|p| crate::places::label(&p)),
    }
}

/// The texts a watermark writes, made of the photo's info and the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    /// The model, or the custom text in its place.
    pub title: String,
    /// "23mm  f/2.0  1/640s  ISO50"
    pub exposure: String,
    pub time: String,
    /// The place's name or its coordinates.
    pub place: String,
    /// The signature (the custom text), if it is to be one.
    pub signature: String,
}

/// 40°27'1"N 35°8'12"E
fn coordinates((lat, lon): (f64, f64)) -> String {
    let dms = |v: f64, pos: char, neg: char| {
        let a = v.abs();
        let d = a.trunc();
        let m = ((a - d) * 60.0).trunc();
        let s = ((a - d) * 3600.0 - m * 60.0).round();
        format!("{}°{}'{}\"{}", d as i64, m as i64, s as i64, if v < 0.0 { neg } else { pos })
    };
    format!("{}  {}", dms(lat, 'N', 'S'), dms(lon, 'E', 'W'))
}

/// The lines `info` makes under `settings`; `months` the months' names (January first).
pub fn lines(info: &Info, settings: &Settings, months: &[String]) -> Lines {
    use chrono::{Datelike, Timelike};
    let custom = settings.custom_text.trim().to_string();
    let signature = matches!(settings.badge, sergi_edit::watermark::Badge::Signature) && !custom.is_empty();
    let title = if settings.show_model {
        if !custom.is_empty() && !signature { custom.clone() } else { info.model.clone().unwrap_or_default() }
    } else if !signature {
        custom.clone()
    } else {
        String::new()
    };
    let mut parts = Vec::new();
    if settings.show_exposure {
        if let Some(f) = info.focal_35mm {
            parts.push(format!("{f}mm"));
        } else if let Some(f) = info.focal_mm {
            parts.push(format!("{}mm", (f * 10.0).round() / 10.0));
        }
        if let Some(f) = info.f_number {
            parts.push(format!("f/{f:.1}"));
        }
        if let Some(s) = &info.shutter {
            parts.push(format!("{s}s"));
        }
        if let Some(i) = info.iso {
            parts.push(format!("ISO{i}"));
        }
    }
    let time = match (settings.show_time, info.taken) {
        (true, Some(t)) => {
            let (y, m, d, hh, mm) = (t.year(), t.month(), t.day(), t.hour(), t.minute());
            match settings.date_format {
                DateFormat::Dots => format!("{y}.{m:02}.{d:02} {hh:02}:{mm:02}"),
                DateFormat::Words => {
                    let name: String = months.get(m as usize - 1).map(|n| n.chars().take(3).collect()).unwrap_or_default();
                    format!("{d} {name} {y}  {hh:02}:{mm:02}")
                }
                DateFormat::Slashes => format!("{d:02}/{m:02}/{y}"),
                DateFormat::Stamp => format!("'{:02} {m:02} {d:02}", y % 100),
            }
        }
        _ => String::new(),
    };
    let place = if settings.show_place {
        if settings.coordinates { info.gps.map(coordinates).unwrap_or_default() } else { info.place.clone().unwrap_or_default() }
    } else {
        String::new()
    };
    Lines { title, exposure: parts.join("  "), time, place, signature: if signature { custom } else { String::new() } }
}

/// The letters the designs write in.
#[derive(Clone)]
pub struct Fonts {
    pub sans: FontFamily,
    pub condensed: FontFamily,
    pub serif: FontFamily,
    pub mono: FontFamily,
}

#[kompozable]
pub fn remember_fonts() -> Fonts {
    let sans = vec![
        font_resource(Res::font::fira_sans_regular(), weight = FontWeight::Normal),
        font_resource(Res::font::fira_sans_medium(), weight = FontWeight::Medium),
        font_resource(Res::font::fira_sans_semibold(), weight = FontWeight::SemiBold),
    ];
    let condensed = font_resource(Res::font::fira_sans_condensed_semibold(), weight = FontWeight::SemiBold);
    let serif = font_resource(Res::font::dejavu_serif());
    let mono = font_resource(Res::font::roboto_mono_medium(), weight = FontWeight::Medium);
    Fonts {
        sans: FontFamily::new(sans),
        condensed: FontFamily::new(vec![condensed]),
        serif: FontFamily::new(vec![serif]),
        mono: FontFamily::new(vec![mono]),
    }
}
