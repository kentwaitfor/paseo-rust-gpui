//! How well a text fits what somebody searches for. Paseo ranks by it wherever one can pick
//! something from a list.

/// How it fits, with the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Exact,
    WholeWord,
    Start,
    StartOfWord,
    Inside,
    /// The letters are in one word in this order, with others between them.
    Scattered,
}

/// A smaller one is better. Several searched words add up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score {
    tier: usize,
    at: usize,
    /// How many letters it goes over.
    spread: usize,
}

impl Score {
    /// Behind everything that was found in a better place.
    pub fn behind(self) -> Self {
        const BEHIND: usize = 99;
        Self {
            tier: self.tier + BEHIND,
            ..self
        }
    }
}

fn lower(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

fn is_in_word(letter: Option<&char>) -> bool {
    letter.is_some_and(|letter| letter.is_ascii_lowercase() || letter.is_ascii_digit())
}

fn together(wanted: &[char], text: &[char]) -> Option<(Fit, usize)> {
    let places = text.windows(wanted.len()).enumerate();
    let found = places.filter(|(_, part)| *part == wanted).map(|(at, _)| {
        let starts = at == 0 || !is_in_word(text.get(at - 1));
        let ends = !is_in_word(text.get(at + wanted.len()));
        let fit = match (starts, ends) {
            (true, true) => Fit::WholeWord,
            _ if at == 0 => Fit::Start,
            (true, false) => Fit::StartOfWord,
            (false, _) => Fit::Inside,
        };
        (fit, at)
    });
    found.min()
}

/// Where the letters begin and how many they go over.
fn scattered(wanted: &[char], text: &[char]) -> Option<(usize, usize)> {
    let mut found = 0;
    let mut first = 0;
    for (at, letter) in text.iter().enumerate() {
        if letter.is_whitespace() {
            found = 0;
        } else if *letter == wanted[found] {
            if found == 0 {
                first = at;
            }
            found += 1;
            if found == wanted.len() {
                return Some((first, at + 1 - first));
            }
        }
    }
    None
}

fn word(wanted: &[char], text: &[char]) -> Option<Score> {
    let score = |fit: Fit, at, spread| Score {
        tier: fit as usize,
        at,
        spread,
    };
    if wanted == text {
        return Some(score(Fit::Exact, 0, 0));
    }
    if let Some((fit, at)) = together(wanted, text) {
        return Some(score(fit, at, 0));
    }
    let (at, spread) = scattered(wanted, text)?;
    Some(score(Fit::Scattered, at, spread))
}

/// `None` unless every word of the search is somewhere in these texts.
pub fn score<'a>(search: &str, texts: impl IntoIterator<Item = &'a str>) -> Option<Score> {
    let texts: Vec<Vec<char>> = texts.into_iter().map(lower).collect();
    let mut sum = Score::default();
    for wanted in search.split_whitespace().map(lower) {
        let best = texts.iter().filter_map(|text| word(&wanted, text)).min()?;
        sum.tier += best.tier;
        sum.at += best.at;
        sum.spread += if best.spread == 0 {
            wanted.len()
        } else {
            best.spread
        };
    }
    Some(sum)
}
