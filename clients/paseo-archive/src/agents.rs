use std::rc::Rc;

use paseo_text_match::{Leniency, Score, Text};

use crate::Place;

/// An agent that was archived while its workspace was not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedAgent<H> {
    pub place: Place<H>,
    pub id: String,
    pub title: Option<String>,
    pub provider: String,
    /// In milliseconds since 1970.
    pub archived_at: i64,
}

fn score<H>(search: &paseo_text_match::Search, agent: &ArchivedAgent<H>) -> Option<Score> {
    let title = Text::new(agent.title.as_deref().unwrap_or_default());
    search.score(&[title], Leniency::ALL)
}

pub fn fits<H>(search: &paseo_text_match::Search, agent: &ArchivedAgent<H>) -> bool {
    score(search, agent).is_some()
}

/// What fits best comes first. The others keep their order.
pub fn rank<H>(
    search: &paseo_text_match::Search,
    agents: &[Rc<ArchivedAgent<H>>],
) -> Vec<Rc<ArchivedAgent<H>>> {
    if search.is_empty() {
        return agents.to_vec();
    }
    let found = agents.iter();
    let mut found: Vec<_> = found
        .filter_map(|agent| Some((score(search, agent)?, agent.clone())))
        .collect();
    found.sort_by_key(|(score, _)| *score);
    found.into_iter().map(|(_, agent)| agent).collect()
}
