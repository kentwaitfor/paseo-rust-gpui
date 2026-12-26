//! Numbers as American English writes them.

use crate::report::Unit;

/// Rounds the digits that a person would write, so that a half goes up. `least` and `most` are how
/// many stand after the point.
fn decimal(value: f64, least: usize, most: usize) -> String {
    let written = format!("{}", value.abs());
    let (whole, rest) = written.split_once('.').unwrap_or((&written, ""));
    let is_up = rest.as_bytes().get(most).is_some_and(|next| *next >= b'5');
    let kept = &rest[..most.min(rest.len())];
    let mut digits: Vec<u8> = whole.bytes().chain(kept.bytes()).collect();
    if is_up {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, b'1');
                break;
            }
            at -= 1;
            if digits[at] == b'9' {
                digits[at] = b'0';
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    let digits = String::from_utf8(digits).unwrap_or_default();
    let (whole, rest) = digits.split_at(digits.len() - kept.len());
    let mut rest = rest.trim_end_matches('0').to_owned();
    while rest.len() < least {
        rest.push('0');
    }
    if rest.is_empty() {
        whole.to_owned()
    } else {
        format!("{whole}.{rest}")
    }
}

/// Puts commas between the thousands.
fn grouped(number: &str) -> String {
    let (whole, rest) = number.split_at(number.find('.').unwrap_or(number.len()));
    let mut text = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text + rest
}

/// Such as `12.3K`.
fn compact(value: f64) -> String {
    const NAMES: [&str; 5] = ["", "K", "M", "B", "T"];
    let mut size = value.abs();
    let mut name = 0;
    while name + 1 < NAMES.len() {
        let is_large = size >= 1000. || decimal(size, 0, 1) == "1000";
        if !is_large {
            break;
        }
        size /= 1000.;
        name += 1;
    }
    let number = decimal(size, 0, 1);
    // Four digits stay together in this way of writing.
    let is_long = number.find('.').unwrap_or(number.len()) > 4;
    let number = if is_long { grouped(&number) } else { number };
    format!("{number}{}", NAMES[name])
}

fn signed(value: f64, unit: Unit, number: &str) -> String {
    let sign = if value < 0. { "-" } else { "" };
    let currency = if unit == Unit::Dollars { "$" } else { "" };
    format!("{sign}{currency}{number}")
}

/// Such as `$1,234.50` or `12,345`.
pub(crate) fn amount(value: f64, unit: Unit) -> String {
    let number = match unit {
        // Less than a dollar keeps the parts of a cent.
        Unit::Dollars if value != 0. && value.abs() < 1. => decimal(value, 2, 4),
        Unit::Dollars => grouped(&decimal(value, 2, 2)),
        Unit::Tokens => compact(value),
        Unit::Pieces => grouped(&decimal(value, 0, 2)),
    };
    signed(value, unit, &number)
}

/// In a few characters, such as `$14`, `$1.2K` or `420`.
pub(crate) fn short_amount(value: f64, unit: Unit) -> String {
    let is_whole = value.fract() == 0.;
    let number = match unit {
        _ if unit == Unit::Tokens || value.abs() >= 1000. => compact(value),
        _ if is_whole => decimal(value, 0, 0),
        Unit::Dollars => decimal(value, 2, 2),
        _ => decimal(value, 0, 2),
    };
    signed(value, unit, &number)
}

/// Whole, from 0 to 100, such as `31%`.
pub(crate) fn percent(value: f64) -> String {
    format!("{}%", decimal(value.clamp(0., 100.), 0, 0))
}

/// Such as `1,234`.
pub(crate) fn count(value: i64) -> String {
    grouped(&value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_written_as_people_do() {
        let dollars = |value| amount(value, Unit::Dollars);
        assert_eq!(dollars(1234.5), "$1,234.50");
        assert_eq!(dollars(0.0123), "$0.0123");
        assert_eq!(dollars(0.5), "$0.50");
        assert_eq!(dollars(0.), "$0.00");
        assert_eq!(dollars(-5.), "-$5.00");
        assert_eq!(dollars(1.005), "$1.01");
        assert_eq!(dollars(999.999), "$1,000.00");
        assert_eq!(amount(12345., Unit::Pieces), "12,345");
        assert_eq!(amount(2.5, Unit::Pieces), "2.5");
        assert_eq!(amount(1234., Unit::Tokens), "1.2K");
    }

    #[test]
    fn short_amounts_need_few_characters() {
        let dollars = |value| short_amount(value, Unit::Dollars);
        assert_eq!(dollars(14.), "$14");
        assert_eq!(dollars(12.5), "$12.50");
        assert_eq!(dollars(1234.5), "$1.2K");
        assert_eq!(short_amount(12345., Unit::Pieces), "12.3K");
        assert_eq!(short_amount(420., Unit::Pieces), "420");
        assert_eq!(short_amount(1.25, Unit::Pieces), "1.25");
        assert_eq!(short_amount(1_234_567., Unit::Tokens), "1.2M");
        assert_eq!(short_amount(999_960., Unit::Tokens), "1M");
    }

    #[test]
    fn a_share_is_whole_and_no_more_than_all() {
        let written = [30.5, 30.4, -3., 140., 99.6].map(percent);
        assert_eq!(written, ["31%", "30%", "0%", "100%", "100%"]);
        assert_eq!(count(1234), "1,234");
    }
}
