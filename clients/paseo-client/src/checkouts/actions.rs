//! What the user can do with a checkout.

use paseo_protocol::{
    CheckoutCommitRequest, CheckoutDiscardChangesRequest, CheckoutForgeSetAutoMergeRequest,
    CheckoutForgeSetAutoMergeRequestMergeMethod, CheckoutGithubSetAutoMergeRequest,
    CheckoutGithubSetAutoMergeRequestMergeMethod, CheckoutMergeFromBaseRequest,
    CheckoutMergeRequest, CheckoutMergeRequestStrategy, CheckoutPrCreateRequest,
    CheckoutPrMergeRequest, CheckoutPrMergeRequestMergeMethod, CheckoutPullRequest,
    CheckoutPushRequest, CheckoutRefreshRequest, SessionOutboundMessage,
};

use super::status::refused;
use crate::hello::ServerInfo;
use crate::questions::{Failure, Question};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

/// The daemon does it without asking back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Everything that changed. The daemon writes the message.
    Commit,
    Pull,
    Push,
    PullAndPush,
    /// Fetches, and looks at the pull request again.
    Refresh,
    CreatePullRequest,
    MergePullRequest(MergeMethod),
    EnableAutoMerge(MergeMethod),
    DisableAutoMerge,
    /// Merges this branch into its base.
    MergeInto(String),
    /// Merges the base into this branch.
    MergeFrom(String),
    /// Throws away what changed in these files.
    Discard(Vec<String>),
}

/// An action, whatever it is about. Each one runs once at a time in a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ActionKind {
    Commit,
    Pull,
    Push,
    PullAndPush,
    Refresh,
    CreatePullRequest,
    MergePullRequest(MergeMethod),
    EnableAutoMerge(MergeMethod),
    DisableAutoMerge,
    MergeInto,
    MergeFrom,
    Discard,
}

/// How far an action is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Progress {
    #[default]
    Idle,
    /// Also until everything that it may have changed is up to date.
    Running,
    /// For a second after it went well.
    Done,
}

impl Action {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::Commit => ActionKind::Commit,
            Self::Pull => ActionKind::Pull,
            Self::Push => ActionKind::Push,
            Self::PullAndPush => ActionKind::PullAndPush,
            Self::Refresh => ActionKind::Refresh,
            Self::CreatePullRequest => ActionKind::CreatePullRequest,
            Self::MergePullRequest(method) => ActionKind::MergePullRequest(*method),
            Self::EnableAutoMerge(method) => ActionKind::EnableAutoMerge(*method),
            Self::DisableAutoMerge => ActionKind::DisableAutoMerge,
            Self::MergeInto(_) => ActionKind::MergeInto,
            Self::MergeFrom(_) => ActionKind::MergeFrom,
            Self::Discard(_) => ActionKind::Discard,
        }
    }

    /// What to ask, and what to ask after that went well.
    pub(super) fn questions(
        self,
        cwd: &str,
        server: Option<&ServerInfo>,
    ) -> Result<(Question, Option<Question>), Failure> {
        let (cwd, request_id) = (cwd.to_owned(), String::new());
        let question = match self {
            Self::Commit => CheckoutCommitRequest {
                r#type: Default::default(),
                cwd,
                message: None,
                add_all: Some(true),
                request_id,
            }
            .into(),
            Self::Pull => pull(cwd),
            Self::Push => push(cwd),
            Self::PullAndPush => return Ok((pull(cwd.clone()), Some(push(cwd)))),
            Self::Refresh => CheckoutRefreshRequest {
                r#type: Default::default(),
                cwd,
                request_id,
            }
            .into(),
            Self::CreatePullRequest => CheckoutPrCreateRequest {
                r#type: Default::default(),
                cwd,
                title: None,
                body: None,
                base_ref: None,
                request_id,
            }
            .into(),
            Self::MergePullRequest(method) => CheckoutPrMergeRequest {
                r#type: Default::default(),
                cwd,
                merge_method: match method {
                    MergeMethod::Merge => CheckoutPrMergeRequestMergeMethod::Merge,
                    MergeMethod::Squash => CheckoutPrMergeRequestMergeMethod::Squash,
                    MergeMethod::Rebase => CheckoutPrMergeRequestMergeMethod::Rebase,
                },
                request_id,
            }
            .into(),
            Self::EnableAutoMerge(method) => set_auto_merge(cwd, Some(method), server)?,
            Self::DisableAutoMerge => set_auto_merge(cwd, None, server)?,
            Self::MergeInto(base) => CheckoutMergeRequest {
                r#type: Default::default(),
                cwd,
                base_ref: Some(base),
                strategy: Some(CheckoutMergeRequestStrategy::Merge),
                require_clean_target: Some(true),
                request_id,
            }
            .into(),
            Self::MergeFrom(base) => CheckoutMergeFromBaseRequest {
                r#type: Default::default(),
                cwd,
                base_ref: Some(base),
                require_clean_target: Some(true),
                request_id,
            }
            .into(),
            Self::Discard(paths) => CheckoutDiscardChangesRequest {
                r#type: Default::default(),
                cwd,
                paths,
                request_id,
            }
            .into(),
        };
        Ok((question, None))
    }
}

