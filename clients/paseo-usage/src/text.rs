//! What people read. The words are Paseo's.

use jiff::{Timestamp, Zoned};

use crate::amount::{amount, count, percent};
use crate::preferences::DisplayAs;
use crate::report::{Amount, Balance, Problem, Trouble};

pub const REFRESH_FAILED: &str = "Unable to refresh usage";
pub const NO_HOSTS: &str = "No connected hosts";
pub const LOADING: &str = "Loading usage...";
pub const EMPTY: &str = "No usage data";
pub const ERROR_TITLE: &str = "Unable to load usage";
pub const ALL_HIDDEN: &str = "No usage sources shown";
/// What stands in place of a value that nobody told.
pub const UNKNOWN: &str = "—";

/// Such as `31% used` or `69% left`.
pub fn share(value: f64, display: DisplayAs) -> String {
    let share = percent(value);
    match display {
        DisplayAs::Used => format!("{share} used"),
        DisplayAs::Remaining => format!("{share} left"),
    }
}

/// What a row says of a balance, and how much of its limit is used, in percent.
pub fn balance(balance: &Balance) -> (String, Option<f64>) {
    let write = |value| amount(value, balance.unit);
    match balance.amount() {
        Some(Amount::OfLimit { used, limit }) => {
            let text = used.map_or_else(|| UNKNOWN.into(), write);
            let share = used.map(|used| used / limit * 100.);
            (format!("{text} / {}", write(limit)), share)
        }
        Some(Amount::Remaining(left)) => (format!("{} left", write(left)), None),
        Some(Amount::Used(used)) => (write(used), None),
        None => (UNKNOWN.into(), None),
    }
}

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// In two units, such as `2d 23h`. `None` once the time has come.
fn time_until(at: Timestamp, now: Timestamp) -> Option<String> {
    let left = at.as_millisecond() - now.as_millisecond();
    if left <= 0 {
        return None;
    }
    let (days, hours, minutes) = (left / DAY, left % DAY / HOUR, left % HOUR / MINUTE);
    let two = |more: String, less: i64, unit: &str| match less {
        0 => more,
        less => format!("{more} {less}{unit}"),
    };
    Some(match (days, hours) {
        (1, 0) => "24h".into(),
        (1.., _) => two(format!("{}d", count(days)), hours, "h"),
        (_, 1..) => two(format!("{hours}h"), minutes, "m"),
        _ => format!("{minutes}m"),
    })
}

/// How long until it resets. `is_retained` if nobody knows whether it did since.
pub fn resets_in(at: Timestamp, is_retained: bool, now: Timestamp) -> String {
    match time_until(at, now) {
        Some(left) => format!("resets in {left}"),
        None if is_retained => "Reset time passed".into(),
        None => "resetting now".into(),
    }
}

/// `None` once the time has come.
pub fn retrying_in(at: Timestamp, now: Timestamp) -> Option<String> {
    Some(format!("Retrying in {}", time_until(at, now)?))
}

/// What a user learns who asks again although the source wants to be left alone.
pub fn deferred(at: Timestamp, now: Timestamp) -> Option<String> {
    let left = time_until(at, now)?;
    Some(format!("Rate limited · retrying in {left}"))
}

/// Such as `3:00 PM` today, `Fri 11:59 AM` in the six days after, and `Thu, Nov 5, 10:00 AM` later.
/// `None` once the time has come.
pub fn clock(at: Timestamp, now: &Zoned) -> Option<String> {
    if at <= now.timestamp() {
        return None;
    }
    let at = at.to_zoned(now.time_zone().clone());
    let time = at.strftime("%-I:%M %p");
    let days = (at.date() - now.date()).get_days();
    Some(match days {
        0 => time.to_string(),
        ..=6 => format!("{} {time}", at.strftime("%a")),
        _ => format!("{}, {time}", at.strftime("%a, %b %-d")),
    })
}

/// How long ago it was.
pub fn ago(at: Timestamp, now: Timestamp) -> String {
    let past = now.as_millisecond() - at.as_millisecond();
    match past {
        ..MINUTE => "just now".into(),
        MINUTE..HOUR => format!("{}m ago", past / MINUTE),
        HOUR..DAY => format!("{}h ago", past / HOUR),
        _ => format!("{}d ago", count(past / DAY)),
    }
}

fn remedy(command: Option<&str>) -> String {
    match command {
        Some(command) if !command.is_empty() => format!("Run {command} to refresh it."),
        _ => "Sign in again.".into(),
    }
}

