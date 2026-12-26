//! Finds in random texts what the original finds, and offers the same.
//!
//! `clients/compare/record-completion.mjs` made them.

use paseo_completion::{Command, Mention, Own, Place, Provided, Slash, Source, Typed};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Story {
    text: String,
    /// In UTF-16 units, as all places here.
    caret: usize,
    /// Their names, and whether they are skills.
    commands: Vec<(String, bool)>,
    is_draft: bool,
    has_attachments: bool,
    path: String,
    /// Where it starts, and what was typed of it.
    slash: Option<(usize, String)>,
    mention: Option<(usize, String)>,
    /// With the best first.
    offered: Option<Vec<Offered>>,
    with_command: Option<String>,
    with_file: Option<String>,
    sent: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Offered {
    is_own: bool,
    name: String,
    marked: Vec<[usize; 2]>,
}

fn units(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

fn byte(text: &str, unit: usize) -> usize {
    let mut places = text.char_indices().map(|(at, _)| at).chain([text.len()]);
    places.find(|at| units(text, *at) == unit).unwrap()
}

fn offered(story: &Story, slash: &Slash) -> Vec<Offered> {
    let provided = story.commands.iter().map(|(name, is_skill)| Provided {
        name: name.clone(),
        is_skill: *is_skill,
        ..Provided::default()
    });
    let provided: Vec<_> = provided.collect();
    let place = match (slash.is_at_start(), story.is_draft) {
        (false, _) => Place::Inline,
        (true, true) => Place::StartOfDraft,
        (true, false) => Place::Start,
    };
    let matching = Command::matching(&provided, place, &slash.query).into_iter();
    let offered = matching.map(|Command { source, marks }| {
        let name = source.name();
        let marked = marks.iter();
        let marked = marked.map(|mark| [units(name, mark.start), units(name, mark.end)]);
        Offered {
            marked: marked.collect(),
            name: name.to_owned(),
            is_own: matches!(source, Source::Own(_)),
        }
    });
    offered.collect()
}

fn play(line: &str) {
    let story: Story = serde_json::from_str(line).unwrap();
    let text = &story.text;
    let caret = byte(text, story.caret);
    let typed = Typed::at(text, caret);
    let told = |start: usize, query: &str| Some((units(text, start), query.to_owned()));
    match &typed {
        Some(Typed::File(mention)) => {
            let Mention { range, query } = mention;
            assert_eq!(told(range.start, query), story.mention, "{line}");
            let (text, _) = mention.complete(text, &story.path);
            assert_eq!(Some(text), story.with_file, "{line}");
        }
        Some(Typed::Command(slash)) => {
            assert_eq!(story.mention, None, "{line}");
            let Slash { range, query } = slash;
            assert_eq!(told(range.start, query), story.slash, "{line}");
            assert_eq!(Some(offered(&story, slash)), story.offered, "{line}");
            let (text, _) = slash.complete(text, "compact");
            assert_eq!(Some(text), story.with_command, "{line}");
        }
        None => assert_eq!((None, None), (story.slash, story.mention), "{line}"),
    }
    let sent = Own::sent(text, story.has_attachments).map(Own::name);
    assert_eq!(sent, story.sent.as_deref(), "{line}");
}

#[test]
fn offers_what_the_original_offers() {
    include_str!("original-stories.jsonl")
        .lines()
        .for_each(play);
}

/// `PASEO_COMPLETIONS=<file from record-completion.mjs> cargo test -p paseo-completion -- --ignored`
#[test]
#[ignore = "needs a recording"]
fn offers_what_the_original_offers_in_more_stories() {
    let stories = std::fs::read_to_string(std::env::var("PASEO_COMPLETIONS").unwrap()).unwrap();
    stories.lines().for_each(play);
}
