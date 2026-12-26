//! The flags of the Kitty keyboard protocol, as a program asked for them.

use std::fmt;

/// None are set if the protocol is off.
///
/// Paseo takes every number, also one without a meaning, and gives it back as JavaScript writes it.
/// So this is a number of JavaScript.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct KittyFlags(f64);

// No digits make a number that differs from itself.
impl Eq for KittyFlags {}

impl KittyFlags {
    /// `None` if these are not digits. More than fit into the largest number make it infinite.
    pub fn read(digits: &[u8]) -> Option<Self> {
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let digits = str::from_utf8(digits).ok()?;
        digits.parse().ok().map(Self)
    }

    /// Whether the protocol is on.
    pub fn any(self) -> bool {
        self.0 > 0.
    }
}

impl From<u32> for KittyFlags {
    fn from(flags: u32) -> Self {
        Self(flags.into())
    }
}

/// As JavaScript writes them.
impl fmt::Display for KittyFlags {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_infinite() {
            formatter.write_str("Infinity")
        } else if self.0 < 1e21 {
            write!(formatter, "{}", self.0)
        } else {
            let text = format!("{:e}", self.0);
            formatter.write_str(&text.replace('e', "e+"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_written_as_javascript_does() {
        let many = "9".repeat(400);
        for (digits, written) in [
            ("007", "7"),
            ("9001200425", "9001200425"),
            ("9007199254740993", "9007199254740992"),
            ("123456789012345678901", "123456789012345680000"),
            ("1000000000000000000000", "1e+21"),
            ("90012004200490012004255", "9.001200420049001e+22"),
            (&many, "Infinity"),
        ] {
            let flags = KittyFlags::read(digits.as_bytes()).expect("a number");
            assert_eq!(flags.to_string(), written);
            assert!(flags.any());
        }
        assert_eq!(KittyFlags::read(b""), None);
        assert_eq!(KittyFlags::read(b"1e3"), None);
        assert!(!KittyFlags::default().any());
    }
}
