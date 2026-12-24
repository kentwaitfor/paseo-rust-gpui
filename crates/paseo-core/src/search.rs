//! Finds a name that somebody remembers, also with a typing mistake in it.

/// What somebody typed. Every word of it has to be in one of a row's names.
pub struct Search(Vec<Vec<char>>);

impl Search {
    /// `None` if nothing was typed.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.to_lowercase();
        let words: Vec<_> = text.split_whitespace().map(letters).collect();
        (!words.is_empty()).then_some(Self(words))
    }

    pub fn finds(&self, names: &[&str]) -> bool {
        let names: Vec<_> = names.iter().map(|name| name.to_lowercase()).collect();
        let found = |word: &Vec<char>| names.iter().any(|name| matches(word, name));
        self.0.iter().all(found)
    }
}

fn letters(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn matches(asked: &[char], name: &str) -> bool {
    let in_order = |word: &str| {
        let mut rest = word.chars();
        asked
            .iter()
            .all(|letter| rest.any(|other| other == *letter))
    };
    // This also covers a part of a word as it is.
    if name.split_whitespace().any(in_order) {
        return true;
    }
    let mut words = name.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit());
    words.any(|word| !word.is_empty() && resembles(asked, &letters(word)))
}

/// Whether a word, or its beginning, differs from what was asked by a few mistakes only. In four
/// letters only two swapped neighbours count, because one other letter makes too many words.
fn resembles(asked: &[char], word: &[char]) -> bool {
    let allowed = match asked.len() {
        ..4 => return false,
        4..8 => 1,
        _ => 2,
    };
    let beginnings = [word.len(), asked.len(), asked.len() + allowed];
    beginnings.into_iter().any(|end| {
        let word = &word[..end.min(word.len())];
        if asked.len() == 4 {
            word.len() == 4
                && asked != word
                && mistakes(asked, word) == 1
                && sorted(asked) == sorted(word)
        } else {
            mistakes(asked, word) <= allowed
        }
    })
}

fn sorted(word: &[char]) -> Vec<char> {
    let mut word = word.to_vec();
    word.sort_unstable();
    word
}

/// How many letters to add, remove, replace or swap with their neighbour to get from `a` to `b`.
fn mistakes(a: &[char], b: &[char]) -> usize {
    let mut before: Vec<usize> = vec![];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, letter) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, other) in b.iter().enumerate() {
            let replaced = last[j] + usize::from(letter != other);
            let mut fewest = replaced.min(last[j + 1] + 1).min(row[j] + 1);
            if i > 0 && j > 0 && *letter == b[j - 1] && a[i - 1] == *other {
                fewest = fewest.min(before[j - 1] + 1);
            }
            row.push(fewest);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_by_its_parts_and_with_small_mistakes() {
        let names = ["paseo-babysit", "Label as Design", "Configuration of main"];
        let finds = |text: &str| Search::new(text).unwrap().finds(&names);
        for text in [
            "baby",
            "pasbab",
            "LAB des",
            "main paseo",
            "confug",
            "mian",
            "lable",
            "cofnigurtaion",
        ] {
            assert!(finds(text), "{text}");
        }
        for text in [
            "labdes",
            "mail",
            "maim",
            "lebal",
            "dsg main other",
            "cnofgi",
            "mia",
        ] {
            assert!(!finds(text), "{text}");
        }
        assert!(Search::new(" ").is_none());
    }
}