/// Why an account has nothing to tell.
pub fn problem(problem: &Problem, now: Timestamp) -> String {
    match problem {
        Problem::NoQuota(why) => why.clone(),
        Problem::Rejected {
            status,
            refreshed_by,
        } => {
            let remedy = remedy(refreshed_by.as_deref());
            format!("Login rejected (HTTP {status}). {remedy}")
        }
        Problem::Expired { at, refreshed_by } => {
            let ago = at.map(|at| ago(at, now)).unwrap_or_default();
            format!("Login expired {ago}. {}", remedy(refreshed_by.as_deref()))
        }
    }
}

/// Why an attempt failed, and when the next one is.
pub fn trouble(trouble: &Trouble, now: Timestamp) -> String {
    match trouble {
        Trouble::Unavailable(why) => problem(why, now),
        Trouble::Error { error, retry_at } => match retry_at.and_then(|at| retrying_in(at, now)) {
            Some(retry) => format!("{error} {retry}"),
            None => error.clone(),
        },
    }
}

/// When the values are from. `deferral` is until when the source wants to be left alone.
pub fn freshness(
    at: Option<Timestamp>,
    is_retained: bool,
    deferral: Option<Timestamp>,
    now: Timestamp,
) -> String {
    let fresh = match at.map(|at| ago(at, now)) {
        Some(ago) if is_retained => format!("Last updated {ago}"),
        Some(ago) => format!("Updated {ago}"),
        None => "No successful update".into(),
    };
    match deferral.and_then(|at| retrying_in(at, now)) {
        Some(retry) => format!("{fresh} · {retry}"),
        None => fresh,
    }
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn within(minutes: i64) -> Timestamp {
        NOW + minutes.minutes()
    }

    #[test]
    fn it_counts_down_in_two_units() {
        let (hour, day) = (60, 24 * 60);
        for (minutes, text) in [
            (2 * day + 23 * hour + 10, "2d 23h"),
            (4 * hour + 59, "4h 59m"),
            (hour, "1h"),
            (37, "37m"),
            (day, "24h"),
            (day + 30, "24h"),
            (day + hour, "1d 1h"),
            (2 * day, "2d"),
        ] {
            let text = format!("resets in {text}");
            assert_eq!(resets_in(within(minutes), false, NOW), text);
        }
        assert_eq!(resets_in(NOW + 59.seconds(), false, NOW), "resets in 0m");
        assert_eq!(resets_in(NOW, false, NOW), "resetting now");
        assert_eq!(resets_in(NOW, true, NOW), "Reset time passed");
    }

    #[test]
    fn the_exact_time_goes_by_days_of_the_calendar() {
        let new_york = TimeZone::fixed(jiff::tz::offset(-5));
        let at = |month, day, hour, minute| {
            let time = date(2026, month, day).at(hour, minute, 0, 0);
            time.to_zoned(new_york.clone()).unwrap()
        };
        let now = at(10, 29, 12, 0);
        let clock = |time: Zoned| clock(time.timestamp(), &now);
        for (time, text) in [
            (at(10, 29, 15, 0), "3:00 PM"),
            (at(10, 30, 11, 59), "Fri 11:59 AM"),
            (at(11, 4, 15, 0), "Wed 3:00 PM"),
            (at(11, 5, 10, 0), "Thu, Nov 5, 10:00 AM"),
            (at(11, 6, 15, 0), "Fri, Nov 6, 3:00 PM"),
        ] {
            assert_eq!(clock(time).as_deref(), Some(text));
        }
        assert_eq!(clock(now.clone()), None);
    }

    #[test]
    fn problems_say_what_helps() {
        let expired = Problem::Expired {
            at: Some(NOW),
            refreshed_by: Some("tool login".into()),
        };
        let now = within(120);
        assert_eq!(
            problem(&expired, now),
            "Login expired 2h ago. Run tool login to refresh it."
        );
        let rejected = Problem::Rejected {
            status: 401,
            refreshed_by: None,
        };
        assert_eq!(
            problem(&rejected, now),
            "Login rejected (HTTP 401). Sign in again."
        );
        let error = Trouble::Error {
            error: "Too many requests.".into(),
            retry_at: Some(within(125)),
        };
        assert_eq!(trouble(&error, now), "Too many requests. Retrying in 5m");
        assert_eq!(trouble(&error, within(125)), "Too many requests.");
    }

    #[test]
    fn values_say_how_fresh_they_are() {
        let now = within(3 * 24 * 60);
        assert_eq!(freshness(Some(NOW), false, None, now), "Updated 3d ago");
        assert_eq!(freshness(Some(NOW), true, None, now), "Last updated 3d ago");
        assert_eq!(freshness(None, false, None, now), "No successful update");
        let later = now + 10.minutes();
        assert_eq!(
            freshness(Some(now), false, Some(later), now),
            "Updated just now · Retrying in 10m"
        );
    }
}
