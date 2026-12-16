use std::fmt::Display;

use chrono::{DateTime, TimeZone};
use porthmos_core::{i18n, size_text};

use crate::settings_view::DateFormat;

const LAST_SECOND_OF_YEAR_9999: i64 = 253_402_300_799;

/// A transfer speed, such as `1.5 MB/s`.
pub fn rate_text(bytes_per_second: u64) -> String {
    format!("{}/s", size_text(bytes_per_second))
}

pub fn size(bytes: u64, is_dir: bool) -> String {
    if is_dir { "—".to_string() } else { size_text(bytes) }
}

pub fn modified<Tz: TimeZone>(modified: Option<u64>, zone: &Tz) -> String
where
    Tz::Offset: Display,
{
    let seconds = modified.and_then(|seconds| i64::try_from(seconds).ok()).filter(|s| *s <= LAST_SECOND_OF_YEAR_9999);
    match seconds.and_then(|seconds| DateTime::from_timestamp(seconds, 0)) {
        Some(moment) => moment.with_timezone(zone).format("%Y-%m-%d %H:%M").to_string(),
        None => String::new(),
    }
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const RELATIVE_DAYS: i64 = 30;

/// `modified` in the chosen style; `now` is the current time in seconds since the epoch.
pub fn when_at<Tz: TimeZone>(style: DateFormat, modified_at: Option<u64>, now: i64, zone: &Tz) -> String
where
    Tz::Offset: Display,
{
    let iso = || modified(modified_at, zone);
    let Some(seconds) =
        modified_at.and_then(|seconds| i64::try_from(seconds).ok()).filter(|s| *s <= LAST_SECOND_OF_YEAR_9999)
    else {
        return String::new();
    };
    match style {
        DateFormat::Iso => iso(),
        DateFormat::Local => match DateTime::from_timestamp(seconds, 0) {
            Some(moment) => moment.with_timezone(zone).format(&i18n::text("gui.date.pattern")).to_string(),
            None => String::new(),
        },
        DateFormat::Relative => {
            let age = now - seconds;
            match age {
                ..0 => iso(),
                0..MINUTE => i18n::text("gui.date.just_now"),
                MINUTE..HOUR => i18n::plural("gui.date.minutes_ago", (age / MINUTE) as usize),
                HOUR..DAY => i18n::plural("gui.date.hours_ago", (age / HOUR) as usize),
                _ if age < RELATIVE_DAYS * DAY => i18n::plural("gui.date.days_ago", (age / DAY) as usize),
                _ => iso(),
            }
        }
    }
}

pub fn when<Tz: TimeZone>(style: DateFormat, modified_at: Option<u64>, zone: &Tz) -> String
where
    Tz::Offset: Display,
{
    when_at(style, modified_at, chrono::Utc::now().timestamp(), zone)
}

#[cfg(test)]
mod tests;
