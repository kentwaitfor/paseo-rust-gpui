//! One agent with an open conversation: its turns, the messages that wait for them, and what the
//! provider sends.

mod rewind;
mod switch;

use crate::adapters::uploads::Words;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use paseo_core::agents::idling::Open;
use paseo_core::agents::letters::{Sender, delivered, shown};
use paseo_core::agents::mailbox::{Haste, Mail, Mailbox, Next, Now, Release, Way};
use paseo_core::agents::news::{End, about_message};
use paseo_core::agents::{
    Agent, Answer, Block, Change, Command, Errands, Going, Outcome, Prompt, Reason, Request,
    RequestKind, Session, Status, Visibility, notices, patch,
};
use paseo_core::timeline::{Difference, Entry, Grouping, Item, Metric, ToolStatus};
use serde_json::{Map, Value};
use tokio::sync::{Mutex, MutexGuard, Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::import::each_letter;
use super::snapshot::Snapshot;
use super::subagents::{Subagents, keep_subagents};
use super::{
    AgentError, Message, NotWaiting, Queued, When, check_enabled, check_folder, in_background,
    is_command, now, now_after, text_digest, together,
};
use crate::adapters::storage::{
    Conversation, Listed, ReceiptState, Storage, WAITING_LIMIT, WaitingMessage,
};
use crate::catalogs::Catalogs;
use crate::followers::Seen;
use crate::providers::{
    Changed, Event, Handle, Opened, Opening, Past, Provider, ProviderError, Row, Unanswered, What,
};
use crate::updates::{Departure, News, Notice, Stream, Update, Updates};

pub use rewind::RewindError;
pub use switch::SwitchError;

/// How long a provider may take to answer that a turn has to stop.
const STOP_ANSWER_LIMIT: Duration = Duration::from_secs(30);
/// How long the end of a turn may take after that. A turn that the provider stopped then counts
/// as over.
const STOP_LIMIT: Duration = Duration::from_secs(2);

/// A Stop ends the provider's program if the one before is at least this old and still waits.
const PATIENCE: Duration = Duration::from_secs(2);

/// Counts the conversations of all agents.
static OPENED: AtomicU64 = AtomicU64::new(0);

pub struct Live {
    /// Changes are published while this is locked, so that all listeners see one order.
    pub state: Mutex<State>,
    /// Told when a turn ends or the agent asks something.
    pub changed: watch::Sender<()>,
    /// Held while something is done that the next thing has to wait for, so that messages keep
    /// their order. Comes before the lane.
    order: Mutex<()>,
    /// Held while the provider's conversation is used or replaced.
    lane: Mutex<()>,
    /// For [`Live::provider`].
    catalogs: Arc<Catalogs>,
    /// The provider's conversation, while it is open.
    handle: StdMutex<Option<Arc<dyn Handle>>>,
    /// The number of the last conversation that was opened.
    conversation: AtomicU64,
    /// That one ended by itself. See [`Handle::stays_after_end`].
    stays: AtomicBool,
    /// Takes over what the open conversation says, until it closes.
    follower: StdMutex<Option<JoinHandle<()>>>,
    /// Asks the follower to wait. See [`Live::quiet`].
    pauses: StdMutex<Option<mpsc::UnboundedSender<Pause>>>,
    storage: Arc<Storage>,
    saver: StdMutex<Option<JoinHandle<()>>>,
    /// Opens the conversation anew. Whoever asks for that meanwhile waits for the same work.
    refreshing: StdMutex<Option<Refreshing>>,
    written: watch::Receiver<Written>,
    /// The latest Stop of the user.
    stop: StdMutex<Option<Stop>>,
}

/// A Stop of the user, for a provider whose program can be ended.
struct Stop {
    turn: String,
    since: Instant,
    /// Told to end the program.
    force: Arc<Notify>,
    /// How it went. The other end is gone as soon as nobody works on it.
    outcome: watch::Receiver<Option<Result<(), AgentError>>>,
}

/// Told when the follower waits. It goes on when the other end is gone.
/// How a conversation is after it was opened anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refreshed {
    /// How many rows it has.
    pub rows: usize,
    /// The provider has another conversation than the one here, which stays as it is.
    pub diverged: bool,
}

type Pause = oneshot::Sender<oneshot::Receiver<()>>;

type Refreshing = Shared<BoxFuture<'static, Result<Refreshed, AgentError>>>;

pub struct State {
    pub agent: Snapshot,
    /// Read when somebody needs it for the first time.
    history: Option<Conversation>,
    grouping: Grouping,
    /// Messages for the next turn.
    queue: Mailbox<Message>,
    /// Counts how often the user stopped the agent.
    stops: u64,
    /// Requests whose answer is on its way to the provider. The agent no longer shows them.
    answering: HashMap<String, Request>,
    /// The latest request of which clients know the answer.
    told: Option<String>,
    /// Requests that the agent's tool policy answers. Clients never hear of them.
    settled: HashSet<String>,
    /// The turn that the provider has not taken yet, and since when it runs. Clients do not hear
    /// of one that cannot start, only of its failure, as in Paseo.
    starting: Option<Starting>,
    /// The turn that somebody stopped last.
    stopped: Option<String>,
    /// The agent is about to move to another provider.
    moving: bool,
    /// The last turn began with news about an agent that this one follows.
    has_news: bool,
    /// The conversation shows the message of this turn only under the provider's name for it.
    shows_named: bool,
    /// The turn whose end the user hears of when the count of awaited agents is right again. The
    /// count only follows after the provider has the news, and a quick turn is over by then.
    unheard: Option<String>,
    pub(super) subagents: Subagents,
    pub(super) storage: Arc<Storage>,
    /// The agent as it has to be saved. `None` after the daemon closed it.
    saves: Option<watch::Sender<Save>>,
    pub(super) updates: Arc<Updates>,
}

/// A turn that the provider has not taken yet.
struct Starting {
    turn: String,
    at: String,
    /// Whether the agent asked for attention, if the turn before failed. One more failure does not
    /// call the user again.
    failed_before: Option<Option<paseo_core::agents::Attention>>,
}

/// A form of the agent on its way to the disk.
#[derive(Clone)]
struct Save {
    /// Counts them.
    number: u64,
    agent: Snapshot,
}

/// The last form that was written, and what went wrong with it.
#[derive(Default)]
struct Written {
    number: u64,
    error: Option<String>,
}

/// What was put away when an agent was archived.
#[derive(Clone, Copy)]
pub enum Away {
    Itself,
    /// Its workspace, or the agent that it works for.
    WithOther,
}

/// Where a message goes in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Last,
    /// Before the first one that moves the agent to another provider.
    BeforeMoves,
}

/// What became of messages that were given to the provider.
enum Given {
    Taken,
    /// It was a command that the provider ran beside the turns, so the next messages can go.
    Aside,
    /// The provider has them not, but they are in the conversation, next to the error.
    Shown,
    /// The turn takes no messages, so they wait for its end.
    Refused,
    /// The turn that they had to join is over.
    TooLate,
    /// The agent has no such mode, so those that ask for it can never be delivered.
    Unfit,
    Failed(AgentError),
}

/// A conversation that is opened again.
#[derive(Clone, Copy)]
enum Opens {
    /// It was closed for a while. As in Paseo, the last error is forgotten then.
    Closed,
    /// It was only closed to open it anew.
    Again,
    /// Its program ended, and a turn goes on.
    InTurn,
}

impl Live {
    pub fn new(
        agent: Snapshot,
        history: Option<Conversation>,
        catalogs: Arc<Catalogs>,
        storage: Arc<Storage>,
        updates: Arc<Updates>,
    ) -> Self {
        let first = Save {
            number: 0,
            agent: agent.clone(),
        };
        let (saves, changes) = watch::channel(first);
        let (writes, written) = watch::channel(Written::default());
        let saver = tokio::spawn(save(Arc::clone(&storage), changes, writes));
        Self {
            state: Mutex::new(State {
                agent,
                history,
                grouping: Grouping::default(),
                queue: Mailbox::default(),
                stops: 0,
                answering: HashMap::new(),
                told: None,
                settled: HashSet::new(),
                starting: None,
                stopped: None,
                moving: false,
                has_news: false,
                shows_named: false,
                unheard: None,
                subagents: Subagents::default(),
                storage: Arc::clone(&storage),
                saves: Some(saves),
                updates,
            }),
            changed: watch::Sender::new(()),
            order: Mutex::default(),
            lane: Mutex::default(),
            catalogs,
            handle: StdMutex::default(),
            conversation: AtomicU64::default(),
            stays: AtomicBool::default(),
            follower: StdMutex::default(),
            pauses: StdMutex::default(),
            storage,
            saver: StdMutex::new(Some(saver)),
            refreshing: StdMutex::default(),
            written,
            stop: StdMutex::default(),
        }
    }

    /// Waits until the agent is on the disk as it is now.
    pub async fn saved(&self) -> Result<(), AgentError> {
        let number = match &self.state.lock().await.saves {
            Some(saves) => saves.borrow().number,
            None => return Ok(()),
        };
        let mut written = self.written.clone();
        // It only ends early if the daemon does.
        let reached = written.wait_for(|written| written.number >= number).await;
        match reached.ok().and_then(|written| written.error.clone()) {
            Some(error) => Err(AgentError::Storage(error)),
            None => Ok(()),
        }
    }

    /// Uses an open conversation until it closes.
    pub fn connect(self: &Arc<Self>, handle: Arc<dyn Handle>, events: mpsc::Receiver<Event>) {
        *lock(&self.handle) = Some(handle);
        let number = OPENED.fetch_add(1, Ordering::Relaxed);
        self.conversation.store(number, Ordering::Relaxed);
        self.stays.store(false, Ordering::Relaxed);
        let (pauses, asked) = mpsc::unbounded_channel();
        *lock(&self.pauses) = Some(pauses);
        let follower = tokio::spawn(Arc::clone(self).follow(events, asked));
        *lock(&self.follower) = Some(follower);
    }

    /// Waits until nothing else is done with the agent.
    pub async fn alone(&self) -> (MutexGuard<'_, ()>, MutexGuard<'_, ()>) {
        (self.order.lock().await, self.lane.lock().await)
    }

    fn handle(&self) -> Option<Arc<dyn Handle>> {
        lock(&self.handle).clone()
    }

    pub fn can_steer(&self) -> bool {
        self.handle().is_some_and(|handle| handle.can_steer())
    }

    /// The provider's conversation. Opens it again if it is closed. Only called with the lane
    /// held.
    async fn open(self: &Arc<Self>) -> Result<Arc<dyn Handle>, AgentError> {
        if let Some(handle) = self.handle() {
            if !handle.is_over() {
                return Ok(handle);
            }
            self.forgotten().await;
        }
        self.open_anew(Opens::Closed).await
    }

    async fn open_anew(self: &Arc<Self>, what: Opens) -> Result<Arc<dyn Handle>, AgentError> {
        let handle = self.connect_again(what).await?;
        self.judge_open_rewind(&*handle).await;
        Ok(handle)
    }

    /// Whether the program ended and the next turn has to start it again.
    async fn reopens_in_turn(&self) -> bool {
        match self.handle() {
            Some(handle) if !handle.is_over() => return false,
            Some(_) => self.forgotten().await,
            None => {}
        }
        let agent = self.state.lock().await.agent.clone();
        let provider = self.catalogs.provider(&agent.provider);
        agent.archived_at.is_none()
            && agent.status() != Status::Closed
            && !agent.session.id.is_empty()
            && provider.is_some_and(|provider| provider.reopens_in_turn())
    }

