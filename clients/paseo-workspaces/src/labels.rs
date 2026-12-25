//! The labels that people put on workspaces.
//!
//! A daemon has a list of them, its catalog, and each workspace names those that it has. The colors
//! are only in the catalog.

use std::collections::BTreeSet;

use paseo_client::labels::{key, normalized};
use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};

use crate::collation::by_letters;

/// It has no spaces around it and is not empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelName(String);

impl LabelName {
    /// `None` if nothing is written there.
    pub fn new(text: &str) -> Option<Self> {
        Some(Self(normalized(text))).filter(|name| !name.0.is_empty())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The same for all names that mean one label.
    pub fn key(&self) -> LabelKey {
        LabelKey(key(&self.0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LabelKey(String);

impl LabelKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub name: LabelName,
    pub color: LabelColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelColor {
    /// A new label has it until the user takes another one.
    #[default]
    Violet,
    Sky,
    Emerald,
    Orange,
    Pink,
    Indigo,
    Teal,
    Red,
    Amber,
    Blue,
}

impl LabelColor {
    /// In the order in which people see them.
    pub const ALL: [Self; 10] = [
        Self::Violet,
        Self::Sky,
        Self::Emerald,
        Self::Orange,
        Self::Pink,
        Self::Indigo,
        Self::Teal,
        Self::Red,
        Self::Amber,
        Self::Blue,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Violet => "Violet",
            Self::Sky => "Sky",
            Self::Emerald => "Emerald",
            Self::Orange => "Orange",
            Self::Pink => "Pink",
            Self::Indigo => "Indigo",
            Self::Teal => "Teal",
            Self::Red => "Red",
            Self::Amber => "Amber",
            Self::Blue => "Blue",
        }
    }
}

impl From<WorkspaceLabelColor> for LabelColor {
    fn from(said: WorkspaceLabelColor) -> Self {
        use WorkspaceLabelColor as Said;
        match said {
            Said::Violet => Self::Violet,
            Said::Sky => Self::Sky,
            Said::Emerald => Self::Emerald,
            Said::Orange => Self::Orange,
            Said::Pink => Self::Pink,
            Said::Indigo => Self::Indigo,
            Said::Teal => Self::Teal,
            Said::Red => Self::Red,
            Said::Amber => Self::Amber,
            Said::Blue => Self::Blue,
        }
    }
}

impl From<LabelColor> for WorkspaceLabelColor {
    fn from(own: LabelColor) -> Self {
        match own {
            LabelColor::Violet => Self::Violet,
            LabelColor::Sky => Self::Sky,
            LabelColor::Emerald => Self::Emerald,
            LabelColor::Orange => Self::Orange,
            LabelColor::Pink => Self::Pink,
            LabelColor::Indigo => Self::Indigo,
            LabelColor::Teal => Self::Teal,
            LabelColor::Red => Self::Red,
            LabelColor::Amber => Self::Amber,
            LabelColor::Blue => Self::Blue,
        }
    }
}

impl From<&Label> for WorkspaceLabelDefinition {
    fn from(own: &Label) -> Self {
        Self {
            name: own.name.as_str().into(),
            color: own.color.into(),
        }
    }
}

/// Whether the user can change the labels of a daemon now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Access {
    #[default]
    Offline,
    /// The daemon is too old for labels.
    Unsupported,
    Online {
        /// It could not tell its labels. Those that it told before are still there.
        has_failed: bool,
    },
}

/// The labels that a daemon has. They stay while it is away.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    all: Vec<Label>,
    pub access: Access,
}

impl Catalog {
    pub fn new(said: &[WorkspaceLabelDefinition], access: Access) -> Self {
        let label = |said: &WorkspaceLabelDefinition| {
            Some(Label {
                name: LabelName::new(&said.name)?,
                color: said.color.into(),
            })
        };
        Self {
            all: said.iter().filter_map(label).collect(),
            access,
        }
    }

    /// In the order of the daemon, also while it is away.
    pub fn all(&self) -> &[Label] {
        &self.all
    }

    pub(crate) fn has(&self, label: &LabelKey) -> bool {
        self.all.iter().any(|own| own.name.key() == *label)
    }

    /// Those with these names, in the order of the names. What the catalog does not have has no
    /// color, so it is left out.
    pub fn named(&self, names: &[String]) -> Vec<Label> {
        let label = |name: &String| {
            let key = LabelName::new(name)?.key();
            self.all.iter().find(|own| own.name.key() == key).cloned()
        };
        names.iter().filter_map(label).collect()
    }

    /// What the user can choose from, by the names.
    pub fn choices(&self) -> Vec<&Label> {
        let mut all: Vec<_> = match self.access {
            Access::Online { .. } => self.all.iter().collect(),
            Access::Offline | Access::Unsupported => vec![],
        };
        all.sort_by(|a, b| by_letters(a.name.as_str(), b.name.as_str()));
        all
    }
}

/// The user gives a workspace a label, or takes it away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub label: Label,
    pub is_assigned: bool,
    /// It comes from [`NewLabel`], and not from [`Choosing`].
    pub is_new: bool,
}

/// What came of it, with the reason for the user if the daemon refused.
pub type Outcome = Result<(), String>;

/// A label to choose for a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: Label,
    pub is_assigned: bool,
    /// The daemon has not answered yet.
    pub is_pending: bool,
}

