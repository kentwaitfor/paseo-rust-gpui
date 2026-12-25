//! Finds a name that somebody remembers, also with a typing mistake in it.

/// What somebody typed. Every word of it has to be in one of a row's names.
#[derive(Debug, Clone)]
pub struct Search(Vec<Vec<char>>);

/// How well a row fits a search. The best comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Closeness {
    /// A word begins with it.
    Word,
    /// It is somewhere inside a word.
    InsideWord,
    /// Its letters are in a word, in the same order.
    Scattered,
}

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

impl Search {
    /// How well these names fit, without forgiving mistakes. The word that fits worst counts.
    /// `None` if a word is not there.
    pub fn closeness(&self, names: &[&str]) -> Option<Closeness> {
        let names: Vec<_> = names.iter().map(|name| name.to_lowercase()).collect();
        let mut worst = Closeness::Word;
        for word in &self.0 {
            let best = names.iter().filter_map(|name| closeness(word, name)).min();
            worst = worst.max(best?);
        }
        Some(worst)
    }

    /// The same, but names with a typing mistake are there too. They fit worst.
    pub fn about(&self, names: &[&str]) -> Option<Closeness> {
        let forgiven = || self.finds(names).then_some(Closeness::Scattered);
        self.closeness(names).or_else(forgiven)
    }
}

fn closeness(asked: &[char], name: &str) -> Option<Closeness> {
    let word: String = asked.iter().collect();
    let part_of_word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let mut found = None;
    let mut from = 0;
    // Finds that overlap count too.
    while let Some(at) = name[from..].find(&word) {
        let before = name[..from + at].chars().next_back();
        if !before.is_some_and(part_of_word) {
            return Some(Closeness::Word);
        }
        found = Some(Closeness::InsideWord);
        from += at + name[from + at..].chars().next().map_or(1, char::len_utf8);
    }
    let mut words = name.split_whitespace();
    found.or_else(|| {
        words
            .any(|word| in_order(asked, word))
            .then_some(Closeness::Scattered)
    })
}

fn in_order(asked: &[char], word: &str) -> bool {
    let mut rest = word.chars();
    asked
        .iter()
        .all(|letter| rest.any(|other| other == *letter))
}

fn letters(text: &str) -> Vec<char> {
    text.chars().collect()
}

fn matches(asked: &[char], name: &str) -> bool {
    // This also covers a part of a word as it is.
    if name.split_whitespace().any(|word| in_order(asked, word)) {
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

    #[test]
    fn whole_words_fit_better_than_parts_and_mistakes_do_not_fit() {
        let names = ["Fix zeta91-parser", "unzeta91d", "/top/work"];
        let how = |text: &str| Search::new(text).unwrap().closeness(&names);
        for (text, expected) in [
            ("ZETA91", Some(Closeness::Word)),
            ("par fix", Some(Closeness::Word)),
            ("eta91", Some(Closeness::InsideWord)),
            ("fix eta91", Some(Closeness::InsideWord)),
            ("ztprs", Some(Closeness::Scattered)),
            ("fixzeta", None),
            ("fix nothing", None),
            ("zeat91", None),
        ] {
            assert_eq!(how(text), expected, "{text}");
        }
        let again = Search::new("aab").unwrap();
        assert_eq!(again.closeness(&["xaaab aab"]), Some(Closeness::Word));
    }
}
