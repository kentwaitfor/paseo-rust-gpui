//! Creates agents, gives them messages, and keeps what they answer.
//!
//! Every row of a conversation is saved before clients hear about it. After a restart the agents
//! are there again, but their providers only start with the next message.

mod live;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use paseo_core::agents::{Agent, Answer, Busy, Plan, Status};
use paseo_core::timeline::{Entry, History, Item, Part};
use serde_json::json;
use tokio::sync::RwLock;
use uuid::Uuid;

use self::live::Live;
use crate::adapters::storage::{Listed, Storage, digest};
use crate::providers::{Opened, Opening, Provider, ProviderError};
use crate::updates::{Update, Updates};

#[derive(Debug, Clone, thiserror::Error)]
pub enum AgentError {
    #[error("Agent not found: {0}")]
    NotFound(String),
    #[error("Unknown provider: {0}")]
    NoProvider(String),
    #[error("Working directory does not exist: {0}")]
    NoFolder(String),
    #[error("agent_id_conflict")]
    TakenId,
    /// The same key came with another request.
    #[error("agent_request_key_conflict")]
    KeyConflict,
    #[error("No pending permission request with id '{0}'")]
    NoRequest(String),
    #[error("A response to this permission request is already being submitted")]
    AlreadyAnswered,
    /// The daemon stopped while a provider was given this message.
    #[error("agent_request_outcome_unknown")]
    Unknown,
    #[error("Agent {agent} already has {limit} queued messages")]
    TooMany { agent: String, limit: usize },
    #[error("Agent data cannot be read or saved: {0}")]
    Storage(String),
    #[error("{0}")]
    Busy(#[from] Busy),
    #[error("{0}")]
    Provider(#[from] ProviderError),
}

impl From<rusqlite::Error> for AgentError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<std::io::Error> for AgentError {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

pub struct Agents {
    providers: HashMap<&'static str, Arc<dyn Provider>>,
    live: RwLock<HashMap<String, Arc<Live>>>,
    storage: Arc<Storage>,
    updates: Arc<Updates>,
}

/// When a message reaches an agent that is in the middle of a turn. Without a turn, each of them
/// starts one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// In the running turn. If the provider cannot do that, the message replaces the turn.
    Now,
    /// In place of the running turn.
    Instead,
    /// After the running turn.
    Next,
}

impl When {
    /// The protocol's name, which is part of a message's fingerprint.
    fn name(self) -> &'static str {
        match self {
            Self::Now => "steer",
            Self::Instead => "interrupt",
            Self::Next => "queue",
        }
    }
}

/// What a client hears about a message that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub message_id: String,
    pub guidance: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Message {
    id: String,
    text: String,
    /// Tells a repeated request from another one with the same id. Without an id from the client
    /// there is none, and the conversation does not show the id.
    fingerprint: Option<String>,
}

impl Message {
    fn item(&self) -> Item {
        let id = self.fingerprint.is_some().then(|| self.id.clone());
        Item::UserMessage {
            text: self.text.clone(),
            message_id: id.clone(),
            client_message_id: id,
        }
    }
}

/// A part of a conversation, and the agent at that moment.
pub struct Reading {
    pub agent: Agent,
    pub epoch: String,
    pub next_seq: u64,
    /// The reader's place belongs to another numbering, so this is the latest part instead.
    pub stale: bool,
    /// The reader's place is ahead of the conversation, so this is the latest part instead.
    pub gap: bool,
    pub entries: Vec<Entry>,
    pub start_seq: Option<u64>,
    pub end_seq: Option<u64>,
    pub has_older: bool,
    pub has_newer: bool,
}

/// How waiting for an agent ended.
pub struct Finish {
    pub agent: Agent,
    pub last_message: Option<String>,
    pub timed_out: bool,
}

impl Agents {
    /// Brings back the saved agents. Messages that waited are delivered now, unless the user had
    /// stopped their agent.
    pub async fn load(
        providers: impl IntoIterator<Item = (&'static str, Arc<dyn Provider>)>,
        storage: Storage,
        updates: Arc<Updates>,
    ) -> Result<Self, AgentError> {
        let agents = Self {
            providers: providers.into_iter().collect(),
            live: RwLock::default(),
            storage: Arc::new(storage),
            updates,
        };
        let mut waiting = agents.storage.waiting.all()?;
        for mut agent in agents.storage.records.load()? {
            let provider = agents.providers.get(agent.provider.as_str()).cloned();
            agent.provider_missing = provider.is_none();
            let id = agent.id.clone();
            let live = agents.watch(agent, None, provider);
            if let Some(messages) = waiting.remove(&id) {
                live.restore(messages).await?;
            }
            agents.live.write().await.insert(id, live);
        }
        Ok(agents)
    }

    fn watch(
        &self,
        agent: Agent,
        history: Option<History>,
        provider: Option<Arc<dyn Provider>>,
    ) -> Arc<Live> {
        let (storage, updates) = (Arc::clone(&self.storage), Arc::clone(&self.updates));
        Arc::new(Live::new(agent, history, provider, storage, updates))
    }

    /// Creates an agent. Clients hear that it is ready with [`Agents::announce`].
    pub async fn create(&self, plan: Plan) -> Result<Agent, AgentError> {
        let live = self.open(plan).await?;
        let agent = live.state.lock().await.agent.clone();
        Ok(agent)
    }

    /// Tells clients about an agent as it is now.
    pub async fn announce(&self, id: &str) -> Result<Agent, AgentError> {
        let live = self.find(id).await?;
        let state = live.state.lock().await;
        state.publish_agent();
        Ok(state.agent.clone())
    }

    async fn open(&self, mut plan: Plan) -> Result<Arc<Live>, AgentError> {
        let provider = self
            .providers
            .get(plan.provider.as_str())
            .ok_or_else(|| AgentError::NoProvider(plan.provider.clone()))?;
        check_folder(&plan.cwd).await?;
        if self.live.read().await.contains_key(&plan.id) {
            return Err(AgentError::TakenId);
        }
        let model = plan.config.model.as_deref().map(str::trim);
        if model.is_none_or(|model| model.is_empty() || model == "default") {
            plan.config.model = default_model(&**provider, &plan.cwd).await;
        }
        let opening = Opening {
            agent: plan.id.clone(),
            cwd: plan.cwd.clone(),
            config: plan.config.clone(),
            resume: None,
        };
        let Opened {
            session,
            events,
            handle,
        } = provider.open(opening).await?;
        let mut agent = Agent::new(plan, session, &now());
        let id = agent.id.clone();
        let history = History::new(Uuid::new_v4().to_string());
        self.storage.conversations.create(&id, &history.epoch)?;
        let (storage, first) = (Arc::clone(&self.storage), agent.clone());
        in_background(move || storage.records.save(&first)).await?;
        self.updates.publish(Update::Agent(Box::new(agent.clone())));
        agent.ready(&now());
        let live = self.watch(agent, Some(history), Some(Arc::clone(provider)));
        live.connect(handle, events);
        live.state.lock().await.publish_agent();
        self.live.write().await.insert(id, Arc::clone(&live));
        Ok(live)
    }

    /// Every provider with its id, in the order of the ids.
    pub fn providers(&self) -> Vec<(&'static str, Arc<dyn Provider>)> {
        let mut providers: Vec<_> = self
            .providers
            .iter()
            .map(|(id, p)| (*id, Arc::clone(p)))
            .collect();
        providers.sort_by_key(|(id, _)| *id);
        providers
    }

    pub async fn exists(&self, id: &str) -> bool {
        self.live.read().await.contains_key(id)
    }

    /// Ends every provider and saves the agents. Nothing they do afterwards counts.
    pub async fn close(&self) {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        join_all(live.iter().map(|live| live.close())).await;
    }

    /// Takes a message, once for each message id. `Some` if it waits for the next turn.
    pub async fn send(
        &self,
        id: &str,
        text: &str,
        message: Option<&str>,
        when: When,
    ) -> Result<Option<Queued>, AgentError> {
        let message = Message {
            id: message.map_or_else(|| Uuid::new_v4().to_string(), str::to_owned),
            text: text.into(),
            fingerprint: message
                .map(|_| digest(&json!({ "prompt": text, "activeTurnBehavior": when.name() }))),
        };
        self.find(id).await?.send(message, when).await
    }

    /// Stops the running turn, if there is one.
    pub async fn cancel(&self, id: &str) -> Result<(), AgentError> {
        self.find(id).await?.cancel().await
    }

    /// Answers something that the agent asked.
    pub async fn answer(&self, id: &str, request: &str, answer: &Answer) -> Result<(), AgentError> {
        self.find(id).await?.answer(request, answer).await
    }

    /// Waits until the agent has nothing to do, or waits for the user.
    pub async fn finish(&self, id: &str, limit: Option<Duration>) -> Result<Finish, AgentError> {
        let live = self.find(id).await?;
        let mut changed = live.changed.subscribe();
        let quiet = async {
            // `live` keeps the sender, so waiting for a change cannot fail.
            while busy(&live.state.lock().await.agent) && changed.changed().await.is_ok() {}
        };
        let timed_out = match limit {
            Some(limit) => tokio::time::timeout(limit, quiet).await.is_err(),
            None => {
                quiet.await;
                false
            }
        };
        let mut state = live.state.lock().await;
        Ok(Finish {
            agent: state.agent.clone(),
            last_message: state.history()?.last_message().map(str::to_owned),
            timed_out,
        })
    }

    pub async fn get(&self, id: &str) -> Result<Agent, AgentError> {
        Ok(self.find(id).await?.state.lock().await.agent.clone())
    }

    /// Every agent that is not hidden, the last changed first.
    pub async fn all(&self, archived: bool) -> Vec<Agent> {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut agents = Vec::with_capacity(live.len());
        for live in live {
            agents.push(live.state.lock().await.agent.clone());
        }
        agents.retain(|agent| !agent.hidden && (archived || agent.archived_at.is_none()));
        agents.sort_by(|a, b| (&b.updated_at, &a.id).cmp(&(&a.updated_at, &b.id)));
        agents
    }

    /// The user has seen what these agents did. Fails without a change if there is no such agent.
    pub async fn seen(&self, ids: &[String]) -> Result<Vec<Agent>, AgentError> {
        let mut found = vec![];
        for id in ids {
            found.push(self.find(id).await?);
        }
        let mut agents = vec![];
        for live in found {
            let mut state = live.state.lock().await;
            if state.agent.seen() {
                state.publish_agent();
            }
            agents.push(state.agent.clone());
        }
        Ok(agents)
    }

    /// The messages that wait for an agent.
    pub async fn waiting(&self, id: &str) -> Result<Vec<Listed>, AgentError> {
        self.find(id).await?;
        let (storage, id) = (Arc::clone(&self.storage), id.to_owned());
        let list = move || {
            let found = storage.waiting.list(&id);
            found.map_err(std::io::Error::other)
        };
        Ok(in_background(list).await?)
    }

    /// Calls `read` with an agent and its conversation, as they are at one moment.
    pub async fn look<T>(
        &self,
        id: &str,
        read: impl FnOnce(&Agent, &History) -> T,
    ) -> Result<T, AgentError> {
        let live = self.find(id).await?;
        live.state.lock().await.look(read)
    }

    /// `epoch` is the numbering that the reader's place belongs to.
    pub async fn read(
        &self,
        id: &str,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
        whole_turns: bool,
    ) -> Result<Reading, AgentError> {
        let live = self.find(id).await?;
        let mut state = live.state.lock().await;
        let agent = state.agent.clone();
        let history = state.history()?;
        let stale = epoch.is_some_and(|epoch| epoch != history.epoch);
        let gap = !stale && matches!(part, Part::After(seq) if seq >= history.next_seq());
        let part = if stale || gap { Part::Latest } else { part };
        let page = history.page(part, limit, whole_turns);
        Ok(Reading {
            agent,
            epoch: history.epoch.clone(),
            next_seq: history.next_seq(),
            stale,
            gap,
            entries: page.entries.into_iter().cloned().collect(),
            start_seq: page.start_seq,
            end_seq: page.end_seq,
            has_older: page.has_older,
            has_newer: page.has_newer,
        })
    }

    async fn find(&self, id: &str) -> Result<Arc<Live>, AgentError> {
        let live = self.live.read().await.get(id).cloned();
        live.ok_or_else(|| AgentError::NotFound(id.into()))
    }
}

async fn check_folder(path: &str) -> Result<(), AgentError> {
    let folder = tokio::fs::metadata(path).await;
    if folder.is_ok_and(|found| found.is_dir()) {
        Ok(())
    } else {
        Err(AgentError::NoFolder(path.into()))
    }
}

/// Runs work that waits for the disk.
async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> std::io::Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(std::io::Error::other(error)))
}

