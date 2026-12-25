//! One list, and how it keeps up with the daemon.

use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use paseo_protocol::{SessionInboundMessage, SessionOutboundMessage};

use super::overlays::{Overlay, OverlayId, Overlays};
use super::{Answer, Collection, Content, Cursor, Resource, Update};
use crate::questions::{Ask, Failure, Question, RequestId};

const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);
/// How often to catch up for the same update before it is dropped.
const PASSES_PER_UPDATE: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Nothing is known yet.
    Loading,
    /// From before a lost connection, or with more to come.
    Stale,
    Ready,
    Retrying,
    /// The last attempt failed.
    Failed,
}

/// What there is to see of a list.
#[derive(Debug)]
pub struct Shown<R: Resource> {
    pub status: Status,
    pub list: Option<Arc<Collection<R>>>,
    pub error: Option<Failure>,
    /// The keys of what the daemon has not confirmed yet.
    pub pending: BTreeSet<String>,
}

impl<R: Resource> Default for Shown<R> {
    fn default() -> Self {
        Self {
            status: Status::Loading,
            list: None,
            error: None,
            pending: BTreeSet::new(),
        }
    }
}

impl<R: Resource> Clone for Shown<R> {
    fn clone(&self) -> Self {
        Self {
            status: self.status,
            list: self.list.clone(),
            error: self.error.clone(),
            pending: self.pending.clone(),
        }
    }
}

impl<R: Resource> PartialEq for Shown<R> {
    fn eq(&self, other: &Self) -> bool {
        self.status == other.status
            && self.list == other.list
            && self.error == other.error
            && self.pending == other.pending
    }
}

/// What the daemon said last.
#[derive(Debug)]
pub(super) struct View<R: Resource> {
    pub cursor: Cursor,
    pub list: Arc<Collection<R>>,
}

impl<R: Resource> Clone for View<R> {
    fn clone(&self) -> Self {
        Self {
            cursor: self.cursor.clone(),
            list: self.list.clone(),
        }
    }
}

/// Adds an answer to the view it was asked for.
pub(super) fn fold<R: Resource>(
    view: Option<&View<R>>,
    answer: Answer<R>,
) -> Result<View<R>, Failure> {
    let broken = || Failure::Broken(R::ANSWER.into());
    let cursor = answer.cursor.ok_or_else(broken)?;
    let list = match (answer.content.ok_or_else(broken)?, view) {
        (Content::All(snapshot), _) => Collection::new(snapshot),
        (Content::Changes(changes), Some(view)) => {
            let mut list = Collection::clone(&view.list);
            list.apply(changes);
            list
        }
        (Content::Changes(_), None) => return Err(broken()),
    };
    Ok(View {
        cursor,
        list: Arc::new(list),
    })
}

pub(super) fn read<R: Resource>(message: &SessionOutboundMessage) -> Result<Answer<R>, Failure> {
    let response = R::response(message).ok_or_else(|| Failure::Broken(R::ANSWER.into()))?;
    R::answer(response).map_err(|error| Failure::Refused {
        error,
        code: None,
        request: Some(R::NAME.into()),
        in_answer: true,
    })
}

/// Asks once for what came after a place.
pub(super) struct Reads<R> {
    pub list: R,
    pub after: Option<Cursor>,
}

impl<R: Resource> Ask for Reads<R> {
    type Answer = R::Response;
    const NAME: &'static str = R::NAME;
    const ANSWER: &'static str = R::ANSWER;

    fn message(&self, id: &RequestId) -> SessionInboundMessage {
        self.list.request(id, false, self.after.as_ref())
    }

    fn answer(message: &SessionOutboundMessage) -> Option<&R::Response> {
        R::response(message)
    }
}

/// How far the client got. The connection asks again by itself after a loss, and then has to ask
/// from here.
#[derive(Debug, Default)]
struct Progress {
    cursor: Option<Cursor>,
    /// Counts the requests, so that an answer can be told to be older than something else.
    requests: u64,
    /// The last request to subscribe.
    subscribing: u64,
}

