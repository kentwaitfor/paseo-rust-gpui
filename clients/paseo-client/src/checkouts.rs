//! What the client knows of the folders that somebody works in: how they are checked out, their pull
//! request and their commits, and what the user does with them.
//!
//! The daemon tells whenever a status changes, so each part is asked for once, and again when the
//! client may have missed something: after each connection, and after each action.

mod actions;
pub mod branches;
mod fetched;
mod folder;
mod status;

pub use actions::{Action, ActionKind, MergeMethod, Progress};
pub use fetched::Fetched;
pub use status::{
    AheadBehind, BaseBranch, CheckoutError, CheckoutStatus, Commit, Commits, ForgeAccess, Git,
    PullRequestStatus, Told, UpstreamState,
};

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    CheckoutCommitsListRequest, CheckoutPrStatusRequest, CheckoutStatusRequest,
    CheckoutStatusUpdatePayload, SessionEventSubscription, SessionEventsSetSubscriptionRequest,
    SessionOutboundMessage,
};

use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::hello::ServerInfo;
use crate::questions::{Ask, Failure, Question};
use crate::time::{Moment, Timers};
use fetched::{Next, Slot};
use folder::Folder;

/// How long something is kept that nobody looks at.
const KEPT: Duration = Duration::from_secs(5 * 60);
/// How long an action shows that it went well.
const DONE: Duration = Duration::from_secs(1);

/// One thing to know about a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    Status,
    PullRequest,
    /// Only daemons for which [`lists_commits`] holds have these.
    Commits,
}

const PARTS: [Part; 3] = [Part::Status, Part::PullRequest, Part::Commits];

/// Whether the daemon can list the commits of a branch.
pub fn lists_commits(server: &ServerInfo) -> bool {
    server.can("commitsList") && server.can("commitBaseClassification")
}

/// What there is to see of a folder.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShownCheckout {
    pub status: Fetched<CheckoutStatus>,
    pub pull_request: Fetched<PullRequestStatus>,
    pub commits: Fetched<Commits>,
    /// Those that are not idle.
    pub actions: BTreeMap<ActionKind, Progress>,
}

impl ShownCheckout {
    pub fn progress(&self, action: ActionKind) -> Progress {
        self.actions.get(&action).copied().unwrap_or_default()
    }
}

/// All folders that the client knows something about, at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown(BTreeMap<Folder, Arc<ShownCheckout>>);

impl Shown {
    pub fn get(&self, folder: &str) -> Option<&Arc<ShownCheckout>> {
        self.0.get(&Folder::new(folder))
    }
}

type Done = Box<dyn FnOnce(Result<(), Failure>) + Send>;

/// Hand every effect of the connection to [`Checkouts::hear`].
#[derive(Default)]
pub struct Checkouts {
    known: BTreeMap<Folder, Known>,
    runs: BTreeMap<(Folder, ActionKind), Run>,
    renewals: Vec<Renewal>,
    questions: HashMap<QuestionId, For>,
    /// What the daemon said of itself, also after the connection is gone.
    server: Option<ServerInfo>,
    /// The daemon's news about every folder.
    news: Option<SubscriptionId>,
    timers: Timers<Due>,
    shown: Shown,
    has_changed: bool,
}

/// What is known of a folder.
#[derive(Default)]
struct Known {
    /// The path by which somebody asked for it.
    path: String,
    status: Slot<CheckoutStatus>,
    pull_request: Slot<PullRequestStatus>,
    commits: Slot<Commits>,
    done: BTreeSet<ActionKind>,
}

struct Run {
    step: Step,
    waiting: Vec<Done>,
}

/// Somebody waits until these parts came again.
struct Renewal {
    folder: Folder,
    parts: Settling,
    over: Box<dyn FnOnce() + Send>,
}

enum Step {
    Asked {
        then: Option<Question>,
    },
    /// It went well, and now these parts are asked for again.
    Settling(Settling),
}

type Settling = BTreeMap<Part, Patience>;

/// Whether an action goes on waiting for a part if the client starts to ask for it anew. The
/// original's library lets that happen once, or not at all if the client was asking already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Patience {
    OnceMore,
    Gone,
}

enum For {
    Part(Folder, Part),
    Action(Folder, ActionKind),
}

#[derive(Debug, Clone, PartialEq)]
enum Due {
    AskAgain(Folder, Part),
    Forget(Folder, Part),
    /// An action stops showing that it went well.
    Rest(Folder, ActionKind),
}

