//! How long ago something was, in as few letters as possible.

use std::time::Duration;

use jiff::{Timestamp, Zoned};
use paseo_client::chat::Time;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Such as "now", "5m", "2h", "3d", and "Jan 15" after a week. With it comes when it changes, but
/// not for a date, which stays.
pub fn ago(time: Time, now: &Zoned) -> (String, Option<Time>) {
    let past = now.timestamp().as_millisecond() - time.0;
    if past < MINUTE {
        return ("now".into(), Some(Time(time.0 + MINUTE)));
    }
    if past >= 7 * DAY {
        return (date(time, now), None);
    }
    let (unit, letter) = if past < HOUR {
        (MINUTE, 'm')
    } else if past < DAY {
        (HOUR, 'h')
    } else {
        (DAY, 'd')
    };
    let count = past / unit;
    let change = Time(time.0 + (count + 1) * unit);
    (format!("{count}{letter}"), Some(change))
}

fn date(time: Time, now: &Zoned) -> String {
    let Ok(time) = Timestamp::from_millisecond(time.0) else {
        return String::new();
    };
    let time = time.to_zoned(now.time_zone().clone());
    time.strftime("%b %-d").to_string()
}

/// What [`ago`] says, for a place with more room. Dates stay as they are.
pub(crate) fn in_words(ago: String) -> String {
    match &*ago {
        "now" => "just now".into(),
        _ if ago.starts_with(|first: char| first.is_ascii_digit()) => format!("{ago} ago"),
        _ => ago,
    }
}

/// How long from now.
pub fn until(time: Time, now: &Zoned) -> Duration {
    let rest = time.0 - now.timestamp().as_millisecond();
    Duration::from_millis(rest.try_into().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn it_gets_less_exact_with_time() {
        let now = 1_768_478_400_000; // January 15, 2026, at noon.
        let zoned = Timestamp::from_millisecond(now).unwrap();
        let zoned = zoned.to_zoned(TimeZone::fixed(jiff::tz::offset(9)));
        for (past, text, rest) in [
            (-5, "now", Some(MINUTE + 5)),
            (MINUTE - 1, "now", Some(1)),
            (MINUTE, "1m", Some(MINUTE)),
            (HOUR - 1, "59m", Some(1)),
            (HOUR, "1h", Some(HOUR)),
            (DAY + HOUR, "1d", Some(DAY - HOUR)),
            (7 * DAY - 1, "6d", Some(1)),
            // Where the user is, the day has already ended.
            (7 * DAY + 11 * HOUR, "Jan 8", None),
            (40 * DAY, "Dec 6", None),
        ] {
            let (label, change) = ago(Time(now - past), &zoned);
            assert_eq!(label, text);
            assert_eq!(change.map(|Time(change)| change - now), rest, "{text}");
        }
    }
}
