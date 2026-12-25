//! How many lines changed, in few letters.

/// Such as `1.2k`. One digit is left after the point, if it isn't zero.
pub fn compact(count: u64) -> String {
    const UNITS: [&str; 5] = ["", "k", "m", "b", "t"];
    let mut unit = 0;
    let mut size = 1_u64;
    // What would be rounded to a thousand is one of the next unit.
    while unit + 1 < UNITS.len() && tenths(count, size) >= 10_000 {
        (unit, size) = (unit + 1, size * 1000);
    }
    if unit == 0 {
        return count.to_string();
    }
    let tenths = tenths(count, size);
    let unit = UNITS[unit];
    match tenths % 10 {
        0 => format!("{}{unit}", tenths / 10),
        rest => format!("{}.{rest}{unit}", tenths / 10),
    }
}

fn tenths(count: u64, size: u64) -> u64 {
    let count = u128::from(count) * 10 + u128::from(size) / 2;
    u64::try_from(count / u128::from(size)).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the original's formatter writes them.
    #[test]
    fn large_counts_are_short() {
        let counts = [
            (0, "0"),
            (999, "999"),
            (1000, "1k"),
            (1049, "1k"),
            (1050, "1.1k"),
            (1234, "1.2k"),
            (12_345, "12.3k"),
            (999_949, "999.9k"),
            (999_950, "1m"),
            (12_345_678, "12.3m"),
        ];
        for (count, text) in counts {
            assert_eq!(compact(count), text);
        }
    }
}
