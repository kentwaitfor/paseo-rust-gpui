use paseo_text_match::{Fit, Leniency, Search, Text, Word};

/// How well something fits what was typed. A smaller one is better.
///
/// What ends with the last letter typed gets nothing for it. The order would jump in the middle of
/// a word otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score {
    /// Whether a word is only in a keyword, which nobody sees.
    by_keyword: bool,
    /// Of all words together.
    places: usize,
}

/// How good the place of a word is. The best one is the start of a text.
fn place(word: &Word, text: &Text, scattered: bool) -> Option<usize> {
    if text.starts_with(word) {
        return Some(0);
    }
    let leniency = Leniency {
        scattered,
        mistakes: false,
    };
    Some(match word.find(text, leniency)?.fit {
        Fit::Exact | Fit::WholeWord | Fit::Start | Fit::StartOfWord => 1,
        Fit::Inside => 2,
        Fit::Scattered | Fit::Mistaken => 3,
    })
}

/// `None` if a word is nowhere.
pub fn score<'a>(
    search: &Search,
    read: impl IntoIterator<Item = &'a str>,
    keywords: impl IntoIterator<Item = &'a str>,
) -> Option<Score> {
    let read: Vec<_> = read.into_iter().map(Text::new).collect();
    let words = search.words().iter();
    let places = words.map(|word| read.iter().filter_map(|text| place(word, text, true)).min());
    let places: Vec<_> = places.collect();
    if let Some(places) = places.iter().copied().sum() {
        return Some(Score {
            by_keyword: false,
            places,
        });
    }
    let keywords: Vec<_> = keywords.into_iter().map(Text::new).collect();
    let words = search.words().iter().zip(places);
    let places = words.map(|(word, seen)| {
        let hidden = keywords.iter().filter_map(|text| place(word, text, false));
        hidden.chain(seen).min()
    });
    Some(Score {
        by_keyword: true,
        places: places.sum::<Option<usize>>()?,
    })
}
