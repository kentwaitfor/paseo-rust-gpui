//! Times and time zones as Paseo writes and reads them.

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};
use paseo_core::schedules::{Moment, Offsets, Zones};

const MINUTE: i64 = 60_000;

/// The time zones that this computer knows, and those that are only a distance, such as `+05:30`.
pub struct Clocks;

impl Zones for Clocks {
    fn offsets(&self, name: &str) -> Option<Offsets> {
        let zone = distance(name).or_else(|| TimeZone::get(name).ok())?;
        Some(Box::new(move |moment| {
            let seconds = zone.to_offset(timestamp(moment)).seconds();
            i64::from(seconds / 60) * MINUTE
        }))
    }
}

/// `+05:30`, `+0530` or `+05`.
fn distance(name: &str) -> Option<TimeZone> {
    let sign = match name.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let rest = &name[1..];
    let (hours, minutes) = match rest.len() {
        2 => (rest, "00"),
        4 => (rest.get(..2)?, rest.get(2..)?),
        5 => rest.split_once(':')?,
        _ => return None,
    };
    let number = |text: &str, end: i32| {
        let is_number = text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_digit());
        let number: i32 = text.parse().ok().filter(|_| is_number)?;
        (number < end).then_some(number)
    };
    let seconds = number(hours, 24)? * 3600 + number(minutes, 60)? * 60;
    let offset = Offset::from_seconds(sign * seconds).ok()?;
    Some(TimeZone::fixed(offset))
}

pub fn now() -> Moment {
    Moment(Timestamp::now().as_millisecond())
}

fn timestamp(Moment(millis): Moment) -> Timestamp {
    Timestamp::from_millisecond(millis).unwrap_or(match millis < 0 {
        true => Timestamp::MIN,
        false => Timestamp::MAX,
    })
}

/// Such as `2026-01-01T00:00:00.000Z`. A time after the year 9999 is written as the end of that year.
pub fn written(moment: Moment) -> String {
    format!("{:.3}", timestamp(moment))
}

/// Reads a time as JavaScript does. A date alone is in UTC, and a time without a zone is in that of this computer.
pub fn read(text: &str) -> Option<Moment> {
    let text = text.trim();
    let is_date = text.len() == "2026-01-01".len();
    let time = if let Ok(time) = text.parse::<Timestamp>() {
        time
    } else if let Some(date) = text.parse::<Date>().ok().filter(|_| is_date) {
        TimeZone::UTC
            .to_timestamp(date.to_datetime(Time::midnight()))
            .ok()?
    } else if let Ok(time) = text.parse::<DateTime>() {
        TimeZone::system().to_timestamp(time).ok()?
    } else {
        jiff::fmt::rfc2822::parse(text).ok()?.timestamp()
    };
    Some(Moment(time.as_millisecond()))
}

#[cfg(test)]
mod tests {
    use paseo_core::schedules::Cadence;

    use super::*;

    /// The run after a time, as text.
    fn next(expression: &str, zone: &str, after: &str) -> Result<String, String> {
        let cadence = Cadence::Cron {
            expression: expression.into(),
            zone: Some(zone.into()),
        };
        let next = cadence.next(read(after).unwrap(), &Clocks);
        next.map(written).map_err(|error| error.to_string())
    }

