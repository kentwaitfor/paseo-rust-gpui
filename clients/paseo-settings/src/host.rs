//! What the clients of a daemon can change about it.

use crate::providers::{Choices, ProviderChange};
use crate::terminals::{Profile, ProfileChange};

/// Some of the tools that Paseo gives to agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ToolGroup {
    Orchestration,
    Schedules,
    ChangeRequests,
    Browser,
}

impl ToolGroup {
    pub const ALL: [Self; 4] = [
        Self::Orchestration,
        Self::Schedules,
        Self::ChangeRequests,
        Self::Browser,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Orchestration => "orchestration",
            Self::Schedules => "schedules",
            Self::ChangeRequests => "changeRequests",
            Self::Browser => "browser",
        }
    }

    /// Whether agents get them if nobody chose.
    pub const fn is_on_at_first(self) -> bool {
        !matches!(self, Self::Browser)
    }
}

/// The tools for the agents of a daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tools {
    /// Without it, agents get none of them.
    pub is_on: bool,
    /// In the order of [`ToolGroup::ALL`].
    groups: [bool; 4],
    /// Before 0.18.2 a daemon knows only those for the browser.
    pub has_groups: bool,
}

impl Default for Tools {
    fn default() -> Self {
        Self::new(true, false, |_| None)
    }
}

impl Tools {
    /// `chosen` says what somebody chose for a group.
    pub fn new(is_on: bool, has_groups: bool, chosen: impl Fn(ToolGroup) -> Option<bool>) -> Self {
        let is_group_on = |group: ToolGroup| chosen(group).unwrap_or(group.is_on_at_first());
        Self {
            is_on,
            groups: ToolGroup::ALL.map(is_group_on),
            has_groups,
        }
    }

    pub const fn is_group_on(&self, group: ToolGroup) -> bool {
        self.groups[group as usize]
    }

    /// Those that this daemon can turn on and off.
    pub fn groups(&self) -> impl Iterator<Item = ToolGroup> + use<> {
        let has_all = self.has_groups;
        let all = ToolGroup::ALL.into_iter();
        all.filter(move |group| has_all || *group == ToolGroup::Browser)
    }
}

/// What an agent is told at first when it goes on after a restart.
pub const RESUME_PROMPT: &str = "Resume working.";

/// Whether agents go on after a restart of the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resume {
    pub is_on: bool,
    /// What they are told then.
    pub prompt: String,
}

/// What a daemon does with its agents by itself. What it can't do is none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Runtime {
    pub resume: Option<Resume>,
    /// Whether it stops the programs of agents that nobody used for an hour.
    pub releases_idle: Option<bool>,
}

/// The model that somebody chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnModel {
    pub provider: String,
    /// Empty for the usual one of the provider.
    pub model: String,
}

/// How a daemon writes the names of workspaces and branches, and the texts of commits and pull
/// requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// None if the daemon chooses.
    pub model: Option<OwnModel>,
    /// What is said about them in addition. None if the daemon is older than 0.18.
    pub instructions: Option<String>,
}

/// How far the update of a daemon is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Downloading,
    Installing,
    Complete,
}

/// The settings of a daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostSettings {
    pub tools: Tools,
    /// What all agents are told in addition.
    pub system_prompt: String,
    /// Whether the programs in its terminals tell what they do.
    pub has_terminal_hooks: bool,
    pub runtime: Runtime,
    pub providers: Choices,
    /// Whether a workspace is archived once its pull request is merged.
    pub archives_merged: bool,
    /// None until the daemon told its settings.
    pub metadata: Option<Metadata>,
    /// None until the daemon told its settings.
    pub terminal_profiles: Option<Vec<Profile>>,
}

/// What a person wants to be different.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Tools(bool),
    ToolGroup(ToolGroup, bool),
    SystemPrompt(String),
    Resume(bool),
    ResumePrompt(String),
    ReleaseIdle(bool),
    ArchiveMerged(bool),
    MetadataModel(Option<OwnModel>),
    MetadataInstructions(String),
    TerminalHooks(bool),
    TerminalProfile(ProfileChange),
    /// Of the provider with this ID.
    Provider(String, ProviderChange),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_get_all_but_the_browser_at_first() {
        let tools = Tools::default();
        let on = ToolGroup::ALL.map(|group| tools.is_group_on(group));
        assert_eq!((tools.is_on, on), (true, [true, true, true, false]));
        let chosen = |group| (group == ToolGroup::Schedules).then_some(false);
        let tools = Tools::new(false, true, chosen);
        let on = ToolGroup::ALL.map(|group| tools.is_group_on(group));
        assert_eq!((tools.is_on, on), (false, [true, false, true, false]));
    }

    #[test]
    fn an_older_daemon_knows_only_the_tools_for_the_browser() {
        let groups = |has_groups| {
            let tools = Tools::new(true, has_groups, |_| None);
            tools.groups().collect::<Vec<_>>()
        };
        assert_eq!(groups(true), ToolGroup::ALL);
        assert_eq!(groups(false), [ToolGroup::Browser]);
    }
}
