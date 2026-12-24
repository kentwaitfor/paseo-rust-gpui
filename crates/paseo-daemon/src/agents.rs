//! Creates agents, gives them messages, and keeps what they answer.
//!
//! Agents are kept in memory only. Saving them is the next step, so they do not outlive the
//! daemon yet.

mod live;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use paseo_core::agents::{Agent, Answer, Busy, Plan, Status};
use paseo_core::timeline::{Entry, Item, Part};
use serde_json::Value;
use tokio::sync::{Mutex, OnceCell, RwLock};
use uuid::Uuid;

use self::live::Live;
use crate::providers::{Opened, Provider, ProviderError};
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
    #[error("{0}")]
    Busy(#[from] Busy),
    #[error("{0}")]
    Provider(#[from] ProviderError),
}

pub struct Agents {
    providers: HashMap<&'static str, Box<dyn Provider>>,
    live: RwLock<HashMap<String, Arc<Live>>>,
    /// Creations by key, so that a client that asks again gets the same agent.
    creations: Mutex<HashMap<String, Arc<Creation>>>,
    updates: Arc<Updates>,
}

struct Creation {
    request: Value,
    agent_id: String,
    done: OnceCell<Agent>,
}

/// An agent that is asked for. `key` stays the same when a client asks again.
pub struct Order {
    pub key: String,
    /// The request as it came, to recognise another request with the same key.
    pub request: Value,
    /// Without an id in the plan, the daemon chooses one.
    pub plan: Plan,
}

/// Steps of a creation that a client can follow.
pub enum Step {
    Accepted { agent_id: String },
    Ready(Box<Agent>),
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

/// What a client hears about a message that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub message_id: String,
    pub guidance: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Message {
    id: String,
    /// Whether the client chose the id. Otherwise the conversation does not show it.
    named: bool,
    text: String,
}

impl Message {
    fn item(&self) -> Item {
        let id = self.named.then(|| self.id.clone());
        Item::UserMessage {
            text: self.text.clone(),
            message_id: id.clone(),
            client_message_id: id,
        }
    }
}

/// Hears about the steps of a creation, one after the other.
pub type Follow<'a> = dyn Fn(Step) -> BoxFuture<'a, ()> + Send + Sync + 'a;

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
    pub fn new(
        providers: impl IntoIterator<Item = (&'static str, Box<dyn Provider>)>,
        updates: Arc<Updates>,
    ) -> Self {
        Self {
            providers: providers.into_iter().collect(),
            live: RwLock::default(),
            creations: Mutex::default(),
            updates,
        }
    }

    /// Creates an agent, once for each key. `follow` hears about the steps in order.
    pub async fn create(&self, order: Order, follow: &Follow<'_>) -> Result<Agent, AgentError> {
        let Order {
            key,
            request,
            mut plan,
        } = order;
        let creation = {
            let mut creations = self.creations.lock().await;
            let known = creations.entry(key).or_insert_with(|| {
                let chosen = Some(plan.id.clone()).filter(|id| !id.is_empty());
                Arc::new(Creation {
                    request: request.clone(),
                    agent_id: chosen.unwrap_or_else(|| Uuid::new_v4().to_string()),
                    done: OnceCell::new(),
                })
            });
            if known.request != request {
                return Err(AgentError::KeyConflict);
            }
            Arc::clone(known)
        };
        plan.id.clone_from(&creation.agent_id);
        follow(Step::Accepted {
            agent_id: creation.agent_id.clone(),
        })
        .await;
        let open = async {
            let live = self.open(plan).await?;
            let agent = live.state.lock().await.agent.clone();
            follow(Step::Ready(Box::new(agent.clone()))).await;
            self.updates.publish(Update::Agent(Box::new(agent.clone())));
            Ok::<_, AgentError>(agent)
        };
        // A failed creation leaves the cell empty, so that the next request tries again.
        creation.done.get_or_try_init(|| open).await.cloned()
    }

    async fn open(&self, plan: Plan) -> Result<Arc<Live>, AgentError> {
        let provider = self
            .providers
            .get(plan.provider.as_str())
            .ok_or_else(|| AgentError::NoProvider(plan.provider.clone()))?;
        let folder = tokio::fs::metadata(&plan.cwd).await;
        if !folder.is_ok_and(|found| found.is_dir()) {
            return Err(AgentError::NoFolder(plan.cwd));
        }
        if self.live.read().await.contains_key(&plan.id) {
            return Err(AgentError::TakenId);
        }
        let Opened {
            session,
            events,
            handle,
        } = provider.open(plan.cwd.clone(), plan.config.clone()).await?;
        let agent = Agent::new(plan, session, &now());
        let id = agent.id.clone();
        let live = Arc::new(Live::new(agent, handle, Arc::clone(&self.updates)));
        self.live.write().await.insert(id, Arc::clone(&live));
        {
            let mut state = live.state.lock().await;
            state.publish_agent();
            state.agent.ready(&now());
            state.publish_agent();
        }
        tokio::spawn(Arc::clone(&live).follow(events));
        Ok(live)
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
            named: message.is_some(),
            text: text.into(),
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
        let state = live.state.lock().await;
        Ok(Finish {
            agent: state.agent.clone(),
            last_message: state.history.last_message().map(str::to_owned),
            timed_out,
        })
    }

    pub async fn get(&self, id: &str) -> Result<Agent, AgentError> {
        Ok(self.find(id).await?.state.lock().await.agent.clone())
    }

    /// Every agent, the last changed first.
    pub async fn all(&self) -> Vec<Agent> {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut agents = Vec::with_capacity(live.len());
        for live in live {
            agents.push(live.state.lock().await.agent.clone());
        }
        agents.sort_by(|a, b| (&b.updated_at, &a.id).cmp(&(&a.updated_at, &b.id)));
        agents
    }

    /// `epoch` is the numbering that the reader's place belongs to.
    pub async fn read(
        &self,
        id: &str,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
    ) -> Result<Reading, AgentError> {
        let live = self.find(id).await?;
        let state = live.state.lock().await;
        let history = &state.history;
        let stale = epoch.is_some_and(|epoch| epoch != history.epoch);
        let gap = !stale && matches!(part, Part::After(seq) if seq >= history.next_seq());
        let page = history.page(if stale || gap { Part::Latest } else { part }, limit);
        Ok(Reading {
            agent: state.agent.clone(),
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use paseo_core::agents::{Capabilities, Config, Outcome, Session};

    use tokio::sync::mpsc;

    use super::*;
    use crate::providers::{Event, Handle, What};

    /// Answers "stop" by closing, "no" with an error, "work" only when it is interrupted, "deaf"
    /// never, and anything else with its own text.
    struct Fake;
    struct FakeHandle(StdMutex<Option<mpsc::Sender<Event>>>, StdMutex<String>);

    impl Provider for Fake {
        fn open(&self, _: String, _: Config) -> BoxFuture<'_, Result<Opened, ProviderError>> {
            let (sender, events) = mpsc::channel(8);
            let session = Session {
                id: "s".into(),
                model: None,
                mode: None,
                modes: vec![],
                capabilities: Capabilities::default(),
                usage_scope: None,
            };
            let handle = Box::new(FakeHandle(StdMutex::new(Some(sender)), StdMutex::default()));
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

    fn agents() -> Agents {
        let fake: Box<dyn Provider> = Box::new(Fake);
        Agents::new([("fake", fake)], Arc::default())
    }

    fn order(key: &str, provider: &str) -> Order {
        let plan = Plan {
            provider: provider.into(),
            cwd: "/".into(),
            ..Plan::default()
        };
        Order {
            key: key.into(),
            request: provider.into(),
            plan,
        }
    }

    async fn create(agents: &Agents, key: &str, provider: &str) -> Result<Agent, AgentError> {
        agents
            .create(order(key, provider), &|_| Box::pin(async {}))
            .await
    }

    #[tokio::test]
    async fn asking_twice_with_one_key_makes_one_agent() {
        let agents = agents();
        let (first, second) =
            tokio::join!(create(&agents, "k", "fake"), create(&agents, "k", "fake"));
        assert_eq!(first.unwrap().id, second.unwrap().id);
        assert_eq!(agents.all().await.len(), 1);
        let other = create(&agents, "k", "other").await;
        assert!(matches!(other, Err(AgentError::KeyConflict)));
        let unknown = create(&agents, "k2", "other").await;
        assert!(matches!(unknown, Err(AgentError::NoProvider(_))));
    }

    #[tokio::test]
    async fn a_message_sent_again_is_not_delivered_again() {
        let agents = agents();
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
                .read(&id, Part::Latest, None, 0)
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
        let agents = agents();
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
        let agents = agents();
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "hi", None, When::Instead).await.unwrap();
        agents.finish(&id, None).await.unwrap();
        let old = agents
            .read(&id, Part::After(1), Some("old"), 0)
            .await
            .unwrap();
        assert!(old.stale && old.entries.len() == 2);
        let ahead = agents.read(&id, Part::After(9), None, 0).await.unwrap();
        assert!(ahead.gap && ahead.entries.len() == 2);
        let next = agents
            .read(&id, Part::After(1), Some(&old.epoch), 0)
            .await
            .unwrap();
        assert!(!next.stale && !next.gap && next.entries.len() == 1);
    }

    async fn texts(agents: &Agents, id: &str) -> Vec<String> {
        let reading = agents.read(id, Part::Latest, None, 0).await.unwrap();
        let text = |entry: Entry| match entry.item {
            Item::UserMessage { text, .. } => format!("> {text}"),
            Item::AssistantMessage { text, .. } => text,
            other => panic!("unexpected {other:?}"),
        };
        reading.entries.into_iter().map(text).collect()
    }

    #[tokio::test]
    async fn queued_messages_share_the_next_turn() {
        let agents = agents();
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
        let agents = agents();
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
        let agents = agents();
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
        let agents = agents();
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "deaf", None, When::Instead).await.unwrap();
        agents.cancel(&id).await.unwrap();
        assert!(agents.get(&id).await.unwrap().turn().is_none());
    }
}