struct Follows<R> {
    list: R,
    progress: Arc<Mutex<Progress>>,
}

impl<R: Resource> Ask for Follows<R> {
    type Answer = R::Response;
    const NAME: &'static str = R::NAME;
    const ANSWER: &'static str = R::ANSWER;

    fn message(&self, id: &RequestId) -> SessionInboundMessage {
        let mut progress = self.progress.lock().expect("nothing panics with it");
        progress.requests += 1;
        progress.subscribing = progress.requests;
        self.list.request(id, true, progress.cursor.as_ref())
    }

    fn answer(message: &SessionOutboundMessage) -> Option<&R::Response> {
        R::response(message)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ReadId(u64);

pub(super) enum Effect<R: Resource> {
    Subscribe(Question),
    Unsubscribe,
    Read(ReadId, Question),
    /// There is something else to see.
    Changed(Shown<R>),
    /// Call [`Partition::retry`] after this time, or not at all.
    RetryAfter(Option<Duration>),
    /// The view is worth keeping for later.
    Saved,
    /// The daemon refused the list, so nothing kept of it holds.
    Forgotten,
}

/// Asking for what was missed. Only one runs at a time.
struct CatchUp {
    read: ReadId,
    request: u64,
    /// The view that the answer adds to.
    revision: u64,
    /// The update that is first in line, and how many passes did not help it.
    stuck: Option<(Cursor, u32)>,
}

pub(super) struct Partition<R: Resource> {
    list: R,
    overlays: Overlays<R>,
    shown: Shown<R>,
    is_open: bool,
    view: Option<View<R>>,
    /// Counts the views.
    revision: u64,
    progress: Arc<Mutex<Progress>>,
    is_subscribed: bool,
    /// Updates that wait until the client caught up.
    held: Option<VecDeque<Update<R>>>,
    catch_up: Option<CatchUp>,
    reads: u64,
    backoff: Duration,
    effects: VecDeque<Effect<R>>,
}

impl<R: Resource> Partition<R> {
    pub fn new(list: R) -> Self {
        Self {
            list,
            overlays: Overlays::default(),
            shown: Shown::default(),
            is_open: false,
            view: None,
            revision: 0,
            progress: Arc::default(),
            is_subscribed: false,
            held: None,
            catch_up: None,
            reads: 0,
            backoff: FIRST_RETRY,
            effects: VecDeque::new(),
        }
    }

    pub fn shown(&self) -> &Shown<R> {
        &self.shown
    }

    pub fn view(&self) -> Option<&View<R>> {
        self.view.as_ref()
    }

    /// Whether nothing would be lost with it.
    pub fn is_idle(&self) -> bool {
        !self.is_open && self.overlays.is_empty()
    }

    pub fn next_effect(&mut self) -> Option<Effect<R>> {
        self.effects.pop_front()
    }

    /// Somebody watches. Shows what was kept until the daemon answers.
    pub fn open(&mut self, kept: Option<View<R>>) {
        self.is_open = true;
        self.backoff = FIRST_RETRY;
        *self.progress.lock().expect("nothing panics with it") = Progress::default();
        if kept.is_some() {
            self.set_view(kept);
            self.reshow(Some(Status::Stale), None);
        }
        self.start();
    }

    /// Nobody watches any more.
    pub fn close(&mut self) {
        self.is_open = false;
        self.overlays.drop_agreed();
        self.stop();
        self.effects.push_back(Effect::RetryAfter(None));
        self.set_view(None);
        self.shown.error = None;
        self.reshow(Some(Status::Loading), None);
    }

    pub fn retry(&mut self) {
        if !self.is_open || self.is_subscribed {
            return;
        }
        self.effects.push_back(Effect::RetryAfter(None));
        self.reshow(Some(Status::Retrying), Some(None));
        self.start();
    }

    pub fn interrupted(&mut self) {
        if !self.is_open {
            return;
        }
        self.held = None;
        self.catch_up = None;
        self.effects.push_back(Effect::RetryAfter(None));
        if self.shown.status == Status::Failed && !self.is_subscribed {
            return;
        }
        let status = match self.view {
            Some(_) => Status::Stale,
            None => Status::Loading,
        };
        self.reshow(Some(status), None);
    }

    /// The connection itself renews the subscriptions that it knows.
    pub fn connected(&mut self) {
        self.backoff = FIRST_RETRY;
        self.retry();
    }

    /// The daemon answered the subscription.
    pub fn granted(&mut self, answer: Result<Answer<R>, Failure>) {
        if !self.is_subscribed {
            return;
        }
        let request = self.progress().subscribing;
        let folded = answer.and_then(|answer| {
            let has_newer = answer.has_newer;
            Ok((fold(self.view.as_ref(), answer)?, has_newer))
        });
        let (view, has_newer) = match folded {
            Ok(folded) => folded,
            Err(failure) => return self.fail(failure),
        };
        self.backoff = FIRST_RETRY;
        let status = if has_newer {
            Status::Stale
        } else {
            Status::Ready
        };
        self.commit(view, Some(status), Some(None), Some(request));
        if has_newer || self.overlays.outrun(request) {
            self.catch_up();
        }
    }

    pub fn refused(&mut self, failure: Failure) {
        if self.is_subscribed {
            self.fail(failure);
        }
    }

    pub fn update(&mut self, update: Update<R>) {
        if let Some(held) = &mut self.held {
            held.push_back(update);
            return;
        }
        let Some(view) = &self.view else {
            return;
        };
        let same_epoch = update.cursor.epoch == view.cursor.epoch;
        if same_epoch && update.cursor.seq <= view.cursor.seq {
            return;
        }
        if !same_epoch || update.after > view.cursor.seq {
            self.held = Some([update].into());
            return self.catch_up();
        }
        let mut list = Collection::clone(&view.list);
        list.apply(update.changes);
        let view = View {
            cursor: update.cursor,
            list: Arc::new(list),
        };
        self.commit(view, None, None, None);
    }

    /// The daemon answered an [`Effect::Read`].
    pub fn answered(&mut self, id: ReadId, answer: Result<Answer<R>, Failure>) {
        let Some(running) = self.catch_up.take_if(|running| running.read == id) else {
            return;
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(failure) => return self.fail(failure),
        };
        if self.view.is_some() && self.revision != running.revision {
            // It adds to a view that is no longer there.
            return self.read(running.stuck);
        }
        let has_newer = answer.has_newer;
        let view = match fold(self.view.as_ref(), answer) {
            Ok(view) => view,
            Err(failure) => return self.fail(failure),
        };
        self.commit(view, None, None, Some(running.request));
        if has_newer || self.overlays.outrun(running.request) {
            return self.read(running.stuck);
        }
        self.replay(running);
    }

    /// Applies the updates that waited. Those that still do not fit wait for another pass.
    fn replay(&mut self, running: CatchUp) {
        let stuck = running.stuck.clone();
        // While it is set, an update that does not fit starts no other.
        self.catch_up = Some(running);
        self.reshow(Some(Status::Ready), Some(None));
        for update in self.held.take().into_iter().flatten() {
            self.update(update);
        }
        self.catch_up = None;

        let first = self.held.as_ref().and_then(VecDeque::front);
        let Some(first) = first.map(|update| update.cursor.clone()) else {
            if self.overlays.outrun(self.progress().requests) {
                self.read(stuck);
            }
            return;
        };
        let passes = match stuck {
            Some((cursor, passes)) if cursor == first => passes + 1,
            _ => 1,
        };
        if passes < PASSES_PER_UPDATE {
            return self.read(Some((first, passes)));
        }
        // Those behind it may still fit.
        if let Some(held) = &mut self.held {
            held.pop_front();
        }
        self.held.take_if(|held| held.is_empty());
        if self.held.is_some() || self.overlays.outrun(self.progress().requests) {
            self.read(None);
        }
    }

    pub fn add(&mut self, id: OverlayId, overlay: Overlay<R>) {
        self.overlays.add(id, overlay);
        self.reshow(None, None);
    }

    pub fn remove(&mut self, id: OverlayId) {
        self.overlays.remove(id);
        self.reshow(None, None);
    }

    /// The daemon agreed to what an overlay shows. It stays until the list shows it too.
    pub fn agreed(&mut self, id: OverlayId) {
        let requests = self.progress().requests;
        let list = self.view.as_ref().map(|view| &*view.list);
        let Some(settled) = self.overlays.agree(id, requests, list) else {
            return;
        };
        let gave_up = !self.is_subscribed && self.shown.status == Status::Failed;
        if settled || !self.is_open || gave_up {
            self.remove(id);
        } else if self.is_subscribed && self.view.is_some() && self.held.is_none() {
            // The daemon may have sent the change already.
            self.catch_up();
        }
    }

    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().expect("nothing panics with it")
    }

    fn start(&mut self) {
        if self.is_subscribed {
            return;
        }
        self.is_subscribed = true;
        self.progress().subscribing = 0;
        let follows = Follows {
            list: self.list.clone(),
            progress: self.progress.clone(),
        };
        self.effects.push_back(Effect::Subscribe(follows.into()));
    }

    fn stop(&mut self) {
        self.held = None;
        self.catch_up = None;
        if std::mem::take(&mut self.is_subscribed) {
            self.effects.push_back(Effect::Unsubscribe);
        }
    }

    fn catch_up(&mut self) {
        if self.catch_up.is_none() {
            self.read(None);
        }
    }

    fn read(&mut self, stuck: Option<(Cursor, u32)>) {
        self.held.get_or_insert_default();
        let id = ReadId(self.reads);
        self.reads += 1;
        let (request, after) = {
            let mut progress = self.progress();
            progress.requests += 1;
            (progress.requests, progress.cursor.clone())
        };
        self.catch_up = Some(CatchUp {
            read: id,
            request,
            revision: self.revision,
            stuck,
        });
        let reads = Reads {
            list: self.list.clone(),
            after,
        };
        self.effects.push_back(Effect::Read(id, reads.into()));
    }

    fn fail(&mut self, failure: Failure) {
        self.stop();
        let refuses_list = matches!(
            failure,
            Failure::Refused {
                in_answer: true,
                ..
            }
        );
        if refuses_list {
            // Asking again would not help.
            self.set_view(None);
            self.overlays.drop_agreed();
            self.effects.push_back(Effect::Forgotten);
        } else {
            self.effects
                .push_back(Effect::RetryAfter(Some(self.backoff)));
            self.backoff = (self.backoff * 2).min(LAST_RETRY);
        }
        self.reshow(Some(Status::Failed), Some(Some(failure)));
    }

    fn set_view(&mut self, view: Option<View<R>>) {
        self.progress().cursor = view.as_ref().map(|view| view.cursor.clone());
        self.view = view;
        self.revision += 1;
    }

    fn commit(
        &mut self,
        view: View<R>,
        status: Option<Status>,
        error: Option<Option<Failure>>,
        answered: Option<u64>,
    ) {
        self.overlays.prune(&view.list, answered);
        self.set_view(Some(view));
        self.reshow(status, error);
        self.effects.push_back(Effect::Saved);
    }

    fn reshow(&mut self, status: Option<Status>, error: Option<Option<Failure>>) {
        let shown = Shown {
            status: status.unwrap_or(self.shown.status),
            list: self
                .overlays
                .show(self.view.as_ref().map(|view| &view.list)),
            error: error.unwrap_or_else(|| self.shown.error.clone()),
            pending: self.overlays.pending(),
        };
        if shown != self.shown {
            self.shown = shown.clone();
            self.effects.push_back(Effect::Changed(shown));
        }
    }
}
