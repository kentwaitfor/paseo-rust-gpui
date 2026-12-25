//! The order of names in lists, which is that of JavaScript's `localeCompare`.

use std::cmp::Ordering;

/// Everything on the keyboard but letters, as the Unicode Collation Algorithm sorts it.
const SIGNS: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";
/// The accented letters of western Europe, in the order of their accents, and what they stand for.
const ACCENTED: &str = "áàâåäãçéèêëíìîïñóòôöõúùûüýÿ";
const PLAIN: &str = "aaaaaaceeeeiiiinooooouuuuyy";
/// The place of `a`, behind all signs.
const LETTERS: u32 = 0x100;
/// The place of the first letter that has none of its own here. Those follow by their code.
const OTHERS: u32 = 0x200;

/// Compares two names. First only their letters and signs count, then the accents, and then a small
/// letter comes before its capital. Letters from beyond western Europe are in the order of their codes.
pub fn by_language(a: &str, b: &str) -> Ordering {
    let compare = |part: fn(&Weight) -> Option<u32>| {
        let weights = |name: &str| -> Vec<u32> {
            let weights = name.chars().flat_map(char::to_lowercase).map(weigh);
            weights.filter_map(|weight| part(&weight)).collect()
        };
        weights(a).cmp(&weights(b))
    };
    let capitals = |name: &str| -> Vec<bool> { name.chars().map(char::is_uppercase).collect() };
    compare(|weight| weight.letter)
        .then_with(|| compare(|weight| Some(weight.accent)))
        .then_with(|| capitals(a).cmp(&capitals(b)))
}

/// Compares two names as JavaScript does with `numeric` and the `base` sensitivity. A number in a name
/// counts as a whole, and capitals and accents do not count.
pub fn by_number(a: &str, b: &str) -> Ordering {
    parts(a).cmp(&parts(b))
}

/// The place of each letter, and for a number also how long it is and its digits.
fn parts(name: &str) -> Vec<(u32, usize, String)> {
    let mut all: Vec<(u32, usize, String)> = vec![];
    let mut is_number = false;
    for letter in name.chars().flat_map(char::to_lowercase) {
        let was_number = std::mem::replace(&mut is_number, letter.is_ascii_digit());
        if !is_number {
            all.extend(weigh(letter).letter.map(|place| (place, 0, String::new())));
            continue;
        }
        if !was_number {
            let place = weigh('0').letter.unwrap_or_default();
            all.push((place, 0, String::new()));
        }
        // Zeros at the start say nothing.
        if let Some((_, length, digits)) = all.last_mut()
            && (letter != '0' || !digits.is_empty())
        {
            *length += 1;
            digits.push(letter);
        }
    }
    all
}

struct Weight {
    /// `None` for what does not count as a letter or sign, such as an accent that stands alone.
    letter: Option<u32>,
    accent: u32,
}

fn weigh(letter: char) -> Weight {
    let plain = |letter: Option<u32>| Weight { letter, accent: 0 };
    let place = |among: &str| among.chars().position(|other| other == letter);
    if letter.is_ascii_lowercase() {
        return plain(Some(LETTERS + u32::from(letter)));
    }
    if let Some(place) = place(SIGNS) {
        return plain(u32::try_from(place).ok());
    }
    if letter.is_control() {
        return plain(None);
    }
    if let Some(place) = place(ACCENTED) {
        let stands_for = PLAIN.chars().nth(place).map(u32::from);
        return Weight {
            letter: stands_for.map(|letter| LETTERS + letter),
            accent: u32::try_from(place).map_or(1, |place| place + 1),
        };
    }
    match letter {
        '\u{300}'..='\u{36f}' => Weight {
            letter: None,
            accent: u32::from(letter),
        },
        other => plain(Some(OTHERS + u32::from(other))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `localeCompare` makes of these names.
    const SORTED: [&str; 35] = [
        "", "_", "-", ".github", "(a)", "@b", "$", "0", "10", "2", "a", "A", "ä", "a b", "a_b",
        "a-b", "a.b", "a/b", "a/B", "A/b", "a$", "ab", "aB", "Ab", "AB", "e", "é", "É", "ea", "f",
        "n", "ñ", "o", "z", "中",
    ];

    #[test]
    fn sorts_as_javascript_does() {
        for pair in SORTED.windows(2) {
            assert_eq!(by_language(pair[0], pair[1]), Ordering::Less, "{pair:?}");
            assert_eq!(by_language(pair[1], pair[0]), Ordering::Greater, "{pair:?}");
        }
        assert_eq!(by_language("é", "é"), Ordering::Equal);
        assert_eq!(by_language("e\u{301}a", "eb"), Ordering::Less);
        assert_eq!(by_language("ä", "á"), Ordering::Greater);
    }

    #[test]
    fn a_number_can_count_as_a_whole() {
        let sorted = [
            "", "-", "2", "10", "a", "A 2", "a 10", "a1", "a02", "a10", "ab", "É", "f",
        ];
        for pair in sorted.windows(2) {
            assert_eq!(by_number(pair[0], pair[1]), Ordering::Less, "{pair:?}");
            assert_eq!(by_number(pair[1], pair[0]), Ordering::Greater, "{pair:?}");
        }
        for (a, b) in [("Web", "web"), ("é", "E"), ("a01", "a1"), ("0", "00")] {
            assert_eq!(by_number(a, b), Ordering::Equal, "{a} {b}");
        }
    }
}