fn pull(cwd: String) -> Question {
    let request = CheckoutPullRequest {
        r#type: Default::default(),
        cwd,
        request_id: String::new(),
    };
    request.into()
}

fn push(cwd: String) -> Question {
    let request = CheckoutPushRequest {
        r#type: Default::default(),
        cwd,
        request_id: String::new(),
    };
    request.into()
}

/// `None` turns it off.
fn set_auto_merge(
    cwd: String,
    method: Option<MergeMethod>,
    server: Option<&ServerInfo>,
) -> Result<Question, Failure> {
    let can = |feature| server.is_some_and(|server| server.can(feature));
    let (enabled, request_id) = (method.is_some(), String::new());
    if can("checkoutForgeSetAutoMerge") {
        type Method = CheckoutForgeSetAutoMergeRequestMergeMethod;
        let request = CheckoutForgeSetAutoMergeRequest {
            r#type: Default::default(),
            cwd,
            enabled,
            merge_method: method.map(|method| match method {
                MergeMethod::Merge => Method::Merge,
                MergeMethod::Squash => Method::Squash,
                MergeMethod::Rebase => Method::Rebase,
            }),
            request_id,
        };
        return Ok(request.into());
    }
    if can("checkoutGithubSetAutoMerge") {
        type Method = CheckoutGithubSetAutoMergeRequestMergeMethod;
        let request = CheckoutGithubSetAutoMergeRequest {
            r#type: Default::default(),
            cwd,
            enabled,
            merge_method: method.map(|method| match method {
                MergeMethod::Merge => Method::Merge,
                MergeMethod::Squash => Method::Squash,
                MergeMethod::Rebase => Method::Rebase,
            }),
            request_id,
        };
        return Ok(request.into());
    }
    let reason = "Update the host to use auto-merge actions.";
    Err(Failure::NotAsked(reason.into()))
}

/// Whether the daemon did what it was asked.
pub(super) fn outcome(answer: &SessionOutboundMessage) -> Result<(), Failure> {
    use SessionOutboundMessage as Answer;
    let error = match answer {
        Answer::CheckoutCommitResponse(answer) => &answer.payload.error,
        Answer::CheckoutPullResponse(answer) => &answer.payload.error,
        Answer::CheckoutPushResponse(answer) => &answer.payload.error,
        Answer::CheckoutRefreshResponse(answer) => &answer.payload.error,
        Answer::CheckoutPrCreateResponse(answer) => &answer.payload.error,
        Answer::CheckoutPrMergeResponse(answer) => &answer.payload.error,
        Answer::CheckoutForgeSetAutoMergeResponse(answer) => &answer.payload.error,
        Answer::CheckoutGithubSetAutoMergeResponse(answer) => &answer.payload.error,
        Answer::CheckoutMergeResponse(answer) => &answer.payload.error,
        Answer::CheckoutMergeFromBaseResponse(answer) => &answer.payload.error,
        Answer::CheckoutDiscardChangesResponse(answer) => {
            return match &answer.payload.error {
                _ if answer.payload.success => Ok(()),
                Some(error) => Err(refused(error)),
                // The interface has its own words for this.
                None => Err(Failure::Refused {
                    error: String::new(),
                    code: None,
                    request: None,
                    in_answer: true,
                }),
            };
        }
        // The connection only gives answers of the right kind.
        _ => return Ok(()),
    };
    error.as_ref().map_or(Ok(()), |error| Err(refused(error)))
}
