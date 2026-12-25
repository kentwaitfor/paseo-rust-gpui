//! The names of the folders of new worktrees.

const FIRST: [&str; 64] = [
    "amber", "ancient", "autumn", "bold", "brave", "breezy", "bright", "brisk", "calm", "candid",
    "cheerful", "clever", "cosmic", "cozy", "crisp", "curious", "daring", "deep", "eager", "early",
    "fair", "fearless", "fleet", "fluent", "gentle", "gleaming", "golden", "graceful", "happy",
    "hidden", "honest", "humble", "jolly", "keen", "kind", "lively", "loyal", "lucid", "lucky",
    "mellow", "merry", "mighty", "misty", "nimble", "noble", "patient", "playful", "polite",
    "proud", "quick", "quiet", "rapid", "rustic", "serene", "silent", "silver", "steady", "sunny",
    "swift", "tidy", "vivid", "warm", "wise", "young",
];
const SECOND: [&str; 64] = [
    "acorn", "anchor", "aspen", "badger", "beacon", "birch", "breeze", "bridge", "brook", "canyon",
    "cedar", "cliff", "clover", "comet", "coral", "crane", "delta", "dune", "ember", "falcon",
    "fern", "field", "finch", "fjord", "forest", "fox", "garden", "glacier", "grove", "harbor",
    "hawk", "heron", "hill", "island", "lagoon", "lake", "lantern", "lark", "lynx", "maple",
    "marsh", "meadow", "moss", "oak", "ocean", "orchid", "otter", "owl", "pebble", "pine",
    "planet", "pond", "prairie", "raven", "reef", "ridge", "river", "robin", "sparrow", "spruce",
    "summit", "thistle", "valley", "willow",
];

/// Two words, such as "quiet-river". `random` is any number.
pub fn folder_name(random: u128) -> String {
    let first = FIRST[random as usize % FIRST.len()];
    let second = SECOND[(random >> 64) as usize % SECOND.len()];
    format!("{first}-{second}")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn it_takes_one_word_of_each_kind() {
        assert_eq!(folder_name(0), "amber-acorn");
        assert_eq!(folder_name((3 << 64) + 65), "ancient-badger");
        for words in [FIRST, SECOND] {
            assert_eq!(BTreeSet::from(words).len(), 64);
        }
    }
}