    // After Paseo 0.22.4, packages/server/src/server/schedule/cron.test.ts: the tests with real time zones.
    #[test]
    fn a_time_of_day_is_that_of_the_zone() {
        const NEW_YORK: &str = "America/New_York";
        const LINE: &str = "Pacific/Kiritimati";
        let cases = [
            (
                "0 9 1 * 1",
                NEW_YORK,
                "2026-10-17T00:00:00.000Z",
                "2026-10-19T13:00:00.000Z",
            ),
            (
                "0 9 * * 1-5",
                NEW_YORK,
                "2026-01-05T13:59:30.000Z",
                "2026-01-05T14:00:00.000Z",
            ),
            (
                "0 9 * * 1-5",
                NEW_YORK,
                "2026-07-06T12:59:30.000Z",
                "2026-07-06T13:00:00.000Z",
            ),
            // One o'clock comes twice on that day.
            (
                "30 1 1 11 *",
                NEW_YORK,
                "2026-11-01T05:29:30.000Z",
                "2026-11-01T05:30:00.000Z",
            ),
            (
                "30 1 1 11 *",
                NEW_YORK,
                "2026-11-01T05:30:00.000Z",
                "2026-11-01T06:30:00.000Z",
            ),
            // Half past two does not come on March 14, 2027.
            (
                "30 2 14 3 *",
                NEW_YORK,
                "2026-03-14T06:30:00.000Z",
                "2028-03-14T06:30:00.000Z",
            ),
            (
                "0 0 29 2 *",
                NEW_YORK,
                "2026-10-17T00:00:00.000Z",
                "2028-02-29T05:00:00.000Z",
            ),
            (
                "0 0 29 2 *",
                LINE,
                "2026-10-17T00:00:00.000Z",
                "2028-02-28T10:00:00.000Z",
            ),
            (
                "0 0 1 1 *",
                LINE,
                "2026-12-30T23:59:00.000Z",
                "2026-12-31T10:00:00.000Z",
            ),
            (
                "0 0 1 1 *",
                "Etc/GMT+12",
                "2026-12-31T23:59:00.000Z",
                "2027-01-01T12:00:00.000Z",
            ),
            (
                "0 0 31 2,4,6,9,11,12 *",
                NEW_YORK,
                "2026-10-17T00:00:00.000Z",
                "2026-12-31T05:00:00.000Z",
            ),
        ];
        for (expression, zone, after, expected) in cases {
            let found = next(expression, zone, after);
            assert_eq!(found.as_deref(), Ok(expected), "{expression} in {zone}");
        }
        for (expression, after) in [
            ("30 2 8-14 3 */7", "2026-01-01T00:00:00.000Z"),
            ("0 0 31 2,4,6,9,11 *", "2026-10-17T00:00:00.000Z"),
            ("0 0 31 2,4,6,9,11 */2", "2026-10-17T00:00:00.000Z"),
        ] {
            let error =
                format!("Unable to compute next run time for cron expression: {expression}");
            assert_eq!(next(expression, NEW_YORK, after), Err(error));
        }
    }

    #[test]
    fn a_zone_can_be_a_distance() {
        let ahead = |name: &str| {
            Clocks
                .offsets(name)
                .map(|offsets| offsets(Moment(0)) / MINUTE)
        };
        assert_eq!(ahead("+05:30"), Some(330));
        assert_eq!(ahead("-0330"), Some(-210));
        assert_eq!(ahead("+09"), Some(540));
        assert_eq!(ahead("UTC"), Some(0));
        for name in ["Not/AZone", "+5", "+24:00", "+05:60", "+", "+0a", "+é"] {
            assert_eq!(ahead(name), None, "{name}");
        }
    }

    #[test]
    fn times_are_read_as_javascript_reads_them() {
        let read = |text: &str| super::read(text).map(written);
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            read("2026-01-02T03:04:05.678Z"),
            some("2026-01-02T03:04:05.678Z")
        );
        assert_eq!(read("2026-01-02"), some("2026-01-02T00:00:00.000Z"));
        assert_eq!(
            read("2026-01-02T03:04:05+09:00"),
            some("2026-01-01T18:04:05.000Z")
        );
        assert_eq!(
            read("Fri, 02 Jan 2026 03:04:05 GMT"),
            some("2026-01-02T03:04:05.000Z")
        );
        assert!(read("2026-01-02T03:04").is_some());
        assert_eq!(read("tomorrow"), None);
    }

    #[test]
    fn a_time_after_the_last_year_is_still_a_time() {
        assert!(written(Moment(8_640_000_000_000_000)).starts_with("9999-12-"));
    }
}