/// Does the same for a part of any type.
macro_rules! with_slot {
    ($known:expr, $part:expr, |$slot:ident| $act:expr) => {
        match $part {
            Part::Status => {
                let $slot = &mut $known.status;
                $act
            }
            Part::PullRequest => {
                let $slot = &mut $known.pull_request;
                $act
            }
            Part::Commits => {
                let $slot = &mut $known.commits;
                $act
            }
        }
    };
}

impl Checkouts {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Whether there is something else to see since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }

    /// Lets the daemon tell how folders change, over all connections to come. This also happens as
    /// soon as somebody watches something.
    pub fn follow(&mut self, now: Moment, connection: &mut Connection) {
        self.news.get_or_insert_with(|| {
            let request = SessionEventsSetSubscriptionRequest {
                r#type: Default::default(),
                request_id: String::new(),
                events: vec![SessionEventSubscription::CheckoutStatusUpdate],
                notifications: None,
            };
            connection.subscribe(now, request)
        });
    }

    /// Keeps a part up to date until [`Checkouts::unwatch`] is called as often as this.
    pub fn watch(&mut self, now: Moment, connection: &mut Connection, path: &str, part: Part) {
        self.follow(now, connection);
        let folder = Folder::new(path);
        let known = self.known.entry(folder.clone()).or_default();
        path.clone_into(&mut known.path);
        let needs_asking = with_slot!(known, part, |slot| {
            slot.watchers += 1;
            slot.needs_asking()
        });
        self.timers.cancel(&Due::Forget(folder.clone(), part));
        // Nobody tells of new commits as such, so those who come to see them get them anew.
        if needs_asking || part == Part::Commits {
            self.ask_or_join(now, connection, &folder, part);
        }
        self.show(&folder);
    }

    pub fn unwatch(&mut self, now: Moment, path: &str, part: Part) {
        let folder = Folder::new(path);
        let Some(known) = self.known.get_mut(&folder) else {
            return;
        };
        let watchers = with_slot!(known, part, |slot| {
            slot.unwatch();
            slot.watchers
        });
        if watchers == 0 {
            self.timers.set(now, KEPT, Due::Forget(folder, part));
        }
    }

    /// Asks again for all that somebody watches of a folder, for example after something other
    /// than an [`Action`] changed it. `over` is called when all of it came, or is dropped when the
    /// client is closed.
    pub fn renew(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        path: &str,
        over: impl FnOnce() + Send + 'static,
    ) {
        let folder = Folder::new(path);
        let parts = self.renew_parts(now, connection, &folder, &PARTS);
        if parts.is_empty() {
            return over();
        }
        let over = Box::new(over);
        self.renewals.push(Renewal {
            folder,
            parts,
            over,
        });
    }

    /// Does something with a checkout. If the same action runs there already, this waits for that
    /// one instead.
    pub fn run(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        path: &str,
        action: Action,
        done: impl FnOnce(Result<(), Failure>) + Send + 'static,
    ) {
        self.follow(now, connection);
        let (folder, kind) = (Folder::new(path), action.kind());
        let key = (folder.clone(), kind);
        if let Some(run) = self.runs.get_mut(&key) {
            run.waiting.push(Box::new(done));
            return;
        }
        let (question, then) = match action.questions(path, self.server.as_ref()) {
            Ok(questions) => questions,
            Err(failure) => return done(Err(failure)),
        };
        self.timers.cancel(&Due::Rest(folder.clone(), kind));
        let known = self.known.entry(folder.clone()).or_default();
        known.done.remove(&kind);
        let id = connection.ask(now, question);
        self.questions.insert(id, For::Action(folder.clone(), kind));
        let run = Run {
            step: Step::Asked { then },
            waiting: vec![Box::new(done)],
        };
        self.runs.insert(key, run);
        self.show(&folder);
    }

    /// Takes what is for a checkout, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::State(State::Connected) => {
                self.connected(now, connection);
                return Some(effect);
            }
            Effect::State(State::Closed) => {
                self.close();
                return Some(effect);
            }
            // Like the original, it does not ask for the news again after a refusal.
            Effect::Snapshot(id, _) | Effect::Refused(id, _) if self.news == Some(id) => {}
            Effect::Update(id, message) if self.news == Some(id) => {
                if let SessionOutboundMessage::CheckoutStatusUpdate(update) = &*message {
                    self.told(now, connection, &update.payload);
                }
            }
            Effect::Answer(id, answer) => match self.questions.remove(&id) {
                Some(For::Part(folder, part)) => {
                    self.part_answered(now, &folder, part, answer);
                }
                Some(For::Action(folder, kind)) => {
                    let outcome = answer.and_then(|answer| actions::outcome(&answer));
                    self.action_answered(now, connection, folder, kind, outcome);
                }
                None => return Some(Effect::Answer(id, answer)),
            },
            other => return Some(other),
        }
        None
    }

    /// When to call [`Checkouts::tick`], on the steady clock.
    pub fn wake_at(&self) -> Option<Duration> {
        self.timers.next()
    }

    /// Does all that is due.
    pub fn tick(&mut self, now: Moment, connection: &mut Connection) {
        while let Some(due) = self.timers.take_due(now) {
            match due {
                Due::AskAgain(folder, part) => {
                    let Some(known) = self.known.get_mut(&folder) else {
                        continue;
                    };
                    if with_slot!(known, part, |slot| slot.is_due()) {
                        let id = self.ask(now, connection, &folder, part);
                        if let (Some(id), Some(known)) = (id, self.known.get_mut(&folder)) {
                            with_slot!(known, part, |slot| slot.asked_again(id));
                        }
                    } else {
                        self.settled(now, &folder, part);
                    }
                    self.show(&folder);
                }
                Due::Forget(folder, part) => {
                    if let Some(known) = self.known.get_mut(&folder) {
                        with_slot!(
                            known,
                            part,
                            |slot| if slot.watchers == 0 && slot.is_idle() {
                                *slot = Slot::default();
                            }
                        );
                    }
                    self.show(&folder);
                }
                Due::Rest(folder, kind) => {
                    if let Some(known) = self.known.get_mut(&folder) {
                        known.done.remove(&kind);
                    }
                    self.show(&folder);
                }
            }
        }
    }
}

