//! What there is to choose from.

use gpui::SharedString;
use jiff::Timestamp;
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_workspaces::{Dock, Launch, Surroundings};

use crate::names;

/// How many archived agents are to see. Another place shows them all.
const MOST_ARCHIVED: usize = 3;

/// What a workspace offers in a new tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub dock: Dock,
    pub around: Surroundings,
    pub profiles: Vec<Profile>,
    /// Another terminal is still being made, and no second one can start.
    pub is_making_terminal: bool,
    /// The last one first. More than three tell that there are others.
    pub archived: Vec<ArchivedAgent>,
}

/// A terminal that starts something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: SharedString,
    /// Without one, the name starts where the others have theirs.
    pub icon: Option<Icon>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedAgent {
    pub id: String,
    pub title: Option<SharedString>,
    /// Of its provider.
    pub icon: Icon,
    pub archived_at: Timestamp,
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    Launch(Launch),
    /// A terminal with the profile that has this ID.
    Profile(String),
    /// The archived agent with this ID.
    Archived(String),
    /// To see all of them.
    AllArchived,
    /// To change the profiles.
    ProfileSettings,
}

/// What a row does, and how it looks.
pub(crate) struct Row {
    pub(crate) name: Name,
    pub(crate) label: SharedString,
    pub(crate) icon: Option<Icon>,
    pub(crate) end: Option<End>,
    pub(crate) is_disabled: bool,
    pub(crate) chosen: Chosen,
}

/// What is at the end of a row.
#[derive(Debug, Clone, Copy)]
pub(crate) enum End {
    KeysOf(Action),
    /// How long ago this was.
    Since(Timestamp),
}

impl Offer {
    pub(crate) fn launches(&self) -> Vec<Row> {
        let launches = Launch::offered(self.dock, self.around);
        launches.into_iter().map(|own| self.launch(own)).collect()
    }

    fn launch(&self, launch: Launch) -> Row {
        let (label, icon, action) = match launch {
            Launch::Agent => ("Agent", Icon::SquarePen, Some(Action::NewAgent)),
            Launch::Terminal => ("Terminal", Icon::SquareTerminal, Some(Action::NewTerminal)),
            Launch::Changes => ("Changes", Icon::FileDiff, None),
            Launch::Diff => ("Diff", Icon::FileDiff, Some(Action::ShowChanges)),
            Launch::Files => ("Files", Icon::Files, Some(Action::ShowFiles)),
            Launch::Browser => ("Browser", Icon::Globe, Some(Action::NewBrowser)),
            Launch::PullRequest => ("Pull request", Icon::GitPullRequest, None),
        };
        Row {
            name: names::launch(launch),
            label: label.into(),
            icon: Some(icon),
            end: action.map(End::KeysOf),
            is_disabled: launch == Launch::Terminal && self.is_making_terminal,
            chosen: Chosen::Launch(launch),
        }
    }

    pub(crate) fn profile_rows(&self) -> Vec<Row> {
        let row = |profile: &Profile| Row {
            name: names::profile(&profile.id),
            label: profile.name.clone(),
            icon: profile.icon,
            end: None,
            is_disabled: self.is_making_terminal,
            chosen: Chosen::Profile(profile.id.clone()),
        };
        self.profiles.iter().map(row).collect()
    }

    /// The explorer shows none.
    pub(crate) fn archived_rows(&self) -> Vec<Row> {
        let row = |agent: &ArchivedAgent| {
            let title = agent.title.clone().filter(|title| !title.is_empty());
            Row {
                name: names::archived_agent(&agent.id),
                label: title.unwrap_or_else(|| "New session".into()),
                icon: Some(agent.icon),
                end: Some(End::Since(agent.archived_at)),
                is_disabled: false,
                chosen: Chosen::Archived(agent.id.clone()),
            }
        };
        let agents = self.archived.iter().filter(|_| self.dock == Dock::Main);
        agents.take(MOST_ARCHIVED).map(row).collect()
    }

    pub(crate) fn has_more_archived(&self) -> bool {
        self.archived.len() > MOST_ARCHIVED
    }

    /// What the keys of an action choose while the tab has the keyboard. `None` leaves them to the workspace.
    pub(crate) fn chosen_by(&self, action: Action) -> Option<Launch> {
        let wanted: &[Launch] = match action {
            Action::NewAgent => &[Launch::Agent],
            Action::NewTerminal => &[Launch::Terminal],
            Action::NewBrowser => &[Launch::Browser],
            Action::ShowChanges => &[Launch::Changes, Launch::Diff],
            Action::ShowFiles => &[Launch::Files],
            _ => return None,
        };
        let there = Launch::offered(self.dock, self.around);
        let is_free = |launch: &Launch| *launch != Launch::Terminal || !self.is_making_terminal;
        let mut wanted = wanted.iter().copied().filter(is_free);
        wanted.find(|launch| self.dock == Dock::Main && there.contains(launch))
    }
}
