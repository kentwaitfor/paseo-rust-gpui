//! What agents write about a schedule, in short forms.

use super::{Cadence, ScheduleError};

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;

/// A length of time as in `2h30m`, in milliseconds. A bare number counts seconds. What is neither a number nor one of
/// the units is skipped.
pub fn duration(text: &str) -> Result<i64, ScheduleError> {
    let trimmed = text.trim();
    // A number that is too large stays the largest there is, which is after the end of the calendar.
    let number = |digits: &str| digits.parse::<i64>().unwrap_or(i64::MAX);
    if !trimmed.is_empty() && trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(number(trimmed).saturating_mul(SECOND));
    }
    let mut total = None;
    let mut digits = String::new();
    for letter in trimmed.chars() {
        if letter.is_ascii_digit() {
            digits.push(letter);
            continue;
        }
        let digits = std::mem::take(&mut digits);
        let unit = match letter {
            's' => SECOND,
            'm' => MINUTE,
            'h' => HOUR,
            _ => continue,
        };
        if !digits.is_empty() {
            let part = number(&digits).saturating_mul(unit);
            total = Some(part.saturating_add(total.unwrap_or(0)));
        }
    }
    total.ok_or_else(|| ScheduleError::Duration(text.into()))
}

/// The cron expression that runs once in so many milliseconds. Not every length fits into the hours of a day.
pub fn every_as_cron(millis: i64) -> Option<String> {
    if millis <= 0 || millis % MINUTE != 0 {
        return None;
    }
    let minutes = millis / MINUTE;
    let hours = (minutes % 60 == 0).then_some(minutes / 60);
    match (minutes, hours) {
        (1..=59, _) if 60 % minutes == 0 => Some(format!("*/{minutes} * * * *")),
        (_, Some(1)) => Some("0 * * * *".into()),
        (_, Some(24)) => Some("0 0 * * *".into()),
        (_, Some(hours @ 1..=23)) if 24 % hours == 0 => Some(format!("0 */{hours} * * *")),
        _ => None,
    }
}

/// The older form of a cadence, as in `every: "5m"`.
pub fn every(text: &str) -> Result<Cadence, ScheduleError> {
    let expression = every_as_cron(duration(text)?);
    let expression = expression.ok_or_else(|| ScheduleError::Unfaithful(text.into()))?;
    Ok(Cadence::Cron {
        expression,
        zone: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_of_time_has_units_or_counts_seconds() {
        for (text, seconds) in [
            ("90", 90),
            (" 2h30m ", 9_000),
            ("x5m7", 300),
            ("1d2h", 7_200),
            ("1.5h", 18_000),
            ("0", 0),
        ] {
            assert_eq!(duration(text), Ok(seconds * SECOND), "{text}");
        }
        assert_eq!(duration("99999999999999999999h"), Ok(i64::MAX));
        let error = duration("1d").unwrap_err().to_string();
        assert_eq!(
            error,
            "Invalid duration format: 1d. Use formats like: 5m, 30s, 1h, 2h30m"
        );
        assert!(duration(" ").is_err() && duration("5 m").is_err());
    }

    #[test]
    fn only_lengths_that_divide_a_day_become_cron() {
        for (text, cron) in [
            ("60", "*/1 * * * *"),
            ("5m", "*/5 * * * *"),
            ("1h", "0 * * * *"),
            ("3h", "0 */3 * * *"),
            ("24h", "0 0 * * *"),
        ] {
            let expression = every_as_cron(duration(text).unwrap());
            assert_eq!(expression.as_deref(), Some(cron), "{text}");
        }
        for text in ["0", "30s", "7m", "90m", "5h", "25h", "48h"] {
            assert_eq!(every_as_cron(duration(text).unwrap()), None, "{text}");
        }
        let error = every("7m").unwrap_err().to_string();
        assert_eq!(
            error,
            "7m cannot be represented faithfully by five-field cron"
        );
    }
}
