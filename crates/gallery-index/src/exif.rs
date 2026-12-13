//! What the info sheet shows of a photo's EXIF.

use exif::{In, Reader, Tag, Value};
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExifInfo {
    /// Make and model ("Xiaomi 24030PN60G").
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub f_number: Option<f32>,
    /// As photographers write it: "1/120", "2.5" (seconds).
    pub exposure: Option<String>,
    pub iso: Option<u32>,
    pub focal_mm: Option<f32>,
    /// The focal length as on a 35 mm camera (what phones write as "23mm").
    pub focal_35mm: Option<u32>,
    /// Latitude and longitude, decimal degrees (south and west negative).
    pub gps: Option<(f64, f64)>,
    /// When it was shot (ms since the epoch, UTC): DateTimeOriginal (else DateTime), at its OffsetTimeOriginal (else
    /// OffsetTime) when written, else read as this computer's local time.
    pub taken_ms: Option<i64>,
}

/// The photo's EXIF, or `None` if it has none (or can't be read).
pub fn read_exif(path: &Path) -> Option<ExifInfo> {
    exif_of(&mut std::io::BufReader::new(std::fs::File::open(path).ok()?))
}

/// As [`read_exif`], of a file's bytes.
pub fn read_exif_bytes(bytes: &[u8]) -> Option<ExifInfo> {
    exif_of(&mut std::io::Cursor::new(bytes))
}

fn exif_of<R: std::io::BufRead + std::io::Seek>(file: &mut R) -> Option<ExifInfo> {
    let exif = Reader::new().read_from_container(file).ok()?;
    let text = |tag: Tag| -> Option<String> {
        let f = exif.get_field(tag, In::PRIMARY)?;
        match &f.value {
            Value::Ascii(v) => v.first().map(|s| String::from_utf8_lossy(s).trim().to_string()).filter(|s| !s.is_empty()),
            _ => None,
        }
    };
    let rational = |tag: Tag| -> Option<(u32, u32)> {
        match &exif.get_field(tag, In::PRIMARY)?.value {
            Value::Rational(v) => v.first().map(|r| (r.num, r.denom)),
            _ => None,
        }
    };
    let ratio = |tag: Tag| rational(tag).filter(|r| r.1 != 0).map(|(n, d)| ((n as f64 / d as f64) * 10.0).round() as f32 / 10.0);
    let camera = match (text(Tag::Make), text(Tag::Model)) {
        (Some(make), Some(model)) if model.starts_with(&make) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => make.or(model),
    };
    let exposure = rational(Tag::ExposureTime).filter(|r| r.1 != 0).map(|(n, d)| {
        if n < d { format!("1/{}", (d as f64 / n as f64).round() as u64) } else { format!("{}", (n as f64 / d as f64 * 10.0).round() / 10.0) }
    });
    let iso = exif.get_field(Tag::PhotographicSensitivity, In::PRIMARY).and_then(|f| f.value.get_uint(0));
    let gps = (|| {
        let deg = |tag: Tag| -> Option<f64> {
            match &exif.get_field(tag, In::PRIMARY)?.value {
                Value::Rational(v) if v.len() == 3 => Some(v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0),
                _ => None,
            }
        };
        let sign = |tag: Tag, neg: &str| if text(tag).as_deref() == Some(neg) { -1.0 } else { 1.0 };
        Some((deg(Tag::GPSLatitude)? * sign(Tag::GPSLatitudeRef, "S"), deg(Tag::GPSLongitude)? * sign(Tag::GPSLongitudeRef, "W")))
    })();
    let taken_ms = (|| {
        let when = text(Tag::DateTimeOriginal).or_else(|| text(Tag::DateTime))?;
        let at = chrono::NaiveDateTime::parse_from_str(&when, "%Y:%m:%d %H:%M:%S").ok()?;
        let offset = text(Tag::OffsetTimeOriginal).or_else(|| text(Tag::OffsetTime));
        match offset.and_then(|o| chrono::DateTime::parse_from_str(&format!("2000-01-01 00:00:00 {o}"), "%Y-%m-%d %H:%M:%S %:z").ok()) {
            Some(zone) => at.and_local_timezone(*zone.offset()).single().map(|t| t.timestamp_millis()),
            None => at.and_local_timezone(chrono::Local).earliest().map(|t| t.timestamp_millis()),
        }
    })();
    let info = ExifInfo {
        camera,
        lens: text(Tag::LensModel),
        f_number: ratio(Tag::FNumber),
        exposure,
        iso,
        focal_mm: ratio(Tag::FocalLength),
        focal_35mm: exif.get_field(Tag::FocalLengthIn35mmFilm, In::PRIMARY).and_then(|f| f.value.get_uint(0)).filter(|&v| v > 0),
        gps,
        taken_ms,
    };
    (info != ExifInfo::default()).then_some(info)
}
