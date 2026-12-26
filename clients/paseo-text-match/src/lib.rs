//! How well texts fit what somebody searches for, and which of their letters to mark.
//!
//! A search is one or more words in any order. Each of them has to be somewhere in the texts of a
//! thing for it to be found. Places count in UTF-16 units, as in the original.

mod mark;
mod mistakes;

pub use mark::mark;

/// What was typed, word by word.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search(Vec<Word>);

/// One word of a [`Search`]. It is never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word(Vec<u16>);

/// A text to search in. To look for several things in it, make it once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text(Vec<u16>);

/// What else counts as found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Leniency {
    /// The letters are in one word in this order, with others between them.
    pub scattered: bool,
    /// The longer the word, the more mistakes.
    pub mistakes: bool,
}

impl Leniency {
    /// As the original's pickers search.
    pub const SCATTERED: Self = Self {
        scattered: true,
        mistakes: false,
    };

    /// As the original searches in the archive.
    pub const ALL: Self = Self {
        scattered: true,
        mistakes: true,
    };
}

/// How a word is in a text, with the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    Exact,
    WholeWord,
    Start,
    StartOfWord,
    Inside,
    Scattered,
    Mistaken,
}

/// Where a word is in a text. A smaller one is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub fit: Fit,
    /// Where it begins.
    pub at: usize,
    /// How far apart its letters are, or how many mistakes there are.
    pub spread: usize,
}

/// How well a whole search fits, with its words added up. A smaller one is better.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score {
    /// The number of each [`Fit`].
    pub tier: usize,
    pub at: usize,
    /// How far the words go. One that is there as it was typed counts with its own length.
    pub spread: usize,
}

impl Score {
    /// Behind everything that was found in a better place.
    #[must_use]
    pub const fn behind(self) -> Self {
        const BEHIND: usize = 99;
        Self {
            tier: self.tier + BEHIND,
            ..self
        }
    }
}

/// How a whole search was found, by its worst word, with the best first. Unlike a [`Fit`], it stays
/// the same while somebody goes on typing a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Closeness {
    Word,
    InsideWord,
    /// Or with mistakes.
    Scattered,
}

impl From<Fit> for Closeness {
    fn from(fit: Fit) -> Self {
        match fit {
            Fit::Exact | Fit::WholeWord | Fit::Start | Fit::StartOfWord => Self::Word,
            Fit::Inside => Self::InsideWord,
            Fit::Scattered | Fit::Mistaken => Self::Scattered,
        }
    }
}

/// What JavaScript takes for a space.
const fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || letter.is_whitespace() && letter != '\u{85}'
}

/// Without the spaces around it, as JavaScript does it.
pub fn trim(typed: &str) -> &str {
    typed.trim_matches(is_space)
}

fn is_space_unit(unit: u16) -> bool {
    char::from_u32(unit.into()).is_some_and(is_space)
}

/// Only these are in words. All others end one.
const fn is_in_word(unit: u16) -> bool {
    matches!(unit, 0x30..=0x39 | 0x61..=0x7a)
}

fn lower(text: &str) -> Vec<u16> {
    text.to_lowercase().encode_utf16().collect()
}

impl Search {
    pub fn new(typed: &str) -> Self {
        // As a whole, because the letter Σ is another one at the end.
        let typed = trim(typed).to_lowercase();
        let words = typed.split(is_space).filter(|word| !word.is_empty());
        Self(
            words
                .map(|word| Word(word.encode_utf16().collect()))
                .collect(),
        )
    }

    /// Whether nothing was typed. Everything fits then.
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn words(&self) -> &[Word] {
        &self.0
    }

    /// The best place of each word. `None` stands for a word that is in none of these texts.
    fn places(&self, texts: &[Text], leniency: Leniency) -> impl Iterator<Item = Option<Found>> {
        let place = move |word: &Word| {
            let found = texts.iter().filter_map(|text| word.find(text, leniency));
            found.min()
        };
        self.0.iter().map(place)
    }

    /// `None` if one of the words is in none of these texts.
    pub fn score(&self, texts: &[Text], leniency: Leniency) -> Option<Score> {
        let mut sum = Score::default();
        for (word, found) in self.0.iter().zip(self.places(texts, leniency)) {
            let Found { fit, at, spread } = found?;
            sum.tier += fit as usize;
            sum.at += at;
            sum.spread += if spread == 0 { word.0.len() } else { spread };
        }
        Some(sum)
    }

    /// `None` if one of the words is in none of these texts.
    pub fn closeness(&self, texts: &[Text], leniency: Leniency) -> Option<Closeness> {
        let mut worst = Closeness::Word;
        for found in self.places(texts, leniency) {
            worst = worst.max(found?.fit.into());
        }
        Some(worst)
    }
}

impl Text {
    pub fn new(text: &str) -> Self {
        Self(lower(text))
    }

    pub fn starts_with(&self, word: &Word) -> bool {
        self.0.starts_with(&word.0)
    }
}

impl Word {
    /// The best place in the text.
    pub fn find(&self, text: &Text, leniency: Leniency) -> Option<Found> {
        let (wanted, text) = (&*self.0, &*text.0);
        if wanted == text {
            return Some(Found {
                fit: Fit::Exact,
                at: 0,
                spread: 0,
            });
        }
        let scattered = || {
            leniency
                .scattered
                .then(|| scattered(wanted, text))
                .flatten()
        };
        let mistaken = || {
            leniency
                .mistakes
                .then(|| mistakes::find(wanted, text))
                .flatten()
        };
        together(wanted, text).or_else(scattered).or_else(mistaken)
    }
}

fn together(wanted: &[u16], text: &[u16]) -> Option<Found> {
    let places = text.windows(wanted.len()).enumerate();
    let found = places.filter(|(_, part)| *part == wanted).map(|(at, _)| {
        let is_outside = |unit: Option<&u16>| unit.is_none_or(|unit| !is_in_word(*unit));
        let starts = at == 0 || is_outside(text.get(at - 1));
        let ends = is_outside(text.get(at + wanted.len()));
        let fit = match (starts, ends) {
            (true, true) => Fit::WholeWord,
            _ if at == 0 => Fit::Start,
            (true, false) => Fit::StartOfWord,
            (false, _) => Fit::Inside,
        };
        Found { fit, at, spread: 0 }
    });
    found.min()
}

fn scattered(wanted: &[u16], text: &[u16]) -> Option<Found> {
    let mut found = 0;
    let mut first = 0;
    for (at, unit) in text.iter().enumerate() {
        if is_space_unit(*unit) {
            found = 0;
        } else if *unit == wanted[found] {
            if found == 0 {
                first = at;
            }
            found += 1;
            if found == wanted.len() {
                return Some(Found {
                    fit: Fit::Scattered,
                    at: first,
                    spread: at + 1 - first,
                });
            }
        }
    }
    None
}
