//! What a new tab can become, besides a terminal with one of the user's profiles.

/// Something that every workspace has, or can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Launch {
    Agent,
    /// With the user's shell.
    Terminal,
    /// The files that changed. Only the explorer shows their list.
    Changes,
    /// What changed in them.
    Diff,
    /// Only the explorer shows them.
    Files,
    Browser,
    PullRequest,
}

/// Where the new tab is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Dock {
    /// In a pane.
    #[default]
    Main,
    Explorer,
}

/// What a workspace has, and what the window can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Surroundings {
    pub is_repository: bool,
    pub has_pull_request: bool,
    /// Whether the app has a browser of its own.
    pub has_browser: bool,
    /// Then the changes show what changed in each file by themselves.
    pub is_compact: bool,
}

impl Launch {
    const IN_PANES: [Self; 7] = [
        Self::Agent,
        Self::Terminal,
        Self::Changes,
        Self::Diff,
        Self::Files,
        Self::Browser,
        Self::PullRequest,
    ];
    const IN_EXPLORER: [Self; 7] = [
        Self::Changes,
        Self::Terminal,
        Self::Diff,
        Self::Files,
        Self::Agent,
        Self::Browser,
        Self::PullRequest,
    ];

    /// What there is to choose from, in this order.
    pub fn offered(dock: Dock, around: Surroundings) -> Vec<Self> {
        let order = match dock {
            Dock::Main => Self::IN_PANES,
            Dock::Explorer => Self::IN_EXPLORER,
        };
        let is_there = |launch: &Self| match launch {
            Self::Agent | Self::Terminal => true,
            Self::Changes => around.is_repository && dock == Dock::Explorer,
            Self::Diff => around.is_repository && !around.is_compact,
            Self::Files => dock == Dock::Explorer,
            Self::Browser => around.has_browser && dock == Dock::Main,
            Self::PullRequest => around.has_pull_request,
        };
        order.into_iter().filter(is_there).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Launch::{Agent, Browser, Changes, Diff, Files, PullRequest, Terminal};
    use super::*;

    const EVERYTHING: Surroundings = Surroundings {
        is_repository: true,
        has_pull_request: true,
        has_browser: true,
        is_compact: false,
    };

    #[test]
    fn a_pane_and_the_explorer_offer_what_they_can_show() {
        let nothing = Surroundings::default();
        assert_eq!(Launch::offered(Dock::Main, nothing), [Agent, Terminal]);
        assert_eq!(
            Launch::offered(Dock::Main, EVERYTHING),
            [Agent, Terminal, Diff, Browser, PullRequest]
        );
        assert_eq!(
            Launch::offered(Dock::Explorer, nothing),
            [Terminal, Files, Agent]
        );
        assert_eq!(
            Launch::offered(Dock::Explorer, EVERYTHING),
            [Changes, Terminal, Diff, Files, Agent, PullRequest]
        );
    }

    #[test]
    fn a_narrow_window_shows_what_changed_with_the_files() {
        let narrow = Surroundings {
            is_compact: true,
            ..EVERYTHING
        };
        assert!(!Launch::offered(Dock::Explorer, narrow).contains(&Diff));
    }
}
