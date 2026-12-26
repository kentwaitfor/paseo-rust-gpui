//! How long ago something was.

use std::time::Duration;

use jiff::{Timestamp, Zoned};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Such as "just now", "5m ago", "2h ago", "3d ago", and "Jan 15" after a week. With it comes how
/// long it stays true, but not for a date, which always does.
pub fn ago(then: Timestamp, now: &Zoned) -> (String, Option<Duration>) {
    let (label, stays) = short(then, now);
    let label = match stays {
        None => label,
        Some(_) if label == NOW => "just now".into(),
        Some(_) => format!("{label} ago"),
    };
    (label, stays)
}

const NOW: &str = "now";

/// The same in fewer letters: "now", "5m", "2h", "3d" and "Jan 15".
pub fn short(then: Timestamp, now: &Zoned) -> (String, Option<Duration>) {
    let past = now.timestamp().as_millisecond() - then.as_millisecond();
    let rest = |rest: i64| Some(Duration::from_millis(rest.max(1).unsigned_abs()));
    let (unit, letter) = match past {
        ..MINUTE => return (NOW.into(), rest(MINUTE - past)),
        MINUTE..HOUR => (MINUTE, 'm'),
        HOUR..DAY => (HOUR, 'h'),
        _ if past < 7 * DAY => (DAY, 'd'),
        _ => {
            let then = then.to_zoned(now.time_zone().clone());
            return (then.strftime("%b %-d").to_string(), None);
        }
    };
    let count = past / unit;
    (format!("{count}{letter}"), rest((count + 1) * unit - past))
}

#[cfg(test)]
mod tests {
    use jiff::tz::{TimeZone, offset};

    use super::*;

    #[test]
    fn it_gets_less_exact_with_time() {
        let noon: Timestamp = "2026-01-15T12:00:00Z".parse().expect("a time");
        let now = noon.to_zoned(TimeZone::fixed(offset(9)));
        for (past, text, stays) in [
            (-5, "just now", Some(MINUTE + 5)),
            (MINUTE - 1, "just now", Some(1)),
            (MINUTE, "1m ago", Some(MINUTE)),
            (HOUR - 1, "59m ago", Some(1)),
            (HOUR, "1h ago", Some(HOUR)),
            (DAY + HOUR, "1d ago", Some(DAY - HOUR)),
            (7 * DAY - 1, "6d ago", Some(1)),
            // Where the person is, the day has already ended.
            (7 * DAY + 11 * HOUR, "Jan 8", None),
            (40 * DAY, "Dec 6", None),
        ] {
            let then = Timestamp::from_millisecond(noon.as_millisecond() - past).expect("a time");
            let (label, rest) = ago(then, &now);
            assert_eq!(label, text);
            let stays = stays.map(|stays: i64| Duration::from_millis(stays.unsigned_abs()));
            assert_eq!(rest, stays, "{text}");
        }
    }
}
