//! Which actions are offered, and which one is first.

use crate::{
    Action, Forge, Hosting, Mergeable, Merging, Method, Progress, Repository, Request,
    RequestState, Ship, Upstream,
};

/// Whether the workspace can be archived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archiving {
    /// Nobody knows the workspace yet, or what would be lost with its worktree.
    Impossible,
    Possible,
    /// It has begun, or somebody is asked about it. That is only shown after a moment.
    Running {
        is_shown: bool,
    },
}

/// All that decides about the actions.
#[derive(Debug, Clone)]
pub struct Situation<'a> {
    pub repository: &'a Repository,
    pub hosting: &'a Hosting,
    /// Whether the daemon can tell the host to merge later.
    pub sets_auto_merge: bool,
    pub ship: Ship,
    /// The branch was merged from here.
    pub has_shipped: bool,
    pub archiving: Archiving,
}

/// An action as it is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub action: Action,
    pub label: String,
    /// What it is called while it runs.
    pub running: String,
    /// What it is called for a moment after that, and what is told then.
    pub done: String,
    pub progress: Progress,
    pub is_disabled: bool,
    /// Why it can't be done now. A press says so and does nothing else.
    pub refusal: Option<String>,
    /// A line goes above it.
    pub starts_group: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Actions {
    /// Whose mark is on what is done there.
    pub forge: Forge,
    /// What somebody most likely wants to do next.
    pub first: Option<Offer>,
    /// The first one can be among them.
    pub others: Vec<Offer>,
}

impl Actions {
    /// All of them in one list, each once.
    pub fn all(&self) -> impl Iterator<Item = &Offer> {
        let first = self.first.as_ref();
        let is_first = move |offer: &Offer| first.is_some_and(|first| first.action == offer.action);
        first
            .into_iter()
            .chain(self.others.iter().filter(move |offer| !is_first(offer)))
    }
}

impl Offer {
    /// What it is called now.
    pub fn text(&self) -> &str {
        match self.progress {
            Progress::Idle => &self.label,
            Progress::Running => &self.running,
            Progress::Done => &self.done,
        }
    }

    /// Whether a menu closes when it is chosen. The others show there how far they are.
    pub fn closes_menu(&self) -> bool {
        self.progress == Progress::Idle
            && self.action == Action::Request
            && self.label == self.running
    }
}

