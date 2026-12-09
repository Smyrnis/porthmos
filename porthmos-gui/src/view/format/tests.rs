use chrono::{FixedOffset, Utc};

use super::{modified, size};

#[test]
fn sizes_under_a_kilobyte_are_bytes_with_a_unit() {
    assert_eq!(size(0, false), "0 B");
    assert_eq!(size(1023, false), "1023 B");
}

#[test]
fn sizes_use_binary_units_with_one_decimal() {
    assert_eq!(size(1024, false), "1.0 KB");
    assert_eq!(size(1536, false), "1.5 KB");
    assert_eq!(size(5 * 1024 * 1024, false), "5.0 MB");
    assert_eq!(size(3 * 1024 * 1024 * 1024, false), "3.0 GB");
    assert_eq!(size(u64::MAX, false), "16777216.0 TB");
}

#[test]
fn a_folder_has_no_size() {
    assert_eq!(size(4096, true), "—");
}

#[test]
fn modified_shows_date_and_minutes_in_the_given_zone() {
    let zone = FixedOffset::east_opt(2 * 3600).unwrap();

    assert_eq!(modified(Some(1_700_000_000), &zone), "2023-11-15 00:13");
}

#[test]
fn a_missing_or_absurd_modified_time_is_blank() {
    let zone = FixedOffset::east_opt(0).unwrap();

    assert_eq!(modified(None, &zone), "");
    assert_eq!(modified(Some(u64::MAX), &zone), "");
    assert_eq!(modified(Some(300_000_000_000), &zone), "");
}

#[test]
fn the_date_styles_show_the_same_moment_three_ways() {
    use super::when_at;
    use crate::settings_view::DateFormat;

    let moment = 1_800_000_000_u64;
    let now = moment as i64 + 2 * 86_400 + 60;

    assert_eq!(when_at(DateFormat::Iso, Some(moment), now, &Utc), super::modified(Some(moment), &Utc));
    assert_eq!(when_at(DateFormat::Relative, Some(moment), now, &Utc), "2 days ago");
    assert_eq!(when_at(DateFormat::Relative, Some(moment), moment as i64 + 30, &Utc), "just now");
    assert_eq!(when_at(DateFormat::Relative, Some(moment), moment as i64 + 3 * 3600, &Utc), "3 hours ago");
    assert_eq!(when_at(DateFormat::Relative, Some(moment), moment as i64 + 5 * 60, &Utc), "5 minutes ago");
    let old = now + 40 * 86_400;
    assert_eq!(when_at(DateFormat::Relative, Some(moment), old, &Utc), super::modified(Some(moment), &Utc));
    assert_eq!(
        when_at(DateFormat::Relative, Some(moment), moment as i64 - 10, &Utc),
        super::modified(Some(moment), &Utc)
    );
    assert!(when_at(DateFormat::Local, Some(moment), now, &Utc).contains("2027"));
    for style in DateFormat::ALL {
        assert_eq!(when_at(style, None, now, &Utc), "");
    }
}
