//! Commands, and which of them fit.

use std::ops::Range;

use paseo_text_match::{Leniency, Search, Text, mark};

use crate::order::by_name;
use crate::typed::is_space;

/// A command of the agent's provider.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provided {
    pub name: String,
    pub description: String,
    /// What to write after it.
    pub hint: String,
    pub is_skill: bool,
}

/// Paseo's own commands. They run at once instead of going to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    /// Archives the agent.
    Exit,
    /// Archives the agent, and starts a new one like it.
    Clear,
}

impl Own {
    pub const ALL: [Self; 2] = [Self::Exit, Self::Clear];

    /// What was sent, if it is such a command and nothing else.
    pub fn sent(text: &str, has_attachments: bool) -> Option<Self> {
        let name = text.trim_matches(is_space).strip_prefix('/')?;
        let mut all = Self::ALL.into_iter();
        all.find(|own| !has_attachments && own.names().contains(&name))
    }

    pub const fn name(self) -> &'static str {
        self.names()[0]
    }

    /// The first one is to see, and the others work too.
    const fn names(self) -> &'static [&'static str] {
        match self {
            Self::Exit => &["exit", "quit", "q"],
            Self::Clear => &["clear", "new"],
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Exit => "Archive the current agent",
            Self::Clear => "Archive this agent and start a fresh draft",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Provider(Provided),
    Own(Own),
}

/// A command that fits what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub source: Source,
    /// The letters of the name that were typed, in bytes.
    pub marks: Vec<Range<usize>>,
}

/// Where a command is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// At the start of a message to an agent.
    Start,
    /// At the start of a message to an agent that does not exist yet. Paseo's own commands are
    /// about one that does.
    StartOfDraft,
    /// Behind other text.
    Inline,
}

impl Source {
    pub fn name(&self) -> &str {
        match self {
            Self::Provider(command) => &command.name,
            Self::Own(own) => own.name(),
        }
    }

    fn texts(&self) -> Vec<Text> {
        match self {
            Self::Provider(command) => vec![Text::new(&command.name)],
            Self::Own(own) => own.names().iter().map(|name| Text::new(name)).collect(),
        }
    }
}

/// Everything that can be offered there. Paseo's own commands win over others with their names.
fn offered(provided: &[Provided], place: Place) -> Vec<Source> {
    let is_taken = |name: &str| Own::ALL.iter().any(|own| own.names().contains(&name));
    let provided = provided.iter().filter(|command| match place {
        Place::Inline => command.is_skill,
        Place::Start | Place::StartOfDraft => !is_taken(&command.name),
    });
    let provided = provided.cloned().map(Source::Provider);
    let own = Own::ALL.into_iter().filter(|_| place == Place::Start);
    // Without anything typed, Paseo's own commands are the furthest away: they run at once.
    provided.chain(own.map(Source::Own)).collect()
}

impl Command {
    /// The commands that fit, with the best one first.
    pub fn matching(provided: &[Provided], place: Place, query: &str) -> Vec<Self> {
        let search = Search::new(query);
        let offered = offered(provided, place);
        let Some(word) = search.words().first() else {
            let is_own = |source: &Source| matches!(source, Source::Own(_));
            // Paseo's own commands alone wait until somebody looks for them.
            if offered.iter().all(is_own) {
                return vec![];
            }
            let all = offered.into_iter();
            return all
                .map(|source| Self {
                    source,
                    marks: vec![],
                })
                .collect();
        };
        let found = offered.into_iter().filter_map(|source| {
            let texts = source.texts();
            let found = texts.iter();
            let found = found.filter_map(|text| word.find(text, Leniency::SCATTERED));
            Some((found.min()?, source))
        });
        let mut found: Vec<_> = found.collect();
        found.sort_by(|(one, first), (two, second)| {
            one.cmp(two)
                .then_with(|| by_name(first.name(), second.name()))
        });
        let found = found.into_iter().map(|(_, source)| Self {
            marks: mark(source.name(), &search, Leniency::SCATTERED),
            source,
        });
        found.collect()
    }
}
