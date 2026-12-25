use crate::Forge;

/// How a change request gets into its base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Squash,
    Merge,
    Rebase,
}

impl Method {
    pub const ALL: [Self; 3] = [Self::Squash, Self::Merge, Self::Rebase];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Commit,
    Pull,
    Push,
    PullAndPush,
    /// Opens the change request, or makes one if there is none.
    Request,
    MergeRequest(Method),
    EnableAutoMerge(Method),
    DisableAutoMerge,
    /// Merges the branch into its base on this machine.
    MergeBranch,
    MergeFromBase,
    Archive,
}

/// What is told of an action that somebody started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Progress {
    #[default]
    Idle,
    Running,
    /// For a moment after it.
    Done,
}

/// How a person likes to bring a branch to its base. It is kept for each repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ship {
    #[default]
    Request,
    Merge,
}

/// An action in words, before it, during it and after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words {
    pub label: String,
    pub running: String,
    pub done: String,
}

impl Action {
    /// As it is called in Paseo.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Pull => "pull",
            Self::Push => "push",
            Self::PullAndPush => "pull-and-push",
            Self::Request => "pr",
            Self::MergeRequest(Method::Squash) => "merge-pr-squash",
            Self::MergeRequest(Method::Merge) => "merge-pr-merge",
            Self::MergeRequest(Method::Rebase) => "merge-pr-rebase",
            Self::EnableAutoMerge(Method::Squash) => "enable-pr-auto-merge-squash",
            Self::EnableAutoMerge(Method::Merge) => "enable-pr-auto-merge-merge",
            Self::EnableAutoMerge(Method::Rebase) => "enable-pr-auto-merge-rebase",
            Self::DisableAutoMerge => "disable-pr-auto-merge",
            Self::MergeBranch => "merge-branch",
            Self::MergeFromBase => "merge-from-base",
            Self::Archive => "archive-workspace",
        }
    }

    /// What to say if it failed without a reason.
    pub const fn failed(self) -> &'static str {
        match self {
            Self::Commit => "Failed to commit",
            Self::Pull => "Failed to pull",
            Self::Push => "Failed to push",
            Self::PullAndPush => "Failed to pull and push",
            Self::Request => "Failed to create PR",
            Self::MergeRequest(_) => "Failed to merge PR",
            Self::EnableAutoMerge(_) => "Failed to enable auto-merge",
            Self::DisableAutoMerge => "Failed to disable auto-merge",
            Self::MergeBranch => "Failed to merge",
            Self::MergeFromBase => "Failed to merge from base",
            Self::Archive => "Failed to archive workspace",
        }
    }

    /// Whoever starts this one likes to ship this way.
    pub const fn prefers(self) -> Option<Ship> {
        match self {
            Self::Request | Self::MergeRequest(_) | Self::EnableAutoMerge(_) => Some(Ship::Request),
            Self::MergeBranch => Some(Ship::Merge),
            _ => None,
        }
    }

    /// Whether there is nothing left to do in the workspace after it.
    pub const fn ships(self) -> bool {
        matches!(self, Self::MergeRequest(_) | Self::MergeBranch)
    }

    /// A line goes above it in a menu.
    pub(crate) const fn starts_group(self) -> bool {
        matches!(
            self,
            Self::MergeRequest(Method::Squash)
                | Self::EnableAutoMerge(Method::Squash)
                | Self::DisableAutoMerge
                | Self::MergeFromBase
                | Self::Archive
        )
    }

    pub(crate) fn words(self, forge: &Forge, base: &str, has_request: bool) -> Words {
        let words = |label: &str, running: &str, done: &str| Words {
            label: label.into(),
            running: running.into(),
            done: done.into(),
        };
        let noun = forge.noun();
        match self {
            Self::Commit => words("Commit", "Committing...", "Committed"),
            Self::Pull => words("Pull", "Pulling...", "Pulled"),
            Self::Push => words("Push", "Pushing...", "Pushed"),
            Self::PullAndPush => words(
                "Pull and push",
                "Pulling and pushing...",
                "Pulled and pushed",
            ),
            Self::Request if has_request => {
                let view = format!("View {noun}");
                words(&view, &view, &view)
            }
            Self::Request => words(
                &format!("Create {noun}"),
                &format!("Creating {noun}..."),
                &format!("{noun} Created"),
            ),
            Self::MergeRequest(method) => words(
                &format!("Merge {noun} ({})", method.name()),
                &format!("Merging {noun}..."),
                &format!("{noun} merged"),
            ),
            Self::EnableAutoMerge(method) => words(
                &format!("Auto merge ({})", method.name()),
                "Enabling auto-merge...",
                "Auto-merge enabled",
            ),
            Self::DisableAutoMerge => words(
                "Auto-merge enabled",
                "Disabling auto-merge...",
                "Auto-merge disabled",
            ),
            Self::MergeBranch => words("Merge locally", "Merging...", "Merged"),
            Self::MergeFromBase => words(&format!("Update from {base}"), "Updating...", "Updated"),
            Self::Archive => words("Archive workspace", "Archiving...", "Archived"),
        }
    }
}

impl Method {
    const fn name(self) -> &'static str {
        match self {
            Self::Squash => "squash",
            Self::Merge => "merge",
            Self::Rebase => "rebase",
        }
    }
}