fn busy(agent: &Agent) -> bool {
    agent.works() && agent.requests().is_empty()
}

/// Whether waiting for the agent ended in an error, and which.
pub fn failure(agent: &Agent) -> Option<String> {
    let failed = agent.status() == Status::Error;
    failed.then(|| {
        agent
            .last_error
            .clone()
            .unwrap_or_else(|| "Agent failed".into())
    })
}

fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

/// The model for an agent that names none. The provider decides by itself if it cannot say.
async fn default_model(provider: &dyn Provider, cwd: &str) -> Option<String> {
    let catalog = provider.catalog(cwd).await;
    let models = catalog.ok().flatten().unwrap_or_default().models;
    let preferred = models.iter().find(|model| model.default);
    let preferred = preferred.or(models.first());
    preferred.map(|model| model.id.clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use futures_util::future::BoxFuture;

    use paseo_core::agents::{About, Catalog, Outcome, Session};

    use tokio::sync::mpsc;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::providers::{Event, Handle, What};

    /// Answers "stop" by closing, "no" with an error, "work" only when it is interrupted, "deaf"
    /// never, and anything else with its own text.
    struct Fake;
    struct FakeHandle(StdMutex<Option<mpsc::Sender<Event>>>, StdMutex<String>);

    impl Provider for Fake {
        fn about(&self) -> About {
            About::default()
        }

        fn catalog<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
            Box::pin(async { Ok(None) })
        }

        fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
            let (sender, events) = mpsc::channel(8);
            let session = opening.resume.unwrap_or_else(|| Session {
                id: Uuid::new_v4().to_string(),
                ..Session::default()
            });
            let handle = Arc::new(FakeHandle(StdMutex::new(Some(sender)), StdMutex::default()));
            Box::pin(async {
                Ok(Opened {
                    session,
                    events,
                    handle,
                })
            })
        }
    }

    impl Handle for FakeHandle {
        fn prompt<'a>(
            &'a self,
            turn: &'a str,
            text: &'a str,
        ) -> BoxFuture<'a, Result<(), ProviderError>> {
            Box::pin(async move {
                *self.1.lock().unwrap() = text.into();
                let sender = match text {
                    "work" | "deaf" => return Ok(()),
                    "no" => return Err(ProviderError("refused".into())),
                    "stop" => {
                        self.0.lock().unwrap().take();
                        return Ok(());
                    }
                    _ => self.0.lock().unwrap().clone().unwrap(),
                };
                let item = Item::AssistantMessage {
                    text: text.into(),
                    message_id: None,
                };
                for what in [
                    What::Item(item),
                    What::Ended(Outcome::Completed { usage: None }),
                ] {
                    sender
                        .send(Event {
                            turn: turn.into(),
                            what,
                        })
                        .await
                        .unwrap();
                }
                Ok(())
            })
        }

        fn can_steer(&self) -> bool {
            true
        }

        fn steer<'a>(
            &'a self,
            _: &'a str,
            text: &'a str,
        ) -> BoxFuture<'a, Result<bool, ProviderError>> {
            Box::pin(async move { Ok(text != "not now") })
        }

        fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
            Box::pin(async move {
                if *self.1.lock().unwrap() == "deaf" {
                    return Ok(());
                }
                let sender = self.0.lock().unwrap().clone().unwrap();
                let what = What::Ended(Outcome::Canceled {
                    reason: "Interrupted".into(),
                });
                sender
                    .send(Event {
                        turn: turn.into(),
                        what,
                    })
                    .await
                    .unwrap();
                Ok(())
            })
        }

        fn answer<'a>(
            &'a self,
            _: &'a str,
            _: &'a Answer,
        ) -> BoxFuture<'a, Result<(), ProviderError>> {
            Box::pin(async { Err(ProviderError("nothing was asked".into())) })
        }
    }

    /// Agents in a folder of their own, which goes away with them.
    struct Test(Agents, TestFolder);

    impl std::ops::Deref for Test {
        type Target = Agents;
        fn deref(&self) -> &Agents {
            &self.0
        }
    }

    async fn load(folder: &TestFolder) -> Agents {
        let fake: Arc<dyn Provider> = Arc::new(Fake);
        let storage = Storage::open(&folder.0).unwrap();
        Agents::load([("fake", fake)], storage, Arc::default())
            .await
            .unwrap()
    }

    async fn agents() -> Test {
        let folder = TestFolder::new();
        Test(load(&folder).await, folder)
    }

    impl Test {
        async fn restart(self) -> Self {
            let Self(agents, folder) = self;
            agents.close().await;
            drop(agents);
            Self(load(&folder).await, folder)
        }
    }

    async fn create(agents: &Agents, id: &str, provider: &str) -> Result<Agent, AgentError> {
        let plan = Plan {
            id: id.into(),
            provider: provider.into(),
            cwd: "/".into(),
            ..Plan::default()
        };
        agents.create(plan).await
    }

    #[tokio::test]
    async fn an_id_belongs_to_one_agent() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        let again = create(&agents, "k", "fake").await;
        assert!(matches!(again, Err(AgentError::TakenId)));
        let unknown = create(&agents, "k2", "other").await;
        assert!(matches!(unknown, Err(AgentError::NoProvider(_))));
        assert_eq!(agents.all(true).await.len(), 1);
    }

    #[tokio::test]
    async fn after_a_restart_the_same_conversation_goes_on() {
        let agents = agents().await;
        let first = create(&agents, "k", "fake").await.unwrap();
        agents
            .send("k", "hi", Some("m1"), When::Instead)
            .await
            .unwrap();
        agents.finish("k", None).await.unwrap();
        let before = agents
            .read("k", Part::Latest, None, 0, false)
            .await
            .unwrap();

        let agents = agents.restart().await;
        let closed = agents.get("k").await.unwrap();
        assert_eq!(closed.status(), Status::Closed);
        assert_eq!(closed.attention(), before.agent.attention());
        let after = agents
            .read("k", Part::Latest, None, 0, false)
            .await
            .unwrap();
        assert_eq!((after.epoch, after.entries), (before.epoch, before.entries));

        // The message was delivered before the restart, so asking again does nothing.
        agents
            .send("k", "hi", Some("m1"), When::Instead)
            .await
            .unwrap();
        assert_eq!(agents.get("k").await.unwrap().status(), Status::Closed);
        agents
            .send("k", "more", Some("m2"), When::Instead)
            .await
            .unwrap();
        let agent = agents.finish("k", None).await.unwrap().agent;
        assert_eq!(agent.session.id, first.session.id);
        assert_eq!(texts(&agents, "k").await, ["> hi", "hi", "> more", "more"]);
    }

    #[tokio::test]
    async fn messages_that_wait_outlive_a_restart_and_a_stop_still_holds_them() {
        let agents = agents().await;
        for id in ["runs", "stopped"] {
            create(&agents, id, "fake").await.unwrap();
            agents.send(id, "work", None, When::Instead).await.unwrap();
            agents
                .send(id, "later", Some("m"), When::Next)
                .await
                .unwrap();
        }
        agents.cancel("stopped").await.unwrap();

        let agents = agents.restart().await;
        while agents
            .finish("runs", None)
            .await
            .unwrap()
            .last_message
            .is_none()
        {
            tokio::task::yield_now().await;
        }
        assert_eq!(texts(&agents, "runs").await, ["> work", "> later", "later"]);
        assert_eq!(texts(&agents, "stopped").await, ["> work"]);
        agents
            .send("stopped", "go", None, When::Instead)
            .await
            .unwrap();
        agents.finish("stopped", None).await.unwrap();
        let want = ["> work", "> go", "go", "> later", "later"];
        assert_eq!(texts(&agents, "stopped").await, want);
        // The queue is cleared after the turn may already be over.
        while !agents.storage.waiting.all().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn a_message_is_not_repeated_when_nobody_knows_if_it_arrived() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        let refused = agents.send("k", "no", Some("m"), When::Instead).await;
        assert!(matches!(refused, Err(AgentError::Provider(_))));
        let again = agents.restart().await;
        let again = again.send("k", "no", Some("m"), When::Instead).await;
        assert!(matches!(again, Err(AgentError::Unknown)));
    }

    #[tokio::test]
    async fn a_message_sent_again_is_not_delivered_again() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        for _ in 0..2 {
            agents
                .send(&id, "hi", Some("m1"), When::Instead)
                .await
                .unwrap();
            let finish = agents.finish(&id, None).await.unwrap();
            assert_eq!(finish.last_message.as_deref(), Some("hi"));
        }
        assert_eq!(
            agents
                .read(&id, Part::Latest, None, 0, false)
                .await
                .unwrap()
                .entries
                .len(),
            2
        );
        let changed = agents.send(&id, "other", Some("m1"), When::Instead).await;
        assert!(matches!(changed, Err(AgentError::KeyConflict)));
    }

    #[tokio::test]
    async fn a_provider_that_refuses_or_stops_leaves_the_agent_failed_and_not_busy() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        assert!(agents.send(&id, "no", None, When::Instead).await.is_err());
        let agent = agents.finish(&id, None).await.unwrap().agent;
        assert_eq!(failure(&agent).as_deref(), Some("refused"));
        agents.send(&id, "stop", None, When::Instead).await.unwrap();
        let limit = Some(Duration::from_secs(5));
        let finish = agents.finish(&id, limit).await.unwrap();
        assert!(!finish.timed_out && failure(&finish.agent).is_some());
    }

    #[tokio::test]
    async fn a_reader_with_an_old_or_impossible_place_gets_the_latest_part() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "hi", None, When::Instead).await.unwrap();
        agents.finish(&id, None).await.unwrap();
        let old = agents
            .read(&id, Part::After(1), Some("old"), 0, false)
            .await
            .unwrap();
        assert!(old.stale && old.entries.len() == 2);
        let ahead = agents
            .read(&id, Part::After(9), None, 0, false)
            .await
            .unwrap();
        assert!(ahead.gap && ahead.entries.len() == 2);
        let next = agents
            .read(&id, Part::After(1), Some(&old.epoch), 0, false)
            .await
            .unwrap();
        assert!(!next.stale && !next.gap && next.entries.len() == 1);
    }

    async fn texts(agents: &Agents, id: &str) -> Vec<String> {
        let reading = agents.read(id, Part::Latest, None, 0, false).await.unwrap();
        let text = |entry: Entry| match entry.item {
            Item::UserMessage { text, .. } => format!("> {text}"),
            Item::AssistantMessage { text, .. } => text,
            other => panic!("unexpected {other:?}"),
        };
        reading.entries.into_iter().map(text).collect()
    }

    #[tokio::test]
    async fn queued_messages_share_the_next_turn() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "work", None, When::Instead).await.unwrap();
        for text in ["a", "b"] {
            let queued = agents
                .send(&id, text, Some(text), When::Next)
                .await
                .unwrap();
            assert_eq!(queued.unwrap().message_id, text);
        }
        assert_eq!(texts(&agents, &id).await, ["> work"]);
        // A message in place of the turn goes first, and the queue follows it.
        agents.send(&id, "c", None, When::Instead).await.unwrap();
        agents.finish(&id, None).await.unwrap();
        let want = ["> work", "> c", "c", "> a", "> b", "a\n\nb"];
        assert_eq!(texts(&agents, &id).await, want);
    }

    #[tokio::test]
    async fn a_stop_holds_the_queue_until_the_next_message() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "work", None, When::Instead).await.unwrap();
        agents.send(&id, "later", None, When::Next).await.unwrap();
        agents.cancel(&id).await.unwrap();
        let agent = agents.finish(&id, None).await.unwrap().agent;
        assert_eq!(agent.status(), Status::Idle);
        assert_eq!(texts(&agents, &id).await, ["> work"]);
        agents.send(&id, "go", None, When::Instead).await.unwrap();
        agents.finish(&id, None).await.unwrap();
        let want = ["> work", "> go", "go", "> later", "later"];
        assert_eq!(texts(&agents, &id).await, want);
    }

    #[tokio::test]
    async fn a_message_joins_the_turn_or_replaces_it() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "work", None, When::Now).await.unwrap();
        agents.send(&id, "also", None, When::Now).await.unwrap();
        assert!(agents.get(&id).await.unwrap().turn().is_some());
        agents.send(&id, "not now", None, When::Now).await.unwrap();
        agents.finish(&id, None).await.unwrap();
        let want = ["> work", "> also", "> not now", "not now"];
        assert_eq!(texts(&agents, &id).await, want);
    }

    #[tokio::test(start_paused = true)]
    async fn a_provider_that_ignores_a_stop_does_not_keep_the_agent_busy() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "deaf", None, When::Instead).await.unwrap();
        agents.cancel(&id).await.unwrap();
        assert!(agents.get(&id).await.unwrap().turn().is_none());
    }
}
