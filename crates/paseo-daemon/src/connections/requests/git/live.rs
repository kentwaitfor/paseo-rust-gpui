//! Changed lines that a client follows.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use paseo_core::git::Entry;
use paseo_protocol::{
    CheckoutDiffGetRequestCompare, CheckoutDiffGetRequestCompareMode as Mode,
    CheckoutDiffGetResponsePayloadError, CheckoutDiffGetResponsePayloadFilesItem as File,
    CheckoutDiffUpdate, CheckoutDiffUpdatePayload, DiffEndpoint, DiffError, DiffErrorCode as Code,
    DiffSubscribeRequest, DiffSubscribeResponse, DiffSubscribeResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage as Answer,
    SubscribeCheckoutDiffRequest, SubscribeCheckoutDiffResponse,
    SubscribeCheckoutDiffResponsePayload,
};
use tokio::sync::oneshot;

use super::super::{Reply, not_done};
use super::diffs::{TOO_LARGE, describe, fits, not_begun};
use super::unknown;
use crate::adapters::git::diffs::{From, To, Unread, base, root};
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, subscription_id};
use crate::live_diffs::{Begin, End, Lines, Start, Step, Wanted};

mod frames;

use frames::Batch;

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    match request {
        Request::DiffSubscribeRequest(request) => bytes(daemon, *request, outbox).await,
        Request::DiffUnsubscribeRequest(request) => outbox.release(&request.subscription_id),
        Request::SubscribeCheckoutDiffRequest(request) => {
            let named = request.subscription_id.as_deref();
            if let Err(refusal) = subscription_id::allow(outbox.form, named) {
                return Ok(not_done(text, &refusal.to_string()).into());
            }
            messages(daemon, *request, outbox).await;
        }
        Request::UnsubscribeCheckoutDiffRequest(request) => {
            outbox.release(&request.subscription_id);
        }
        other => return Err(other),
    }
    Ok(Reply::Nothing)
}

/// Sends the changes as bytes, and only what is not as before.
async fn bytes(daemon: &Daemon, request: DiffSubscribeRequest, outbox: &Outbox) {
    let id = subscription_id::new(None);
    let answer = |slot: u8, error: Option<DiffError>| {
        let answer = DiffSubscribeResponse {
            r#type: Default::default(),
            payload: DiffSubscribeResponsePayload {
                request_id: request.request_id.clone(),
                subscription_id: match error {
                    Some(_) => String::new(),
                    None => id.clone(),
                },
                slot: slot.into(),
                error,
            },
        };
        outbox.send(Answer::DiffSubscribeResponse(Box::new(answer)))
    };
    let Some((slot, mut ended)) = outbox.follow_diff_bytes(id.clone()) else {
        let error = DiffError {
            code: Code::TOOMANYSUBSCRIPTIONS,
            message: "Too many diff subscriptions".into(),
        };
        return answer(0, Some(error)).await;
    };
    let _looking = daemon
        .workspaces
        .keep_looking(&request.cwd, outbox.looker());
    let folder = daemon.workspaces.absolute(&request.cwd);
    let wanted = match wanted(&folder, &request).await {
        Ok(wanted) => wanted,
        Err(error) => {
            outbox.release(&id);
            return answer(0, Some(refusal(&error))).await;
        }
    };
    let mut steps = daemon.diffs.follow(wanted);
    answer(slot, None).await;
    let mut batch = Batch::new(slot);
    loop {
        let step = tokio::select! {
            biased;
            _ = &mut ended => return,
            () = outbox.gone() => return,
            step = steps.next() => step,
        };
        let Some(step) = step else {
            return;
        };
        let frames = match &step {
            Step::Begin(begin) => vec![batch.begin(begin)],
            Step::Lines(lines) => batch.lines(lines),
            Step::End(end) => batch.end(end, end.error.as_deref().map(refusal).as_ref()),
        };
        for frame in frames {
            if ended.try_recv() != Err(oneshot::error::TryRecvError::Empty) {
                return;
            }
            if !outbox.bytes(frame).await {
                return;
            }
        }
    }
}

async fn wanted(folder: &str, request: &DiffSubscribeRequest) -> Result<Wanted, Unread> {
    let is_split = request.merge_base == Some(true);
    let to = match &request.head {
        DiffEndpoint::Rev(at) => To::Commit(at.rev.clone()),
        DiffEndpoint::Index(_) => To::Index,
        DiffEndpoint::Worktree(_) => To::Folder,
        DiffEndpoint::Empty(_) => return Err(Unread::Invalid("The head cannot be empty")),
    };
    let from = match &request.base {
        DiffEndpoint::Worktree(_) => {
            return Err(Unread::Invalid("The working tree cannot be the base"));
        }
        DiffEndpoint::Index(_) if to != To::Folder => {
            return Err(Unread::Invalid(
                "An index base requires a working tree head",
            ));
        }
        DiffEndpoint::Rev(at) if is_split => From::Split(at.rev.clone()),
        DiffEndpoint::Rev(at) => From::Commit(at.rev.clone()),
        _ if is_split => {
            return Err(Unread::Invalid("Merge base requires a revision base"));
        }
        DiffEndpoint::Index(_) => From::Index,
        DiffEndpoint::Empty(_) => From::Nothing,
    };
    Ok(Wanted {
        root: root(folder).await?,
        from: Start::At(from),
        to,
        are_spaces_ignored: request.ignore_whitespace == Some(true),
        has_colors: request.highlight != Some(false),
    })
}

fn refusal(error: &Unread) -> DiffError {
    DiffError {
        code: match error {
            Unread::Invalid(_) => Code::INVALIDCOMPARE,
            Unread::NoRepository(_) => Code::NOTGITREPO,
            Unread::NoRevision(_) | Unread::NothingToCompareWith => Code::REFNOTFOUND,
            _ => Code::UNKNOWN,
        },
        message: error.to_string(),
    }
}

