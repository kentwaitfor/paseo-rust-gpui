//! Cron expressions: five fields, and the next minute that fits them.

use std::ops::RangeInclusive;

use super::{Moment, Offsets};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// Leap years and weekdays repeat after 400 years.
const DAYS_UNTIL_ALL_REPEATS: i64 = 146_097;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    #[error("Cron expressions must have 5 fields")]
    Fields,
    #[error("Invalid cron {field} {part}")]
    Part {
        field: &'static str,
        part: &'static str,
    },
    #[error("Invalid cron {0} step: use * or a range before /")]
    StepAfterNumber(&'static str),
}

struct Bounds {
    name: &'static str,
    values: RangeInclusive<u8>,
}

const BOUNDS: [Bounds; 5] = [
    Bounds {
        name: "minute",
        values: 0..=59,
    },
    Bounds {
        name: "hour",
        values: 0..=23,
    },
    Bounds {
        name: "day-of-month",
        values: 1..=31,
    },
    Bounds {
        name: "month",
        values: 1..=12,
    },
    Bounds {
        name: "day-of-week",
        values: 0..=6,
    },
];

/// The values that one field allows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Field {
    /// One bit for each value.
    allowed: u64,
    /// Whether the field begins with `*`.
    open: bool,
}

impl Field {
    fn has(&self, value: u8) -> bool {
        self.allowed & (1 << value) != 0
    }

    fn parse(source: &str, bounds: &Bounds) -> Result<Self, CronError> {
        let wrong = |part| CronError::Part {
            field: bounds.name,
            part,
        };
        let mut allowed = 0;
        for part in source.split(',') {
            if part.is_empty() {
                return Err(wrong("field"));
            }
            let (base, step) = match part.split_once('/') {
                Some((base, step)) => (base, step_of(step).ok_or(wrong("step"))?),
                None => (part, 1),
            };
            let values = if base == "*" {
                bounds.values.clone()
            } else if let Some((from, to)) = range_of(base) {
                let inside = |value: &u8| bounds.values.contains(value);
                let from = from.parse().ok().filter(inside).ok_or(wrong("range"))?;
                let to = to.parse().ok().filter(inside).ok_or(wrong("range"))?;
                if from > to {
                    return Err(wrong("range"));
                }
                from..=to
            } else {
                // Paseo once accepted a step after a number, and ignored it. Old schedules may
                // still have one, so only new schedules are refused for it.
                let value = Some(base).filter(|base| is_number(base));
                let value = value.and_then(|value| value.parse().ok());
                let value = value.filter(|value| bounds.values.contains(value));
                let value = value.ok_or(wrong("value"))?;
                value..=value
            };
            for value in values.step_by(step) {
                allowed |= 1 << value;
            }
        }
        let open = source.starts_with('*');
        Ok(Self { allowed, open })
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The step after a `/`. It has to be written as the number is usually written, so not `05`.
fn step_of(text: &str) -> Option<usize> {
    if !is_number(text) || text.starts_with('0') {
        return None;
    }
    // A step that is too large for a number leaves only the first value, as any large step.
    Some(text.parse().unwrap_or(usize::MAX))
}

fn range_of(text: &str) -> Option<(&str, &str)> {
    text.split_once('-')
        .filter(|(from, to)| is_number(from) && is_number(to))
}

/// A cron expression that has been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    minute: Field,
    hour: Field,
    day_of_month: Field,
    month: Field,
    day_of_week: Field,
}

impl Cron {
    /// Reads an expression that is already saved.
    pub fn parse(expression: &str) -> Result<Self, CronError> {
        let parts: Vec<&str> = expression.split_whitespace().collect();
        let [minute, hour, day_of_month, month, day_of_week] = parts[..] else {
            return Err(CronError::Fields);
        };
        Ok(Self {
            minute: Field::parse(minute, &BOUNDS[0])?,
            hour: Field::parse(hour, &BOUNDS[1])?,
            day_of_month: Field::parse(day_of_month, &BOUNDS[2])?,
            month: Field::parse(month, &BOUNDS[3])?,
            day_of_week: Field::parse(day_of_week, &BOUNDS[4])?,
        })
    }

    /// Checks an expression that somebody enters now.
    pub fn check_new(expression: &str) -> Result<(), CronError> {
        Self::parse(expression)?;
        for (field, bounds) in expression.split_whitespace().zip(&BOUNDS) {
            let ignored = |part: &str| {
                part.split_once('/')
                    .is_some_and(|(base, _)| is_number(base))
            };
            if field.split(',').any(ignored) {
                return Err(CronError::StepAfterNumber(bounds.name));
            }
        }
        Ok(())
    }