impl Checkouts {
    /// News from the time without a connection are lost.
    fn connected(&mut self, now: Moment, connection: &mut Connection) {
        self.server = connection.server().cloned();
        let folders: Vec<_> = self.known.keys().cloned().collect();
        for folder in folders {
            for part in PARTS {
                let Some(known) = self.known.get_mut(&folder) else {
                    continue;
                };
                let is_watched = with_slot!(known, part, |slot| {
                    slot.is_old = true;
                    slot.watchers > 0
                });
                if is_watched {
                    self.ask_or_join(now, connection, &folder, part);
                }
            }
            self.show(&folder);
        }
    }

    fn close(&mut self) {
        let runs = std::mem::take(&mut self.runs);
        *self = Self::default();
        self.has_changed = true;
        for done in runs.into_values().flat_map(|run| run.waiting) {
            done(Err(Failure::Closed));
        }
    }

    /// The daemon tells how a folder is, whether or not somebody watches it.
    fn told(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        payload: &CheckoutStatusUpdatePayload,
    ) {
        let status = CheckoutStatus::from(&payload.main);
        let folder = Folder::new(&status.folder);
        self.know(now, &folder, &status.folder, Part::Status)
            .status
            .put(status);
        self.renew_parts(now, connection, &folder, &[Part::Commits]);
        if let Some(sent) = &payload.more.pr_status {
            let folder = Folder::new(&sent.cwd);
            self.know(now, &folder, &sent.cwd, Part::PullRequest)
                .pull_request
                .put(sent.into());
            self.show(&folder);
        }
    }

    /// The daemon can speak of a folder before anybody asks for it. Then nobody may ever do.
    fn know(&mut self, now: Moment, folder: &Folder, path: &str, part: Part) -> &mut Known {
        let known = self.known.entry(folder.clone()).or_insert_with(|| Known {
            path: path.to_owned(),
            ..Known::default()
        });
        let is_watched = with_slot!(known, part, |slot| slot.watchers > 0);
        let forget = Due::Forget(folder.clone(), part);
        if !is_watched && !self.timers.is_set(&forget) {
            self.timers.set(now, KEPT, forget);
        }
        known
    }

