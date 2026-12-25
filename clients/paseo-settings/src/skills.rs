//! The skills that come with Paseo, and which of them a daemon installs for its agents.

use std::collections::BTreeSet;

/// Which skills somebody wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// Also those that a later version brings.
    All,
    Some(BTreeSet<String>),
}

impl Selection {
    pub fn has(&self, skill: &str) -> bool {
        match self {
            Self::All => true,
            Self::Some(skills) => skills.contains(skill),
        }
    }

    /// Takes the skill, or leaves it out. Does nothing while all are wanted.
    pub fn turn(&mut self, skill: &str) {
        if let Self::Some(skills) = self
            && !skills.remove(skill)
        {
            skills.insert(skill.to_owned());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NotInstalled,
    UpToDate,
    /// Something else is installed than what should be.
    Drifted,
}

/// What has to be done to a skill until it is as it should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
    Add,
    Update,
    Delete,
}

/// The skills of a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skills {
    pub state: State,
    /// What is still to do, with the names of the skills.
    pub work: Vec<(Work, String)>,
    /// All that this daemon could install.
    pub available: Vec<String>,
    pub selection: Selection,
}

impl Skills {
    pub fn are_installed(&self) -> bool {
        self.state != State::NotInstalled
    }

    /// Whether there is something to install.
    pub fn has_wanted(&self) -> bool {
        self.available.iter().any(|name| self.selection.has(name))
    }

    /// What an update would do, one line for each skill. None if there is nothing to update. To
    /// delete a skill was somebody's choice, so that is no update.
    pub fn update(&self) -> Option<String> {
        let mut work: Vec<_> = self.work.iter().collect();
        work.retain(|(work, _)| *work != Work::Delete);
        work.sort();
        let lines: Vec<_> = work
            .into_iter()
            .map(|(work, name)| match work {
                Work::Add => format!("Add skill {name}"),
                Work::Update => format!("Update skill {name}"),
                Work::Delete => format!("Delete skill {name}"),
            })
            .collect();
        (self.state == State::Drifted && !lines.is_empty()).then(|| lines.join("\n"))
    }

    /// What to start with when no longer all are wanted.
    pub fn each(&self) -> Selection {
        Selection::Some(self.available.iter().cloned().collect())
    }
}

/// What came of a new selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saved {
    Done(Skills),
    /// Nothing is saved yet: these skills would be deleted, and somebody has to agree first.
    Deletes(Vec<String>),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skills(state: State, work: &[(Work, &str)]) -> Skills {
        let work = work.iter().map(|(work, name)| (*work, (*name).to_owned()));
        Skills {
            state,
            work: work.collect(),
            available: vec!["paseo".into(), "paseo-loop".into()],
            selection: Selection::All,
        }
    }

    #[test]
    fn an_update_adds_first_and_never_deletes() {
        let work = [
            (Work::Update, "b"),
            (Work::Delete, "a"),
            (Work::Add, "z"),
            (Work::Update, "a"),
        ];
        let own = skills(State::Drifted, &work);
        let update = "Add skill z\nUpdate skill a\nUpdate skill b";
        assert_eq!(own.update().as_deref(), Some(update));
        assert_eq!(skills(State::Drifted, &work[1..2]).update(), None);
        assert_eq!(skills(State::NotInstalled, &work).update(), None);
    }

    #[test]
    fn a_selection_starts_with_each_skill() {
        let mut own = skills(State::UpToDate, &[]);
        own.selection.turn("paseo");
        assert_eq!(own.selection, Selection::All);
        let mut selection = own.each();
        assert!(selection.has("paseo"));
        selection.turn("paseo");
        assert!(!selection.has("paseo") && selection.has("paseo-loop"));
        // One that this daemon no longer has is nothing to install.
        own.selection = Selection::Some(["old".to_owned()].into());
        assert!(!own.has_wanted());
    }
}
