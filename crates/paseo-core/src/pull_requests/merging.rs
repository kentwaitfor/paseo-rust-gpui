//! What may be done with a pull request. The rules and their texts are Paseo's, because clients show them.

use std::fmt;

use super::{Facts, GitHubFacts, MergeRules, Mergeable, PullRequest};

/// How the commits get into the base branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Merge,
    Squash,
    Rebase,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Merge => "merge",
            Self::Squash => "squash",
            Self::Rebase => "rebase",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Merge(Method),
    /// The host merges it as soon as it may be.
    MergeWhenReady(Method),
    /// Takes that back.
    DoNotMerge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotAllowed {
    /// What was to be done is named here.
    #[error("Unable to determine current change request number for {0}")]
    NoNumber(&'static str),
    #[error("GitHub merge facts are unavailable for this pull request")]
    NoMergeFacts,
    #[error("GitHub does not report this pull request as ready for direct merge")]
    NotReady,
    #[error("Direct merge is not available because this repository uses a merge queue")]
    HasQueue,
    #[error("Direct merge is not available because auto-merge is already enabled")]
    WillBeMerged,
    #[error("Direct merge is not available because {0} is disabled")]
    NotThisWay(Method),
    #[error("GitHub auto-merge facts are unavailable for this pull request")]
    NoAutoMergeFacts,
    #[error("GitHub does not report this pull request as blocked for auto-merge")]
    NotBlocked,
    #[error("GitHub does not allow this viewer to enable auto-merge")]
    MayNotEnable,
    #[error("Auto-merge is disabled for this repository")]
    NoAutoMerge,
    #[error("Auto-merge is not available because {0} is disabled")]
    NotThisWayLater(Method),
    #[error("Auto-merge is already enabled for this pull request")]
    IsEnabled,
    #[error("Auto-merge is not available because this repository uses a merge queue")]
    HasQueueForLater,
    #[error("Auto-merge is not available because this pull request has conflicts")]
    HasConflicts,
    #[error("Auto-merge is not enabled for this pull request")]
    IsNotEnabled,
    #[error("GitHub does not allow this viewer to disable auto-merge")]
    MayNotDisable,
}

/// The pull request of a checkout, with the number that its host knows it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    number: u64,
    request: PullRequest,
}

/// Something that the host will let the user do, as far as can be told. Only [`Current::allow`] makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allowed {
    number: u64,
    action: Action,
}

impl Allowed {
    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn action(&self) -> Action {
        self.action
    }
}

impl Current {
    pub fn new(request: Option<PullRequest>, purpose: &'static str) -> Result<Self, NotAllowed> {
        let numbered = request.and_then(|request| {
            let number = request.number?;
            Some(Self { number, request })
        });
        numbered.ok_or(NotAllowed::NoNumber(purpose))
    }

    pub fn allow(&self, action: Action) -> Result<Allowed, NotAllowed> {
        let facts = self.request.facts.as_ref();
        let facts = facts.map(|Facts::GitHub(facts)| facts);
        match action {
            Action::Merge(method) => merge(facts.ok_or(NotAllowed::NoMergeFacts)?, method),
            Action::MergeWhenReady(method) => {
                let facts = facts.ok_or(NotAllowed::NoAutoMergeFacts)?;
                merge_when_ready(facts, method, self.request.mergeable)
            }
            Action::DoNotMerge => do_not_merge(facts.ok_or(NotAllowed::NoAutoMergeFacts)?),
        }?;
        Ok(Allowed {
            number: self.number,
            action,
        })
    }
}

fn merge(facts: &GitHubFacts, method: Method) -> Result<(), NotAllowed> {
    let is_ready = matches!(facts.merge_state.as_deref(), Some("CLEAN" | "HAS_HOOKS"));
    check(is_ready, NotAllowed::NotReady)?;
    check(!facts.uses_queue(), NotAllowed::HasQueue)?;
    check(facts.auto_merge.is_none(), NotAllowed::WillBeMerged)?;
    check(facts.rules.allow(method), NotAllowed::NotThisWay(method))
}

fn merge_when_ready(
    facts: &GitHubFacts,
    method: Method,
    mergeable: Mergeable,
) -> Result<(), NotAllowed> {
    let is_blocked = facts.merge_state.as_deref() == Some("BLOCKED");
    check(is_blocked, NotAllowed::NotBlocked)?;
    check(facts.can_enable_auto_merge, NotAllowed::MayNotEnable)?;
    check(facts.rules.auto_merge, NotAllowed::NoAutoMerge)?;
    check(
        facts.rules.allow(method),
        NotAllowed::NotThisWayLater(method),
    )?;
    check(facts.auto_merge.is_none(), NotAllowed::IsEnabled)?;
    check(!facts.uses_queue(), NotAllowed::HasQueueForLater)?;
    check(mergeable != Mergeable::Conflicts, NotAllowed::HasConflicts)
}

fn do_not_merge(facts: &GitHubFacts) -> Result<(), NotAllowed> {
    check(facts.auto_merge.is_some(), NotAllowed::IsNotEnabled)?;
    check(facts.can_disable_auto_merge, NotAllowed::MayNotDisable)?;
    check(!facts.uses_queue(), NotAllowed::HasQueueForLater)
}

