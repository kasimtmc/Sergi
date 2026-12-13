use chrono::{FixedOffset, NaiveDate};
use gallery_index::*;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
// 2026-12-03 00:00 UTC
const DEC3: i64 = 1_796_256_000_000;

fn item(id: i64, taken_ms: i64, bucket: (i64, &str)) -> MediaItem {
    MediaItem {
        id,
        path: format!("/sdcard/DCIM/{id}.jpg"),
        mime: "image/jpeg".into(),
        kind: MediaKind::Image,
        taken_ms,
        modified_ms: taken_ms,
        width: 4000,
        height: 3000,
        size: 1000,
        duration_ms: 0,
        bucket_id: bucket.0,
        bucket_name: bucket.1.into(),
        favorite: false,
        trashed: false,
        expires_ms: 0,
        offline: false,
    }
}

fn utc3() -> FixedOffset {
    FixedOffset::east_opt(3 * 3600).unwrap()
}

const CAM: (i64, &str) = (1, "Camera");

#[test]
fn groups_newest_first() {
    let items = vec![item(1, DEC3 + HOUR, CAM), item(2, DEC3 + 2 * DAY + HOUR, CAM), item(3, DEC3 + DAY + HOUR, CAM)];
    let days = group_by_day(&items, &utc3());
    let dates: Vec<NaiveDate> = days.iter().map(|d| d.day).collect();
    assert_eq!(
        dates,
        vec![
            NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(),
        ]
    );
    assert_eq!(days[0].items, vec![1]);
}

#[test]
fn items_within_a_day_newest_first() {
    let items = vec![item(1, DEC3 + HOUR, CAM), item(2, DEC3 + 5 * HOUR, CAM)];
    let days = group_by_day(&items, &utc3());
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].items, vec![1, 0]);
}

#[test]
fn same_day_across_utc_midnight_uses_offset() {
    // 23:30 UTC on Dec 3 is 02:30 on Dec 4 at +03:00.
    let items = vec![item(1, DEC3 + 23 * HOUR + 30 * 60_000, CAM)];
    let days = group_by_day(&items, &utc3());
    assert_eq!(days[0].day, NaiveDate::from_ymd_opt(2026, 12, 4).unwrap());
}

#[test]
fn taken_falls_back_to_modified() {
    let mut a = item(1, 0, CAM);
    a.modified_ms = DEC3 + HOUR;
    assert_eq!(a.sort_time_ms(), DEC3 + HOUR);
    let days = group_by_day(&[a], &utc3());
    assert_eq!(days[0].day, NaiveDate::from_ymd_opt(2026, 12, 3).unwrap());
}

#[test]
fn trashed_items_left_out_of_days() {
    let mut a = item(1, DEC3, CAM);
    a.trashed = true;
    assert!(group_by_day(&[a], &utc3()).is_empty());
}

#[test]
fn months_newest_first() {
    let items = vec![item(1, DEC3, CAM), item(2, DEC3 - 40 * DAY, CAM)];
    let months = group_by_month(&items, &utc3());
    assert_eq!((months[0].year, months[0].month), (2026, 12));
    assert_eq!((months[1].year, months[1].month), (2026, 10));
}

#[test]
fn albums_camera_first_then_latest() {
    let items = vec![
        item(1, DEC3 + 3 * DAY, (2, "Screenshots")),
        item(2, DEC3, CAM),
        item(3, DEC3 + DAY, (3, "WhatsApp Images")),
    ];
    let names: Vec<String> = albums(&items).into_iter().map(|a| a.name).collect();
    assert_eq!(names, vec!["Camera", "Screenshots", "WhatsApp Images"]);
}

#[test]
fn album_cover_is_newest() {
    let items = vec![item(1, DEC3, CAM), item(2, DEC3 + DAY, CAM), item(3, DEC3 - DAY, CAM)];
    let a = &albums(&items)[0];
    assert_eq!(a.cover, 1);
    assert_eq!(a.count, 3);
    assert_eq!(a.latest_ms, DEC3 + DAY);
}

#[test]
fn trashed_items_excluded_from_albums() {
    let mut t = item(2, DEC3 + DAY, CAM);
    t.trashed = true;
    let items = vec![item(1, DEC3, CAM), t];
    let a = &albums(&items)[0];
    assert_eq!(a.count, 1);
    assert_eq!(a.cover, 0);
}

#[test]
fn group_where_keeps_indices_of_the_whole_list() {
    let items = vec![item(1, DEC3, CAM), item(2, DEC3 + HOUR, (2, "Screenshots")), item(3, DEC3 + 2 * HOUR, CAM)];
    let days = group_by_day_where(&items, &utc3(), |i| i.bucket_id == 1);
    assert_eq!(days.len(), 1);
    assert_eq!(days[0].items, vec![2, 0]);
}

#[test]
fn group_where_can_show_the_trash() {
    let mut t = item(2, DEC3 + HOUR, CAM);
    t.trashed = true;
    let items = vec![item(1, DEC3, CAM), t];
    let days = group_by_day_where(&items, &utc3(), |i| i.trashed);
    assert_eq!(days[0].items, vec![1]);
    let months = group_by_month_where(&items, &utc3(), |i| i.trashed);
    assert_eq!(months[0].items, vec![1]);
}

#[test]
fn future_taken_falls_back_to_modified() {
    // A camera with a wrong clock: shot "in 2099", the file written in 2026.
    let mut a = item(1, 4_070_908_800_000, CAM);
    a.modified_ms = DEC3 + HOUR;
    assert_eq!(a.sort_time_ms(), DEC3 + HOUR);
}

#[test]
fn taken_a_little_after_modified_is_kept() {
    // Cameras that write local time as UTC: hours off, not days.
    let mut a = item(1, DEC3 + 10 * HOUR, CAM);
    a.modified_ms = DEC3;
    assert_eq!(a.sort_time_ms(), DEC3 + 10 * HOUR);
}
