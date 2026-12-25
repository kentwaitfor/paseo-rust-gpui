//! The AI providers of a daemon: how each is, and which of its models a person wants to see.

use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

/// Whether the provider answered when the daemon looked for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ready,
    /// The daemon is looking.
    Loading,
    /// Its program is not there.
    Unavailable,
    /// With what it said, if it said something.
    Failed(Option<String>),
}

/// A provider as its daemon tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub label: String,
    pub is_on: bool,
    pub status: Status,
    /// Those that can be chosen.
    pub models: Vec<Model>,
    /// When it last answered, as the daemon wrote it.
    pub answered: Option<String>,
    /// A page about it.
    pub docs: Option<String>,
}

/// The line below the name of a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Summary {
    /// Nobody knows yet. The line has its place.
    Pending,
    /// With how many models it has.
    Ready(usize),
    /// With what it said, if it said something.
    Failing(Option<String>),
    NotInstalled,
    Off,
}

impl Summary {
    /// What is not installed has nothing to turn on.
    pub fn has_switch(&self) -> bool {
        *self != Self::NotInstalled
    }
}

/// Which models the page of a provider lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lists {
    /// Its own and those that a person added.
    All,
    /// Only those that a person added, because it does not run.
    Added,
    None,
}

impl Provider {
    pub fn summary(&self) -> Summary {
        // The daemon never looks for what is off.
        if !self.is_on {
            return Summary::Off;
        }
        match &self.status {
            Status::Unavailable => Summary::NotInstalled,
            Status::Failed(_) => Summary::Failing(self.problem().map(Into::into)),
            // The last count stays while the daemon looks again.
            Status::Loading if self.models.is_empty() => Summary::Pending,
            Status::Ready | Status::Loading => Summary::Ready(self.models.len()),
        }
    }

    /// What the provider said about its failure, if it said something.
    fn problem(&self) -> Option<&str> {
        let Status::Failed(Some(why)) = &self.status else {
            return None;
        };
        Some(why.trim()).filter(|why| !why.is_empty())
    }

    /// What its page says first, if it is on and fails.
    pub fn failure(&self) -> Option<&str> {
        let fails = self.is_on && matches!(self.status, Status::Failed(_));
        fails.then(|| self.problem().unwrap_or(UNKNOWN))
    }

    pub const fn lists(&self) -> Lists {
        match &self.status {
            _ if !self.is_on => Lists::None,
            Status::Unavailable => Lists::None,
            Status::Failed(_) => Lists::Added,
            Status::Ready | Status::Loading => Lists::All,
        }
    }
}

/// Of a failure without a reason.
pub const UNKNOWN: &str = "Unknown error";

/// What a person chose about the models of one provider.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    /// Models that a person added.
    pub added: Vec<Model>,
    /// The IDs of those that come first where one is chosen. Without any, all are equal.
    pub shown: Vec<String>,
}

/// What a person chose about the providers of a daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    /// By the ID of the provider.
    pub of: BTreeMap<String, Chosen>,
    /// Whether the daemon knows which models come first, as it does since 0.18.1.
    pub has_shown: bool,
}

/// What a person wants to be different about one provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderChange {
    Turn(bool),
    /// The whole list, in this order.
    Show(Vec<String>),
    AddModel(String),
    RemoveModel(String),
}

/// A model comes after those that are chosen already, or goes.
pub fn toggled(shown: &[String], id: &str) -> Vec<String> {
    let mut next: Vec<_> = shown.iter().filter(|own| *own != id).cloned().collect();
    if next.len() == shown.len() {
        next.push(id.to_owned());
    }
    next
}

/// First the chosen ones, in the order in which they were chosen. The others follow as they come.
pub fn shown_first<'a>(models: &'a [Model], shown: &[String]) -> Vec<&'a Model> {
    let find = |id: &String| models.iter().find(|model| model.id == *id);
    let mut all: Vec<_> = shown.iter().filter_map(find).collect();
    let known: HashSet<_> = all.iter().map(|model| &model.id).collect();
    let others = models.iter().filter(|model| !known.contains(&model.id));
    let others: Vec<_> = others.collect();
    all.extend(others);
    all
}

/// How many of the chosen ones the provider still has.
pub fn count_shown(models: &[Model], shown: &[String]) -> usize {
    let has = |id: &&String| models.iter().any(|model| model.id == **id);
    shown.iter().filter(has).count()
}

#[cfg(test)]
mod tests {
    //! The cases of Paseo's `row-summary.test.ts`, `detail-sections.test.ts` and
    //! `shown-models.test.ts` for what the port shows.

    use super::*;

    fn model(id: &str) -> Model {
        Model {
            id: id.into(),
            label: id.to_uppercase(),
            description: None,
        }
    }

    fn provider(is_on: bool, status: Status, models: &[&str]) -> Provider {
        Provider {
            id: "claude".into(),
            label: "Claude".into(),
            is_on,
            status,
            models: models.iter().map(|id| model(id)).collect(),
            answered: None,
            docs: None,
        }
    }

    #[test]
    fn a_line_says_how_a_provider_is() {
        let failed = |why: &str| Status::Failed(Some(why.into()));
        for (provider, summary, lists) in [
            (
                provider(true, Status::Ready, &["a", "b"]),
                Summary::Ready(2),
                Lists::All,
            ),
            (
                provider(true, Status::Loading, &[]),
                Summary::Pending,
                Lists::All,
            ),
            (
                provider(true, Status::Loading, &["a"]),
                Summary::Ready(1),
                Lists::All,
            ),
            (
                provider(true, Status::Unavailable, &[]),
                Summary::NotInstalled,
                Lists::None,
            ),
            (
                provider(false, Status::Unavailable, &[]),
                Summary::Off,
                Lists::None,
            ),
            (
                provider(true, failed(" No key \n"), &[]),
                Summary::Failing(Some("No key".into())),
                Lists::Added,
            ),
            (
                provider(true, failed("  "), &[]),
                Summary::Failing(None),
                Lists::Added,
            ),
        ] {
            assert_eq!((provider.summary(), provider.lists()), (summary, lists));
        }
    }

    #[test]
    fn only_a_provider_that_is_on_tells_a_failure() {
        let failed = || Status::Failed(None);
        assert_eq!(provider(true, failed(), &[]).failure(), Some(UNKNOWN));
        assert_eq!(provider(false, failed(), &[]).failure(), None);
        assert_eq!(provider(true, Status::Unavailable, &[]).failure(), None);
    }

    #[test]
    fn chosen_models_come_first() {
        let models = ["a", "b", "c"].map(model);
        let shown = toggled(&["c".into(), "gone".into()], "a");
        assert_eq!(shown, ["c", "gone", "a"]);
        let ids: Vec<_> = shown_first(&models, &shown)
            .into_iter()
            .map(|model| &*model.id)
            .collect();
        assert_eq!(ids, ["c", "a", "b"]);
        assert_eq!(count_shown(&models, &shown), 2);
        assert_eq!(toggled(&shown, "c"), ["gone", "a"]);
    }
}
