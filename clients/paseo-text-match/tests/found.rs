//! Looks for random words in random texts, which has to find what the original finds.
//!
//! `clients/compare/record-text-match.mjs` made them.

use paseo_text_match::{Closeness, Fit, Leniency, Search, Text, mark};
use serde::Deserialize;

#[derive(Deserialize)]
struct Story {
    query: String,
    fields: Vec<String>,
    words: Vec<String>,
    looks: Vec<Look>,
}

#[derive(Deserialize)]
struct Look {
    scattered: bool,
    mistakes: bool,
    /// By word and then by field: the tier, the place and the spread.
    scores: Vec<Vec<Option<[usize; 3]>>>,
    /// The same for the whole search.
    together: Option<[usize; 3]>,
    closeness: Option<String>,
    /// Where marked letters begin and end, in UTF-16 units.
    marked: Vec<Vec<[usize; 2]>>,
}

const fn tier(fit: Fit) -> usize {
    match fit {
        Fit::Exact => 0,
        Fit::WholeWord => 1,
        Fit::Start => 2,
        Fit::StartOfWord => 3,
        Fit::Inside => 4,
        Fit::Scattered => 5,
        Fit::Mistaken => 6,
    }
}

const fn name(closeness: Closeness) -> &'static str {
    match closeness {
        Closeness::Word => "word",
        Closeness::InsideWord => "inside-word",
        Closeness::Scattered => "scattered",
    }
}

fn play_all(stories: &str) {
    let mut found = 0;
    for story in stories.lines() {
        let Story {
            query,
            fields,
            words,
            looks,
        } = serde_json::from_str(story).unwrap();
        let search = Search::new(&query);
        assert_eq!(search.is_empty(), words.is_empty(), "{story}");
        let texts: Vec<_> = fields.iter().map(|field| Text::new(field)).collect();
        for look in looks {
            let leniency = Leniency {
                scattered: look.scattered,
                mistakes: look.mistakes,
            };
            let ours = search.words().iter().map(|word| {
                let scores = texts.iter().map(|text| {
                    let own = word.find(text, leniency)?;
                    Some([tier(own.fit), own.at, own.spread])
                });
                scores.collect::<Vec<_>>()
            });
            let ours: Vec<_> = ours.collect();
            found += ours.iter().flatten().flatten().count();
            assert_eq!(ours, look.scores, "{leniency:?} {story}");
            let together = search.score(&texts, leniency);
            let together = together.map(|score| [score.tier, score.at, score.spread]);
            assert_eq!(together, look.together, "{leniency:?} {story}");
            let closeness = search.closeness(&texts, leniency).map(name);
            assert_eq!(closeness, look.closeness.as_deref(), "{leniency:?} {story}");
            let marked = fields.iter().map(|field| {
                let unit = |byte: usize| field[..byte].encode_utf16().count();
                let parts = mark(field, &search, leniency).into_iter();
                let parts = parts.map(|part| [unit(part.start), unit(part.end)]);
                parts.collect::<Vec<_>>()
            });
            let marked: Vec<_> = marked.collect();
            assert_eq!(marked, look.marked, "{leniency:?} {story}");
        }
    }
    assert!(found > 0);
}

#[test]
fn finds_what_the_original_finds() {
    play_all(include_str!("original-matches.jsonl"));
}

/// `PASEO_MATCHES=<file from record-text-match.mjs> cargo test -p paseo-text-match -- --ignored`
#[test]
#[ignore = "needs a recording"]
fn finds_what_the_original_finds_in_more_stories() {
    play_all(&std::fs::read_to_string(std::env::var("PASEO_MATCHES").unwrap()).unwrap());
}