fn check(is_fine: bool, reason: NotAllowed) -> Result<(), NotAllowed> {
    is_fine.then_some(()).ok_or(reason)
}

impl GitHubFacts {
    fn uses_queue(&self) -> bool {
        self.has_merge_queue || self.is_in_merge_queue
    }
}

impl MergeRules {
    fn allow(&self, method: Method) -> bool {
        match method {
            Method::Merge => self.merge_commit,
            Method::Squash => self.squash,
            Method::Rebase => self.rebase,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::AutoMerge;
    use super::*;

    const AUTO: AutoMerge = AutoMerge {
        enabled_at: None,
        method: None,
        enabled_by: None,
    };

    /// Whether this can be done with a pull request that is `state` after a change to it.
    fn try_it(
        action: Action,
        state: &str,
        change: impl FnOnce(&mut PullRequest, &mut GitHubFacts),
    ) -> Result<Allowed, NotAllowed> {
        let mut facts = GitHubFacts {
            merge_state: Some(state.into()),
            auto_merge: None,
            can_enable_auto_merge: true,
            can_disable_auto_merge: true,
            can_merge_as_admin: false,
            can_update_branch: false,
            rules: MergeRules {
                auto_merge: true,
                merge_commit: false,
                squash: true,
                rebase: true,
                usual_method: None,
            },
            has_merge_queue: false,
            is_in_merge_queue: false,
        };
        let mut request = PullRequest {
            number: Some(7),
            url: String::new(),
            title: String::new(),
            state: "open".into(),
            is_merged: false,
            is_draft: false,
            base: "main".into(),
            head: "work".into(),
            repository: None,
            mergeable: Mergeable::Yes,
            checks: vec![],
            review: None,
            facts: None,
        };
        change(&mut request, &mut facts);
        request.facts = Some(Facts::GitHub(facts));
        Current::new(Some(request), "merge")?.allow(action)
    }

    #[test]
    fn a_pull_request_is_merged_only_if_github_lets_it_in_now() {
        use NotAllowed::*;
        let squash = Action::Merge(Method::Squash);
        let done = |state| try_it(squash, state, |_, _| {});
        for state in ["CLEAN", "HAS_HOOKS"] {
            let allowed = done(state).unwrap();
            assert_eq!((allowed.number(), allowed.action()), (7, squash));
        }
        for state in ["BLOCKED", "UNSTABLE", "BEHIND"] {
            assert_eq!(done(state), Err(NotReady));
        }
        let merge = Action::Merge(Method::Merge);
        let disabled = NotThisWay(Method::Merge);
        assert_eq!(try_it(merge, "CLEAN", |_, _| {}), Err(disabled));
        let waits = try_it(squash, "CLEAN", |_, facts| facts.auto_merge = Some(AUTO));
        assert_eq!(waits, Err(WillBeMerged));
        let queue = try_it(squash, "CLEAN", |_, facts| facts.is_in_merge_queue = true);
        assert_eq!(queue, Err(HasQueue));
        let unknown = try_it(squash, "CLEAN", |request, _| request.number = None);
        assert_eq!(unknown, Err(NoNumber("merge")));
    }

    #[test]
    fn a_blocked_pull_request_can_be_merged_later() {
        use NotAllowed::*;
        let later = Action::MergeWhenReady(Method::Rebase);
        assert!(try_it(later, "BLOCKED", |_, _| {}).is_ok());
        assert_eq!(try_it(later, "CLEAN", |_, _| {}), Err(NotBlocked));
        type Change = fn(&mut PullRequest, &mut GitHubFacts);
        let cases: [(Change, _); 6] = [
            (|_, it| it.can_enable_auto_merge = false, MayNotEnable),
            (|_, it| it.rules.auto_merge = false, NoAutoMerge),
            (
                |_, it| it.rules.rebase = false,
                NotThisWayLater(Method::Rebase),
            ),
            (|_, it| it.auto_merge = Some(AUTO), IsEnabled),
            (|_, it| it.has_merge_queue = true, HasQueueForLater),
            (|it, _| it.mergeable = Mergeable::Conflicts, HasConflicts),
        ];
        for (change, reason) in cases {
            assert_eq!(try_it(later, "BLOCKED", change), Err(reason));
        }
    }

    #[test]
    fn a_later_merge_can_be_taken_back() {
        use NotAllowed::*;
        let back = Action::DoNotMerge;
        assert_eq!(try_it(back, "BLOCKED", |_, _| {}), Err(IsNotEnabled));
        let waits = |change: fn(&mut GitHubFacts)| {
            try_it(back, "BLOCKED", |_, facts| {
                facts.auto_merge = Some(AUTO);
                change(facts);
            })
        };
        assert!(waits(|_| {}).is_ok());
        assert_eq!(
            waits(|it| it.can_disable_auto_merge = false),
            Err(MayNotDisable)
        );
        assert_eq!(waits(|it| it.has_merge_queue = true), Err(HasQueueForLater));
    }
}
