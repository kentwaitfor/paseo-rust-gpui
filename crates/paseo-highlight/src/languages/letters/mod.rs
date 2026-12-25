//! Which characters can be in names, beyond ASCII too.

#[rustfmt::skip]
mod table;

/// The same as in `compare/letters.mjs`.
#[derive(Clone, Copy)]
pub enum Letters {
    /// The start of a name in Unicode.
    Start = 1,
    /// The rest of a name in Unicode.
    Continue = 2,
    /// The start of a name in Unicode, but no capital letter.
    SmallStart = 4,
    /// Any letter or number.
    Any = 8,
    /// Punctuation and symbols.
    Sign = 16,
}

impl Letters {
    /// Whether a code point is in this set. Halves of a character and -1 never are.
    pub fn has(self, code: i32) -> bool {
        let Ok(code) = u32::try_from(code) else {
            return false;
        };
        let after = table::CHANGES.partition_point(|change| change >> 5 <= code);
        table::CHANGES[after - 1] & self as u32 != 0
    }
}
