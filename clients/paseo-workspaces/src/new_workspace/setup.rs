//! What the user chose for a new workspace, apart from its project.

use std::cmp::Reverse;

use paseo_client::chat::Time;
use paseo_client::references::Found;
use paseo_protocol::CheckoutWorktree;

use super::base::{Action, Base, Checkout, Kind, branch_name};
use super::projects::Choice;
use crate::key::HostId;

/// Where the agents of a workspace work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    /// In the folder of the project.
    Local,
    /// In a new worktree of their own.
    Worktree,
}

/// What the user sees chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Local,
    NewWorktree,
    /// In the worktree at this path. The daemon sees no difference to [`Self::Local`].
    Existing(String),
}

/// A worktree that somebody made before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Existing {
    pub path: String,
    /// Its branch, or else the name of its folder.
    pub name: String,
    pub created: Option<Time>,
}

/// The worktrees that a new workspace can work in, the newest first. The folder of the project is
/// none of them.
pub fn existing(worktrees: &[CheckoutWorktree]) -> Vec<Existing> {
    let others = worktrees.iter().filter(|worktree| !worktree.contains_cwd);
    let mut all: Vec<_> = others.map(Existing::from).collect();
    all.sort_by_key(|own| Reverse(own.created.map_or(0, |time| time.0)));
    all
}

impl From<&CheckoutWorktree> for Existing {
    fn from(told: &CheckoutWorktree) -> Self {
        let mut parts = told.path.rsplit(['/', '\\']);
        let folder = parts.find(|part| !part.is_empty()).unwrap_or(&told.path);
        Self {
            path: told.path.clone(),
            name: told.branch_name.as_deref().unwrap_or(folder).into(),
            created: Time::parse(&told.created_at),
        }
    }
}

/// Git keeps a branch in one worktree at a time.
pub fn holder<'a>(worktrees: &'a [CheckoutWorktree], branch: &str) -> Option<&'a CheckoutWorktree> {
    let has_it = |worktree: &&CheckoutWorktree| worktree.branch_name.as_deref() == Some(branch);
    worktrees.iter().find(has_it)
}

/// What is known of the project.
#[derive(Debug, Clone, Copy, Default)]
pub struct Around<'a> {
    /// All worktrees of its repository, also the folder of the project.
    pub worktrees: &'a [CheckoutWorktree],
    pub makes_worktrees: bool,
    /// Whether the user can say what to do with a base. Otherwise each kind has its usual action.
    pub chooses_action: bool,
}

/// The branch that the user wants to work on is in another worktree already.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.text())]
pub struct Held {
    pub branch: String,
    pub path: String,
    pub is_project: bool,
}

impl Held {
    fn text(&self) -> String {
        let branch = &self.branch;
        if self.is_project {
            return format!(
                "{branch} is checked out in the project directory. Choose Project directory to \
                 work on it, or branch off it."
            );
        }
        let path = without_home(&self.path);
        format!(
            "{branch} is checked out in {path}. Choose that worktree under Existing worktree, or \
             branch off it."
        )
    }
}

/// The path as people write it who are at home there.
pub fn without_home(path: &str) -> String {
    let homes = ["/Users/", "/home/"].iter();
    let rest = homes.filter_map(|homes| path.strip_prefix(homes)).next();
    let Some(rest) = rest.filter(|rest| !rest.is_empty() && !rest.starts_with('/')) else {
        return path.into();
    };
    let below = rest.find('/').map_or("", |at| &rest[at..]);
    format!("~{below}")
}

#[derive(Debug, Clone, Default)]
pub struct Setup {
    base: Option<Base>,
    /// The user has written the address of a change request. The first that is found becomes the
    /// base.
    takes_change: bool,
    isolation: Option<Isolation>,
    existing: Option<String>,
    for_branch: Option<Action>,
    for_change: Option<Action>,
    /// What the worktree was chosen for: the daemon, and what that one calls the project.
    project: Option<(Option<HostId>, Option<String>)>,
}

impl Setup {
    /// The worktrees of another project are not those of the one before.
    pub fn follow(&mut self, project: &Choice) {
        self.follow_at(None, project);
    }