    /// Opens the conversation for a turn that has begun.
    async fn open_in_turn(self: &Arc<Self>) -> Result<Arc<dyn Handle>, AgentError> {
        let handle = self.connect_again(Opens::InTurn).await?;
        self.judge_open_rewind(&*handle).await;
        self.settle_rewind(None).await?;
        Ok(handle)
    }

    /// Opens the provider's conversation again. Only called with the lane held.
    async fn connect_again(self: &Arc<Self>, what: Opens) -> Result<Arc<dyn Handle>, AgentError> {
        let mut agent: Agent = self.state.lock().await.agent.clone().into();
        let in_turn = matches!(what, Opens::InTurn);
        let forgets_error = matches!(what, Opens::Closed) && agent.status() == Status::Closed;
        let provider = self
            .catalogs
            .provider(&agent.provider)
            .ok_or_else(|| AgentError::NoProvider(agent.provider.clone()))?;
        check_enabled(&agent.provider, &*provider)?;
        check_folder(&agent.cwd).await?;
        if agent.config.model.is_none() {
            // An imported conversation has no model before its first turn.
            let model = self
                .catalogs
                .default_model(&agent.provider, &agent.cwd)
                .await;
            self.state
                .lock()
                .await
                .agent
                .config
                .model
                .clone_from(&model);
            agent.config.model = model;
        }
        let title = agent.title_to_open().map(str::to_owned);
        let waiting = self.state.lock().await.unanswered();
        let opening = Opening {
            waiting,
            agent: agent.id,
            workspace: agent.workspace_id,
            title,
            cwd: agent.cwd,
            config: agent.config,
            variables: agent.variables,
            resume: Some(agent.session).filter(|session| !session.id.is_empty()),
            passing: false,
            ..Opening::default()
        };
        let opened = provider.open(opening).await;
        let mut state = self.state.lock().await;
        if state.saves.is_none() {
            return Err(AgentError::Storage("it is closed for good".into()));
        }
        let Opened {
            session,
            events,
            handle,
        } = opened.inspect_err(|_| {
            if !in_turn && state.agent.lose() {
                state.publish_agent();
            }
        })?;
        if in_turn {
            state.agent.reconnect(session);
        } else {
            state.agent.reopen(session);
            if forgets_error {
                state.agent.last_error = None;
            }
            state.publish_agent();
            state.agent.reopened();
            for request in handle.waiting() {
                state.agent.ask(request, &now());
            }
            state.publish_agent();
        }
        state.tell_of_opening(&*provider);
        self.connect(Arc::clone(&handle), events);
        Ok(handle)
    }

    /// Waits until a conversation that ended is noted as such.
    async fn forgotten(&self) {
        let mut changed = self.changed.subscribe();
        let gone = async {
            // `self` keeps the sender, so waiting for a change cannot fail.
            while self.handle().is_some() && changed.changed().await.is_ok() {}
        };
        if tokio::time::timeout(STOP_LIMIT, gone).await.is_err() {
            tracing::warn!("a conversation that ended still tells something");
        }
    }

    /// `None` if this daemon does not have the provider.
    async fn provider(&self) -> Option<Arc<dyn Provider>> {
        let state = self.state.lock().await;
        self.catalogs.provider(&state.agent.provider)
    }

    /// Tells clients if the settings took the agent's provider away, or brought it back. An open
    /// conversation still has its provider.
    pub async fn note_provider(&self) {
        let mut state = self.state.lock().await;
        let known = self.catalogs.provider(&state.agent.provider).is_some();
        let missing = !known && self.handle().is_none();
        if state.agent.provider_missing != missing {
            state.agent.provider_missing = missing;
            state.publish_agent();
        }
    }

    /// What a message to the agent can begin with. Opens the conversation if it is closed.
    pub async fn commands(self: &Arc<Self>) -> Result<Option<Vec<Command>>, AgentError> {
        let handle = {
            let _lane = self.alone().await;
            self.open().await?
        };
        Ok(handle.commands().await?)
    }

