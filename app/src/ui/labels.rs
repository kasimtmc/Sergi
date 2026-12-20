//! How the grid's headers and cells word dates and lengths, in the UI's language.

use crate::Res;
use sergi_index::{DayLabel, GridEntry, day_label, format_duration};
use kompoz::prelude::*;

/// Today in the device's time zone.
pub fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

#[kompozable]
pub fn header_text(entry: GridEntry) -> String {
    let months = string_array_resource(Res::array::months());
    let weekdays = string_array_resource(Res::array::weekdays());
    let month_name = |m: u32| months.get(m as usize - 1).cloned().unwrap_or_default();
    match entry {
        GridEntry::Day(day) => match day_label(day, today()) {
            DayLabel::Today => string_resource(Res::string::today()),
            DayLabel::Yesterday => string_resource(Res::string::yesterday()),
            DayLabel::Date { day, month, weekday, year } => {
                let (d, m, w) = (day as i32, month_name(month), weekdays.get(weekday as usize).cloned().unwrap_or_default());
                match year {
                    None => string_resource_formatted(Res::string::day_header(), &[&d, &m, &w]),
                    Some(y) => string_resource_formatted(Res::string::day_header_year(), &[&d, &m, &w, &y]),
                }
            }
        },
        GridEntry::Month(y, m) => string_resource_formatted(Res::string::month_header(), &[&month_name(m), &y]),
        GridEntry::Item(_) => String::new(),
    }
}

/// A moment as the viewer's title shows it: "6 Aralık, 2026" and "19:45" (local time).
#[kompozable]
pub fn full_date(ms: i64) -> (String, String) {
    use chrono::{Datelike, Timelike};
    let months = string_array_resource(Res::array::months());
    let t = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(&chrono::Local);
    let month = months.get(t.month0() as usize).cloned().unwrap_or_default();
    (
        string_resource_formatted(Res::string::full_date(), &[&(t.day() as i32), &month, &t.year()]),
        format!("{:02}:{:02}", t.hour(), t.minute()),
    )
}

pub fn duration_text(ms: u64) -> String {
    format_duration(ms)
}