    /// Whether the expression allows a day. If both the day of the month and the day of the week
    /// are limited, one of them is enough.
    fn allows_day(&self, day: i64) -> bool {
        let (month, day_of_month) = month_and_day(day);
        if !self.month.has(month) {
            return false;
        }
        let by_month = self.day_of_month.has(day_of_month);
        let by_week = self.day_of_week.has(day_of_week(day));
        if self.day_of_month.open || self.day_of_week.open {
            by_month && by_week
        } else {
            by_month || by_week
        }
    }

    /// The allowed minutes of a day, in milliseconds since midnight.
    fn minutes(&self) -> Vec<i64> {
        let hours = (0..24).filter(|hour| self.hour.has(*hour));
        hours
            .flat_map(|hour| {
                let minutes = (0..60).filter(|minute| self.minute.has(*minute));
                minutes.map(move |minute| (i64::from(hour) * 60 + i64::from(minute)) * MINUTE)
            })
            .collect()
    }

    /// The first minute after a time that fits, or `None` if there is never one. The offsets are
    /// those of the time zone. Without them, the zone is UTC.
    pub fn next(&self, after: Moment, offsets: Option<&Offsets>) -> Option<Moment> {
        let first_minute = (after.0.div_euclid(MINUTE) + 1) * MINUTE;
        let first_day = first_minute.div_euclid(DAY);
        let minutes = self.minutes();
        let offset = |time| offsets.map_or(0, |offsets| offsets(Moment(time)));
        // Looks between two times in which the offset stays the same.
        let find = |start: i64, end: i64, offset: i64| {
            let (start, end) = (start + offset, end + offset);
            let days = start.div_euclid(DAY)..=(end - 1).div_euclid(DAY);
            days.filter(|day| self.allows_day(*day))
                .find_map(|day| {
                    let times = minutes.iter().map(|minute| day * DAY + minute);
                    let mut later = times.skip_while(|time| *time < start);
                    later.next().filter(|time| *time < end)
                })
                .map(|time| Moment(time - offset))
        };
        for day in first_day..first_day + DAYS_UNTIL_ALL_REPEATS + 2 {
            // A day in UTC can have parts of the day before and after it in the zone.
            let near = offsets.is_some() && (self.allows_day(day - 1) || self.allows_day(day + 1));
            if !near && !self.allows_day(day) {
                continue;
            }
            let start = (day * DAY).max(first_minute);
            let end = (day + 1) * DAY;
            let (before, after) = (offset(start), offset(end - MINUTE));
            // The clocks of a zone never change twice within a day.
            let change = if before == after {
                end
            } else {
                change_of(start, end - MINUTE, before, &offset)
            };
            let found = find(start, change, before);
            let found = found.or_else(|| (change < end).then(|| find(change, end, after))?);
            if found.is_some() {
                return found;
            }
        }
        None
    }
}

/// The minute in which the offset changes. The change is after the start, and at the end or before.
fn change_of(mut start: i64, mut end: i64, before: i64, offset: &dyn Fn(i64) -> i64) -> i64 {
    while end - start > MINUTE {
        let middle = (start + end).div_euclid(2 * MINUTE) * MINUTE;
        if offset(middle) == before {
            start = middle;
        } else {
            end = middle;
        }
    }
    end
}

/// The month and the day of the month, for a day counted from January 1, 1970.
fn month_and_day(day: i64) -> (u8, u8) {
    // The years of this calculation begin in March, so that a leap day is the last day of one.
    let day = (day + 719_468).rem_euclid(DAYS_UNTIL_ALL_REPEATS);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    // Both are far below 256.
    (month as u8, day_of_month as u8)
}

/// The day of the week. Sunday is 0, and January 1, 1970 was a Thursday.
fn day_of_week(day: i64) -> u8 {
    (day + 4).rem_euclid(7) as u8
}

#[cfg(test)]
mod tests {
    use super::super::Zones;
    use super::super::tests::{NOW, TwoZones, later};
    use super::*;

    fn moment(day: i64, minutes: i64) -> Moment {
        Moment(day * DAY + minutes * MINUTE)
    }

    /// The day from January 1, 1970.
    fn day(year: i64, month: u8, day_of_month: u8) -> i64 {
        let near = (year - 1970) * 365;
        let is_it = |day: &i64| month_and_day(*day) == (month, day_of_month);
        // The leap days before the year, by the rule for centuries.
        let leaps = |year: i64| year / 4 - year / 100 + year / 400;
        let first = near + leaps(year - 1) - leaps(1969);
        (first..first + 366).find(is_it).unwrap()
    }

    fn next(expression: &str, after: Moment) -> Option<Moment> {
        Cron::parse(expression).unwrap().next(after, None)
    }