    /// Changes how the agent works, unless it is archived. Opens the conversation if it is closed.
    /// `expected` is the provider that the change is meant for.
    pub async fn change(
        self: &Arc<Self>,
        change: Change,
        expected: Option<&str>,
    ) -> Result<Option<&'static str>, AgentError> {
        {
            let state = self.state.lock().await;
            if state.moving && expected.is_none() {
                return Err(SwitchError::Unfinished(state.agent.id.clone()).into());
            }
        }
        let _lane = self.alone().await;
        {
            let agent = &self.state.lock().await.agent;
            if agent.archived_at.is_some() {
                return Err(AgentError::Archived(agent.id.clone()));
            }
            if let Some(expected) = expected.filter(|expected| *expected != agent.provider) {
                return Err(AgentError::OtherProvider {
                    agent: agent.id.clone(),
                    expected: expected.into(),
                    provider: agent.provider.clone(),
                });
            }
        }
        self.change_now(change).await
    }

    /// Changes to the mode that messages ask for. Only called with the lane held.
    async fn enter_mode(self: &Arc<Self>, messages: &[Message]) -> Result<(), AgentError> {
        let mode = messages
            .iter()
            .rev()
            .find_map(|message| message.mode.clone());
        let Some(mode) = mode else {
            return Ok(());
        };
        self.open_for_message().await?;
        let Err(error) = self.change_now(Change::Mode(mode.clone())).await else {
            return Ok(());
        };
        let state = self.state.lock().await;
        let modes = &state.agent.session.modes;
        if modes.is_empty() || modes.iter().any(|known| known.id == mode) {
            return Err(error);
        }
        let valid: Vec<_> = modes.iter().map(|mode| &*mode.id).collect();
        Err(AgentError::NoMode {
            mode,
            provider: state.agent.provider.clone(),
            valid: valid.join(", "),
        })
    }

    /// Only called with the lane held.
    async fn change_now(
        self: &Arc<Self>,
        change: Change,
    ) -> Result<Option<&'static str>, AgentError> {
        let handle = self.open().await?;
        let provider = self.provider().await;
        let given = match (&change, &provider) {
            // A value that is taken away leaves the user's usual one, if there is one.
            (Change::Options(new), Some(provider)) => {
                let mut set = Map::new();
                patch(&mut set, new);
                let mut full = provider.options(set);
                let given = new.keys().map(|name| {
                    let value = full.get_mut(name).map(Value::take);
                    (name.clone(), value.unwrap_or_default())
                });
                Change::Options(given.collect())
            }
            _ => change.clone(),
        };
        let Changed {
            besides,
            settings,
            facts,
            notice,
        } = handle.change(&given).await?;
        let mut state = self.state.lock().await;
        let agent = &mut state.agent;
        for change in [change].iter().chain(&besides) {
            agent.change(change);
        }
        let own = agent.config.provider_options.clone().unwrap_or_default();
        agent.options = match &provider {
            Some(provider) => provider.options(own),
            None => own,
        };
        agent.session.settings = settings;
        agent.session.facts.extend(facts);
        agent.updated_at = now_after(&agent.updated_at);
        state.publish_agent();
        Ok(notice)
    }

    /// The provider's conversation for a message. An archived agent comes back for it, unless its
    /// conversation cannot be opened. Only called with the lane held.
    async fn open_for_message(self: &Arc<Self>) -> Result<Arc<dyn Handle>, AgentError> {
        let archived = self.state.lock().await.agent.archived_at.clone();
        self.bring_back(|_| {}).await?;
        let opened = self.open().await;
        if let (Err(_), Some(at)) = (&opened, archived) {
            let mut state = self.state.lock().await;
            state.agent.archive(&at);
            state.publish_agent();
        }
        opened
    }

    /// Brings the agent back if it is archived. Only called with the lane held.
    /// `adapt` changes it at the same moment.
    async fn bring_back(&self, adapt: impl FnOnce(&mut Agent)) -> Result<(), AgentError> {
        if self.state.lock().await.agent.archived_at.is_none() {
            return Ok(());
        }
        self.shut().await;
        if let Some((provider, session)) = self.keeper().await {
            provider.put_away(&session, false).await?;
        }
        self.put_former_away(false).await;
        let mut state = self.state.lock().await;
        let now = now_after(&state.agent.updated_at);
        state.agent.bring_back(&now);
        adapt(&mut state.agent);
        state.publish_agent();
        Ok(())
    }

    /// The provider, if the agent has a conversation there.
    async fn keeper(&self) -> Option<(Arc<dyn Provider>, Session)> {
        let session = self.state.lock().await.agent.session.clone();
        let provider = self.provider().await?;
        (!session.id.is_empty()).then_some((provider, session))
    }

    pub async fn unarchive(&self) -> Result<(), AgentError> {
        let _lane = self.alone().await;
        self.bring_back(|_| {}).await
    }

    /// Brings an archived agent back and opens its conversation. Returns the number of its rows.
    /// After an error the agent is as before.
    pub async fn bring_back_open(
        self: &Arc<Self>,
        adapt: impl FnOnce(&mut Agent),
    ) -> Result<(Agent, usize), AgentError> {
        let _lane = self.alone().await;
        let before = self.state.lock().await.agent.clone();
        self.bring_back(adapt).await?;
        let opened = self.open().await;
        let mut state = self.state.lock().await;
        if let Err(error) = opened {
            state.agent = before;
            state.publish_agent();
            return Err(error);
        }
        let rows = state.history()?.len();
        Ok((state.agent.clone().into(), rows))
    }

    /// Ends the agent's work and puts it away. Returns since when it is away, which is earlier
    /// than `at` if it was already.
    pub async fn archive(&self, at: &str, by: Option<&str>, away: Away) -> String {
        let mut departure = {
            let state = self.state.lock().await;
            if let Some(at) = &state.agent.archived_at {
                return at.clone();
            }
            state.leaves(End::Archived, by)
        };
        // The provider ends with its conversation, so this only makes the end a better one.
        // As in Paseo, a turn has no end if the agent is put away with another thing.
        if matches!(away, Away::Itself)
            && let Err(error) = self.cancel().await
        {
            tracing::warn!(%error, "an agent was archived in the middle of a turn");
        }
        let _lane = self.alone().await;
        {
            let mut state = self.state.lock().await;
            if let Some(at) = &state.agent.archived_at {
                return at.clone();
            }
            state.flush();
            // As in Paseo, an open agent that is put away with another thing still asks for attention.
            let is_open = state.agent.status() != Status::Closed;
            let is_seen = !is_open || matches!(away, Away::Itself);
            if is_seen && state.agent.seen() && is_open {
                state.publish_agent();
            }
            state.agent.archive(at);
            state.publish_agent();
            departure.missed = state.waiting();
            state.drop_queue();
            state.updates.publish(Update::Left(Box::new(departure)));
        }
        if matches!(away, Away::WithOther)
            && let Some(follower) = lock(&self.follower).take()
        {
            // Nobody hears that the provider's program ends in the middle of its work.
            follower.abort();
        }
        self.shut().await;
        // From now on clients read what is saved, and that does not have what only an open conversation knows.
        self.state.lock().await.agent.lose();
        if let Some((provider, session)) = self.keeper().await
            && let Err(error) = provider.put_away(&session, true).await
        {
            tracing::warn!(%error, "the provider did not archive a conversation");
        }
        self.put_former_away(true).await;
        self.state.lock().await.let_go();
        at.into()
    }

    /// Opens the conversation anew, and brings the agent back if it is archived.
    pub async fn refresh(self: &Arc<Self>) -> Result<Refreshed, AgentError> {
        let live = Arc::clone(self);
        let work = async move {
            let refreshed = live.refresh_alone().await;
            *lock(&live.refreshing) = None;
            refreshed
        };
        let work = lock(&self.refreshing)
            .get_or_insert_with(|| work.boxed().shared())
            .clone();
        work.await
    }

    async fn refresh_alone(self: &Arc<Self>) -> Result<Refreshed, AgentError> {
        if let Some(turn) = self.hold_all().await {
            self.stop(&turn, "reload").await?;
        }
        let _lane = self.alone().await;
        self.bring_back(|_| {}).await?;
        let agent = self.state.lock().await.agent.clone();
        if self.handle().is_some() {
            // The open conversation stays, because it could not be opened again.
            let provider = self.catalogs.provider(&agent.provider);
            if provider.is_none_or(|provider| provider.about().disabled) {
                return Err(AgentError::NoClient(agent.provider.clone()));
            }
        }
        if agent.provider_missing {
            let (agent, provider) = (agent.id.clone(), agent.provider.clone());
            return Err(AgentError::ProviderGone { agent, provider });
        }
        if agent.session.id.is_empty() && self.handle().is_none() {
            return Err(AgentError::NoSession(agent.id.clone()));
        }
        let what = match agent.status() {
            Status::Closed => Opens::Closed,
            _ => Opens::Again,
        };
        self.shut().await;
        self.open_anew(what).await?;
        let diverged = !self.catch_up().await?;
        let mut state = self.state.lock().await;
        state.publish_agent();
        let rows = state.history()?.len();
        Ok(Refreshed { rows, diverged })
    }

    /// Adds what was said in the provider's conversation outside Paseo. What is here stays as it
    /// is. `false` if the two are not the same conversation any more.
    async fn catch_up(&self) -> Result<bool, AgentError> {
        if self.open_intent().await?.is_some() {
            return Ok(true);
        }
        let repeated = self.handle().and_then(|handle| handle.repeated());
        let agent = self.state.lock().await.agent.clone();
        let provider = self.catalogs.provider(&agent.provider);
        let provider = provider.ok_or(AgentError::NoClient(agent.provider.clone()))?;
        let past = match repeated {
            Some(items) => Past {
                rows: items
                    .into_iter()
                    .map(|item| Row { item, at: None })
                    .collect(),
                ..Past::default()
            },
            None if agent.session.id.is_empty() => Past::default(),
            None => provider.replay(&agent.session.id, &agent.cwd).await?,
        };
        let rows = each_letter(past.rows);
        let mut state = self.state.lock().await;
        let items = rows.iter().map(|row| &row.item);
        let first = match state.history()?.compare(items)? {
            Difference::None => return Ok(true),
            Difference::Diverged(why) => {
                tracing::warn!(agent = state.agent.id, why, "the histories differ");
                return Ok(false);
            }
            Difference::More(first) => first,
        };
        for row in rows.into_iter().skip(first) {
            state.record_at(row.item, None, row.at.unwrap_or_else(now));
        }
        let agent = &state.agent;
        let news = keep_subagents(&self.storage, agent, &agent.provider, past.subagents)?;
        for (id, news) in news {
            state.publish_subagent(id, news);
        }
        state.agent.updated_at = now_after(&state.agent.updated_at);
        Ok(true)
    }

    /// Closes the provider's conversation. The next message opens it again. Only called with the
    /// lane held.
    async fn shut(&self) {
        if self.shut_quietly().await {
            self.state.lock().await.publish_agent();
        }
    }

    /// [`Self::shut`] without telling those who watch the agent. `false` if nothing was open.
    async fn shut_quietly(&self) -> bool {
        let handle = lock(&self.handle).take();
        // A plan can still wait after its program ended.
        if handle.is_none() && self.state.lock().await.agent.requests().is_empty() {
            return false;
        }
        if let Some(handle) = handle {
            handle.close().await;
        }
        let follower = lock(&self.follower).take();
        if let Some(mut follower) = follower
            && tokio::time::timeout(STOP_LIMIT, &mut follower)
                .await
                .is_err()
        {
            // What it would still say must not reach the next conversation.
            follower.abort();
        }
        let mut state = self.state.lock().await;
        state.flush();
        let provider = self.catalogs.provider(&state.agent.provider);
        state.give_up_calls(provider.as_deref());
        state.stop_subagents();
        state.forget_background();
        state.agent.provider_missing = provider.is_none();
        state.agent.close();
        self.changed.send_replace(());
        true
    }

    /// Ends the provider's conversation and everything that goes on in it.
    pub async fn put_down(&self) {
        let _lane = self.alone().await;
        self.shut().await;
    }

    /// `None` if the agent has no conversation. The caller holds the locks of the agent `held`, and
    /// whoever holds those of another one is about to do something with it.
    pub async fn as_open(&self, held: Option<&str>) -> Option<Open> {
        let state = self.state.lock().await;
        let agent = &state.agent;
        if agent.status() == Status::Closed {
            return None;
        }
        let is_held = held == Some(&agent.id);
        let is_unused = || self.order.try_lock().is_ok() && self.lane.try_lock().is_ok();
        let changed_at = agent.updated_at.parse::<jiff::Timestamp>().ok();
        let changed_at = changed_at.and_then(|at| at.as_duration().try_into().ok());
        Some(Open {
            agent: agent.id.clone(),
            conversation: self.conversation.load(Ordering::Relaxed),
            parent: agent.parent().map(str::to_owned),
            can_return: !agent.session.id.is_empty(),
            changed_at: changed_at.unwrap_or_default(),
            is_free: state.is_free() && (is_held || is_unused()),
        })
    }

    /// Whether the provider has no use for its program. Most have none for one that ended.
    pub async fn can_stop(&self) -> Result<bool, ProviderError> {
        match self.handle() {
            Some(handle) => handle.can_stop().await,
            None => Ok(!self.stays.load(Ordering::Relaxed)),
        }
    }

    /// Ends the provider's conversation, also if its program ended by itself. Only called with the
    /// locks of [`Self::alone`] held.
    pub async fn rest(&self) {
        let was_open = self.shut_quietly().await;
        let mut state = self.state.lock().await;
        if !was_open {
            state.agent.close();
            self.changed.send_replace(());
        }
        state.publish_agent();
    }

    /// Ends the provider's conversation and saves the agent for the last time.
    pub async fn close(&self) {
        {
            let mut state = self.state.lock().await;
            state.flush();
            let open = self.handle();
            let provider = open.and_then(|_| self.catalogs.provider(&state.agent.provider));
            state.give_up_calls(provider.as_deref());
            state.stop_subagents();
            if state.agent.status() != Status::Closed {
                state.agent.close();
                state.publish_agent();
            }
            state.saves = None;
        }
        self.changed.send_replace(());
        let handle = lock(&self.handle).take();
        if let Some(handle) = handle {
            handle.close().await;
        }
        let saver = lock(&self.saver).take();
        if let Some(saver) = saver
            && let Err(error) = saver.await
        {
            tracing::error!(%error, "an agent was not saved");
        }
    }

    /// Brings back messages that waited when the daemon stopped.
    pub async fn restore(
        self: &Arc<Self>,
        messages: Vec<WaitingMessage>,
    ) -> Result<(), AgentError> {
        let mut state = self.state.lock().await;
        let id = state.agent.id.clone();
        let mut waiting = vec![];
        for message in messages {
            if message.interrupted {
                let arrived = state.history()?.find_map(|entry| {
                    let mut known = delivered(&entry.item);
                    known.any(|known| known == message.id).then_some(())
                })?;
                if arrived.is_some() {
                    if let Some(print) = &message.fingerprint {
                        let completed = ReceiptState::Completed;
                        self.storage
                            .receipts
                            .save(&id, &message.id, print, completed)?;
                    }
                    self.storage.waiting.remove(&id, &[&message.id])?;
                    continue;
                }
                self.storage.waiting.deliver(&id, &[&message.id], None)?;
            }
            let words = Words {
                text: message.text,
                pictures: vec![],
                attached: message.attached,
            };
            let content = match self.storage.uploads.read(words) {
                Ok(content) => Arc::new(content),
                Err(error) => {
                    tracing::warn!(%error, agent = id, "a waiting message cannot be delivered");
                    self.storage.waiting.remove(&id, &[&message.id])?;
                    continue;
                }
            };
            let mut known = Message {
                id: message.id,
                content,
                fingerprint: message.fingerprint,
                sender: message.sender,
                mode: message.mode,
                target: message.target,
                answer: None,
                is_named_by_provider: false,
            };
            known.answer = Some(state.queued(&known, message.haste, self.can_steer()));
            waiting.push((known, message.haste, message.held));
        }
        state.queue.restore(waiting);
        if state.queue.can_go() && !state.agent.interrupted {
            self.start_queued_soon();
        }
        Ok(())
    }

    /// Decides whether an interrupted agent goes on, and starts what waits for it otherwise.
    pub async fn settle_interrupted(self: &Arc<Self>, goes_on: bool) {
        let mut state = self.state.lock().await;
        if !state.agent.interrupted || goes_on {
            return;
        }
        state.agent.interrupted = false;
        state.publish_agent();
        if state.queue.can_go() {
            self.start_queued_soon();
        }
    }

    /// Goes on with the turn that the end of the daemon cut short. Messages that wait come after
    /// it, and those that the user holds back stay.
    pub async fn resume(self: &Arc<Self>, message: Message) -> Result<(), AgentError> {
        let _lane = self.alone().await;
        {
            let mut state = self.state.lock().await;
            // First, so that an agent that ends the daemon is not started again and again.
            state.agent.interrupted = false;
            state.publish_agent();
            if state.agent.turn().is_some() || state.saves.is_none() {
                return Ok(());
            }
            state.history()?;
        }
        let started = self.start(&[message], None).await;
        if started.is_err() && self.state.lock().await.queue.can_go() {
            self.start_queued_soon();
        }
        started
    }

    /// Takes a message. A message that was accepted before is not delivered again. Only the user's
    /// own messages can go without waiting in the queue.
    pub async fn send(
        self: &Arc<Self>,
        message: Message,
        when: When,
    ) -> Result<Option<Queued>, AgentError> {
        if message.sender.is_some() {
            return self.queue(message, when.haste(), Place::Last).await;
        }
        if let Some(target) = message.target.clone() {
            return self.send_elsewhere(message, target, when).await;
        }
        self.name_after(&message.content.text).await;
        if when == When::Next {
            if message.mode.is_none() && self.state.lock().await.goes_aside() {
                let _lane = self.alone().await;
                if self.aside(&message).await? {
                    return Ok(None);
                }
            }
            return self.queue(message, None, Place::Last).await;
        }
        let _lane = self.alone().await;
        let (running, stops) = {
            let mut state = self.state.lock().await;
            state.history()?;
            if let Some(known) = state.accepted_before(&message)? {
                return Ok(known);
            }
            let turn = state.agent.turn().map(|turn| turn.id.clone());
            (turn, state.stops)
        };
        self.enter_mode(std::slice::from_ref(&message)).await?;
        if self.aside(&message).await? {
            return Ok(None);
        }
        let messages = std::slice::from_ref(&message);
        let joined = match &running {
            Some(turn) => when == When::Now && self.steer(turn, messages).await?,
            None => false,
        };
        if !joined {
            if let Some(turn) = running {
                self.make_room(&turn, "replace").await?;
            }
            let goes_on = (!message.is_command()).then_some(stops);
            self.start(messages, goes_on).await?;
        } else if !message.is_command() {
            self.let_go(stops).await;
        }
        Ok(None)
    }

    /// An agent without a name gets one from the first message.
    async fn name_after(&self, text: &str) {
        let mut state = self.state.lock().await;
        if state.agent.name_after(text) {
            state.publish_agent();
        }
    }

    /// Starts the first turn, without a stop in the queue.
    pub async fn begin(self: &Arc<Self>, message: Message) -> Result<(), AgentError> {
        let _lane = self.alone().await;
        if self.aside(&message).await? {
            return Ok(());
        }
        self.start(&[message], None).await
    }

    /// The user goes on after a stop, so messages that wait since then come after this turn.
    /// `stops` tells whether the user stopped the agent again in the meantime.
    async fn let_go(self: &Arc<Self>, stops: u64) {
        let mut state = self.state.lock().await;
        if state.stops != stops || !state.queue.let_go() {
            return;
        }
        if let Err(error) = self.storage.waiting.hold(&state.agent.id, false) {
            tracing::error!(%error, "messages that go again were not saved");
        }
        state.publish_queue();
        if state.agent.turn().is_none() && state.queue.turn_ended() {
            // The turn is over already.
            state.agent.expect_turn();
            self.start_queued_soon();
        }
    }

    /// Lets the provider answer a command beside what the agent does. `false` if the message needs
    /// a turn. Only called with the order held.
    async fn aside(self: &Arc<Self>, message: &Message) -> Result<bool, AgentError> {
        let away = self.state.lock().await.agent.archived_at.is_some();
        // With something attached it is no command.
        let [Block::Typed(typed)] = &message.content.prompt.blocks[..] else {
            return Ok(false);
        };
        if away || !is_command(typed) {
            return Ok(false);
        }
        let handle = self.open().await?;
        let Some(answer) = handle.aside(typed) else {
            return Ok(false);
        };
        self.show_beside_turns(message.item_beside_turns()).await;
        self.note_completed(message).await;
        if let Some(text) = answer.await {
            let message_id = None;
            let answer = Item::AssistantMessage { text, message_id };
            self.show_beside_turns(answer).await;
        }
        Ok(true)
    }

    async fn show_beside_turns(&self, item: Item) {
        let mut state = self.state.lock().await;
        state.flush();
        state.record(item, None);
        state.agent.updated_at = now_after(&state.agent.updated_at);
        state.publish_agent();
    }

    /// Gives messages to the running turn. `false` if the provider does not take them.
    async fn steer(&self, turn: &str, messages: &[Message]) -> Result<bool, AgentError> {
        let Some(handle) = self.handle().filter(|handle| handle.can_steer()) else {
            return Ok(false);
        };
        for message in messages {
            self.note(message, ReceiptState::Pending).await?;
        }
        let (prompt, rows) = together(messages);
        // A quick answer must not come before the messages in the conversation.
        let _quiet = self.quiet().await;
        if !self.runs(turn).await {
            return Ok(false);
        }
        let taken = handle.steer(turn, &prompt).await?;
        if taken {
            for message in messages {
                self.note_completed(message).await;
            }
            let mut state = self.state.lock().await;
            state.flush();
            for row in rows {
                state.record(row, Some(turn));
            }
            state.publish_agent();
            state.publish_agent();
        }
        Ok(taken)
    }

    /// Takes over what the provider has said so far, and nothing more until the result is dropped.
    async fn quiet(&self) -> Option<oneshot::Receiver<()>> {
        let (waits, quiet) = oneshot::channel();
        let asked = lock(&self.pauses).as_ref()?.send(waits);
        asked.ok()?;
        // It fails if the conversation closes.
        quiet.await.ok()
    }

    /// Remembers how far a message came, if its client can ask for it again.
    async fn note(&self, message: &Message, at: ReceiptState) -> Result<(), AgentError> {
        let Some(fingerprint) = message.fingerprint.clone() else {
            return Ok(());
        };
        let agent = self.state.lock().await.agent.id.clone();
        let (storage, id) = (Arc::clone(&self.storage), message.id.clone());
        let save = move || storage.receipts.save(&agent, &id, &fingerprint, at);
        Ok(in_background(save).await?)
    }

    async fn note_completed(&self, message: &Message) {
        // The provider has the message, so this is no reason to tell the client that it failed.
        if let Err(error) = self.note(message, ReceiptState::Completed).await {
            tracing::error!(%error, "a delivered message was not noted");
        }
    }

    /// Stops the turn for the message that takes its place. `action` is what this is for.
    async fn make_room(&self, turn: &str, action: &'static str) -> Result<(), AgentError> {
        {
            let mut state = self.state.lock().await;
            if state.agent.turn().is_some() {
                state.agent.expect_turn();
                state.publish_agent();
            }
        }
        let stopped = self.stop(turn, action).await;
        if stopped.is_err() {
            self.state.lock().await.expect_no_turn();
            self.changed.send_replace(());
        }
        stopped
    }

    async fn queue(
        self: &Arc<Self>,
        mut message: Message,
        haste: Option<Haste>,
        place: Place,
    ) -> Result<Option<Queued>, AgentError> {
        let queued = {
            let mut state = self.state.lock().await;
            let can_steer = self.can_steer();
            state.history()?;
            let is_news = matches!(
                message.sender,
                Some(Sender::Notice(..) | Sender::ChangeRequest(_))
            );
            if is_news && state.agent.archived_at.is_some() {
                // News alone does not bring an agent back.
                return Ok(None);
            }
            let at_work = state.at_work(can_steer);
            let haste = haste.and_then(|haste| haste.if_possible(at_work));
            if let Some(known) = state.accepted_before(&message)? {
                return Ok(known);
            }
            let agent = state.agent.id.clone();
            if state.queue.len() >= WAITING_LIMIT {
                let limit = WAITING_LIMIT;
                return Err(AgentError::TooMany { agent, limit });
            }
            let saved = WaitingMessage {
                id: message.id.clone(),
                text: message.content.text.clone(),
                attached: message.content.attached.clone(),
                sender: message.sender.clone(),
                fingerprint: message.fingerprint.clone(),
                haste,
                held: false,
                mode: message.mode.clone(),
                target: message.target.clone(),
                brings_back: !is_news,
                interrupted: false,
            };
            let before = match place {
                Place::Last => None,
                Place::BeforeMoves => state.queue.first_move().map(|first| first.id.clone()),
            };
            let before = before.as_deref();
            self.storage.waiting.add(&agent, &saved, before, &now())?;
            let queued = state.queued(&message, haste, can_steer);
            message.answer = Some(queued.clone());
            state.updates.publish(Update::Message {
                agent,
                sender: message.sender.clone(),
            });
            let now = tokio::time::Instant::now().into_std();
            let can_go = match place {
                Place::Last => state.queue.add(message, haste, now, at_work),
                Place::BeforeMoves => state.queue.add_before_move(message, haste, now, at_work),
            };
            if can_go {
                self.start_queued_soon();
            } else if let Some(at) = state.queue.opens_at() {
                self.start_queued_at(at);
            }
            state.publish_queue();
            queued
        };
        Ok(Some(queued))
    }

    /// Not `async`, because [`Live::start_queued`] comes back here through the end of its turn.
    fn start_queued_soon(self: &Arc<Self>) {
        tokio::spawn(Arc::clone(self).start_queued());
    }

    /// Delivers news as soon as possible. Ends when the provider has it, or the user took it back.
    pub async fn tell(self: &Arc<Self>, news: Message) -> Result<(), AgentError> {
        let id = news.id.clone();
        let mut changed = self.changed.subscribe();
        self.queue(news, Some(Haste::Join), Place::Last).await?;
        // `self` keeps the sender, so waiting for a change cannot fail.
        while self.state.lock().await.queue.find(&id).is_some() && changed.changed().await.is_ok() {
        }
        Ok(())
    }

    /// Looks at the queue again when its messages no longer wait for others. Each new message sets
    /// an alarm of its own, so one that is too early changes nothing.
    fn start_queued_at(self: &Arc<Self>, at: Instant) {
        let live = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep_until(at.into()).await;
            let mut state = live.state.lock().await;
            let at_work = state.at_work(live.can_steer());
            let now = tokio::time::Instant::now().into_std();
            if state.queue.check_time(now, at_work) {
                live.start_queued_soon();
            }
        });
    }

    async fn start_queued(self: Arc<Self>) {
        let _order = self.order.lock().await;
        self.move_on().await;
    }

    /// Gives the provider the messages that can go now. The end of the turn comes back here for
    /// the others. Returns the ids of those that the provider got. Only called with the order held.
    async fn move_on(self: &Arc<Self>) -> Vec<String> {
        let mut given_ids = vec![];
        loop {
            let mut lane = Some(self.lane.lock().await);
            let Some((way, moves)) = self.next_way().await else {
                self.changed.send_replace(());
                return given_ids;
            };
            if way == Way::Begin
                && !moves
                && let Err(error) = self.open_for_message().await
            {
                self.keep(&error).await;
                return given_ids;
            }
            // The user may have taken some of them back in the meantime.
            let Some((messages, way, turn)) = self.take_next().await else {
                self.changed.send_replace(());
                return given_ids;
            };
            let given = match &messages[..] {
                [
                    message @ Message {
                        target: Some(target),
                        ..
                    },
                ] => {
                    lane = None;
                    let stops_turn = way != Way::Begin;
                    self.deliver_elsewhere(message, target, stops_turn).await
                }
                _ => self.deliver(&messages, way, turn.as_deref()).await,
            };
            let ids: Vec<_> = messages.iter().map(|message| &*message.id).collect();
            let settled = self.settle_queue(&ids, &given).await;
            drop(lane);
            if matches!(given, Given::Taken | Given::Aside) {
                given_ids.extend(ids.into_iter().map(str::to_owned));
            }
            if settled {
                return given_ids;
            }
        }
    }

    /// How the next messages go, and whether the agent moves to another provider for them. `None`
    /// if nothing goes now.
    async fn next_way(&self) -> Option<(Way, bool)> {
        let mut state = self.state.lock().await;
        let Release { ids, way } = state.next(self.can_steer())?;
        let first = ids.first().and_then(|id| state.queue.find(id));
        Some((way, first.is_some_and(|(first, _)| first.target.is_some())))
    }

    /// The next messages, which are on their way from now on, with the running turn.
    async fn take_next(&self) -> Option<(Vec<Message>, Way, Option<String>)> {
        let mut state = self.state.lock().await;
        let Release { ids, way } = state.next(self.can_steer())?;
        let ids: Vec<_> = ids.iter().map(|id| &**id).collect();
        let agent = &state.agent.id;
        if let Err(error) = self.storage.waiting.deliver(agent, &ids, Some(&now())) {
            // Without that, they could reach the agent twice.
            tracing::error!(%error, "waiting messages cannot go");
            state.expect_no_turn();
            return None;
        }
        state.queue.leave(&ids);
        state.publish_queue();
        let found = ids.iter().filter_map(|id| state.queue.find(id));
        let messages = found.map(|(message, _)| message.clone()).collect();
        let turn = state.agent.turn().map(|turn| turn.id.clone());
        Some((messages, way, turn))
    }

    async fn deliver(
        self: &Arc<Self>,
        messages: &[Message],
        way: Way,
        turn: Option<&str>,
    ) -> Given {
        match self.enter_mode(messages).await {
            Ok(()) => {}
            Err(AgentError::NoMode { .. }) => return Given::Unfit,
            Err(error) => return Given::Failed(error),
        }
        if let [message] = messages {
            match self.aside(message).await {
                Ok(true) => return Given::Aside,
                Ok(false) => {}
                Err(error) => return Given::Failed(error),
            }
        }
        if let Some(turn) = turn {
            if matches!(way, Way::Join | Way::JoinOrReplace) {
                match self.steer(turn, messages).await {
                    Ok(true) => return Given::Taken,
                    Err(error) => return Given::Failed(error),
                    Ok(false) if !self.runs(turn).await => return Given::TooLate,
                    Ok(false) if way == Way::Join => return Given::Refused,
                    Ok(false) => {}
                }
            }
            if let Err(error) = self.make_room(turn, "replace").await {
                return Given::Failed(error);
            }
        }
        self.begin_waiting(messages).await
    }

    /// Starts a turn for messages from the queue. Only called with the lane held.
    async fn begin_waiting(self: &Arc<Self>, messages: &[Message]) -> Given {
        match self.start(messages, None).await {
            Ok(()) => Given::Taken,
            // The provider began a turn by itself.
            Err(AgentError::Busy(_)) => Given::Refused,
            Err(error) => {
                // The agent shows the error, and nobody waits for this answer.
                tracing::warn!(%error, "a waiting message was not delivered");
                Given::Shown
            }
        }
    }

    /// Notes what became of messages from the queue. `false` if they have to be tried again.
    async fn settle_queue(&self, ids: &[&str], given: &Given) -> bool {
        let mut state = self.state.lock().await;
        let waiting = &self.storage.waiting;
        let agent = state.agent.id.clone();
        let is_over = |id: &str| match given {
            Given::Taken | Given::Aside | Given::Shown => true,
            Given::Unfit => {
                let found = state.queue.find(id);
                found.is_none_or(|(message, _)| message.mode.is_some())
            }
            _ => false,
        };
        let (over, back): (Vec<_>, Vec<_>) = ids.iter().partition(|id| is_over(id));
        if matches!(given, Given::Unfit) {
            tracing::warn!(
                agent,
                ?over,
                "messages for an unknown mode were not delivered"
            );
        }
        state.queue.remove(&over);
        state.queue.come_back(&back);
        let removed = waiting.remove(&agent, &over);
        if let Err(error) = removed.and_then(|()| waiting.deliver(&agent, &back, None)) {
            tracing::error!(%error, "what became of a waiting message was not saved");
        }
        match given {
            Given::Refused => {
                state.queue.calm_down(ids);
                if let Err(error) = waiting.calm(&agent, ids) {
                    tracing::error!(%error, "a message that waits after all was not saved");
                }
            }
            Given::Failed(error) => {
                tracing::warn!(%error, "waiting messages stay until the user's next message");
                state.hold();
            }
            Given::Taken | Given::Aside | Given::Shown | Given::TooLate | Given::Unfit => {}
        }
        state.publish_queue();
        self.changed.send_replace(());
        !matches!(given, Given::Aside | Given::TooLate | Given::Unfit)
    }

    /// The waiting messages stay where they are after an error.
    async fn keep(&self, error: &AgentError) {
        tracing::warn!(%error, "waiting messages stay until the user's next message");
        let mut state = self.state.lock().await;
        state.hold();
        state.expect_no_turn();
        self.changed.send_replace(());
    }

    /// Takes a waiting message back.
    pub async fn withdraw(&self, id: &str) -> Result<Result<Listed, NotWaiting>, AgentError> {
        let mut state = self.state.lock().await;
        if state.queue.find(id).is_some_and(|(_, leaving)| leaving) {
            return Ok(Err(NotWaiting::Leaving));
        }
        let agent = state.agent.id.clone();
        let waiting = &self.storage.waiting;
        let Some(listed) = waiting.list(&agent)?.into_iter().find(|one| one.id == id) else {
            return Ok(Err(NotWaiting::Unknown));
        };
        waiting.remove(&agent, &[id])?;
        if state.queue.withdraw(id) {
            waiting.hold(&agent, true)?;
        }
        state.publish_queue();
        self.changed.send_replace(());
        Ok(Ok(listed))
    }

    /// Delivers a waiting message and those before it now. Returns the ids of those that the
    /// provider got.
    pub async fn hurry(
        self: &Arc<Self>,
        id: &str,
        when: When,
    ) -> Result<Result<Vec<String>, NotWaiting>, AgentError> {
        let haste = when.haste().unwrap_or(Haste::Replace);
        {
            let mut state = self.state.lock().await;
            if state.queue.find(id).is_some_and(|(_, leaving)| leaving) {
                return Ok(Err(NotWaiting::Leaving));
            }
            let Some(ids) = state.queue.hurry(id, haste) else {
                return Ok(Err(NotWaiting::Unknown));
            };
            let ids: Vec<_> = ids.iter().map(|id| &**id).collect();
            self.storage.waiting.hurry(&state.agent.id, &ids, haste)?;
            state.publish_queue();
        }
        let _order = self.order.lock().await;
        Ok(Ok(self.move_on().await))
    }

    /// Starts a turn. Only called with the lane held and no turn running. `goes_on` is for a message
    /// of the user that lets the queue go on, see [`Self::let_go`].
    async fn start(
        self: &Arc<Self>,
        messages: &[Message],
        goes_on: Option<u64>,
    ) -> Result<(), AgentError> {
        self.start_with(together(messages), messages, goes_on).await
    }

    /// Starts a turn that nobody sent a message for. It replaces the one that runs.
    async fn go_on(self: &Arc<Self>, prompt: Prompt) -> Result<(), AgentError> {
        let _lane = self.alone().await;
        let running = self
            .state
            .lock()
            .await
            .agent
            .turn()
            .map(|turn| turn.id.clone());
        if let Some(turn) = running {
            self.make_room(&turn, "replace").await?;
        }
        self.start_with((prompt, vec![]), &[], None).await
    }

    /// The part of [`Self::start`] after the messages became one prompt, with their rows.
    async fn start_with(
        self: &Arc<Self>,
        (mut prompt, rows): (Prompt, Vec<Item>),
        messages: &[Message],
        goes_on: Option<u64>,
    ) -> Result<(), AgentError> {
        let (open, settled) = match self.reopens_in_turn().await {
            true => (None, Ok(())),
            false => {
                let handle = self.open_for_message().await?;
                (Some(handle), self.settle_rewind(None).await)
            }
        };
        let turn = Uuid::new_v4().to_string();
        {
            let mut state = self.state.lock().await;
            state.introduce(&mut prompt)?;
            let at = now();
            let has_failed = state.agent.status() == Status::Error;
            let failed_before = has_failed.then(|| state.agent.attention().cloned());
            state.agent.start(turn.clone(), &at)?;
            for row in rows {
                state.record(row, Some(&turn));
            }
            let is_news = |message: &Message| matches!(message.sender, Some(Sender::Notice(..)));
            state.has_news = messages.iter().any(is_news);
            state.shows_named = messages.iter().any(|message| message.is_named_by_provider);
            state.unheard = None;
            state.starting = Some(Starting {
                turn: turn.clone(),
                at,
                failed_before,
            });
        }
        let given = async {
            settled?;
            let handle = match open {
                Some(handle) => handle,
                None => self.open_in_turn().await?,
            };
            for message in messages {
                self.note(message, ReceiptState::Pending).await?;
            }
            // A quick answer must not end the turn before the queue goes on. An agent that follows
            // this one would hear that it is done.
            let waits = goes_on.is_some() && !self.state.lock().await.queue.is_empty();
            let _quiet = match waits {
                true => self.quiet().await,
                false => None,
            };
            handle.prompt(&turn, &prompt).await?;
            self.state.lock().await.started();
            if let Some(stops) = goes_on {
                self.let_go(stops).await;
            }
            Ok::<_, AgentError>(())
        };
        if let Err(error) = given.await {
            let (outcome, canceled) = {
                let mut state = self.state.lock().await;
                state.reject(&turn);
                let outcome = state.failure(&turn, error.to_string());
                let is_canceled = matches!(outcome, Outcome::Canceled { .. });
                let canceled = || AgentError::NotDelivered(state.agent.id.clone());
                (outcome, is_canceled.then(canceled))
            };
            self.end(&turn, outcome).await;
            return Err(canceled.unwrap_or(error));
        }
        for message in messages {
            self.note_completed(message).await;
        }
        Ok(())
    }

    /// Stops one thing that goes on in the background.
    pub async fn stop_work(&self, id: &str, token: &str) -> Result<(), AgentError> {
        let handle = self.handle().filter(|handle| handle.can_stop_work());
        let handle = handle.ok_or(AgentError::NoStop)?;
        let id = self.state.lock().await.agent.may_stop(id, token);
        Ok(handle.stop_work(id.ok_or(AgentError::WorkIsOver)?).await?)
    }

    /// Stops what the agent does, as the user wants. Messages that wait stay where they are until
    /// the next one.
    pub async fn cancel(&self) -> Result<(), AgentError> {
        match self.hold_all().await {
            Some(turn) => self.stop_by_user(&turn).await,
            None => Ok(()),
        }
    }

    /// Keeps the messages that wait. Returns the turn that runs.
    async fn hold_all(&self) -> Option<String> {
        let mut state = self.state.lock().await;
        state.hold();
        state.agent.turn().map(|turn| turn.id.clone())
    }

    /// What the user's Stop does. The second one, or one after a Stop that did not work, ends the
    /// provider's program.
    async fn stop_by_user(&self, turn: &str) -> Result<(), AgentError> {
        let handle = self.handle();
        if handle.is_none_or(|handle| handle.end_program(turn).is_none()) {
            return self.stop(turn, "stop").await;
        }
        let force = Arc::new(Notify::new());
        let (tell, outcome) = watch::channel(None);
        let earlier = {
            let mut stop = lock(&self.stop);
            let before = stop.as_ref().filter(|stop| stop.turn == turn);
            match before.filter(|before| before.outcome.has_changed().is_ok()) {
                Some(running) => {
                    if running.since.elapsed() >= PATIENCE {
                        running.force.notify_one();
                    }
                    Some(running.outcome.clone())
                }
                None => {
                    if before.is_some_and(|before| matches!(*before.outcome.borrow(), Some(Err(_))))
                    {
                        force.notify_one();
                    }
                    *stop = Some(Stop {
                        turn: turn.into(),
                        since: Instant::now(),
                        force: Arc::clone(&force),
                        outcome,
                    });
                    None
                }
            }
        };
        if let Some(mut earlier) = earlier {
            let outcome = earlier.wait_for(Option::is_some).await;
            return outcome
                .ok()
                .and_then(|outcome| outcome.clone())
                .unwrap_or(Ok(()));
        }
        let stopped = self.stop_or_force(turn, "stop", &force).await;
        tell.send_replace(Some(stopped.clone()));
        stopped
    }

    async fn stop(&self, turn: &str, action: &'static str) -> Result<(), AgentError> {
        self.stop_or_force(turn, action, &Notify::new()).await
    }

    /// When `force` is told, this ends the provider's program instead of waiting for its answer.
    async fn stop_or_force(
        &self,
        turn: &str,
        action: &'static str,
        force: &Notify,
    ) -> Result<(), AgentError> {
        let mut changed = self.changed.subscribe();
        self.state.lock().await.stopped = Some(turn.into());
        let refused = match self.handle() {
            Some(handle) => {
                let asked = tokio::time::timeout(STOP_ANSWER_LIMIT, handle.interrupt(turn));
                tokio::select! {
                    biased;
                    () = force.notified() => {
                        if let Some(ending) = handle.end_program(turn) {
                            ending.await;
                        }
                        None
                    }
                    asked = asked => match asked {
                        Ok(answer) => answer.err().map(|error| error.to_string()),
                        Err(_) => Some("no answer in time".into()),
                    },
                }
            }
            None => None,
        };
        let over = async {
            // `self` keeps the sender, so waiting for a change cannot fail.
            while self.runs(turn).await && changed.changed().await.is_ok() {}
        };
        if tokio::time::timeout(STOP_LIMIT, over).await.is_err() {
            if let Some(error) = refused {
                tracing::warn!(turn, error, "the provider refused to stop the turn");
                let mut state = self.state.lock().await;
                state.stopped = None;
                let agent = state.agent.id.clone();
                return Err(AgentError::StillRunning { agent, action });
            }
            tracing::warn!(turn, "the provider did not stop the turn in time");
            let reason = "interrupted".into();
            self.state
                .lock()
                .await
                .end(turn, Outcome::Canceled { reason });
            self.changed.send_replace(());
        }
        Ok(())
    }

    async fn runs(&self, turn: &str) -> bool {
        let state = self.state.lock().await;
        state.agent.turn().is_some_and(|current| current.id == turn)
    }

    /// Passes on the user's answer.
    pub async fn answer(
        self: &Arc<Self>,
        request: &str,
        answer: &Answer,
    ) -> Result<(), AgentError> {
        let mut changed = self.changed.subscribe();
        self.open_for_answer(request).await?;
        {
            let mut state = self.state.lock().await;
            if state.answering.contains_key(request) {
                return Err(AgentError::AlreadyAnswered);
            }
            let asked = state.agent.answered(request, &now());
            let Some(asked) = asked else {
                let provider = self.catalogs.provider(&state.agent.provider);
                let gone = || AgentError::NoRequest(request.into());
                provider.ok_or_else(gone)?.answered_in_vain(request)?;
                state.agent.updated_at = now();
                return Ok(());
            };
            state.answering.insert(request.into(), asked);
        }
        // Clients hear about the answer with the provider's own event.
        let handle = self.handle();
        let passed = match &handle {
            Some(handle) => handle.answer(request, answer).await,
            None => Err(ProviderError("The provider is not running".into())),
        };
        if let Ok(Some(prompt)) = passed {
            // Clients should hear about the answer before the next turn.
            let told =
                async { while !self.has_told(request).await && changed.changed().await.is_ok() {} };
            let _ = tokio::time::timeout(STOP_LIMIT, told).await;
            self.state.lock().await.answering.remove(request);
            return self.go_on(prompt).await;
        }
        let mut state = self.state.lock().await;
        let asked = state.answering.remove(request);
        let waits = |request: &Request| request.id == asked.as_ref().map_or("", |asked| &asked.id);
        let waits = handle.is_some_and(|handle| handle.waiting().iter().any(waits));
        if let (Err(_), Some(asked), true) = (&passed, asked, waits || state.agent.turn().is_some())
        {
            // The user can try again.
            state.agent.ask(asked, &now());
            state.publish_agent();
        }
        passed?;
        Ok(())
    }

    /// Some requests wait longer than the program that made them. The answer needs a new one.
    async fn open_for_answer(self: &Arc<Self>, request: &str) -> Result<(), AgentError> {
        if self.handle().is_some_and(|handle| !handle.is_over()) {
            return Ok(());
        }
        let _lane = self.lane.lock().await;
        let waiting = self.state.lock().await.agent.requests().to_vec();
        let asked = waiting.iter().find(|asked| asked.id == request);
        let kinds = [RequestKind::Plan, RequestKind::Question];
        if asked.is_some_and(|asked| kinds.contains(&asked.kind)) && self.reopens_in_turn().await {
            self.connect_again(Opens::InTurn).await?;
        }
        Ok(())
    }

    async fn has_told(&self, request: &str) -> bool {
        self.state.lock().await.told.as_deref() == Some(request)
    }

    /// Takes over what the provider sends until its conversation closes.
    async fn follow(
        self: Arc<Self>,
        mut events: mpsc::Receiver<Event>,
        mut pauses: mpsc::UnboundedReceiver<Pause>,
    ) {
        // What came during a pause.
        let mut held = VecDeque::new();
        loop {
            let due = self.state.lock().await.grouping.due();
            let event = tokio::select! {
                biased;
                () = wait_until(due) => {
                    self.state.lock().await.flush();
                    continue;
                }
                event = async {
                    match held.pop_front() {
                        Some(event) => event,
                        None => events.recv().await,
                    }
                } => event,
                Some(pause) = pauses.recv() => {
                    self.state.lock().await.flush();
                    hold(pause, &mut events, &mut held).await;
                    continue;
                }
            };
            let Some(Event { turn, what }) = event else {
                self.closed().await;
                return;
            };
            self.state.lock().await.started();
            // Rows that wait for more of the same are older than this event.
            let quiet = matches!(
                what,
                What::Item(_)
                    | What::Fact { .. }
                    | What::Background(_)
                    | What::Subagent(_)
                    | What::Remembered(_)
            );
            if !quiet {
                self.state.lock().await.flush();
            }
            match what {
                What::Item(item) => self.state.lock().await.group(item, turn),
                What::Named {
                    messages,
                    name,
                    text,
                } => {
                    let mut state = self.state.lock().await;
                    if messages.is_empty() && std::mem::take(&mut state.shows_named) {
                        state.show_message(name, text, turn);
                    } else {
                        state.name_messages(&messages, &turn, &name, &text);
                    }
                }
                What::Began => {
                    let mut state = self.state.lock().await;
                    let at = now();
                    // If the user's message came first, this turn is only a part of the history.
                    if state.agent.start_unasked(turn.clone(), &at).is_ok() {
                        state.has_news = false;
                        state.unheard = None;
                        state.publish_agent();
                        state.publish_news(Some(&turn), at, News::Started);
                    }
                }
                What::Mode(mode) => {
                    let mut state = self.state.lock().await;
                    state.agent.changed_mode(mode);
                    state.publish_agent();
                }
                What::Modes(modes) => {
                    let mut state = self.state.lock().await;
                    state.agent.session.modes = modes;
                    state.publish_agent();
                }
                What::Thinking(level) => {
                    let mut state = self.state.lock().await;
                    state.agent.change(&Change::Thinking(level));
                    state.publish_agent();
                }
                What::Options(options) => {
                    let mut state = self.state.lock().await;
                    let agent = &mut state.agent;
                    agent.change(&Change::Options(options.clone()));
                    agent.options.extend(options);
                    state.publish_agent();
                }
                What::Model { id, settings } => {
                    let mut state = self.state.lock().await;
                    state.agent.chose_model(id, settings);
                    state.publish_agent();
                }
                What::Fact { name, value } => {
                    let mut state = self.state.lock().await;
                    state.agent.learned(name, value);
                }
                What::Measured(metrics) => {
                    let mut state = self.state.lock().await;
                    state.agent.metrics = metrics;
                    state.publish_agent();
                }
                What::Saved(saved) => {
                    let mut state = self.state.lock().await;
                    let id = saved.id.clone();
                    state.agent.saved_as(saved);
                    state.publish_agent();
                    state.publish_news(Some(&turn), now(), News::Saved(id));
                }
                What::Remembered(saved) => {
                    let mut state = self.state.lock().await;
                    state.agent.saved_as(saved);
                    state.publish_agent();
                }
                What::Used(usage) => {
                    let mut state = self.state.lock().await;
                    state.agent.usage = Some(usage);
                    state.publish_agent();
                }
                What::Background(all) => {
                    let mut state = self.state.lock().await;
                    match all {
                        Some(all) => {
                            if state
                                .agent
                                .works_on(all, &now(), || Uuid::new_v4().to_string())
                            {
                                state.publish_background();
                            }
                        }
                        None => state.forget_background(),
                    }
                }
                What::Subagent(change) => {
                    let mut state = self.state.lock().await;
                    if state.saves.is_some() {
                        state.note_subagent(change);
                    }
                }
                What::Ended(outcome) => self.end(&turn, outcome).await,
                What::Asked(request) => {
                    let mut state = self.state.lock().await;
                    let policy = state.agent.config.tool_policy.as_ref();
                    match policy.and_then(|policy| policy.answer(&request)) {
                        Some(answer) => {
                            state.settled.insert(request.id.clone());
                            // On its own, because the provider may have to send more before it can
                            // take the answer.
                            tokio::spawn(Arc::clone(&self).settle(turn, request, answer));
                        }
                        None => self.ask(&mut state, &turn, request),
                    }
                }
                What::Answered { request, answer } => {
                    let mut state = self.state.lock().await;
                    if state.settled.remove(&request) {
                        continue;
                    }
                    let at = now();
                    state.agent.answered(&request, &at);
                    state.told = Some(request.clone());
                    self.changed.send_replace(());
                    state.publish_agent();
                    state.publish_news(Some(&turn), at, News::Answered { request, answer });
                }
            }
        }
    }

    /// Shows a request to the user.
    fn ask(&self, state: &mut State, turn: &str, request: Box<Request>) {
        let at = now();
        state.flush();
        let first = state.agent.requests().is_empty();
        state.agent.ask((*request).clone(), &at);
        state.publish_agent();
        state.publish_news(Some(turn), at, News::Asked(request));
        if first {
            state.publish_notice(Reason::Permission, turn);
        }
        self.changed.send_replace(());
    }

    /// Gives the provider the answer of the agent's tool policy. If the provider does not take it,
    /// the user decides.
    async fn settle(self: Arc<Self>, turn: String, request: Box<Request>, answer: Answer) {
        let given = match self.handle() {
            Some(handle) => handle.answer(&request.id, &answer).await,
            None => return,
        };
        let mut state = self.state.lock().await;
        let id = &state.agent.id;
        let Err(error) = &given else {
            tracing::info!(
                agent = id,
                request = request.name,
                "the tool policy answered"
            );
            let agent = id.clone();
            drop(state);
            if let Ok(Some(prompt)) = given
                && let Err(error) = self.go_on(prompt).await
            {
                tracing::warn!(agent, %error, "the next turn did not start");
            }
            return;
        };
        tracing::warn!(agent = id, %error, "a provider did not take the answer of a tool policy");
        let is_open = state.settled.remove(&request.id);
        if is_open && state.agent.turn().is_some_and(|now| now.id == turn) {
            self.ask(&mut state, &turn, request);
        }
    }

    /// A provider that stops in the middle of a turn must not look busy forever.
    async fn closed(&self) {
        let mut state = self.state.lock().await;
        if state.saves.is_none() {
            // The daemon closed it.
            return;
        }
        // The next message opens the conversation again.
        let handle = lock(&self.handle).take();
        let stays = handle.is_some_and(|handle| handle.stays_after_end());
        self.stays.store(stays, Ordering::Relaxed);
        state.agent.provider_missing = self.catalogs.provider(&state.agent.provider).is_none();
        state.stop_subagents();
        state.forget_background();
        if !state.moving {
            // What waits behind a move is for the next provider.
            state.hold();
        }
        if let Some(turn) = state.agent.turn().map(|turn| turn.id.clone()) {
            let outcome = state.failure(&turn, "The provider stopped before it finished".into());
            state.end(&turn, outcome);
        }
        self.changed.send_replace(());
    }

    async fn end(self: &Arc<Self>, turn: &str, outcome: Outcome) {
        let mut state = self.state.lock().await;
        let is_it = state.agent.turn().is_some_and(|current| current.id == turn);
        if is_it && state.queue.turn_ended() {
            state.agent.expect_turn();
            self.start_queued_soon();
        }
        state.end(turn, outcome);
        self.changed.send_replace(());
    }
}

