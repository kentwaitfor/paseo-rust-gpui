//! The order that JavaScript gives to names of commands.

use std::cmp::Ordering;

/// Signs come before digits, and those before letters.
const SIGNS: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

pub(crate) fn by_name(one: &str, two: &str) -> Ordering {
    let weights = |name: &str| -> Vec<_> {
        let letters = name.chars().flat_map(char::to_lowercase);
        letters
            .map(|letter| match SIGNS.find(letter) {
                Some(place) => (false, place, letter),
                None => (true, 0, letter),
            })
            .collect()
    };
    // Small letters come first where nothing else differs.
    let capitals = |name: &str| -> Vec<_> { name.chars().map(char::is_uppercase).collect() };
    weights(one)
        .cmp(&weights(two))
        .then_with(|| capitals(one).cmp(&capitals(two)))
}
