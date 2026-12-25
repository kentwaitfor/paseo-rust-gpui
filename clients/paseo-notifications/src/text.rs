//! Texts as JavaScript trims them.

fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
}

/// Without white space around it. `None` if nothing stays.
pub(crate) fn trimmed(text: &str) -> Option<&str> {
    Some(text.trim_matches(is_space)).filter(|text| !text.is_empty())
}
