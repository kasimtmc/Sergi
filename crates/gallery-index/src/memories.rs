//! Memories made from the library: "on this day" in the years before, and trips (days in a row away from home,
//! home being where most photos were taken). Newest first.

use crate::MediaItem;
use chrono::{DateTime, Datelike, NaiveDate, TimeZone};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum MemoryKind {
    /// This day `years` years ago.
    OnThisDay { years: i32 },
    /// Away at `place` from `from` to `to`.
    Trip { place: String, from: NaiveDate, to: NaiveDate },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Memory {
    pub kind: MemoryKind,
    /// Its items (indices into the items given), newest first; the first is its cover.
    pub items: Vec<usize>,
}

/// The fewest photos a trip has.
const TRIP_MIN: usize = 3;
/// At most this many memories.
const MAX: usize = 12;

/// The memories of `items` as of `today`; `place` names where an item was taken (none: unknown).
pub fn memories<Tz: TimeZone>(items: &[MediaItem], today: NaiveDate, tz: &Tz, place: &dyn Fn(&MediaItem) -> Option<String>) -> Vec<Memory> {
    let date = |i: &MediaItem| DateTime::from_timestamp_millis(i.sort_time_ms()).unwrap_or_default().with_timezone(tz).date_naive();
    let mut live: Vec<usize> = (0..items.len()).filter(|&i| !items[i].trashed).collect();
    live.sort_by_key(|&i| std::cmp::Reverse(items[i].sort_time_ms()));
    let mut out = Vec::new();
    // on this day, the years before
    let mut by_year: HashMap<i32, Vec<usize>> = HashMap::new();
    for &i in &live {
        let d = date(&items[i]);
        if d.month() == today.month() && d.day() == today.day() && d.year() < today.year() {
            by_year.entry(today.year() - d.year()).or_default().push(i);
        }
    }
    let mut years: Vec<i32> = by_year.keys().copied().collect();
    years.sort();
    for y in years {
        out.push(Memory { kind: MemoryKind::OnThisDay { years: y }, items: by_year.remove(&y).unwrap_or_default() });
    }
    // trips: home is the most common place; a run of days (a day's gap at most) at one other place
    let places: Vec<(usize, NaiveDate, Option<String>)> = live.iter().map(|&i| (i, date(&items[i]), place(&items[i]))).collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (_, _, p) in &places {
        if let Some(p) = p {
            *counts.entry(p.as_str()).or_default() += 1;
        }
    }
    let home = counts.into_iter().max_by_key(|(_, n)| *n).map(|(p, _)| p.to_string());
    let mut trips: Vec<Memory> = Vec::new();
    let mut run: Option<(String, NaiveDate, NaiveDate, Vec<usize>)> = None;
    // (oldest first, to walk the days forward)
    for (i, d, p) in places.iter().rev() {
        let away = p.as_ref().filter(|p| Some(*p) != home.as_ref());
        match (&mut run, away) {
            (Some((rp, _, to, ids)), Some(p)) if rp == p && (*d - *to).num_days() <= 2 => {
                *to = *d;
                ids.push(*i);
            }
            (_, Some(p)) => {
                if let Some((rp, from, to, ids)) = run.take()
                    && ids.len() >= TRIP_MIN
                {
                    trips.push(Memory { kind: MemoryKind::Trip { place: rp, from, to }, items: ids.into_iter().rev().collect() });
                }
                run = Some((p.clone(), *d, *d, vec![*i]));
            }
            // a photo without a place doesn't end a trip; one at home does
            (Some(_), None) if p.is_some() => {
                if let Some((rp, from, to, ids)) = run.take()
                    && ids.len() >= TRIP_MIN
                {
                    trips.push(Memory { kind: MemoryKind::Trip { place: rp, from, to }, items: ids.into_iter().rev().collect() });
                }
            }
            _ => {}
        }
    }
    if let Some((rp, from, to, ids)) = run
        && ids.len() >= TRIP_MIN
    {
        trips.push(Memory { kind: MemoryKind::Trip { place: rp, from, to }, items: ids.into_iter().rev().collect() });
    }
    trips.reverse();
    out.extend(trips);
    out.truncate(MAX);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MediaItem, MediaKind};
    use chrono::{NaiveDate, Utc};

    fn item(id: i64, ymd: (i32, u32, u32)) -> MediaItem {
        let ms = NaiveDate::from_ymd_opt(ymd.0, ymd.1, ymd.2).unwrap().and_hms_opt(12, 0, 0).unwrap().and_utc().timestamp_millis();
        MediaItem {
            id,
            path: format!("/p/{id}.jpg"),
            mime: "image/jpeg".into(),
            kind: MediaKind::Image,
            taken_ms: ms,
            modified_ms: ms,
            width: 1,
            height: 1,
            size: 1,
            duration_ms: 0,
            bucket_id: 1,
            bucket_name: "Camera".into(),
            favorite: false,
            trashed: false,
            expires_ms: 0,
            offline: false,
        }
    }

    #[test]
    fn on_this_day_in_earlier_years() {
        let items = vec![item(1, (2024, 12, 7)), item(2, (2023, 12, 7)), item(3, (2024, 12, 6)), item(4, (2026, 12, 7))];
        let m = memories(&items, NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(), &Utc, &|_| None);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].kind, MemoryKind::OnThisDay { years: 2 });
        assert_eq!(m[0].items, vec![0]);
        assert_eq!(m[1].kind, MemoryKind::OnThisDay { years: 3 });
    }

    #[test]
    fn a_trip_away_from_home() {
        let mut items = Vec::new();
        for d in 1..=20 {
            items.push(item(d, (2026, 6, d as u32)));
        }
        for d in 1..=3u32 {
            for k in 0..3 {
                items.push(item(100 + d as i64 * 10 + k, (2026, 8, 20 + d)));
            }
        }
        let place = |i: &MediaItem| Some(if i.id >= 100 { "Antalya".to_string() } else { "Çorum".to_string() });
        let m = memories(&items, NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(), &Utc, &place);
        assert_eq!(m.len(), 1);
        match &m[0].kind {
            MemoryKind::Trip { place, from, to } => {
                assert_eq!(place, "Antalya");
                assert_eq!((*from, *to), (NaiveDate::from_ymd_opt(2026, 8, 21).unwrap(), NaiveDate::from_ymd_opt(2026, 8, 23).unwrap()));
            }
            k => panic!("{k:?}"),
        }
        assert_eq!(m[0].items.len(), 9);
    }

    #[test]
    fn too_few_away_is_no_trip() {
        let items = vec![item(1, (2026, 6, 1)), item(2, (2026, 6, 2)), item(3, (2026, 6, 3)), item(4, (2026, 7, 1)), item(5, (2026, 7, 1))];
        let place = |i: &MediaItem| Some(if i.id >= 4 { "İzmir".to_string() } else { "Çorum".to_string() });
        assert!(memories(&items, NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(), &Utc, &place).is_empty());
    }
}