impl Situation<'_> {
    /// `progress` tells of each action how far it is.
    pub fn actions(&self, progress: impl Fn(Action) -> Progress) -> Actions {
        let offer = |action| self.offer(action, &progress);
        let first = self.first();
        let mut others = vec![Action::Pull, Action::Push, Action::PullAndPush];
        if !self.repository.base.is_current {
            others.push(Action::MergeFromBase);
            if self.repository.base.takes_merges {
                others.push(Action::MergeBranch);
            }
            others.push(Action::Request);
            if let Some(merging) = self.merges_request() {
                others.extend(merging.methods().map(Action::MergeRequest));
            }
            if let Some(merging) = self.enables_auto() {
                others.extend(merging.methods().map(Action::EnableAutoMerge));
            }
            if self.sets_auto_merge && self.merging().is_some_and(|merging| merging.is_auto) {
                others.push(Action::DisableAutoMerge);
            }
        }
        if first != Some(Action::Archive) {
            others.push(Action::Archive);
        }
        Actions {
            forge: self.hosting.forge.clone(),
            first: first.map(offer),
            others: others.into_iter().map(offer).collect(),
        }
    }

    fn offer(&self, action: Action, progress: &impl Fn(Action) -> Progress) -> Offer {
        let has_request = self.request().is_some();
        let base = self.repository.base.label();
        let words = action.words(&self.hosting.forge, base, has_request);
        let told = progress(action);
        let (progress, is_disabled) = match (action, self.archiving) {
            (Action::Archive, Archiving::Impossible) => (Progress::Idle, true),
            (Action::Archive, Archiving::Possible) => (Progress::Idle, false),
            (Action::Archive, Archiving::Running { is_shown: false }) => (Progress::Idle, true),
            (Action::Archive, Archiving::Running { is_shown: true }) => (Progress::Running, true),
            _ => {
                let is_disabled = self.repository.is_broken || told == Progress::Running;
                // Looking at a change request takes no time.
                let is_looking = action == Action::Request && has_request;
                let shown = if is_looking { Progress::Idle } else { told };
                (shown, is_disabled)
            }
        };
        let cannot_disable = action == Action::DisableAutoMerge
            && !self
                .merging()
                .is_some_and(|merging| merging.can_disable_auto);
        Offer {
            action,
            label: words.label,
            running: words.running,
            done: words.done,
            progress,
            is_disabled: is_disabled || cannot_disable,
            refusal: if is_disabled {
                None
            } else {
                self.refusal(action)
            },
            starts_group: action.starts_group(),
        }
    }

    fn request(&self) -> Option<&Request> {
        self.hosting.request.as_ref()
    }

    fn merging(&self) -> Option<&Merging> {
        self.request()?.merging.as_ref()
    }

    fn first(&self) -> Option<Action> {
        let Repository {
            is_dirty,
            is_own_worktree,
            base,
            ..
        } = self.repository;
        let is_merged = self.request().is_some_and(|request| request.is_merged);
        if !is_dirty && (self.has_shipped || is_merged) {
            return Some(Action::Archive);
        }
        if *is_dirty {
            return Some(Action::Commit);
        }
        let behind = self.repository.behind.unwrap_or(0);
        if self.repository.can_pull && behind > 0 {
            return Some(Action::Pull);
        }
        if self.repository.can_push && self.has_new_commits() && behind == 0 {
            return Some(Action::Push);
        }
        if let Some(merging) = self.merges_request() {
            return merging.default().map(Action::MergeRequest);
        }
        if let Some(merging) = self.enables_auto() {
            return merging.default().map(Action::EnableAutoMerge);
        }
        let shows_request = self.hosting.is_connected && self.request().is_some();
        if shows_request && self.merging().is_some_and(|merging| merging.is_auto) {
            return Some(Action::Request);
        }
        if !base.is_current {
            let can_request = self.hosting.is_connected && (shows_request || base.ahead > 0);
            if self.ship == Ship::Request && can_request {
                return Some(Action::Request);
            }
            if base.takes_merges && base.ahead > 0 {
                return Some(Action::MergeBranch);
            }
            if self.can_update() {
                return Some(Action::MergeFromBase);
            }
        }
        if shows_request {
            return Some(Action::Request);
        }
        // Another folder of the person's is not offered to be put away.
        is_own_worktree.then_some(Action::Archive)
    }

    /// Whether there is something to push.
    fn has_new_commits(&self) -> bool {
        let ahead_of_base = self.repository.base.ahead > 0;
        match self.repository.upstream {
            Upstream::Tracked => self.repository.ahead.unwrap_or(0) > 0,
            Upstream::None => ahead_of_base,
            // Elsewhere that would bring back a branch that somebody deleted.
            Upstream::Gone | Upstream::Unknown => self.repository.is_own_worktree && ahead_of_base,
        }
    }

    fn can_update(&self) -> bool {
        let Repository { base, is_dirty, .. } = self.repository;
        !base.is_current && base.is_known() && !is_dirty && base.behind > 0
    }

    /// The change request, if it is one that could be merged at some time.
    fn mergeable(&self) -> Option<&Request> {
        self.request().filter(|request| {
            self.hosting.is_connected
                && request.state == RequestState::Open
                && !request.is_draft
                && !request.is_merged
                && request.mergeable != Mergeable::Conflicts
        })
    }

    /// How the change request can be merged now.
    fn merges_request(&self) -> Option<Ways<'_>> {
        let request = self.mergeable()?;
        if self.repository.base.ahead == 0 || self.repository.is_dirty {
            return None;
        }
        let can_merge = match &request.merging {
            Some(merging) => {
                merging.is_ready
                    && !merging.is_auto
                    && !merging.is_queued
                    && !merging.methods.is_empty()
            }
            None => {
                let is_same = self.repository.ahead == Some(0) && self.repository.behind == Some(0);
                request.mergeable == Mergeable::Yes && is_same && !self.can_update()
            }
        };
        can_merge.then_some(Ways(request.merging.as_ref()))
    }

    /// How the host can be told to merge the change request when it is ready.
    fn enables_auto(&self) -> Option<Ways<'_>> {
        let merging = self.mergeable()?.merging.as_ref()?;
        let can_enable = self.sets_auto_merge
            && merging.can_enable_auto
            && !merging.is_auto
            && !merging.is_queued
            && !merging.methods.is_empty();
        can_enable.then_some(Ways(Some(merging)))
    }

    /// Why it can't be done now.
    fn refusal(&self, action: Action) -> Option<String> {
        let repository = self.repository;
        let base = &repository.base;
        let (forge, noun) = (self.hosting.forge.name(), self.hosting.forge.noun());
        let is_connected = self.hosting.is_connected;
        let text = match action {
            Action::Pull if !repository.can_pull => PULL_NO_REMOTE,
            Action::Pull if repository.is_dirty => PULL_DIRTY,
            Action::Pull => match repository.behind {
                None => PULL_NO_REMOTE,
                Some(0) => PULL_UP_TO_DATE,
                Some(_) => return None,
            },
            Action::Push if !repository.can_push => PUSH_NO_REMOTE,
            Action::Push if repository.behind.unwrap_or(0) > 0 => PUSH_BEHIND,
            Action::Push if self.has_new_commits() => return None,
            Action::Push if repository.upstream == Upstream::Gone => PUSH_GONE,
            Action::Push => PUSH_NOTHING,
            Action::PullAndPush if !repository.can_pull || !repository.can_push => BOTH_NO_REMOTE,
            Action::PullAndPush if repository.is_dirty => BOTH_DIRTY,
            Action::PullAndPush => match (repository.behind, repository.ahead) {
                (Some(0), Some(0)) => BOTH_IN_SYNC,
                (None | Some(0), _) => BOTH_NO_INCOMING,
                (Some(_), None | Some(0)) => BOTH_NOTHING,
                (Some(_), Some(_)) => return None,
            },
            Action::Request if !is_connected => {
                let does = if self.request().is_some() {
                    "View"
                } else {
                    "Create"
                };
                return Some(format!(
                    "{does} {noun} isn't available right now because {forge} isn't connected"
                ));
            }
            Action::Request if self.request().is_none() && base.ahead == 0 => REQUEST_NO_COMMITS,
            Action::DisableAutoMerge if !self.merging()?.can_disable_auto => AUTO_CANNOT_DISABLE,
            Action::MergeBranch if !base.is_known() => MERGE_NO_BASE,
            Action::MergeBranch if repository.is_dirty => MERGE_DIRTY,
            Action::MergeBranch if base.ahead == 0 => MERGE_NOTHING,
            Action::MergeFromBase if !base.is_known() => UPDATE_NO_BASE,
            Action::MergeFromBase if repository.is_dirty => UPDATE_DIRTY,
            Action::MergeFromBase if base.behind == 0 => {
                return Some(format!("{UPDATE_CURRENT} {}", base.label()));
            }
            // Merging a change request is only offered when it can be done.
            _ => return None,
        };
        Some(text.into())
    }
}