/// Sends all changes in one message, and again when they are others. Older clients want this.
async fn messages(daemon: &Daemon, request: SubscribeCheckoutDiffRequest, outbox: &Outbox) {
    let id = subscription_id::new(request.subscription_id.as_deref());
    let mut ended = outbox.follow_diff(id.clone());
    let _looking = daemon
        .workspaces
        .keep_looking(&request.cwd, outbox.looker());
    let folder = daemon.workspaces.absolute(&request.cwd);
    let answer = |changes: Changes| {
        let answer = SubscribeCheckoutDiffResponse {
            r#type: Default::default(),
            payload: SubscribeCheckoutDiffResponsePayload {
                subscription_id: id.clone(),
                cwd: folder.clone(),
                files: changes.files,
                error: changes.error,
                diff_too_large: changes.is_too_large,
                request_id: request.request_id.clone(),
            },
        };
        outbox.send(Answer::SubscribeCheckoutDiffResponse(Box::new(answer)))
    };
    let mut steps =
        match checkout(&folder, &request.compare, daemon.workspaces.all_worktrees()).await {
            Ok(Some(wanted)) => daemon.diffs.follow(wanted),
            nothing => {
                answer(Changes {
                    error: nothing.err().map(|error| not_begun(&error)),
                    ..Changes::default()
                })
                .await;
                // There is nothing to follow, but the client still looks at the folder.
                tokio::select! { _ = ended => {}, () = outbox.gone() => {} }
                return;
            }
        };
    let mut collected = Collected::default();
    let mut told: Option<Changes> = None;
    loop {
        let step = tokio::select! {
            biased;
            _ = &mut ended => return,
            () = outbox.gone() => return,
            step = steps.next() => step,
        };
        let Some(step) = step else {
            return;
        };
        let changes = match step {
            Step::Begin(begin) => {
                collected.begin(begin);
                continue;
            }
            Step::Lines(lines) => {
                collected.new.insert(lines.path.clone(), lines);
                continue;
            }
            Step::End(end) => collected.end(&end),
        };
        // Something can be new without a change that the client sees, such as a commit.
        if told.as_ref() == Some(&changes) {
            continue;
        }
        if told.replace(changes.clone()).is_none() {
            answer(changes).await;
            continue;
        }
        let update = CheckoutDiffUpdate {
            r#type: Default::default(),
            payload: CheckoutDiffUpdatePayload {
                subscription_id: id.clone(),
                cwd: folder.clone(),
                files: changes.files,
                error: changes.error,
                diff_too_large: changes.is_too_large,
            },
        };
        outbox
            .send(Answer::CheckoutDiffUpdate(Box::new(update)))
            .await;
    }
}

/// `None` if there is nothing to compare with.
async fn checkout(
    folder: &str,
    compare: &CheckoutDiffGetRequestCompare,
    all: &Path,
) -> Result<Option<Wanted>, Unread> {
    let from = match compare.mode {
        Mode::Uncommitted => Start::At(From::Commit("HEAD".into())),
        Mode::Base | Mode::All => {
            let named = compare.base_ref.clone();
            if base(folder, named.as_deref(), all).await?.is_none() {
                return Ok(None);
            }
            Start::Base {
                named,
                worktrees: all.to_owned(),
            }
        }
    };
    Ok(Some(Wanted {
        root: root(folder).await?,
        from,
        to: match compare.mode {
            Mode::Base => To::Commit("HEAD".into()),
            Mode::Uncommitted | Mode::All => To::Folder,
        },
        are_spaces_ignored: compare.ignore_whitespace == Some(true),
        has_colors: true,
    }))
}

/// What an older client sees.
#[derive(Debug, Clone, Default, PartialEq)]
struct Changes {
    files: Vec<File>,
    error: Option<CheckoutDiffGetResponsePayloadError>,
    is_too_large: Option<bool>,
}

/// Puts the steps together.
#[derive(Default)]
struct Collected {
    begun: Option<Begin>,
    new: HashMap<String, Arc<Lines>>,
    /// The lines at the last end.
    all: HashMap<String, Arc<Lines>>,
}

impl Collected {
    fn begin(&mut self, begin: Begin) {
        self.begun = Some(begin);
        self.new.clear();
    }

    fn end(&mut self, end: &End) -> Changes {
        let mut before = std::mem::take(&mut self.all);
        if let Some(error) = &end.error {
            return Changes {
                error: Some(unknown(error)),
                is_too_large: Some(false),
                ..Changes::default()
            };
        }
        let files = self.begun.take().map(|begin| begin.files);
        let files = files.as_deref().unwrap_or_default().iter();
        let files: Vec<File> = files
            .map(|(entry, is_new)| self.file(entry, *is_new, end, &mut before))
            .collect();
        if !fits(&files) {
            return Changes {
                error: Some(unknown(&TOO_LARGE)),
                is_too_large: Some(true),
                ..Changes::default()
            };
        }
        Changes {
            files,
            ..Changes::default()
        }
    }

    fn file(
        &mut self,
        entry: &Entry,
        is_new: bool,
        end: &End,
        before: &mut HashMap<String, Arc<Lines>>,
    ) -> File {
        let lines = match is_new {
            _ if !entry.is_text || end.too_long.contains(&entry.path) => None,
            true => self.new.remove(&entry.path),
            false => before.remove(&entry.path),
        };
        let file = describe(entry, lines.as_ref().map(|lines| lines.body.clone()));
        self.all
            .extend(lines.map(|lines| (entry.path.clone(), lines)));
        file
    }
}
