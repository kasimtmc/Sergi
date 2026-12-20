//! Items grouped by day and by month (newest first), and the albums (MediaStore's buckets: the folders).

use crate::MediaItem;
use chrono::{DateTime, Datelike, NaiveDate, TimeZone};
use std::collections::HashMap;

/// One day's items, as indices into the items given, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct DaySection {
    pub day: NaiveDate,
    pub items: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonthSection {
    pub year: i32,
    pub month: u32,
    pub items: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Album {
    pub bucket_id: i64,
    pub name: String,
    /// Its newest item (an index into the items given).
    pub cover: usize,
    pub count: usize,
    pub latest_ms: i64,
}

fn local_date<Tz: TimeZone>(ms: i64, offset: &Tz) -> NaiveDate {
    DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(offset).date_naive()
}

/// The items `keep` takes, newest first, with their dates.
fn dated<Tz: TimeZone>(items: &[MediaItem], offset: &Tz, keep: impl Fn(&MediaItem) -> bool) -> Vec<(usize, NaiveDate)> {
    let mut order: Vec<usize> = (0..items.len()).filter(|&i| keep(&items[i])).collect();
    order.sort_by(|&a, &b| items[b].sort_time_ms().cmp(&items[a].sort_time_ms()).then(items[b].id.cmp(&items[a].id)));
    order.into_iter().map(|i| (i, local_date(items[i].sort_time_ms(), offset))).collect()
}

/// The items not in the trash, by day.
pub fn group_by_day<Tz: TimeZone>(items: &[MediaItem], offset: &Tz) -> Vec<DaySection> {
    group_by_day_where(items, offset, |i| !i.trashed)
}

/// The items `keep` takes (an album's, the trash's), by day; indices into the whole `items`.
pub fn group_by_day_where<Tz: TimeZone>(items: &[MediaItem], offset: &Tz, keep: impl Fn(&MediaItem) -> bool) -> Vec<DaySection> {
    let mut out: Vec<DaySection> = Vec::new();
    for (i, day) in dated(items, offset, keep) {
        match out.last_mut() {
            Some(s) if s.day == day => s.items.push(i),
            _ => out.push(DaySection { day, items: vec![i] }),
        }
    }
    out
}

/// The items not in the trash, by month.
pub fn group_by_month<Tz: TimeZone>(items: &[MediaItem], offset: &Tz) -> Vec<MonthSection> {
    group_by_month_where(items, offset, |i| !i.trashed)
}

pub fn group_by_month_where<Tz: TimeZone>(
    items: &[MediaItem],
    offset: &Tz,
    keep: impl Fn(&MediaItem) -> bool,
) -> Vec<MonthSection> {
    let mut out: Vec<MonthSection> = Vec::new();
    for (i, day) in dated(items, offset, keep) {
        match out.last_mut() {
            Some(s) if s.year == day.year() && s.month == day.month() => s.items.push(i),
            _ => out.push(MonthSection { year: day.year(), month: day.month(), items: vec![i] }),
        }
    }
    out
}

/// The camera's folder: shown first among the albums.
fn is_camera(name: &str) -> bool {
    name.eq_ignore_ascii_case("camera")
}

pub fn albums(items: &[MediaItem]) -> Vec<Album> {
    let mut by_bucket: HashMap<i64, Album> = HashMap::new();
    for (i, item) in items.iter().enumerate().filter(|(_, it)| !it.trashed) {
        let t = item.sort_time_ms();
        let album = by_bucket.entry(item.bucket_id).or_insert_with(|| Album {
            bucket_id: item.bucket_id,
            name: item.bucket_name.clone(),
            cover: i,
            count: 0,
            latest_ms: t,
        });
        album.count += 1;
        if t > album.latest_ms {
            album.latest_ms = t;
            album.cover = i;
        }
    }
    let mut out: Vec<Album> = by_bucket.into_values().collect();
    out.sort_by(|a, b| {
        is_camera(&b.name).cmp(&is_camera(&a.name)).then(b.latest_ms.cmp(&a.latest_ms)).then(a.name.cmp(&b.name))
    });
    out
}