    /// The same, where there are several daemons. Two of them can use the same id.
    pub fn follow_at(&mut self, host: Option<&HostId>, project: &Choice) {
        let id = match project {
            Choice::Project(project) | Choice::Gone(project) => Some(project.id.clone()),
            Choice::NoProject => None,
            Choice::Nothing => return,
        };
        let now = (host.cloned(), id);
        if self.project.as_ref().is_some_and(|before| *before != now) {
            self.existing = None;
        }
        self.project = Some(now);
    }

    /// What the user picked, or a change request in the message.
    pub fn base(&self) -> Option<&Base> {
        self.base.as_ref()
    }

    pub fn action(&self, kind: Kind, around: Around<'_>) -> Action {
        let chosen = match kind {
            Kind::Branch => self.for_branch,
            Kind::Change => self.for_change,
        };
        let chosen = chosen.filter(|_| around.chooses_action);
        chosen.unwrap_or(kind.usual_action())
    }

    pub fn choose_action(&mut self, kind: Kind, action: Action) {
        match kind {
            Kind::Branch => self.for_branch = Some(action),
            Kind::Change => self.for_change = Some(action),
        }
    }

    /// `usual` is what the user chose the last time.
    pub fn place(&self, usual: Option<Isolation>, around: Around<'_>) -> Place {
        if !around.makes_worktrees {
            return Place::Local;
        }
        let is_there = |path: &&String| {
            let mut others = around.worktrees.iter().filter(|own| !own.contains_cwd);
            others.any(|own| own.path == **path)
        };
        if let Some(path) = self.existing.as_ref().filter(is_there) {
            return Place::Existing(path.clone());
        }
        match self.isolation.or(usual) {
            Some(Isolation::Worktree) => Place::NewWorktree,
            Some(Isolation::Local) | None => Place::Local,
        }
    }

    pub fn choose_isolation(&mut self, isolation: Isolation) {
        self.isolation = Some(isolation);
        self.existing = None;
    }

    pub fn choose_existing(&mut self, path: String) {
        self.existing = Some(path);
    }

    /// The worktree that already has the branch that the user wants to work on.
    pub fn held<'a>(&self, base: &Base, around: Around<'a>) -> Option<&'a CheckoutWorktree> {
        let Base::Branch(branch) = base else {
            return None;
        };
        if self.action(Kind::Branch, around) == Action::BranchOff {
            return None;
        }
        holder(around.worktrees, branch_name(&branch.reference))
    }

    /// Whoever wants to work on a branch that is in a worktree already works there. Tells whether
    /// the base is another one now.
    pub fn choose_base(&mut self, base: Base, around: Around<'_>) -> bool {
        match self.held(&base, around) {
            None => {
                self.base = Some(base);
                self.takes_change = false;
                return true;
            }
            Some(own) if own.contains_cwd => {
                self.isolation = Some(Isolation::Local);
                self.existing = None;
            }
            Some(own) => self.existing = Some(own.path.clone()),
        }
        false
    }

    /// The user has written the address of a change request.
    pub fn expect_change(&mut self) {
        self.takes_change = true;
    }

    /// That change request is found.
    pub fn found_change(&mut self, change: Found) {
        if self.takes_change {
            self.base = Some(Base::Change(Box::new(change)));
            self.takes_change = false;
        }
    }

    /// The change requests of the old project say nothing about the new one.
    pub fn forget_base(&mut self) {
        self.base = None;
        self.takes_change = false;
    }

    /// `usual` is the base if the user picked none. Without any, the daemon chooses.
    pub fn checkout(
        &self,
        usual: Option<&Base>,
        around: Around<'_>,
    ) -> Result<Option<Checkout>, Held> {
        let Some(base) = self.base().or(usual) else {
            return Ok(None);
        };
        match self.held(base, around) {
            Some(own) => Err(Held {
                branch: own.branch_name.clone().unwrap_or_default(),
                path: own.path.clone(),
                is_project: own.contains_cwd,
            }),
            None => Ok(Some(Checkout::of(base, self.action(base.kind(), around)))),
        }
    }
}
