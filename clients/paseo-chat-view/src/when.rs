//! When something happened, in words.

use jiff::civil::Weekday;
use jiff::{Timestamp, Zoned};
use paseo_client::chat::Time;

/// Such as "10:11 PM" today, "Wednesday 10:11 PM" in the six days before, and
/// "May 14, 2026, 10:11 PM" at any other time.
pub(crate) fn when(time: Time, now: &Zoned) -> String {
    let Ok(time) = Timestamp::from_millisecond(time.0) else {
        return String::new();
    };
    let time = time.to_zoned(now.time_zone().clone());
    let clock = time.strftime("%-I:%M %p");
    let days_ago = (now.date() - time.date()).get_days();
    match days_ago {
        0 => clock.to_string(),
        1..7 => format!("{} {clock}", name(time.weekday())),
        _ => format!("{}, {clock}", time.strftime("%b %-d, %Y")),
    }
}

fn name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Monday",
        Weekday::Tuesday => "Tuesday",
        Weekday::Wednesday => "Wednesday",
        Weekday::Thursday => "Thursday",
        Weekday::Friday => "Friday",
        Weekday::Saturday => "Saturday",
        Weekday::Sunday => "Sunday",
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{DateTime, date};
    use jiff::tz::TimeZone;

    use super::*;

    /// The cases are those of the original's own tests, and those next to them.
    #[test]
    fn the_day_is_told_as_far_as_it_is_needed() {
        let zone = TimeZone::fixed(jiff::tz::offset(9));
        let at = |time: DateTime| time.to_zoned(zone.clone()).expect("a time that there is");
        let thursday = date(2026, 5, 14).at(17, 30, 0, 0);
        let friday = date(2026, 9, 25).at(11, 47, 0, 0);
        for (time, now, text) in [
            (date(2026, 5, 14).at(12, 23, 0, 0), thursday, "12:23 PM"),
            (date(2026, 5, 14).at(0, 5, 0, 0), thursday, "12:05 AM"),
            (
                date(2026, 5, 13).at(23, 59, 0, 0),
                thursday,
                "Wednesday 11:59 PM",
            ),
            (
                date(2026, 5, 11).at(22, 12, 0, 0),
                thursday,
                "Monday 10:12 PM",
            ),
            (
                date(2026, 9, 18).at(12, 2, 0, 0),
                friday,
                "Sep 18, 2026, 12:02 PM",
            ),
            (
                date(2026, 4, 1).at(9, 5, 0, 0),
                thursday,
                "Apr 1, 2026, 9:05 AM",
            ),
            // A clock can be wrong.
            (
                date(2026, 5, 15).at(9, 5, 0, 0),
                thursday,
                "May 15, 2026, 9:05 AM",
            ),
        ] {
            let time = Time(at(time).timestamp().as_millisecond());
            assert_eq!(when(time, &at(now)), text);
        }
    }
}