/// Choosing the labels of one workspace. Each press changes one, and the next can come at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choosing {
    pending: BTreeSet<LabelKey>,
    problem: Option<String>,
}

impl Choosing {
    pub fn choices(&self, catalog: &Catalog, assigned: &[Label]) -> Vec<Choice> {
        let choice = |label: &Label| {
            let key = label.name.key();
            Choice {
                is_assigned: assigned.iter().any(|own| own.name.key() == key),
                is_pending: self.pending.contains(&key),
                label: label.clone(),
            }
        };
        catalog.choices().into_iter().map(choice).collect()
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn forget_problem(&mut self) {
        self.problem = None;
    }

    /// `None` while the daemon still works on this label, so that two quick presses do not end the
    /// wrong way round.
    pub fn toggle(&mut self, choice: &Choice) -> Option<Assignment> {
        if !self.pending.insert(choice.label.name.key()) {
            return None;
        }
        self.problem = None;
        Some(Assignment {
            label: choice.label.clone(),
            is_assigned: !choice.is_assigned,
            is_new: false,
        })
    }

    pub fn settle(&mut self, label: &Label, outcome: Outcome) {
        // The user may have come back to the menu since.
        if self.pending.remove(&label.name.key())
            && let Err(why) = outcome
        {
            self.problem = Some(why);
        }
    }
}

/// A label that the user makes for a workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewLabel {
    /// As it is written so far.
    pub name: String,
    pub color: LabelColor,
    pending: Option<LabelKey>,
    problem: Option<String>,
}

impl NewLabel {
    pub const fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn has_name(&self) -> bool {
        LabelName::new(&self.name).is_some()
    }

    /// `None` without a name, or while the daemon still makes it.
    pub fn submit(&mut self) -> Option<Assignment> {
        let name = LabelName::new(&self.name).filter(|_| !self.is_pending())?;
        self.pending = Some(name.key());
        self.problem = None;
        Some(Assignment {
            label: Label {
                name,
                color: self.color,
            },
            is_assigned: true,
            is_new: true,
        })
    }

    /// True if the label is made. Otherwise all stays as the user wrote it.
    pub fn settle(&mut self, label: &Label, outcome: Outcome) -> bool {
        if self.pending.as_ref() != Some(&label.name.key()) {
            return false;
        }
        self.pending = None;
        self.problem = outcome.err();
        self.problem.is_none()
    }
}
