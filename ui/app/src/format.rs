//! Turns raw values into the words and numbers people read.

use crate::model::Event;

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

/// A calendar time in the viewer's own time zone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// Where the current time and the viewer's time zone come from.
pub trait Clock {
    fn now_ms(&self) -> i64;
    fn local(&self, ms: i64) -> LocalTime;
    fn twelve_hour(&self) -> bool;
}

/// UTC clock with a settable time.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FixedClock(pub i64);

#[cfg(test)]
impl Clock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.0
    }
    fn local(&self, ms: i64) -> LocalTime {
        utc(ms)
    }
    fn twelve_hour(&self) -> bool {
        false
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn month_name(month: u32) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
pub fn utc(ms: i64) -> LocalTime {
    let days = ms.div_euclid(DAY);
    let minutes = ms.rem_euclid(DAY) / MINUTE;
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let part = (5 * day_of_year + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    LocalTime {
        year: year as i32,
        month: month as u32,
        day: (day_of_year - (153 * part + 2) / 5 + 1) as u32,
        hour: (minutes / 60) as u32,
        minute: (minutes % 60) as u32,
    }
}

/// Reads an RFC 3339 timestamp as milliseconds since 1970.
pub fn parse_time(value: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| value.get(range)?.parse::<i64>().ok();
    let bytes = value.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[13] != b':' {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    // Go writes year 1 for "no time".
    if year < 1970 {
        return None;
    }
    let mut rest = &value[19..];
    let mut millis = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        let padded = format!("{:0<3}", &fraction[..digits.min(3)]);
        millis = padded.parse::<i64>().ok()?;
        rest = &fraction[digits..];
    }
    let offset = match rest.as_bytes().first()? {
        b'Z' | b'z' => 0,
        sign @ (b'+' | b'-') => {
            let hours = rest.get(1..3)?.parse::<i64>().ok()?;
            let minutes = rest.get(4..6)?.parse::<i64>().ok()?;
            let total = hours * HOUR + minutes * MINUTE;
            if *sign == b'-' { -total } else { total }
        }
        _ => return None,
    };
    let days = days_from_civil(year, month, day);
    Some(days * DAY + hour * HOUR + minute * MINUTE + second * 1000 + millis - offset)
}

pub fn time_of(value: Option<&str>) -> Option<i64> {
    value.and_then(parse_time)
}

pub fn clock_time(time: LocalTime, twelve_hour: bool) -> String {
    if !twelve_hour {
        return format!("{:02}:{:02}", time.hour, time.minute);
    }
    let suffix = if time.hour < 12 { "AM" } else { "PM" };
    let hour = match time.hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{hour}:{:02} {suffix}", time.minute)
}

/// "Today", "Yesterday", "12 Oct", or "12 Oct 2025" for other years.
pub fn day_label(clock: &dyn Clock, ms: i64) -> String {
    let day = |time: LocalTime| days_from_civil(i64::from(time.year), i64::from(time.month), i64::from(time.day));
    let now = clock.local(clock.now_ms());
    let then = clock.local(ms);
    match day(now) - day(then) {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ if now.year == then.year => format!("{} {}", then.day, month_name(then.month)),
        _ => format!("{} {} {}", then.day, month_name(then.month), then.year),
    }
}

pub fn date_time(clock: &dyn Clock, value: Option<&str>) -> String {
    match time_of(value) {
        Some(ms) => format!("{}, {}", day_label(clock, ms), clock_time(clock.local(ms), clock.twelve_hour())),
        None => "Never".to_owned(),
    }
}

/// Short age such as "now", "12 min ago" or "3 days ago".
pub fn relative(clock: &dyn Clock, value: Option<&str>) -> String {
    let Some(ms) = time_of(value) else {
        return "never".to_owned();
    };
    ago(clock, ms)
}

pub fn ago(clock: &dyn Clock, ms: i64) -> String {
    let age = clock.now_ms() - ms;
    let unit = |amount: i64, name: &str| format!("{amount} {name}{} ago", if amount == 1 { "" } else { "s" });
    match age {
        _ if age < MINUTE => "just now".to_owned(),
        _ if age < HOUR => format!("{} min ago", age / MINUTE),
        _ if age < DAY => unit(age / HOUR, "hour"),
        _ if age < 60 * DAY => unit(age / DAY, "day"),
        _ => day_label(clock, ms),
    }
}

pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut amount = value as f64;
    let mut unit = 0;
    while amount >= 1024.0 && unit < UNITS.len() - 1 {
        amount /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{value} B") } else { format!("{amount:.1} {}", UNITS[unit]) }
}

pub fn count(amount: u64, singular: &str) -> String {
    if amount == 1 { format!("1 {singular}") } else { format!("{amount} {singular}s") }
}

pub fn store_name(store: &str) -> &str {
    match store {
        "steam" => "Steam",
        "epic" => "Epic",
        "gog" => "GOG",
        "local" => "Found on this device",
        "custom" => "Added by you",
        "remote" => "From R2",
        other => other,
    }
}

/// Completed and total steps, or `None` when there is nothing to show yet.
pub fn progress(completed: Option<f64>, total: Option<f64>) -> Option<(f64, f64)> {
    let total = total.filter(|value| value.is_finite() && *value > 0.0)?;
    let completed = completed.filter(|value| value.is_finite())?;
    Some((completed.clamp(0.0, total), total))
}

/// A title and a detail line for one activity event.
pub fn activity(event: &Event, game: &str) -> (String, String) {
    let subject = if game.is_empty() { String::new() } else { format!(" for {game}") };
    let own = |title: &str, detail: &str| (title.to_owned(), detail.to_owned());
    match event.kind.as_str() {
        "catalog.failed" => own("Game catalog update failed", &event.message),
        "discovery.failed" => own("Game scan failed", &event.message),
        "game.discovered" => {
            (format!("Added {}", if game.is_empty() { "a game" } else { game }), "Found during a game scan".to_owned())
        }
        "restore.completed" => {
            (format!("Restore completed{subject}"), "The previous files were backed up first".to_owned())
        }
        "restore.failed" => (format!("Restore failed{subject}"), event.message.clone()),
        "snapshot.completed" => (format!("Backup created{subject}"), "Saved locally".to_owned()),
        "snapshot.deleted" => (format!("Backup deleted{subject}"), "Removed from the selected locations".to_owned()),
        "snapshot.failed" => (format!("Backup failed{subject}"), event.message.clone()),
        "snapshot.retained" => (format!("Old backup removed{subject}"), "Removed by the retention limit".to_owned()),
        "storage.error" => own("Storage error", &event.message),
        "storage.reconcile.completed" => {
            let unreadable = event.number("invalid").unwrap_or_default() as u64;
            let detail = if unreadable == 0 {
                "Remote backups are up to date on this device".to_owned()
            } else {
                format!("Skipped {}", count(unreadable, "unreadable remote backup"))
            };
            ("R2 history refreshed".to_owned(), detail)
        }
        "sync.completed" => {
            let attention = if event.message.is_empty() { "" } else { " · Some items need attention" };
            (
                "Sync finished".to_owned(),
                format!(
                    "{} new backups · {} uploaded{attention}",
                    event.result("createdSnapshots"),
                    event.result("synced")
                ),
            )
        }
        "upload.completed" => (format!("Uploaded backup{subject}"), "Stored in R2".to_owned()),
        "upload.failed" => (format!("Upload failed{subject}"), event.message.clone()),
        _ if event.message.is_empty() => own("SaveKnot activity", "Completed"),
        _ => own("SaveKnot activity", &event.message),
    }
}

pub fn is_failure(event: &Event) -> bool {
    event.kind.ends_with(".failed") || event.kind == "storage.error"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(json: &str) -> Event {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn missing_and_invalid_times_read_as_never() {
        let clock = FixedClock(0);
        for value in ["invalid", "", "0001-01-01T00:00:00Z", "2026-13-01T00:00:00Z"] {
            assert_eq!(date_time(&clock, Some(value)), "Never", "{value}");
            assert_eq!(relative(&clock, Some(value)), "never");
        }
        assert_eq!(date_time(&clock, None), "Never");
    }

    #[test]
    fn parses_offsets_and_fractions() {
        let base = parse_time("2026-12-25T04:41:23Z").unwrap();
        assert_eq!(utc(base).hour, 4);
        assert_eq!(parse_time("2026-12-25T10:11:23+05:30"), Some(base));
        assert_eq!(parse_time("2026-12-25T04:41:23.5Z"), Some(base + 500));
        assert_eq!(parse_time("2026-12-25T04:41:23.123456789Z"), Some(base + 123));
    }

    #[test]
    fn calendar_round_trips_across_leap_years() {
        for (year, month, day) in [(1970, 1, 1), (2000, 2, 29), (2026, 12, 31), (2100, 3, 1)] {
            let time = utc(days_from_civil(year, month, day) * DAY);
            assert_eq!((i64::from(time.year), i64::from(time.month), i64::from(time.day)), (year, month, day));
        }
    }

    #[test]
    fn ages_and_days_are_readable() {
        let clock = FixedClock(parse_time("2026-12-25T12:00:00Z").unwrap());
        assert_eq!(relative(&clock, Some("2026-12-25T11:59:40Z")), "just now");
        assert_eq!(relative(&clock, Some("2026-12-25T11:00:00Z")), "1 hour ago");
        assert_eq!(relative(&clock, Some("2026-12-22T11:00:00Z")), "3 days ago");
        assert_eq!(date_time(&clock, Some("2026-12-24T23:05:00Z")), "Yesterday, 23:05");
        assert_eq!(date_time(&clock, Some("2025-10-02T09:05:00Z")), "2 Oct 2025, 09:05");
    }

    #[test]
    fn twelve_hour_clock_has_no_zero_hour() {
        let at = |hour| LocalTime { hour, minute: 5, ..LocalTime::default() };
        assert_eq!(clock_time(at(0), true), "12:05 AM");
        assert_eq!(clock_time(at(12), true), "12:05 PM");
        assert_eq!(clock_time(at(15), true), "3:05 PM");
    }

    #[test]
    fn progress_is_finite_and_clamped() {
        assert_eq!(progress(Some(0.0), Some(0.0)), None);
        assert_eq!(progress(Some(f64::NAN), Some(3.0)), None);
        assert_eq!(progress(Some(4.0), Some(f64::INFINITY)), None);
        assert_eq!(progress(None, Some(3.0)), None);
        assert_eq!(progress(Some(4.0), Some(3.0)), Some((3.0, 3.0)));
        assert_eq!(progress(Some(-4.0), Some(3.0)), Some((0.0, 3.0)));
    }

    #[test]
    fn activity_reads_as_plain_words() {
        let text = |json, game| {
            let (title, detail) = activity(&event(json), game);
            format!("{title} | {detail}")
        };
        assert_eq!(text(r#"{"type":"snapshot.completed"}"#, "Abyssus"), "Backup created for Abyssus | Saved locally");
        assert_eq!(
            text(r#"{"type":"upload.failed","message":"network unavailable"}"#, "Abyssus"),
            "Upload failed for Abyssus | network unavailable"
        );
        assert_eq!(
            text(r#"{"type":"sync.completed","data":{"result":{"createdSnapshots":2,"synced":3}}}"#, ""),
            "Sync finished | 2 new backups · 3 uploaded"
        );
        assert_eq!(text(r#"{"type":"mystery"}"#, ""), "SaveKnot activity | Completed");
    }
}