    /// Marks these parts as old, and asks again for those that somebody watches. Gives back which.
    fn renew_parts(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        folder: &Folder,
        parts: &[Part],
    ) -> Settling {
        let mut asked = BTreeMap::new();
        for part in parts.iter().copied() {
            let Some(known) = self.known.get_mut(folder) else {
                break;
            };
            let (is_watched, has_value, is_idle, question) = with_slot!(known, part, |slot| {
                slot.is_old = true;
                let has_value = slot.shown.value.is_some();
                (
                    slot.watchers > 0,
                    has_value,
                    slot.is_idle(),
                    slot.question(),
                )
            });
            if !is_watched || !can_ask(connection, folder, part) {
                continue;
            }
            // The answer on its way can be from before the change. Paseo takes it for the status
            // all the same, and also for whatever comes for the first time.
            let starts = is_idle || has_value;
            let patience = if starts {
                Patience::OnceMore
            } else {
                Patience::Gone
            };
            asked.insert(part, patience);
            if starts {
                if !is_idle {
                    self.started_anew(now, folder, part);
                }
                let Some(known) = self.known.get_mut(folder) else {
                    break;
                };
                self.timers.cancel(&Due::AskAgain(folder.clone(), part));
                match question {
                    Some(question) if part == Part::Status => {
                        with_slot!(known, part, |slot| slot.start(question));
                        continue;
                    }
                    Some(question) => {
                        self.questions.remove(&question);
                        connection.forget(question);
                    }
                    None => {}
                }
                self.start(now, connection, folder, part);
            } else {
                self.ask_or_join(now, connection, folder, part);
            }
        }
        self.show(folder);
        asked
    }

    fn ask_or_join(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        folder: &Folder,
        part: Part,
    ) {
        if can_ask(connection, folder, part)
            && let Some(known) = self.known.get_mut(folder)
            && !with_slot!(known, part, |slot| slot.join())
        {
            self.start(now, connection, folder, part);
        }
    }

    fn start(&mut self, now: Moment, connection: &mut Connection, folder: &Folder, part: Part) {
        let id = self.ask(now, connection, folder, part);
        if let (Some(id), Some(known)) = (id, self.known.get_mut(folder)) {
            with_slot!(known, part, |slot| slot.start(id));
        }
    }

    fn ask(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        folder: &Folder,
        part: Part,
    ) -> Option<QuestionId> {
        let (cwd, request_id) = (self.known.get(folder)?.path.clone(), String::new());
        let question: Question = match part {
            Part::Status => CheckoutStatusRequest {
                r#type: Default::default(),
                cwd,
                request_id,
            }
            .into(),
            Part::PullRequest => CheckoutPrStatusRequest {
                r#type: Default::default(),
                cwd,
                request_id,
            }
            .into(),
            Part::Commits => CheckoutCommitsListRequest {
                r#type: Default::default(),
                cwd,
                request_id,
            }
            .into(),
        };
        let id = connection.ask(now, question);
        self.questions.insert(id, For::Part(folder.clone(), part));
        Some(id)
    }

    fn part_answered(
        &mut self,
        now: Moment,
        folder: &Folder,
        part: Part,
        answer: Result<Arc<SessionOutboundMessage>, Failure>,
    ) {
        fn read<A: Ask, T>(
            answer: Result<Arc<SessionOutboundMessage>, Failure>,
            read: impl FnOnce(&A::Answer) -> Result<T, Failure>,
        ) -> Result<T, Failure> {
            let answer = answer?;
            let answer = A::answer(&answer).ok_or_else(|| Failure::Broken(A::ANSWER.into()))?;
            read(answer)
        }
        let Some(known) = self.known.get_mut(folder) else {
            return;
        };
        let next = match part {
            Part::Status => known
                .status
                .hear(read::<CheckoutStatusRequest, _>(answer, |answer| {
                    Ok((&answer.payload).into())
                })),
            Part::PullRequest => known
                .pull_request
                .hear(read::<CheckoutPrStatusRequest, _>(answer, |answer| {
                    Ok((&answer.payload).into())
                })),
            Part::Commits => known
                .commits
                .hear(read::<CheckoutCommitsListRequest, _>(answer, |answer| {
                    (&answer.payload).try_into()
                })),
        };
        match next {
            Next::AskAgainIn(wait) => {
                self.timers
                    .set(now, wait, Due::AskAgain(folder.clone(), part));
            }
            Next::Settled => self.settled(now, folder, part),
        }
        self.show(folder);
    }