    #[test]
    fn days_have_their_month_and_weekday() {
        assert_eq!(month_and_day(0), (1, 1));
        assert_eq!(month_and_day(-1), (12, 31));
        assert_eq!(month_and_day(day(2028, 2, 29)), (2, 29));
        assert_eq!(day_of_week(day(2026, 10, 19)), 1);
        assert_eq!(moment(day(2026, 1, 1), 0), NOW);
    }

    /// From Paseo's tests of its cron expressions.
    #[test]
    fn a_wrong_expression_says_what_is_wrong() {
        let said = |expression| Cron::check_new(expression).unwrap_err().to_string();
        assert_eq!(said("* * *"), "Cron expressions must have 5 fields");
        assert_eq!(said("*/5/2 * * * *"), "Invalid cron minute step");
        assert_eq!(said("*/05 * * * *"), "Invalid cron minute step");
        assert_eq!(said("60 * * * *"), "Invalid cron minute value");
        assert_eq!(said("300 * * * *"), "Invalid cron minute value");
        assert_eq!(said("* 24 * * *"), "Invalid cron hour value");
        assert_eq!(said("* * 31-1 * *"), "Invalid cron day-of-month range");
        assert_eq!(said("* * * */0 *"), "Invalid cron month step");
        assert_eq!(said("* * * * mon"), "Invalid cron day-of-week value");
        assert_eq!(said("1,, * * * *"), "Invalid cron minute field");
        let after_number = "Invalid cron day-of-month step: use * or a range before /";
        assert_eq!(said("* * 1/2 * *"), after_number);
        assert_eq!(Cron::check_new("*/5 9-17 * 1,6 1-5"), Ok(()));
    }

    #[test]
    fn an_old_step_after_a_number_is_ignored() {
        let at_five = Some(moment(day(2026, 1, 1), 5));
        assert_eq!(next("5/15 * * * *", NOW), at_five);
        assert_eq!(next("5/15 * * * *", later(5)), Some(later(65)));
    }

    #[test]
    fn steps_begin_at_the_start_of_the_range() {
        let field = Field::parse("5-59/15", &BOUNDS[0]).unwrap();
        let has: Vec<u8> = (0..60).filter(|minute| field.has(*minute)).collect();
        assert_eq!(has, [5, 20, 35, 50]);
    }

    /// From Paseo's tests of the next run.
    #[test]
    fn one_of_two_limited_days_is_enough() {
        let nine = 9 * 60;
        let cases = [
            ("0 9 1 * 1", (30, 10 * 60), (2026, 11, 1)),
            ("0 9 1 * *", (17, 0), (2026, 11, 1)),
            ("0 9 * * 1", (17, 0), (2026, 10, 19)),
            ("0 9 */2 * 1", (19, nine), (2026, 11, 9)),
            ("0 9 1-31 * 1", (17, 0), (2026, 10, 17)),
            ("0 9 1,15 * 5", (17, 0), (2026, 10, 23)),
        ];
        for (expression, (after, minutes), (year, month, on)) in cases {
            let after = moment(day(2026, 10, after), minutes);
            let expected = Some(moment(day(year, month, on), nine));
            assert_eq!(next(expression, after), expected, "{expression}");
        }
    }

    #[test]
    fn rare_days_are_found_and_impossible_ones_are_not() {
        let from = |year, month, on| moment(day(year, month, on), 0);
        let leap = next("0 0 29 2 *", from(2096, 2, 29));
        assert_eq!(leap, Some(from(2104, 2, 29)));
        let on_sunday = next("0 0 29 2 */7", from(2088, 2, 29));
        assert_eq!(on_sunday, Some(from(2128, 2, 29)));
        assert_eq!(next("0 0 30 2 *", NOW), None);
        assert_eq!(next("0 0 31 2,4,6,9,11 *", NOW), None);
    }

    #[test]
    fn times_are_those_of_the_zone() {
        let ahead = TwoZones.offsets("Ahead").unwrap();
        let midnight = Cron::parse("0 0 1 1 *").unwrap();
        // Two hours before the year begins in UTC.
        let new_year = Moment(NOW.0 - 120 * MINUTE);
        let before = Moment(new_year.0 - MINUTE);
        assert_eq!(midnight.next(before, Some(&ahead)), Some(new_year));
    }

    #[test]
    fn a_time_that_the_clocks_skip_never_comes() {
        // The clocks go from 21:00 to 22:00, two hours after NOW.
        let changing = TwoZones.offsets("Changing").unwrap();
        let next = |expression, after| {
            let cron = Cron::parse(expression).unwrap();
            cron.next(after, Some(&changing))
        };
        assert_eq!(next("59 20 * * *", NOW), Some(later(119)));
        assert_eq!(next("0 22 * * *", NOW), Some(later(120)));
        let half_past_nine = next("30 21 * * *", NOW);
        assert_eq!(half_past_nine, Some(later(24 * 60 + 90)));
    }
}
