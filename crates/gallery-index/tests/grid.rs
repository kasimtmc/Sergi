use chrono::NaiveDate;
use gallery_index::*;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn day_entries_put_a_header_before_each_day() {
    let sections = vec![
        DaySection { day: d(2026, 12, 5), items: vec![3, 1] },
        DaySection { day: d(2026, 12, 4), items: vec![0] },
    ];
    assert_eq!(
        day_entries(&sections),
        vec![
            GridEntry::Day(d(2026, 12, 5)),
            GridEntry::Item(3),
            GridEntry::Item(1),
            GridEntry::Day(d(2026, 12, 4)),
            GridEntry::Item(0),
        ]
    );
}

#[test]
fn month_entries_put_a_header_before_each_month() {
    let sections = vec![MonthSection { year: 2026, month: 12, items: vec![2, 0] }];
    assert_eq!(month_entries(&sections), vec![GridEntry::Month(2026, 12), GridEntry::Item(2), GridEntry::Item(0)]);
}

#[test]
fn day_label_today_and_yesterday() {
    let today = d(2026, 12, 6);
    assert_eq!(day_label(d(2026, 12, 6), today), DayLabel::Today);
    assert_eq!(day_label(d(2026, 12, 5), today), DayLabel::Yesterday);
}

#[test]
fn day_label_this_year_has_no_year() {
    let today = d(2026, 12, 6);
    // 2026-12-03 is a Thursday (weekday 3, Monday = 0).
    assert_eq!(day_label(d(2026, 12, 3), today), DayLabel::Date { day: 3, month: 12, weekday: 3, year: None });
}

#[test]
fn day_label_other_years_have_the_year() {
    let today = d(2026, 1, 2);
    assert_eq!(
        day_label(d(2025, 12, 30), today),
        DayLabel::Date { day: 30, month: 12, weekday: 1, year: Some(2025) }
    );
}

#[test]
fn columns_step_through_the_densities() {
    assert_eq!(COLUMN_STEPS, [2, 3, 4, 6, 9]);
    assert_eq!(next_columns(4, true), 3); // pinch out: bigger cells
    assert_eq!(next_columns(4, false), 6);
    assert_eq!(next_columns(2, true), 2);
    assert_eq!(next_columns(9, false), 9);
    assert_eq!(next_columns(5, false), 6); // a stored value off the steps
}

#[test]
fn months_shown_only_at_the_densest() {
    assert!(shows_months(9));
    assert!(!shows_months(6));
}

#[test]
fn durations_read_as_minutes_and_seconds() {
    assert_eq!(format_duration(0), "0:00");
    assert_eq!(format_duration(65_400), "1:05");
    assert_eq!(format_duration(3_723_000), "1:02:03");
}

#[test]
fn a_cell_shows_no_length_it_doesnt_know() {
    assert_eq!(cell_length(0), None);
    assert_eq!(cell_length(5_000).as_deref(), Some("0:05"));
}