/// The ways to merge a change request. A host that doesn't tell takes all of them.
struct Ways<'a>(Option<&'a Merging>);

impl Ways<'_> {
    fn methods(&self) -> impl Iterator<Item = Method> + '_ {
        let allowed = self.0.map(|merging| &merging.methods);
        Method::ALL
            .into_iter()
            .filter(move |method| allowed.is_none_or(|allowed| allowed.contains(method)))
    }

    fn default(&self) -> Option<Method> {
        let preferred = self.0.and_then(|merging| merging.preferred);
        let mut methods = self.methods();
        self.methods()
            .find(|method| Some(*method) == preferred)
            .or_else(|| methods.next())
    }
}

const PULL_NO_REMOTE: &str =
    "Pull isn't available here because this branch is not connected to a remote yet";
const PULL_DIRTY: &str =
    "Pull isn't available while you have local changes so commit or stash them first";
const PULL_UP_TO_DATE: &str = "Pull isn't available because this branch is already up to date";
const PUSH_NO_REMOTE: &str =
    "Push isn't available here because this branch is not connected to a remote yet";
const PUSH_BEHIND: &str =
    "Push isn't available yet because there are newer changes to bring in first";
const PUSH_GONE: &str = "Push isn't available because the branch this one tracks no longer exists";
const PUSH_NOTHING: &str = "Push isn't available because there is nothing new to send";
const BOTH_NO_REMOTE: &str =
    "Pull and push isn't available here because this branch is not connected to a remote yet";
const BOTH_DIRTY: &str =
    "Pull and push isn't available while you have local changes so commit or stash them first";
const BOTH_IN_SYNC: &str = "Pull and push isn't available because this branch is already in sync";
const BOTH_NO_INCOMING: &str =
    "Pull and push isn't available because there are no incoming changes to pull first";
const BOTH_NOTHING: &str =
    "Pull and push isn't available because there is nothing new to send after pulling";
const REQUEST_NO_COMMITS: &str =
    "Create PR isn't available because this branch doesn't have any new commits yet";
const AUTO_CANNOT_DISABLE: &str = "Auto-merge is enabled, but this account can't disable it";
const MERGE_NO_BASE: &str = "Merge isn't available because we couldn't determine the base branch";
const MERGE_DIRTY: &str =
    "Merge isn't available while you have local changes so commit or stash them first";
const MERGE_NOTHING: &str =
    "Merge isn't available because this branch doesn't have anything new to merge yet";
const UPDATE_NO_BASE: &str = "Update isn't available because we couldn't determine the base branch";
const UPDATE_DIRTY: &str =
    "Update isn't available while you have local changes so commit or stash them first";
const UPDATE_CURRENT: &str =
    "Update isn't available because this branch is already up to date with";
