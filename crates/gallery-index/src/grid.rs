//! What the photos' grid shows, line by line: a header before each day (or month) and the items under it; how a
//! day's header reads; the grid's densities (columns) a pinch steps through.

use crate::{DaySection, MonthSection};
use chrono::{Datelike, NaiveDate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridEntry {
    Day(NaiveDate),
    Month(i32, u32),
    /// An index into the library's items.
    Item(usize),
}

pub fn day_entries(sections: &[DaySection]) -> Vec<GridEntry> {
    let mut out = Vec::with_capacity(sections.iter().map(|s| s.items.len() + 1).sum());
    for s in sections {
        out.push(GridEntry::Day(s.day));
        out.extend(s.items.iter().map(|&i| GridEntry::Item(i)));
    }
    out
}

pub fn month_entries(sections: &[MonthSection]) -> Vec<GridEntry> {
    let mut out = Vec::with_capacity(sections.iter().map(|s| s.items.len() + 1).sum());
    for s in sections {
        out.push(GridEntry::Month(s.year, s.month));
        out.extend(s.items.iter().map(|&i| GridEntry::Item(i)));
    }
    out
}

/// A day's header: the UI words it in its language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayLabel {
    Today,
    Yesterday,
    /// `weekday` 0 is Monday; `year` only when it isn't this year.
    Date { day: u32, month: u32, weekday: u32, year: Option<i32> },
}

pub fn day_label(day: NaiveDate, today: NaiveDate) -> DayLabel {
    if day == today {
        return DayLabel::Today;
    }
    if today.pred_opt() == Some(day) {
        return DayLabel::Yesterday;
    }
    DayLabel::Date {
        day: day.day(),
        month: day.month(),
        weekday: day.weekday().num_days_from_monday(),
        year: (day.year() != today.year()).then_some(day.year()),
    }
}

/// The grid's column counts, biggest cells first.
pub const COLUMN_STEPS: [u32; 5] = [2, 3, 4, 6, 9];

/// The next density from `current`: `bigger` (a pinch out) fewer columns, else more.
pub fn next_columns(current: u32, bigger: bool) -> u32 {
    if bigger {
        COLUMN_STEPS.iter().rev().copied().find(|&c| c < current).unwrap_or(COLUMN_STEPS[0])
    } else {
        COLUMN_STEPS.iter().copied().find(|&c| c > current).unwrap_or(COLUMN_STEPS[COLUMN_STEPS.len() - 1])
    }
}

/// The densest grid groups by month, the others by day.
pub fn shows_months(columns: u32) -> bool {
    columns >= COLUMN_STEPS[COLUMN_STEPS.len() - 1]
}

/// A video's length on its cell; `-:--` when it isn't known (a container whose header doesn't tell it), never a wrong
/// 0:00.
pub fn cell_length(ms: u64) -> String {
    if ms > 0 { format_duration(ms) } else { "-:--".into() }
}

/// A video's length on its cell: `m:ss`, or `h:mm:ss` from an hour.
pub fn format_duration(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