/// Takes the events without looking at them, so that the provider never has to wait. The last one
/// is `None` if the conversation closed.
async fn hold(
    pause: Pause,
    events: &mut mpsc::Receiver<Event>,
    held: &mut VecDeque<Option<Event>>,
) {
    let (mut goes_on, quiet) = oneshot::channel();
    if pause.send(quiet).is_err() {
        return;
    }
    loop {
        let closed = matches!(held.back(), Some(None));
        tokio::select! {
            () = goes_on.closed() => return,
            event = events.recv(), if !closed => held.push_back(event),
        }
    }
}

/// Saves an agent after each change, until the daemon closes it.
async fn save(
    storage: Arc<Storage>,
    mut changes: watch::Receiver<Save>,
    written: watch::Sender<Written>,
) {
    while changes.changed().await.is_ok() {
        let storage = Arc::clone(&storage);
        let Save { number, agent } = changes.borrow_and_update().clone();
        let id = agent.id.clone();
        let saved = in_background(move || storage.records.save(&agent)).await;
        let error = saved.err().map(|error| error.to_string());
        if let Some(error) = &error {
            tracing::error!(%error, agent = id, "an agent was not saved");
        }
        written.send_replace(Written { number, error });
    }
}

pub(super) fn lock<T>(shared: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Every change is a single step, so the value is whole after a panic.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Saves an entry that changed without a new row, if there is one.
fn save_change(
    storage: &Storage,
    agent: &str,
    history: &mut Conversation,
    changed: impl IntoIterator<Item = Entry>,
) -> rusqlite::Result<()> {
    for entry in changed {
        let saved = storage.conversations.update(agent, &entry);
        history.shelved(entry.seq_start, saved.is_ok());
        saved?;
    }
    Ok(())
}

async fn wait_until(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due.into()).await,
        None => std::future::pending().await,
    }
}

