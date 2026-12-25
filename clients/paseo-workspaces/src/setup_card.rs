//! Whether to tell the user that new worktrees of a project don't prepare themselves.

use std::fmt;

use paseo_protocol::{
    CreationSnapshotWorkspace, CreationSnapshotWorkspaceProjectKind as Kind, PaseoConfigRaw,
    PaseoLifecycleCommandRaw,
};

use crate::key::HostId;

/// A project with Git on a daemon, to which an open workspace belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupPlace {
    pub host: HostId,
    pub project: String,
    /// Where its settings are.
    pub folder: String,
}

impl SetupPlace {
    /// `None` if the workspace belongs to no project, or to one without Git.
    pub fn of(host: &HostId, said: &CreationSnapshotWorkspace) -> Option<Self> {
        let project = said.project_id.as_deref()?;
        let folder = said.project_root_path.as_deref()?.trim();
        let is_known = !project.trim().is_empty() && !folder.is_empty();
        (said.project_kind == Some(Kind::Git) && is_known).then(|| Self {
            host: host.clone(),
            project: project.to_owned(),
            folder: folder.to_owned(),
        })
    }
}

impl fmt::Display for SetupPlace {
    /// As the original remembers that the user closed the card.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "worktree-setup-missing:{}:{}", self.host.0, self.project)
    }
}

/// Whether these settings of a project prepare a new worktree. A project can have none.
pub fn has_setup(settings: Option<&PaseoConfigRaw>) -> bool {
    let worktree = settings.and_then(|settings| settings.worktree.as_ref());
    match worktree.and_then(|worktree| worktree.setup.as_ref()) {
        Some(PaseoLifecycleCommandRaw::Text(command)) => !command.trim().is_empty(),
        Some(PaseoLifecycleCommandRaw::List(commands)) => {
            commands.iter().any(|command| !command.trim().is_empty())
        }
        None => false,
    }
}

/// The cards that the user closed. They don't come back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClosedCards(Vec<String>);

impl ClosedCards {
    /// As [`Self::to_text`] wrote them. What makes no sense counts as none.
    pub fn from_text(text: &str) -> Self {
        Self(serde_json::from_str(text).unwrap_or_default())
    }

    pub fn to_text(&self) -> String {
        serde_json::json!(self.0).to_string()
    }

    pub fn has(&self, place: &SetupPlace) -> bool {
        self.0.contains(&place.to_string())
    }

    pub fn close(&mut self, place: &SetupPlace) {
        if !self.has(place) {
            self.0.push(place.to_string());
        }
    }
}
