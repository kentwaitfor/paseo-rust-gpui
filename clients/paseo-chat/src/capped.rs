//! A very long message shows only its start.

use unicode_segmentation::UnicodeSegmentation;

/// In UTF-16 units, as the original counts.
const MOST: usize = 32_000;

/// The part of a message to show, if that is not all of it.
#[must_use]
pub fn capped(message: &str) -> Option<&str> {
    // A letter takes no more units than bytes.
    if message.len() <= MOST || message.encode_utf16().count() <= MOST {
        return None;
    }
    let mut units = 0;
    // The first letter that reaches beyond the end is left out as a whole.
    let end = message.grapheme_indices(true).find_map(|(at, letter)| {
        units += letter.encode_utf16().count();
        (units > MOST).then_some(at)
    });
    Some(&message[..end.unwrap_or(message.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_that_fits_stays_whole() {
        assert_eq!(capped(&"a".repeat(MOST)), None);
        assert_eq!(capped(&"é".repeat(MOST)), None);
    }

    #[test]
    fn it_does_not_cut_a_letter() {
        assert_eq!(capped(&"a".repeat(MOST + 1)).map(str::len), Some(MOST));
        let family = "👨‍👩‍👧";
        let text = format!("{}{family}", "a".repeat(MOST - 1));
        assert_eq!(capped(&text).map(str::len), Some(MOST - 1));
    }
}