impl State {
    /// How a turn ended that did not get to its end. If somebody stopped it, this is no failure.
    fn failure(&self, turn: &str, error: String) -> Outcome {
        match self.stopped.as_deref() == Some(turn) {
            true => Outcome::Canceled {
                reason: "interrupted".into(),
            },
            false => Outcome::Failed {
                error,
                code: None,
                details: None,
            },
        }
    }

    /// The conversation, read from the disk at the first time.
    pub fn history(&mut self) -> Result<&mut Conversation, AgentError> {
        let history = match self.history.take() {
            Some(history) => history,
            None => self.load_history()?,
        };
        Ok(self.history.insert(history))
    }

    /// Forgets the conversation until somebody reads it, because there can be thousands of archived agents.
    fn let_go(&mut self) {
        if self.agent.archived_at.is_some() {
            self.history.take_if(|history| history.is_shelved());
        }
    }

    #[cfg(test)]
    pub fn is_read(&self) -> bool {
        self.history.is_some()
    }

    fn load_history(&self) -> Result<Conversation, AgentError> {
        let conversations = &self.storage.conversations;
        let Agent { id, provider, .. } = &*self.agent;
        if let Some(history) = conversations.load(id, provider)? {
            return Ok(history);
        }
        let epoch = Uuid::new_v4().to_string();
        Ok(conversations.create(id, provider, &epoch)?)
    }