    /// A part came, or the client gave up on it.
    fn settled(&mut self, now: Moment, folder: &Folder, part: Part) {
        if let Some(known) = self.known.get_mut(folder)
            && with_slot!(known, part, |slot| slot.watchers == 0)
        {
            self.timers
                .set(now, KEPT, Due::Forget(folder.clone(), part));
        }
        self.end_waits(now, folder, |parts| {
            parts.remove(&part);
        });
    }

    /// The client gives up on a question of this part and asks from the beginning.
    fn started_anew(&mut self, now: Moment, folder: &Folder, part: Part) {
        self.end_waits(now, folder, |parts| match parts.get_mut(&part) {
            Some(patience @ Patience::OnceMore) => *patience = Patience::Gone,
            Some(Patience::Gone) => {
                parts.remove(&part);
            }
            None => {}
        });
    }

    /// Changes what others wait for in a folder. Those with nothing left to wait for go on.
    fn end_waits(&mut self, now: Moment, folder: &Folder, change: impl Fn(&mut Settling)) {
        let mut over = vec![];
        for ((of, kind), run) in &mut self.runs {
            if let Step::Settling(parts) = &mut run.step
                && of == folder
            {
                change(parts);
                if parts.is_empty() {
                    over.push(*kind);
                }
            }
        }
        for kind in over {
            self.finish(now, folder.clone(), kind, Ok(()));
        }
        let ended = self.renewals.extract_if(.., |renewal| {
            if renewal.folder != *folder {
                return false;
            }
            change(&mut renewal.parts);
            renewal.parts.is_empty()
        });
        for renewal in ended {
            (renewal.over)();
        }
    }

    fn action_answered(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        folder: Folder,
        kind: ActionKind,
        outcome: Result<(), Failure>,
    ) {
        let key = (folder.clone(), kind);
        let Some(run) = self.runs.get_mut(&key) else {
            return;
        };
        if let Err(failure) = outcome {
            return self.finish(now, folder, kind, Err(failure));
        }
        if let Step::Asked { then } = &mut run.step
            && let Some(question) = then.take()
        {
            let id = connection.ask(now, question);
            self.questions.insert(id, For::Action(folder, kind));
            return;
        }
        let asked = self.renew_parts(now, connection, &folder, &PARTS);
        if asked.is_empty() {
            self.finish(now, folder, kind, Ok(()));
        } else if let Some(run) = self.runs.get_mut(&key) {
            run.step = Step::Settling(asked);
        }
    }

    fn finish(
        &mut self,
        now: Moment,
        folder: Folder,
        kind: ActionKind,
        outcome: Result<(), Failure>,
    ) {
        let run = self.runs.remove(&(folder.clone(), kind));
        if outcome.is_ok() {
            if let Some(known) = self.known.get_mut(&folder) {
                known.done.insert(kind);
            }
            self.timers.set(now, DONE, Due::Rest(folder.clone(), kind));
        }
        self.show(&folder);
        for done in run.into_iter().flat_map(|run| run.waiting) {
            done(outcome.clone());
        }
    }

    /// Brings what there is to see of a folder up to date, and forgets it if nothing is left.
    fn show(&mut self, folder: &Folder) {
        let Some(known) = self.known.get(folder) else {
            return;
        };
        let runs = self.runs.keys().filter(|(of, _)| of == folder);
        let done = known.done.iter().map(|kind| (*kind, Progress::Done));
        let shown = ShownCheckout {
            status: known.status.shown.clone(),
            pull_request: known.pull_request.shown.clone(),
            commits: known.commits.shown.clone(),
            actions: done
                .chain(runs.map(|(_, kind)| (*kind, Progress::Running)))
                .collect(),
        };
        let watchers = known.status.watchers + known.pull_request.watchers + known.commits.watchers;
        if watchers == 0 && shown == ShownCheckout::default() {
            self.known.remove(folder);
            self.has_changed |= self.shown.0.remove(folder).is_some();
        } else if self.shown.0.get(folder).is_none_or(|old| **old != shown) {
            self.shown.0.insert(folder.clone(), Arc::new(shown));
            self.has_changed = true;
        }
    }
}

fn can_ask(connection: &Connection, folder: &Folder, part: Part) -> bool {
    let can = |server: &ServerInfo| part != Part::Commits || lists_commits(server);
    connection.state() == &State::Connected
        && !folder.is_nowhere()
        && connection.server().is_some_and(can)
}