    /// Calls `read` with the agent and its conversation, as they are at one moment. That of an archived
    /// agent does not stay in memory.
    pub fn look<T>(
        &mut self,
        read: impl FnOnce(&Agent, &Conversation) -> rusqlite::Result<T>,
    ) -> Result<T, AgentError> {
        let history = self.history.take();
        let history = self.history.insert(match history {
            Some(history) => history,
            None => self.load_history()?,
        });
        let found = read(&self.agent, history);
        self.let_go();
        Ok(found?)
    }

    /// What was said about a message that came before, if it did.
    fn accepted_before(&self, message: &Message) -> Result<Option<Option<Queued>>, AgentError> {
        let waits = self.queue.find(&message.id);
        let Some(fingerprint) = &message.fingerprint else {
            return Ok(waits.map(|(known, _)| known.answer.clone()));
        };
        if let Some((known, _)) = waits {
            // The pictures are saved again with each request, so they have other names now.
            return if known.fingerprint == message.fingerprint {
                Ok(Some(known.answer.clone()))
            } else {
                Err(AgentError::KeyConflict)
            };
        }
        match self.storage.receipts.find(&self.agent.id, &message.id)? {
            None => Ok(None),
            Some(receipt) if receipt.fingerprint != *fingerprint => Err(AgentError::KeyConflict),
            Some(receipt) if receipt.state == ReceiptState::Pending => Err(AgentError::Unknown),
            Some(_) => Ok(Some(None)),
        }
    }

    fn queued(&self, message: &Message, haste: Option<Haste>, can_steer: bool) -> Queued {
        let alone = message.sender.is_none();
        Queued {
            message_id: message.id.clone(),
            haste,
            guidance: about_message(haste, self.at_work(can_steer), alone),
        }
    }

    /// Whether the agent has something to do, and does not wait for the user.
    pub fn busy(&self) -> bool {
        let expects = !self.queue.is_held() && !self.queue.is_empty();
        self.moving || self.agent.requests().is_empty() && (self.agent.works() || expects)
    }

    /// Whether nothing goes on and nothing waits, not even something that a stop holds.
    fn is_free(&self) -> bool {
        let agent = &self.agent;
        let rests = matches!(agent.status(), Status::Idle | Status::Error);
        let asks = !agent.requests().is_empty() || !self.answering.is_empty();
        rests
            && !asks
            && !self.moving
            && self.starting.is_none()
            && self.queue.is_empty()
            && !agent.needs_its_program()
            && !self.subagents.work()
            && agent.visibility != Visibility::Internal
    }

    /// Whether the provider may answer a command of the user beside the running turn. A command
    /// after a move is for the next provider.
    fn goes_aside(&self) -> bool {
        self.agent.turn().is_some() && self.queue.first_move().is_none()
    }

    /// Whether the agent is in the middle of something, or messages wait for it.
    fn has_work(&self) -> bool {
        self.goes_on() || !self.queue.is_empty()
    }

    /// Whether the agent has work that needs no new message of the user. Messages that a stop
    /// holds are none.
    pub fn goes_on(&self) -> bool {
        let agent = &self.agent;
        let expects = !self.queue.is_held() && !self.queue.is_empty();
        agent.works() || agent.waits_for() > 0 || !agent.requests().is_empty() || expects
    }

    /// Tells that the agent is about to go. The result becomes complete when it is gone.
    pub fn leaves(&self, end: End, by: Option<&str>) -> Departure {
        self.updates.publish(Update::Leaves(self.agent.id.clone()));
        Departure {
            agent: self.agent.id.clone(),
            title: self.agent.title.clone(),
            end,
            by: by.map(str::to_owned),
            worked: self.has_work(),
            missed: vec![],
        }
    }

    /// The messages that wait, with their senders.
    pub fn waiting(&self) -> Vec<(String, Option<Sender>)> {
        let named = |message: &Message| (message.id.clone(), message.sender.clone());
        self.queue.iter().map(named).collect()
    }

    /// The agent, for the one who tells others about it. That one only needs what the agent said
    /// last if there are others.
    pub fn seen_now(&mut self, is_followed: bool) -> Result<Seen, AgentError> {
        let answer = match is_followed {
            true => self.history()?.last_message()?,
            false => None,
        };
        let held = self.queue.is_held();
        let waiting = self.waiting().into_iter().filter(|_| !held);
        let senders = waiting.map(|(_, sender)| sender).collect();
        Ok(Seen::new(self.agent.clone(), answer, senders))
    }

    /// What the agent does, as the queue has to know it.
    fn at_work(&self, takes_more: bool) -> Now {
        if self.agent.works() {
            Now::Runs { takes_more }
        } else {
            Now::Idle
        }
    }

    /// The messages that go to the provider now, if there are any.
    fn next(&mut self, can_steer: bool) -> Option<Release> {
        self.saves.as_ref()?;
        // A turn that is only expected does not run yet: the messages are what it waits for.
        let agent = match self.agent.turn() {
            Some(_) => Now::Runs {
                takes_more: can_steer,
            },
            None => Now::Idle,
        };
        let Next { release, calmed } = self.queue.next(agent);
        if !calmed.is_empty() {
            let calmed: Vec<_> = calmed.iter().map(|id| &**id).collect();
            if let Err(error) = self.storage.waiting.calm(&self.agent.id, &calmed) {
                tracing::error!(%error, "messages that wait after all were not saved");
            }
            self.publish_queue();
        }
        if release.is_none() && agent == Now::Idle {
            self.expect_no_turn();
        }
        release
    }

    /// The user stopped the agent, so its messages wait for their next one.
    fn hold(&mut self) {
        self.stops += 1;
        if !self.queue.hold() {
            return;
        }
        if let Err(error) = self.storage.waiting.hold(&self.agent.id, true) {
            tracing::error!(%error, "a stop was not saved");
        }
        self.publish_queue();
    }

    fn group(&mut self, item: Item, turn: String) {
        let turn = Some(turn).filter(|turn| !turn.is_empty());
        for (item, turn) in self.grouping.add(item, turn, Instant::now()) {
            let is_of_user = matches!(item, Item::UserMessage { .. });
            self.record(item, turn.as_deref());
            if is_of_user {
                self.publish_agent();
            }
        }
    }

    fn flush(&mut self) {
        for (item, turn) in self.grouping.flush(Instant::now()) {
            self.record(item, turn.as_deref());
        }
    }

    fn record(&mut self, item: Item, turn: Option<&str>) {
        let at = now();
        // Not for what the provider's own history adds.
        if matches!(item, Item::UserMessage { .. }) {
            self.agent.heard_user(&at);
        }
        self.record_at(item, turn, at);
    }

    fn record_at(&mut self, item: Item, turn: Option<&str>, at: String) {
        let item = item.limited();
        let agent = self.agent.id.clone();
        let provider = self.agent.provider.clone();
        let storage = Arc::clone(&self.storage);
        let history = match self.history() {
            Ok(history) => history,
            Err(error) => {
                tracing::error!(%error, agent, "a row was lost");
                return;
            }
        };
        if history.is_retired(&item, turn) {
            return;
        }
        let added = match history.append(&provider, item.clone(), turn, &at) {
            Ok(added) => added,
            Err(error) => {
                tracing::error!(%error, agent, "a row was lost");
                return;
            }
        };
        let (seq, start) = (added.seq, added.entry.seq_start);
        let saved = storage.conversations.add(&agent, &added, &item);
        history.shelved(start, saved.is_ok());
        if let Err(error) = saved {
            // Clients still get the row, so the user sees it until the daemon stops.
            tracing::error!(%error, agent, "a row was not saved");
        }
        let news = News::Row {
            item,
            seq,
            epoch: history.epoch.clone(),
            retirements: history.retirements(),
        };
        self.publish_news(turn, at, news);
    }

    /// Shows a message that only the provider has a name for.
    fn show_message(&mut self, name: String, text: String, turn: String) {
        let got = Item::UserMessage {
            text,
            message_id: Some(name),
            client_message_id: None,
            images: vec![],
        };
        for item in shown(got, text_digest) {
            self.group(item, turn.clone());
        }
    }

    /// Notes what the provider calls messages that it got as one, and what each of them says there.
    fn name_messages(&mut self, messages: &[String], turn: &str, name: &str, text: &str) {
        let turn = Some(turn).filter(|turn| !turn.is_empty());
        let got = Item::UserMessage {
            text: text.into(),
            message_id: None,
            client_message_id: messages.first().cloned(),
            images: vec![],
        };
        let agent = self.agent.id.clone();
        let storage = Arc::clone(&self.storage);
        let history = match self.history() {
            Ok(history) => history,
            Err(error) => {
                tracing::error!(%error, agent, "a message was not named");
                return;
            }
        };
        for one in shown(got, text_digest) {
            let Item::UserMessage {
                text,
                client_message_id: Some(message),
                ..
            } = one
            else {
                continue;
            };
            if !messages.contains(&message) {
                continue;
            }
            let named = history.name_message(&message, turn, name, &text);
            let named = named.map(|entry| entry.cloned());
            let saved = named.and_then(|entry| save_change(&storage, &agent, history, entry));
            if let Err(error) = saved {
                tracing::error!(%error, agent, "the name of a message was not saved");
            }
        }
    }

    fn end(&mut self, turn: &str, outcome: Outcome) {
        self.flush();
        let at = now();
        let before = self.agent.attention().map(|attention| attention.reason);
        if !self.agent.end(turn, &outcome, &at) {
            return;
        }
        let starting = self.starting.take();
        let failed_before = starting.and_then(|starting| starting.failed_before);
        let failed_again = before == Some(Reason::Error);
        let is_new = failed_before.is_none() && !failed_again;
        if let Some(attention) = failed_before {
            self.agent.attend_as_before(attention);
        }
        let too_late = match &outcome {
            // What still waits is from a helper that works on.
            Outcome::Completed { .. } => None,
            Outcome::Failed { .. } => Some("Turn failed"),
            Outcome::Canceled { .. } => Some("Interrupted"),
        };
        if let Some(why) = too_late {
            for request in self.agent.withdraw_requests() {
                let news = News::Answered {
                    request: request.id,
                    answer: Answer::too_late(why),
                };
                self.publish_news(Some(turn), at.clone(), news);
            }
        }
        let mut metrics = vec![];
        match &outcome {
            Outcome::Completed {
                metrics: measured, ..
            } => {
                metrics.clone_from(measured);
                if metrics.is_empty() {
                    let model = self.agent.model();
                    metrics.extend(model.map(|model| Metric::new("Model", model)));
                }
                self.set_metrics(turn, metrics.clone());
            }
            Outcome::Failed {
                error,
                code,
                details,
            } => {
                let text = failure(error, code.as_deref(), details.as_deref());
                let text = format!("[System Error] {text}");
                let message_id = None;
                self.record(Item::AssistantMessage { text, message_id }, None);
            }
            Outcome::Canceled { .. } => {}
        }
        let next_turn = self.agent.next_turn();
        // An agent that goes straight on has not changed for those who watch it.
        if !next_turn {
            self.publish_agent();
        }
        let news = News::Ended {
            outcome,
            metrics,
            next_turn,
        };
        self.publish_news(Some(turn), at, news);
        let reason = self.agent.attention().map(|attention| attention.reason);
        if let Some(reason) = reason.filter(|_| !next_turn && is_new) {
            // It goes on when the others are done, and the user hears of it then.
            if reason == Reason::Finished && self.agent.awaits_others() {
                self.unheard = self.has_news.then(|| turn.to_owned());
            } else {
                self.publish_notice(reason, turn);
            }
        }
    }

    /// Since when the end of the agent's work waits for the user.
    fn finished_since(&self) -> Option<String> {
        let attention = self.agent.attention()?;
        (attention.reason == Reason::Finished).then(|| attention.since.clone())
    }

    /// The agent waits for this many others now.
    pub(super) fn awaits(&mut self, others: usize) {
        if !self.agent.awaits(others) {
            return;
        }
        self.publish_agent();
        let unheard = self.unheard.take().filter(|_| others == 0);
        if let Some(turn) = unheard.filter(|_| self.finished_since().is_some()) {
            self.publish_notice(Reason::Finished, &turn);
        }
    }

    /// The daemon does this for the agent now.
    pub(super) fn has_errands(&mut self, of: Errands, all: Vec<Going>) {
        if self.agent.has_errands(of, all) {
            self.publish_background();
        }
    }

    /// Calls the user, unless the agent works for another one or in the background.
    fn publish_notice(&self, reason: Reason, turn: &str) {
        let shown = self.agent.visibility == Visibility::Shown && self.agent.parent().is_none();
        let Some(workspace) = self.agent.workspace_id.clone().filter(|_| shown) else {
            return;
        };
        let history = self.history.as_ref();
        let message = history.map(|history| history.last_message_of(turn));
        let message = message.transpose().unwrap_or_else(|error| {
            tracing::error!(%error, agent = self.agent.id, "the last message cannot be read");
            None
        });
        let message = message.flatten();
        let request = self.agent.requests().last();
        self.updates.publish(Update::Notice(Box::new(Notice {
            agent: self.agent.id.clone(),
            workspace,
            reason,
            text: notices::body(reason, message.as_deref(), request),
            at: now(),
            unread_since: self.finished_since().filter(|_| reason == Reason::Finished),
            told: OnceLock::new(),
        })));
    }

    fn set_metrics(&mut self, turn: &str, metrics: Vec<Metric>) {
        let Some(history) = &mut self.history else {
            return;
        };
        let changed = history.set_metrics(turn, metrics);
        let changed = changed.map(|entry| entry.cloned());
        let saved =
            changed.and_then(|entry| save_change(&self.storage, &self.agent.id, history, entry));
        if let Err(error) = saved {
            tracing::error!(%error, "the facts of a turn were not saved");
        }
    }

    fn expect_no_turn(&mut self) {
        if self.agent.expect_no_turn(&now()) {
            self.publish_agent();
        }
    }

    /// Forgets the messages that wait.
    fn drop_queue(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let ids: Vec<_> = self
            .queue
            .iter()
            .map(|message| message.id.clone())
            .collect();
        self.queue.clear();
        let agent = &self.agent.id;
        if let Err(error) = self.storage.waiting.clear(agent) {
            tracing::error!(%error, "messages for an archived agent are still in the queue");
            // Without this they would reach the agent after the next start.
            if let Err(error) = self.storage.records.drop_messages(agent, &ids) {
                tracing::error!(%error, "nothing notes that these messages are not wanted");
            }
        }
        self.publish_queue();
    }

    /// The requests that the user has not answered yet.
    fn unanswered(&mut self) -> Vec<Unanswered> {
        let requests = self.agent.requests().to_vec();
        if requests.is_empty() {
            return vec![];
        }
        let rows = self.history().and_then(|history| Ok(history.open_calls()?));
        let rows = rows.unwrap_or_else(|error| {
            tracing::error!(%error, "open tool calls cannot be read");
            vec![]
        });
        let turn_of = |request: &Request| {
            let about = |entry: &&Entry| matches!(&entry.item, Item::ToolCall(call) if call.call_id == request.id);
            rows.iter()
                .find(about)
                .and_then(|entry| entry.turn_id.clone())
        };
        let requests = requests.into_iter();
        let waiting = requests.map(|request| Unanswered {
            turn: turn_of(&request),
            request,
        });
        waiting.collect()
    }

    /// Notes that no result of a tool call is expected any more, if the provider sees it like that.
    /// The rows of requests that still wait are over in any case.
    fn give_up_calls(&mut self, provider: Option<&dyn Provider>) {
        let all = provider.is_some_and(Provider::gives_up_calls);
        let waiting = self.agent.requests().iter();
        let waiting: Vec<_> = waiting.map(|request| request.id.clone()).collect();
        if !all && waiting.is_empty() {
            return;
        }
        let Ok(history) = self.history() else { return };
        let open = history.open_calls().unwrap_or_else(|error| {
            tracing::error!(%error, "open tool calls cannot be read");
            vec![]
        });
        for entry in open {
            if let Item::ToolCall(mut call) = entry.item {
                let asks = waiting.contains(&call.call_id);
                if !all && !asks {
                    continue;
                }
                if asks {
                    call.metadata.get_or_insert_default();
                }
                call.status = ToolStatus::Canceled;
                self.record(Item::ToolCall(call), entry.turn_id.as_deref());
            }
        }
    }

    /// Tells clients where the provider keeps the conversation that it opened, if they get to know
    /// it so early.
    pub fn tell_of_opening(&self, provider: &dyn Provider) {
        if provider.tells_of_opening() {
            let id = self.agent.session.id.clone();
            self.publish_news(None, now(), News::Saved(id));
        }
    }

    /// The provider has taken the turn.
    fn started(&mut self) {
        if let Some(Starting { turn, at, .. }) = self.starting.take() {
            self.publish_agent();
            self.publish_news(Some(&turn), at, News::Started);
            self.publish_agent();
        }
    }

    /// Tells clients about the agent and saves it. Changes that come fast are saved together. While
    /// a turn starts, they wait for what becomes of it.
    pub fn publish_agent(&self) {
        self.publish_in(Update::Agent);
    }

    fn publish_in(&self, form: fn(Snapshot) -> Update) {
        // Nothing that an agent does after its end counts.
        let Some(saves) = &self.saves else { return };
        if self.starting.is_some() {
            return;
        }
        saves.send_modify(|save| {
            save.number += 1;
            save.agent.clone_from(&self.agent);
        });
        self.updates.publish(form(self.agent.clone()));
    }

    fn publish_background(&self) {
        let items = self.agent.background().unwrap_or_default();
        let items = items.into_iter().cloned().collect();
        let agent = self.agent.id.clone();
        self.updates.publish(Update::Background { agent, items });
        self.publish_in(match self.agent.status() {
            Status::Closed => Update::AsSaved,
            _ => Update::Agent,
        });
    }

    fn forget_background(&mut self) {
        if self.agent.stops_background() {
            self.publish_background();
        }
    }

    fn publish_queue(&self) {
        let held = self.queue.is_held();
        let waiting = self.queue.iter().filter(|_| !held);
        self.updates.publish(Update::Queue {
            agent: self.agent.id.clone(),
            senders: waiting.map(|message| message.sender.clone()).collect(),
        });
    }

    fn publish_news(&self, turn: Option<&str>, at: String, news: News) {
        self.updates.publish(Update::Stream(Box::new(Stream {
            agent: self.agent.id.clone(),
            provider: self.agent.provider.clone(),
            turn: turn.filter(|turn| !turn.is_empty()).map(str::to_owned),
            at,
            news,
        })));
    }
}

/// What a conversation says about a failed turn.
pub fn failure(error: &str, code: Option<&str>, details: Option<&str>) -> String {
    let error = Some(error.trim()).filter(|error| !error.is_empty());
    let mut text = error.unwrap_or("Provider run failed").to_owned();
    if let Some(code) = code {
        text.push_str(&format!("\n\ncode: {code}"));
    }
    let details = details.map(str::trim).filter(|text| !text.is_empty());
    if let Some(details) = details.filter(|details| Some(*details) != error) {
        text.push_str(&format!("\n\n{details}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{failure, is_command};

    #[test]
    fn a_failure_is_told_with_what_helps_to_find_the_reason() {
        let all = failure("It broke", Some("7"), Some(" No key\n"));
        assert_eq!(all, "It broke\n\ncode: 7\n\nNo key");
        let twice = failure("No key", None, Some("No key"));
        assert_eq!(twice, "No key");
        assert_eq!(failure(" ", None, None), "Provider run failed");
    }

    #[test]
    fn a_path_is_no_command() {
        assert!(is_command("/goal pause"));
        assert!(is_command(" /compact\nnow"));
        for text in ["/tmp/build.log", "/", "/ goal", "say /goal", ""] {
            assert!(!is_command(text), "{text}");
        }
    }
}
