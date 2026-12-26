//! Creates agents, gives them messages, and keeps what they answer.
//!
//! Every row of a conversation is saved before clients hear about it. After a restart the agents
//! are there again, but their providers only start with the next message.

mod asking;
mod callers;
mod drafts;
mod idling;
mod import;
mod keeping;
mod live;
mod post;
mod restart;
mod snapshot;
mod subagents;

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as SyncMutex};
use std::time::Duration;

use futures_util::future::join_all;
use paseo_core::agents::creating::NoMode;
use paseo_core::agents::letters::{self, Sender, enveloped, sealed, shown};
use paseo_core::agents::mailbox::{Haste, Mail};
use paseo_core::agents::news::End;
use paseo_core::agents::{
    Agent, Answer, Busy, Catalog, Change, Command, Config, NoAgent, Plan, Prompt, Session, Status,
    Target, ToolPolicy, Visibility, is_full_id, parent_in,
};
use paseo_core::timeline::{Entry, Item, Part, Retirement};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

pub use self::callers::ambiguous;
pub use self::live::failure as turn_failure;
use self::live::{Live, RewindError};
pub use self::live::{Refreshed, SwitchError};
use crate::adapters::storage::{Conversation, Listed, Moving, Storage, digest};
use crate::adapters::uploads::{Content, UploadError, Uploads, Words};
use crate::catalogs::{Catalogs, Known, Offered, Providers};
use crate::providers::{Extent, Opened, Opening, Past, Provider, ProviderError};
use crate::updates::{Departure, Update, Updates};
pub use asking::Question;
pub use idling::stop_idle;
pub use import::Resumption;
pub use snapshot::Snapshot;
pub use subagents::SubagentReading;

/// How long whoever sent a message waits until the turn begins. Codex alone may take 90 seconds.
const START_LIMIT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, thiserror::Error)]
pub enum AgentError {
    #[error("Agent not found: {0}")]
    NotFound(String),
    #[error("Agent is archived: {0}")]
    Archived(String),
    #[error("{0}")]
    Unnamed(#[from] NoAgent),
    #[error("archiveAgent: agentId must be a UUID")]
    NoId,
    #[error("requireAgent: agentId must be a UUID")]
    NoAgentId,
    #[error("Provider subagent not found")]
    NoSubagent,
    #[error("Background work cannot be stopped")]
    NoStop,
    #[error("Background work is no longer available to stop")]
    WorkIsOver,
    #[error("Unknown agent '{0}'")]
    UnknownAgent(String),
    #[error("Agent {agent} references unavailable provider '{provider}'")]
    ProviderGone { agent: String, provider: String },
    #[error("Agent {0} cannot be refreshed because it lacks persistence")]
    NoSession(String),
    #[error("Provider {0} is not configured")]
    NoProvider(String),
    #[error("No client registered for provider '{0}'")]
    NoClient(String),
    #[error("Provider '{0}' is disabled")]
    Disabled(String),
    /// Nobody said where a conversation should go on. The words are those of Paseo's runtime.
    #[error("The \"path\" argument must be of type string. Received undefined")]
    NoPlace,
    #[error("Working directory does not exist: {0}")]
    NoFolder(String),
    #[error("Working directory is not a directory: {0}")]
    NotAFolder(String),
    #[error("Provider '{0}' does not support importing sessions")]
    NoImport(String),
    #[error("Provider session is already imported: {0}")]
    AlreadyImported(String),
    #[error("Provider session cwd does not match import cwd: {0}")]
    OtherFolder(String),
    #[error("Agent is no longer settled and read: {0}")]
    NotRead(String),
    #[error("agent_id_conflict")]
    TakenId,
    #[error("Agent manager is shutting down")]
    Closing,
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
    #[error(
        "{0} run did not start within {limit} seconds (phase: run start)",
        limit = START_LIMIT.as_secs()
    )]
    NotBegun(String),
    #[error("Agent {agent} already has {limit} queued messages")]
    TooMany { agent: String, limit: usize },
    #[error(
        "Cannot update settings for provider '{expected}' because agent {agent} is now using \
         '{provider}'"
    )]
    OtherProvider {
        agent: String,
        expected: String,
        provider: String,
    },
    #[error("Invalid mode \"{mode}\" for {provider}. Valid modes are: {valid}")]
    NoMode {
        mode: String,
        provider: String,
        valid: String,
    },
    /// A new agent cannot begin like this.
    #[error("{0}")]
    NoStart(#[from] NoMode),
    #[error("Provider '{0}' is not available")]
    Unavailable(String),
    #[error("Agent data cannot be read or saved: {0}")]
    Storage(String),
    #[error("{0}")]
    Busy(#[from] Busy),
    #[error("{0}")]
    Upload(#[from] UploadError),
    /// `action` is what the turn had to stop for.
    #[error(
        "Cannot {action} agent {agent} because its active run cancellation was not acknowledged"
    )]
    StillRunning { agent: String, action: &'static str },
    #[error("Agent {0} run was canceled before its turn started; its prompt was not delivered")]
    NotDelivered(String),
    #[error(
        "toolPolicy preapproval '{server}.{tool}' requires MCP server '{server}' in the same agent request"
    )]
    NoSuchServer { server: String, tool: String },
    #[error("Provider '{0}' does not support MCP servers")]
    NoToolServers(String),
    #[error("This daemon cannot give an agent of '{0}' instructions yet")]
    NoInstructions(String),
    /// The provider does not have such options, so nothing was started.
    #[error("{0}")]
    BadOptions(ProviderError),
    #[error("{0}")]
    Provider(#[from] ProviderError),
    #[error("{0}")]
    Rewind(#[from] RewindError),
    #[error("{0}")]
    Switch(#[from] SwitchError),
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
    catalogs: Arc<Catalogs>,
    live: RwLock<HashMap<String, Arc<Live>>>,
    /// Held while a conversation is imported, so that nobody imports it twice.
    importing: Mutex<()>,
    storage: Arc<Storage>,
    updates: Arc<Updates>,
    /// The daemon stops, so it takes no new agents.
    closing: AtomicBool,
    /// Messages for agents that are gone, which were still in the queue when the daemon started.
    strays: SyncMutex<Vec<Departure>>,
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

    fn haste(self) -> Option<Haste> {
        match self {
            Self::Now => Some(Haste::Join),
            Self::Instead => Some(Haste::Replace),
            Self::Next => None,
        }
    }
}

/// What a client hears about a message that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub message_id: String,
    /// How it gets past the end of the running turn, if it does.
    pub haste: Option<Haste>,
    pub guidance: &'static str,
}

/// Why a message cannot be taken from the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotWaiting {
    Unknown,
    /// It is on its way to the provider.
    Leaving,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Message {
    id: String,
    content: Arc<Content>,
    /// Tells a repeated request from another one with the same id. Without an id from the client
    /// there is none, and the conversation does not show the id.
    fingerprint: Option<String>,
    /// `None` for the user.
    sender: Option<Sender>,
    /// The mode that the agent changes to for it.
    mode: Option<String>,
    /// The provider that the agent moves to for it.
    target: Option<Target>,
    /// What the client heard, for when it asks again.
    answer: Option<Queued>,
    /// The conversation shows it only when the provider has it, under the provider's name.
    is_named_by_provider: bool,
}

impl Mail for Message {
    fn id(&self) -> &str {
        &self.id
    }

    fn sender(&self) -> Option<&Sender> {
        self.sender.as_ref()
    }

    fn is_command(&self) -> bool {
        is_command(&self.content.prompt.typed())
    }

    fn mode(&self) -> Option<&str> {
        self.mode.as_deref()
    }

    fn moves_agent(&self) -> bool {
        self.target.is_some()
    }
}

/// Whether a message begins with a slash and a name. `/tmp/build.log` is only a path.
fn is_command(text: &str) -> bool {
    let name = text.trim_start().strip_prefix('/');
    let name = name.and_then(|rest| rest.split(char::is_whitespace).next());
    name.is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

/// Messages in the form that the provider gets them in, and the rows that show them. Several at
/// once are marked, so that they can be told apart when the provider's conversation is read again.
fn together(messages: &[Message]) -> (Prompt, Vec<Item>) {
    let alone = messages.len() == 1;
    let marked = messages.iter().map(|message| {
        let form = if alone { sealed } else { enveloped };
        let prompt = message.content.prompt.clone();
        form(prompt, message.sender.clone(), &message.id)
    });
    let prompts: Vec<_> = marked.collect();
    let rows = messages.iter().zip(&prompts);
    let rows = rows.filter(|(message, _)| !message.is_named_by_provider);
    let rows = rows.flat_map(|(message, prompt)| {
        let named = !alone || message.fingerprint.is_some();
        let id = named.then(|| message.id.clone());
        let item = Item::UserMessage {
            text: prompt.typed(),
            message_id: id.clone(),
            client_message_id: id,
            images: message.content.pictures.clone(),
        };
        shown(item, text_digest)
    });
    let rows = rows.collect();
    let named = messages
        .iter()
        .filter(|message| !message.is_named_by_provider);
    let ids = named.map(|message| message.id.clone()).collect();
    let prompt = Prompt::joined(&prompts);
    let needs_name = messages.iter().any(|message| message.is_named_by_provider);
    let prompt = Prompt {
        ids,
        needs_name,
        ..prompt
    };
    (prompt, rows)
}

/// The name of a message without one, as Paseo makes it.
pub fn text_digest(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Message {
    /// The row of a message that began no turn. Nobody can go back to it.
    fn item_beside_turns(&self) -> Item {
        Item::UserMessage {
            text: self.content.prompt.typed(),
            message_id: None,
            client_message_id: self.fingerprint.is_some().then(|| self.id.clone()),
            images: self.content.pictures.clone(),
        }
    }
}

/// Tells a message from another one, as Paseo does.
fn fingerprint(
    content: &Content,
    sender: Option<&Sender>,
    when: When,
    mode: Option<&str>,
) -> String {
    let mut message = json!({
        "prompt": content.prompt.plain(),
        "activeTurnBehavior": when.name(),
    });
    if let Some(mode) = mode {
        message["sessionMode"] = mode.into();
    }
    let uploaded = &content.pictures[content.inline..];
    if !uploaded.is_empty() {
        message["uploadedImages"] = uploaded.into();
    }
    if let Some(Sender::Agent(from)) = sender {
        message["sourceAgentId"] = from.agent.as_str().into();
        if let Some(server) = &from.server {
            message["sourceAgentServerId"] = server.as_str().into();
        }
    }
    digest(&message)
}

/// Tells a message for another provider from another one, as Paseo does.
fn switch_fingerprint(content: &Content, target: &Target) -> String {
    let mut message = json!({
        "kind": "provider_switch",
        "provider": target.provider,
        "model": target.model,
        "modeId": target.mode,
        "thinkingOptionId": target.thinking,
        "providerOptions": target.options,
        "prompt": content.prompt.plain(),
    });
    let uploaded = &content.pictures[content.inline..];
    if !uploaded.is_empty() {
        message["uploadedImages"] = uploaded.into();
    }
    digest(&message)
}

/// A part of a conversation, and the agent at that moment.
pub struct Reading {
    pub agent: Agent,
    pub page: Page,
}

/// A part of a conversation.
pub struct Page {
    pub epoch: String,
    pub next_seq: u64,
    /// The reader's place belongs to another numbering, so this is the latest part instead.
    pub stale: bool,
    /// The reader's place is ahead of the conversation, so this is the latest part instead.
    pub gap: bool,
    /// None if the reader took them one by one.
    pub entries: Vec<Entry>,
    pub start_seq: Option<u64>,
    pub end_seq: Option<u64>,
    pub has_older: bool,
    pub has_newer: bool,
    pub retirements: Vec<Retirement>,
    /// The number of the last move to another provider, or 0.
    pub segment_start: u64,
}

impl Page {
    /// `epoch` is the numbering that the reader's place belongs to.
    fn of(
        history: &Conversation,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
        whole_turns: bool,
        rewinds: bool,
    ) -> rusqlite::Result<Self> {
        let mut entries = vec![];
        let page = Self::read_out(history, part, epoch, limit, whole_turns, rewinds, |entry| {
            entries.push(entry);
            ControlFlow::Continue(())
        })?;
        Ok(Self { entries, ..page })
    }

    /// The same, but gives the entries to `take` until it breaks off. The page has none.
    fn read_out(
        history: &Conversation,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
        whole_turns: bool,
        rewinds: bool,
        mut take: impl FnMut(Entry) -> ControlFlow<()>,
    ) -> rusqlite::Result<Self> {
        let stale = epoch.is_some_and(|epoch| epoch != history.epoch_for(rewinds));
        let gap = !stale && matches!(part, Part::After(seq) if seq >= history.next_seq());
        let part = if stale || gap { Part::Latest } else { part };
        let page = history.find_page(part, limit, whole_turns);
        history.read_places(&page.entries, |some| {
            some.into_iter().map(limited).try_for_each(&mut take)
        })?;
        Ok(Self {
            epoch: history.epoch_for(rewinds),
            next_seq: history.next_seq(),
            stale,
            gap,
            entries: vec![],
            start_seq: page.start_seq,
            end_seq: page.end_seq,
            has_older: page.has_older,
            has_newer: page.has_newer,
            retirements: page.retirements,
            segment_start: history.segment_start(),
        })
    }
}

/// How waiting for an agent ended.
pub struct Finish {
    pub agent: Agent,
    pub last_message: Option<String>,
    pub timed_out: bool,
}

impl Agents {
    /// Brings back the saved agents. Messages that waited are delivered now, unless the user had
    /// stopped their agent. Those for an interrupted agent wait for [`Agents::go_on`].
    pub async fn load(
        catalogs: Arc<Catalogs>,
        storage: Storage,
        updates: Arc<Updates>,
    ) -> Result<Self, AgentError> {
        let agents = Self {
            catalogs,
            live: RwLock::default(),
            importing: Mutex::default(),
            storage: Arc::new(storage),
            updates,
            closing: AtomicBool::new(false),
            strays: SyncMutex::default(),
        };
        let mut waiting = agents.storage.waiting.all()?;
        let mut moving: HashMap<_, _> =
            agents.storage.conversations.moving()?.into_iter().collect();
        for mut agent in agents.storage.records.load()? {
            if let Some(moving) = moving.remove(&agent.id) {
                agents.finish_move(&mut agent, moving)?;
            }
            let provider = agents.catalogs.provider(&agent.provider);
            agent.provider_missing = provider.is_none();
            if let Some(provider) = &provider {
                agent.options = provider.options(std::mem::take(&mut agent.options));
            }
            let id = agent.id.clone();
            let messages = waiting.remove(&id).map(|all| agents.wanted(&agent, all));
            let live = agents.watch(agent, None);
            if let Some(messages) = messages {
                live.restore(messages?).await?;
            }
            agents.live.write().await.insert(id, live);
        }
        for (id, messages) in waiting {
            agents.storage.waiting.clear(&id)?;
            agents.stray(id, None, End::Deleted, messages);
        }
        Ok(agents)
    }

    /// Finishes a move to another provider that the end of the daemon cut short, if it counts
    /// already.
    fn finish_move(&self, agent: &mut Agent, moving: Moving) -> Result<(), AgentError> {
        let has_moved = agent.provider == moving.to_provider && agent.conversation() == moving.to;
        if moving.marker.is_some() && !has_moved {
            let session = moving.to.map(|to| Session {
                id: to.saved.id,
                native_handle: to.saved.native_handle,
                metadata: to.saved.metadata,
                ..Session::default()
            });
            let session = session.unwrap_or_default();
            agent.move_over(moving.to_provider, moving.config, session, &now());
            agent.close();
            self.storage.records.save(agent)?;
        }
        Ok(self.storage.conversations.set_moving(&agent.id, None)?)
    }

    fn watch(&self, agent: impl Into<Snapshot>, history: Option<Conversation>) -> Arc<Live> {
        let catalogs = Arc::clone(&self.catalogs);
        let (storage, updates) = (Arc::clone(&self.storage), Arc::clone(&self.updates));
        Arc::new(Live::new(agent.into(), history, catalogs, storage, updates))
    }

    /// What a provider offers for new agents in a folder. An error if there can be none.
    pub async fn offer(&self, provider: &str, cwd: &str) -> Result<Arc<Catalog>, AgentError> {
        let id = || provider.to_owned();
        let entry = self.catalogs.one(&Some(cwd.to_owned()), provider).await;
        let entry = entry.ok_or_else(|| AgentError::NoProvider(id()))?;
        match entry.offered {
            _ if entry.about.disabled => Err(AgentError::Disabled(id())),
            Offered::Ready { catalog, .. } => Ok(catalog),
            Offered::Broken(error) => Err(ProviderError(error).into()),
            Offered::Missing | Offered::Loading => Err(AgentError::Unavailable(id())),
        }
    }

    /// Creates an agent. Clients hear that it is ready with [`Agents::announce`].
    pub async fn create(&self, plan: Plan) -> Result<Agent, AgentError> {
        let live = self.open(plan, None).await?;
        let agent = live.state.lock().await.agent.clone();
        Ok(agent.into())
    }

    /// Tells clients about an agent as it is now.
    pub async fn announce(&self, id: &str) -> Result<Agent, AgentError> {
        let live = self.find(id).await?;
        let state = live.state.lock().await;
        state.publish_agent();
        Ok(state.agent.clone().into())
    }

    /// `past` is an earlier conversation to go on with, and what was said in it.
    async fn open(
        &self,
        mut plan: Plan,
        past: Option<(Session, Option<Past>)>,
    ) -> Result<Arc<Live>, AgentError> {
        let provider = self.provider(&plan.provider)?;
        check_folder(&plan.cwd).await?;
        if self.live.read().await.contains_key(&plan.id) {
            return Err(AgentError::TakenId);
        }
        if let Some(parent) = parent_in(&plan.labels)
            && let Ok(parent) = self.find(parent).await
        {
            let parent = parent.state.lock().await;
            let policy = parent.agent.config.tool_policy.as_ref();
            plan.config.tool_policy = ToolPolicy::under(plan.config.tool_policy.take(), policy);
        }
        let (id, cwd, config) = (&plan.provider, &plan.cwd, &mut plan.config);
        prepare(&self.catalogs, id, &*provider, cwd, config, past.is_none()).await?;
        let (resume, past) = past.unzip();
        let opening = Opening {
            agent: plan.id.clone(),
            workspace: plan.workspace_id.clone(),
            cwd: plan.cwd.clone(),
            config: plan.config.clone(),
            variables: plan.variables.clone(),
            title: plan.title.clone(),
            resume,
            waiting: vec![],
            passing: false,
            ..Opening::default()
        };
        let Opened {
            session,
            events,
            handle,
        } = provider.open(opening).await?;
        let past = match past {
            // Read now, because only an open conversation is sure to be there.
            Some(None) => {
                let mut past = provider.replay(&session.id, &plan.cwd).await?;
                past.rows = import::each_letter(past.rows);
                Some(past)
            }
            past => past.flatten(),
        };
        let mut agent = Agent::new(plan, session, &now());
        agent.options = provider.options(std::mem::take(&mut agent.options));
        let id = agent.id.clone();
        let conversations = &self.storage.conversations;
        let epoch = Uuid::new_v4().to_string();
        let mut history = conversations.create(&id, &agent.provider, &epoch)?;
        if let Some(past) = past {
            let (now, rows) = (now(), past.rows.into_iter());
            let rows = rows.map(|row| (row.item, row.at.unwrap_or_else(|| now.clone())));
            conversations.add_all(&id, &mut history, &agent.provider, rows.collect())?;
            let provider = &agent.provider;
            subagents::keep_subagents(&self.storage, &agent, provider, past.subagents)?;
        }
        let (storage, first) = (Arc::clone(&self.storage), agent.clone());
        in_background(move || storage.records.save(&first)).await?;
        self.updates.publish(Update::Agent(agent.clone().into()));
        agent.ready(&now());
        let live = self.watch(agent, Some(history));
        live.connect(handle, events);
        {
            let state = live.state.lock().await;
            state.publish_agent();
            state.tell_of_opening(&*provider);
        }
        {
            // Checked with the lock held, so that `close` sees every agent that gets past here.
            let mut all = self.live.write().await;
            if !self.closing.load(Ordering::SeqCst) {
                all.insert(id, Arc::clone(&live));
                return Ok(live);
            }
        }
        // It is saved, so it is there after the restart.
        live.close().await;
        Err(AgentError::Closing)
    }

    pub fn providers(&self) -> Arc<Providers> {
        self.catalogs.providers()
    }

    /// What the providers offer.
    pub fn catalogs(&self) -> &Arc<Catalogs> {
        &self.catalogs
    }

    /// Takes other providers, because the settings changed. Conversations that are open go on as
    /// they are, and use the new provider when they are opened again.
    pub async fn replace_providers<E>(
        &self,
        make: impl FnOnce() -> Result<Known, E>,
    ) -> Result<(), E> {
        self.catalogs.replace(make)?;
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        for live in live {
            live.note_provider().await;
        }
        Ok(())
    }

    /// A provider that can be used.
    fn provider(&self, id: &str) -> Result<Arc<dyn Provider>, AgentError> {
        let provider = self.catalogs.provider(id);
        let provider = provider.ok_or_else(|| AgentError::NoProvider(id.into()))?;
        check_enabled(id, &*provider)?;
        Ok(provider)
    }

    pub async fn exists(&self, id: &str) -> bool {
        self.live.read().await.contains_key(id)
    }

    /// Takes no new agents, because the daemon stops. The others go on until [`Agents::close`].
    pub fn refuse_new(&self) {
        self.closing.store(true, Ordering::SeqCst);
    }

    /// Ends every provider and saves the agents. Nothing they do afterwards counts.
    pub async fn close(&self) {
        self.refuse_new();
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        join_all(live.iter().map(|live| live.close())).await;
    }

    /// The files that clients send for their messages.
    pub fn uploads(&self) -> &Uploads {
        &self.storage.uploads
    }

    /// Reads the pictures of a message.
    pub async fn read_words(&self, words: Words) -> Result<Content, AgentError> {
        let storage = Arc::clone(&self.storage);
        let read = in_background(move || Ok(storage.uploads.read(words)));
        Ok(read.await??)
    }

    /// Takes a message, once for each message id. `Some` if it waits in the queue. Without a sender,
    /// the user wrote it. The agent changes to the mode, if there is one, right before the message.
    pub async fn send_in_mode(
        &self,
        id: &str,
        words: impl Into<Words>,
        sender: Option<Sender>,
        message: Option<&str>,
        when: When,
        mode: Option<String>,
    ) -> Result<Option<Queued>, AgentError> {
        self.find(id).await?;
        let content = self.read_words(words.into()).await?;
        self.give(id, content, sender, message, when, mode).await
    }

    /// How an agent of this daemon introduces itself to others.
    pub async fn sender(&self, id: &str) -> Sender {
        let title = self.get(id).await.ok().and_then(|agent| agent.title);
        let title = title.map(|title| title.trim().to_owned());
        Sender::Agent(letters::From {
            agent: id.into(),
            server: None,
            title: title.filter(|title| !title.is_empty()),
        })
    }

    /// Like [`Agents::send_in_mode`], for a message whose pictures are read.
    pub async fn give(
        &self,
        id: &str,
        content: Content,
        sender: Option<Sender>,
        message: Option<&str>,
        when: When,
        mode: Option<String>,
    ) -> Result<Option<Queued>, AgentError> {
        let fingerprint =
            message.map(|_| fingerprint(&content, sender.as_ref(), when, mode.as_deref()));
        let message = Message {
            id: message.map_or_else(|| Uuid::new_v4().to_string(), str::to_owned),
            fingerprint,
            content: Arc::new(content),
            sender,
            mode: mode.filter(|mode| !mode.is_empty()),
            target: None,
            answer: None,
            is_named_by_provider: false,
        };
        let live = self.find(id).await?;
        in_time(&live, send(&live, message, when)).await
    }

    /// Starts a new agent on the words of a schedule. Nobody gave these an id.
    pub async fn begin_schedule(&self, id: &str, content: Content) -> Result<(), AgentError> {
        let message = Message {
            id: Uuid::new_v4().to_string(),
            fingerprint: None,
            content: Arc::new(content),
            sender: None,
            mode: None,
            target: None,
            answer: None,
            is_named_by_provider: true,
        };
        let live = self.find(id).await?;
        let own = Arc::clone(&live);
        in_time(&live, async move { own.begin(message).await }).await
    }

    /// Starts a new agent on the first message of the one that made it.
    pub async fn begin(
        &self,
        id: &str,
        content: Content,
        sender: impl Into<Option<Sender>>,
        message: &str,
    ) -> Result<(), AgentError> {
        let sender = sender.into();
        // The provider's name for a message of the user is found by its id.
        let fingerprint = sender
            .is_none()
            .then(|| fingerprint(&content, None, When::Next, None));
        let message = Message {
            id: message.into(),
            fingerprint,
            content: Arc::new(content),
            sender,
            mode: None,
            target: None,
            answer: None,
            is_named_by_provider: false,
        };
        let live = self.find(id).await?;
        let own = Arc::clone(&live);
        in_time(&live, async move { own.begin(message).await }).await
    }

    /// Moves an agent to another provider with a message of the user. `Some` if it waits in the
    /// queue.
    pub async fn switch(
        &self,
        id: &str,
        words: Words,
        target: Target,
        message: &str,
        when: When,
    ) -> Result<Option<Queued>, AgentError> {
        let live = self.find(id).await?;
        let content = self.read_words(words).await?;
        let message = Message {
            id: message.into(),
            fingerprint: Some(switch_fingerprint(&content, &target)),
            content: Arc::new(content),
            sender: None,
            mode: None,
            target: Some(target),
            answer: None,
            is_named_by_provider: false,
        };
        in_time(&live, send(&live, message, when)).await
    }

    /// Takes a waiting message back, so that the user can change it.
    pub async fn withdraw(
        &self,
        id: &str,
        message: &str,
    ) -> Result<Result<Listed, NotWaiting>, AgentError> {
        self.find(id).await?.withdraw(message).await
    }

    /// Delivers a waiting message, and those before it, without waiting for the end of the turn.
    /// Returns the ids of the messages that the provider got.
    pub async fn hurry(
        &self,
        id: &str,
        message: &str,
        when: When,
    ) -> Result<Result<Vec<String>, NotWaiting>, AgentError> {
        self.find(id).await?.hurry(message, when).await
    }

    /// Stops the running turn, if there is one.
    pub async fn cancel(&self, id: &str) -> Result<(), AgentError> {
        self.find(id).await?.cancel().await
    }

    /// Goes back to before a message. `by` is the client that asked for it.
    pub async fn rewind(
        &self,
        id: &str,
        message: &str,
        extent: Extent,
        by: Option<Uuid>,
    ) -> Result<(), AgentError> {
        let live = self.known(id).await?;
        if live.state.lock().await.history()?.is_from_before(message)? {
            return Err(SwitchError::EarlierProvider.into());
        }
        live.rewind(message, extent, by).await
    }

    /// Stops one thing that goes on in the background of an agent. `token` is from its list.
    pub async fn stop_work(&self, id: &str, work: &str, token: &str) -> Result<(), AgentError> {
        let live = self.find(id).await;
        let live = live.map_err(|_| AgentError::UnknownAgent(id.into()))?;
        live.stop_work(work, token).await
    }

    /// Answers something that the agent asked.
    pub async fn answer(&self, id: &str, request: &str, answer: &Answer) -> Result<(), AgentError> {
        self.known(id).await?.answer(request, answer).await
    }

    /// Changes an agent, which opens its conversation if it is closed. `expected` is the provider
    /// that the client had in mind. Returns what the user should know about the change.
    pub async fn change(
        &self,
        id: &str,
        change: Change,
        expected: Option<&str>,
    ) -> Result<Option<&'static str>, AgentError> {
        self.find(id).await?.change(change, expected).await
    }

    /// What a message to the agent can begin with. `None` if its provider has no such list. An
    /// archived agent is not opened for this, so it counts as not found.
    pub async fn commands(&self, id: &str) -> Result<Option<Vec<Command>>, AgentError> {
        let live = self.find(id).await?;
        if live.state.lock().await.agent.archived_at.is_some() {
            return Err(AgentError::NotFound(id.into()));
        }
        live.commands().await
    }

    /// What the first message to a new agent could begin with.
    pub async fn commands_before(
        &self,
        provider: &str,
        cwd: String,
        config: Config,
    ) -> Result<Option<Vec<Command>>, AgentError> {
        let known = self.provider(provider)?;
        check_folder(&cwd).await?;
        let opening = Opening {
            cwd,
            config,
            passing: true,
            ..Opening::default()
        };
        // Nobody listens to what this conversation says.
        let Opened { handle, .. } = known.open(opening).await?;
        let commands = handle.commands().await;
        handle.close().await;
        Ok(commands?)
    }

    /// Waits until the agent has nothing to do, or waits for the user.
    pub async fn finish(&self, id: &str, limit: Option<Duration>) -> Result<Finish, AgentError> {
        let live = self.find(id).await?;
        let mut changed = live.changed.subscribe();
        let quiet = async {
            // `live` keeps the sender, so waiting for a change cannot fail.
            while live.state.lock().await.busy() && changed.changed().await.is_ok() {}
        };
        let timed_out = match limit {
            Some(limit) => tokio::time::timeout(limit, quiet).await.is_err(),
            None => {
                quiet.await;
                false
            }
        };
        let mut state = live.state.lock().await;
        let last_message = state.look(|_, history| history.last_message())?;
        Ok(Finish {
            agent: state.agent.clone().into(),
            last_message,
            timed_out,
        })
    }

    pub async fn get(&self, id: &str) -> Result<Agent, AgentError> {
        Ok(self.find(id).await?.state.lock().await.agent.clone().into())
    }

    /// Every agent that is not internal, the last changed first.
    pub async fn all(&self, archived: bool) -> Vec<Snapshot> {
        let mut agents = self.also_internal().await;
        agents.retain(|agent| {
            agent.visibility != Visibility::Internal && (archived || agent.archived_at.is_none())
        });
        agents.sort_by(|a, b| (&b.updated_at, &a.id).cmp(&(&a.updated_at, &b.id)));
        agents
    }

    /// Every agent, in no order.
    pub async fn also_internal(&self) -> Vec<Snapshot> {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut agents = Vec::with_capacity(live.len());
        for live in live {
            agents.push(live.state.lock().await.agent.clone());
        }
        agents
    }

    /// The user has seen what these agents did. Fails without a change if there is no such agent.
    pub async fn seen(&self, ids: &[String]) -> Result<Vec<Snapshot>, AgentError> {
        let mut found = vec![];
        for id in ids {
            found.push(self.find(id).await?);
        }
        let mut agents = vec![];
        for live in found {
            let mut state = live.state.lock().await;
            // As in Paseo, an archived agent stays as it is.
            if state.agent.archived_at.is_none() && state.agent.seen() {
                state.publish_agent();
            }
            agents.push(state.agent.clone());
        }
        Ok(agents)
    }

    /// Asks the user to look at an agent again.
    pub async fn unread(&self, id: &str) -> Result<(), AgentError> {
        let live = self.find(id).await?;
        let mut state = live.state.lock().await;
        let now = now_after(&state.agent.updated_at);
        if state.agent.archived_at.is_some() || !state.agent.unread(&now) {
            return Err(AgentError::NotRead(id.into()));
        }
        state.publish_agent();
        Ok(())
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
        read: impl FnOnce(&Agent, &Conversation) -> rusqlite::Result<T>,
    ) -> Result<T, AgentError> {
        let live = self.find(id).await?;
        live.state.lock().await.look(read)
    }

    /// Gives a part of a conversation to `take`, entry by entry, until it breaks off. A page can be
    /// too large to be in memory as a whole. `epoch` is the numbering that the reader's place
    /// belongs to. `rewinds` tells whether the reader knows that a conversation can lose its end.
    #[expect(clippy::too_many_arguments, reason = "they are one question")]
    pub async fn read_out(
        &self,
        id: &str,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
        whole_turns: bool,
        rewinds: bool,
        take: impl FnMut(Entry) -> ControlFlow<()>,
    ) -> Result<Reading, AgentError> {
        let live = self.find(id).await?;
        live.state.lock().await.look(|agent, history| {
            let page = Page::read_out(history, part, epoch, limit, whole_turns, rewinds, take)?;
            let agent = agent.clone();
            Ok(Reading { agent, page })
        })
    }

    /// The same with all entries in the page.
    #[cfg(test)]
    async fn read(
        &self,
        id: &str,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
        whole_turns: bool,
        rewinds: bool,
    ) -> Result<Reading, AgentError> {
        let mut entries = vec![];
        let read = self.read_out(id, part, epoch, limit, whole_turns, rewinds, |entry| {
            entries.push(entry);
            ControlFlow::Continue(())
        });
        let Reading { agent, page } = read.await?;
        let page = Page { entries, ..page };
        Ok(Reading { agent, page })
    }

    /// An agent that the user knows.
    async fn find_public(&self, id: &str) -> Result<Arc<Live>, AgentError> {
        let live = self.find(id).await?;
        if live.state.lock().await.agent.visibility == Visibility::Internal {
            return Err(AgentError::UnknownAgent(id.into()));
        }
        Ok(live)
    }

    /// Like [`Agents::find`], for the requests that Paseo refuses in other words.
    async fn known(&self, id: &str) -> Result<Arc<Live>, AgentError> {
        self.find(id).await.map_err(|_| match is_full_id(id) {
            true => AgentError::UnknownAgent(id.into()),
            false => AgentError::NoAgentId,
        })
    }

    async fn find(&self, id: &str) -> Result<Arc<Live>, AgentError> {
        let live = self.live.read().await.get(id).cloned();
        live.ok_or_else(|| AgentError::NotFound(id.into()))
    }
}

async fn check_folder(path: &str) -> Result<(), AgentError> {
    match tokio::fs::metadata(path).await {
        Ok(found) if found.is_dir() => Ok(()),
        Ok(_) => Err(AgentError::NotAFolder(path.into())),
        Err(_) => Err(AgentError::NoFolder(path.into())),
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

/// A message that came in pieces can have grown too large to send.
fn limited(mut entry: Entry) -> Entry {
    entry.item = entry.item.limited();
    entry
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

fn send(
    live: &Arc<Live>,
    message: Message,
    when: When,
) -> impl Future<Output = Result<Option<Queued>, AgentError>> + Send + use<> {
    let live = Arc::clone(live);
    async move { live.send(message, when).await }
}

/// Waits for a turn to begin, but not forever. The work goes on if nobody waits any more, because
/// the provider may still take the message.
async fn in_time<T: Send + 'static>(
    live: &Live,
    work: impl Future<Output = Result<T, AgentError>> + Send + 'static,
) -> Result<T, AgentError> {
    match tokio::time::timeout(START_LIMIT, tokio::spawn(work)).await {
        Ok(Ok(done)) => done,
        Ok(Err(error)) => std::panic::resume_unwind(error.into_panic()),
        Err(_) => {
            let provider = live.state.lock().await.agent.provider.clone();
            Err(AgentError::NotBegun(provider))
        }
    }
}

pub fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

/// The time now, or just after `before`, so that clients see that an agent is newer.
fn now_after(before: &str) -> String {
    let now = now();
    if now.as_str() > before {
        return now;
    }
    let next = before.parse::<jiff::Timestamp>().ok();
    let next = next.and_then(|time| time.checked_add(jiff::Span::new().milliseconds(1)).ok());
    next.map_or(now, |time| format!("{time:.3}"))
}

/// Checks what an agent gets with a provider, and fills in what was not chosen. `new` unless an
/// earlier conversation goes on, which keeps its own choices.
async fn prepare(
    catalogs: &Arc<Catalogs>,
    id: &str,
    provider: &dyn Provider,
    cwd: &str,
    config: &mut Config,
    new: bool,
) -> Result<(), AgentError> {
    if new {
        modernize(provider, config);
    }
    let options = config.provider_options.clone().unwrap_or_default();
    provider.check(&options).map_err(AgentError::BadOptions)?;
    let servers = config.tool_servers.clone().unwrap_or_default();
    let approved = config.tool_policy.iter();
    for (server, tool) in approved.flat_map(ToolPolicy::approved_on_servers) {
        // The daemon's own server is not part of a request.
        if server != "paseo" && !servers.contains_key(server) {
            let (server, tool) = (server.into(), tool.into());
            return Err(AgentError::NoSuchServer { server, tool });
        }
    }
    if !servers.is_empty() && !provider.takes_tool_servers() {
        return Err(AgentError::NoToolServers(id.into()));
    }
    if config.instructions.is_some() && !provider.takes_instructions() {
        return Err(AgentError::NoInstructions(id.into()));
    }
    let model = config.model.as_deref().map(str::trim);
    let unchosen = model.is_none_or(|model| model.is_empty() || model == "default");
    if unchosen && new {
        config.model = catalogs.default_model(id, cwd).await;
    }
    Ok(())
}

/// Puts what a client asks for in the words of an older version into those of this one.
pub fn modernize(provider: &dyn Provider, config: &mut Config) {
    let given = config.provider_options.is_some();
    let mut options = config.provider_options.take().unwrap_or_default();
    provider.modernize(&mut config.mode, &mut options);
    config.provider_options = Some(options).filter(|options| given || !options.is_empty());
}

fn check_enabled(id: &str, provider: &dyn Provider) -> Result<(), AgentError> {
    if provider.about().disabled {
        return Err(AgentError::Disabled(id.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use futures_util::future::BoxFuture;
    use indexmap::IndexMap;

    use paseo_core::agents::subagents::{
        Change as Told, Description, Selection, Status as Working, Subagent,
    };
    use paseo_core::agents::{About, Catalog, Outcome, Session};
    use paseo_core::timeline::Metric;

    use tokio::sync::mpsc;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::storage::WaitingMessage;
    use crate::followers::Follow;
    use paseo_core::agents::Earlier;

    use crate::providers::{Changed, Event, Handle, Past, Row, Search, What};
    use serde_json::{Map, Value};

    impl Agents {
        /// Takes a message of the user.
        pub async fn send(
            &self,
            id: &str,
            words: impl Into<Words>,
            message: Option<&str>,
            when: When,
        ) -> Result<Option<Queued>, AgentError> {
            self.send_from(id, words, None, message, when).await
        }

        /// Takes a message of the user or of an agent.
        async fn send_from(
            &self,
            id: &str,
            words: impl Into<Words>,
            sender: Option<Sender>,
            message: Option<&str>,
            when: When,
        ) -> Result<Option<Queued>, AgentError> {
            self.send_in_mode(id, words, sender, message, when, None)
                .await
        }
    }

    /// Answers "stop" by closing, "no" with an error, "work" only when it is interrupted, "deaf"
    /// never, "stubborn" with an error when it is interrupted, "late" also with an error although
    /// the turn then ends, and anything else with its own text. After "last" is interrupted, the
    /// conversation is over, too. "help" comes with two helpers, of which "done" ended and "busy"
    /// works, and "again" lets "done" work once more. After "own" a turn of the provider's own
    /// follows. It says "used" three times, and in between how much it used.
    #[derive(Default)]
    struct Fake {
        disabled: bool,
    }
    struct FakeHandle(StdMutex<Option<mpsc::Sender<Event>>>, StdMutex<String>);

    impl Provider for Fake {
        fn about(&self) -> About {
            About {
                disabled: self.disabled,
                ..About::default()
            }
        }

        fn catalog<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
            Box::pin(async { Ok(None) })
        }

        fn options(&self, mut own: Map<String, Value>) -> Map<String, Value> {
            own.entry("usual").or_insert(1.into());
            own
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

        fn earlier(
            &self,
            search: Search,
        ) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
            let named = |id: usize| Earlier {
                id: id.to_string(),
                cwd: "/work".into(),
                title: Some(format!("Number {id}")),
                changed_at: id.to_string(),
                ..Earlier::default()
            };
            Box::pin(async move { Ok(Some((1..4).take(search.limit).map(named).collect())) })
        }

        fn past<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
            let row = |item| Row { item, at: None };
            let asked = Item::UserMessage {
                text: "hello\nthere".into(),
                message_id: None,
                client_message_id: None,
                images: vec![],
            };
            let answered = Item::AssistantMessage {
                text: "hi".into(),
                message_id: None,
            };
            let rows = vec![row(asked), row(answered)];
            Box::pin(async {
                Ok(Some(Past {
                    rows,
                    ..Past::default()
                }))
            })
        }
    }

    impl Handle for FakeHandle {
        fn prompt<'a>(
            &'a self,
            turn: &'a str,
            prompt: &'a Prompt,
        ) -> BoxFuture<'a, Result<(), ProviderError>> {
            Box::pin(async move {
                let text = &*prompt.text();
                *self.1.lock().unwrap() = text.into();
                let sender = match text {
                    "work" | "last" | "deaf" | "stubborn" | "late" => return Ok(()),
                    "no" => return Err(ProviderError("refused".into())),
                    "slow" => {
                        tokio::time::sleep(START_LIMIT + Duration::from_secs(1)).await;
                        self.0.lock().unwrap().clone().unwrap()
                    }
                    "ask" => {
                        let sender = self.0.lock().unwrap().clone().unwrap();
                        for name in ["fine", "broken"] {
                            let request = json!({
                                "id": name, "provider": "fake", "name": name, "kind": "tool",
                            });
                            let what = What::Asked(serde_json::from_value(request).unwrap());
                            let turn = turn.into();
                            sender.send(Event { turn, what }).await.unwrap();
                        }
                        return Ok(());
                    }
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
                let end = What::Ended(Outcome::Completed {
                    usage: None,
                    metrics: vec![],
                });
                let mut events = vec![(turn, What::Item(item.clone())), (turn, end.clone())];
                if text == "used" {
                    let used = (turn, What::Used(paseo_core::agents::Usage::default()));
                    events = vec![(turn, What::Item(item.clone())); 3];
                    events.insert(2, used);
                    events.push((turn, end.clone()));
                }
                let helper = |id: &str, status| {
                    What::Subagent(Told::Described(Box::new(Description {
                        id: id.into(),
                        status: Some(status),
                        ..Description::default()
                    })))
                };
                if text == "help" {
                    let said = What::Subagent(Told::Item {
                        id: "done".into(),
                        item: item.clone(),
                        at: None,
                    });
                    let news = [
                        helper("done", Working::Running),
                        said.clone(),
                        said,
                        helper("done", Working::Completed),
                        helper("busy", Working::Running),
                    ];
                    events.splice(0..0, news.map(|what| (turn, what)));
                }
                if text == "again" {
                    events.insert(0, (turn, helper("done", Working::Running)));
                }
                if text == "own" {
                    events.extend([
                        ("own-turn", What::Began),
                        ("own-turn", What::Mode("plan".into())),
                        ("own-turn", What::Item(item)),
                        ("own-turn", end),
                        ("", What::Measured(vec![Metric::new("Cost", "$1")])),
                    ]);
                }
                for (turn, what) in events {
                    let turn = turn.into();
                    sender.send(Event { turn, what }).await.unwrap();
                }
                Ok(())
            })
        }

        fn can_steer(&self) -> bool {
            true
        }

        fn is_over(&self) -> bool {
            self.0.lock().unwrap().is_none()
        }

        fn steer<'a>(
            &'a self,
            turn: &'a str,
            prompt: &'a Prompt,
        ) -> BoxFuture<'a, Result<bool, ProviderError>> {
            Box::pin(async move {
                let text = prompt.text();
                if text == "quick" {
                    let sender = self.0.lock().unwrap().clone().unwrap();
                    // More than fit in the channel, so somebody has to take them meanwhile.
                    for number in 0..200 {
                        let item = Item::AssistantMessage {
                            text: format!("{number} "),
                            message_id: None,
                        };
                        let (turn, what) = (turn.into(), What::Item(item));
                        sender.send(Event { turn, what }).await.unwrap();
                    }
                    let what = What::Ended(Outcome::Completed {
                        usage: None,
                        metrics: vec![],
                    });
                    let turn = turn.into();
                    sender.send(Event { turn, what }).await.unwrap();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok(!text.contains("not now"))
            })
        }

        fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
            Box::pin(async move {
                let text = self.1.lock().unwrap().clone();
                let refused = Err(ProviderError("refused".into()));
                match &*text {
                    "deaf" => return Ok(()),
                    "stubborn" => return refused,
                    _ => {}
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
                if text == "last" {
                    self.0.lock().unwrap().take();
                }
                if text == "late" { refused } else { Ok(()) }
            })
        }

        fn answer<'a>(
            &'a self,
            request: &'a str,
            answer: &'a Answer,
        ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
            Box::pin(async move {
                if request != "fine" {
                    return Err(ProviderError("refused".into()));
                }
                let sender = self.0.lock().unwrap().clone().unwrap();
                let what = What::Answered {
                    request: request.into(),
                    answer: answer.clone(),
                };
                let turn = String::new();
                sender.send(Event { turn, what }).await.unwrap();
                Ok(None)
            })
        }

        /// Refuses the mode "no", and says every option that it gets as a fact.
        fn change<'a>(
            &'a self,
            change: &'a Change,
        ) -> BoxFuture<'a, Result<Changed, ProviderError>> {
            Box::pin(async move {
                Ok(match change {
                    Change::Mode(mode) if mode == "no" => {
                        return Err(ProviderError("refused".into()));
                    }
                    Change::Thinking(_) => Changed {
                        besides: vec![Change::Thinking(Some("high".into()))],
                        notice: Some("later"),
                        ..Changed::default()
                    },
                    Change::Options(options) => Changed {
                        facts: options.clone(),
                        ..Changed::default()
                    },
                    _ => Changed::default(),
                })
            })
        }
    }

    /// Agents in a folder of their own, which goes away with them.
    struct Test(Arc<Agents>, TestFolder);

    impl std::ops::Deref for Test {
        type Target = Agents;
        fn deref(&self) -> &Agents {
            &self.0
        }
    }

    async fn load(folder: &TestFolder) -> Agents {
        let fake: Arc<dyn Provider> = Arc::new(Fake::default());
        let off = Arc::new(Fake { disabled: true });
        let storage = Storage::open(&folder.0).unwrap();
        let known = Known::new(IndexMap::from([
            ("fake".to_owned(), fake),
            ("off".to_owned(), off),
        ]));
        let catalogs = Catalogs::new(known, "/".into(), Arc::default());
        Agents::load(Arc::new(catalogs), storage, Arc::default())
            .await
            .unwrap()
    }

    async fn agents() -> Test {
        let folder = TestFolder::new();
        Test(Arc::new(load(&folder).await), folder)
    }

    impl Test {
        async fn restart(self) -> Self {
            let Self(agents, folder) = self;
            agents.close().await;
            drop(agents);
            Self(Arc::new(load(&folder).await), folder)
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
    async fn an_agent_that_comes_too_late_for_the_daemon_is_there_after_the_restart() {
        let agents = agents().await;
        agents.refuse_new();
        let late = create(&agents, "k", "fake").await;
        assert!(matches!(late, Err(AgentError::Closing)));
        assert!(!agents.exists("k").await);
        let agents = agents.restart().await;
        assert!(agents.exists("k").await);
    }

    #[tokio::test]
    async fn a_finished_agent_calls_the_user_unless_another_agent_waits_for_it() {
        let agents = agents().await;
        let (sender, notices) = std::sync::mpsc::channel();
        agents.updates.listen(move |update| {
            if let Update::Notice(notice) = &**update {
                sender.send(notice.clone()).unwrap();
            }
            true
        });
        let parent = json!({ "paseo.parent-agent-id": "p" });
        for (id, labels) in [("helper", parent), ("own", json!({}))] {
            let plan = Plan {
                id: id.into(),
                provider: "fake".into(),
                cwd: "/".into(),
                workspace_id: Some("w".into()),
                labels: serde_json::from_value(labels).unwrap(),
                ..Plan::default()
            };
            agents.create(plan).await.unwrap();
            agents.send(id, "**hi**", None, When::Now).await.unwrap();
            agents.finish(id, None).await.unwrap();
        }
        let notice = notices.try_recv().unwrap();
        assert_eq!((&*notice.agent, &*notice.workspace), ("own", "w"));
        assert_eq!(
            (notice.reason, &*notice.text),
            (paseo_core::agents::Reason::Finished, "hi")
        );
        assert!(notices.try_recv().is_err());
    }

    #[tokio::test]
    async fn clients_hear_nothing_of_what_a_tool_policy_answers() {
        let agents = agents().await;
        let (sender, news) = std::sync::mpsc::channel();
        agents.updates.listen(move |update| {
            if let Update::Stream(stream) = &**update
                && let crate::updates::News::Asked(request) = &stream.news
            {
                sender.send(request.id.clone()).unwrap();
            }
            true
        });
        let policy = json!({ "preapproved": [], "unmatched": "deny" });
        let parent = json!({ "paseo.parent-agent-id": "k" });
        for (id, policy, labels) in [("k", policy, json!({})), ("helper", json!(null), parent)] {
            let plan = Plan {
                id: id.into(),
                provider: "fake".into(),
                cwd: "/".into(),
                labels: serde_json::from_value(labels).unwrap(),
                config: Config {
                    tool_policy: serde_json::from_value(policy).unwrap(),
                    ..Config::default()
                },
                ..Plan::default()
            };
            agents.create(plan).await.unwrap();
            agents.send(id, "ask", None, When::Now).await.unwrap();
            let agent = agents.finish(id, None).await.unwrap().agent;
            // The provider did not take the answer to the second one, so the user decides.
            let open: Vec<_> = agent.requests().iter().map(|one| &*one.id).collect();
            assert_eq!(open, ["broken"]);
            assert_eq!(news.try_iter().collect::<Vec<_>>(), ["broken"]);
        }
    }

    #[tokio::test]
    async fn what_a_provider_would_ignore_is_refused() {
        let agents = agents().await;
        let refused = async |config: Value| {
            let policy = json!({ "preapproved": [config["approved"]] });
            let plan = Plan {
                id: "k".into(),
                provider: "fake".into(),
                cwd: std::env::temp_dir().to_string_lossy().into_owned(),
                config: Config {
                    instructions: config["instructions"].as_str().map(str::to_owned),
                    tool_servers: serde_json::from_value(config["servers"].clone())
                        .unwrap_or_default(),
                    tool_policy: serde_json::from_value(policy).ok(),
                    ..Config::default()
                },
                ..Plan::default()
            };
            agents.create(plan).await.unwrap_err().to_string()
        };
        let servers = json!({ "hub": { "type": "http", "url": "https://hub.example" } });
        assert_eq!(
            refused(json!({ "servers": servers })).await,
            "Provider 'fake' does not support MCP servers"
        );
        assert_eq!(
            refused(json!({ "instructions": "be brief" })).await,
            "This daemon cannot give an agent of 'fake' instructions yet"
        );
        let approved = json!({ "kind": "mcp", "server": "other", "tool": "read" });
        assert_eq!(
            refused(json!({ "servers": servers, "approved": approved })).await,
            "toolPolicy preapproval 'other.read' requires MCP server 'other' in the same agent request"
        );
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
            .read("k", Part::Latest, None, 0, false, true)
            .await
            .unwrap();

        let agents = agents.restart().await;
        let closed = agents.get("k").await.unwrap();
        assert_eq!(closed.status(), Status::Closed);
        assert_eq!(closed.attention(), before.agent.attention());
        let after = agents
            .read("k", Part::Latest, None, 0, false, true)
            .await
            .unwrap();
        assert_eq!(
            (after.page.epoch, after.page.entries),
            (before.page.epoch, before.page.entries)
        );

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
    async fn a_change_is_for_the_provider_in_mind_and_outlives_a_restart() {
        let agents = agents().await;
        let before = create(&agents, "k", "fake").await.unwrap();
        let mode = |mode: &str| Change::Mode(mode.into());
        let wrong = agents.change("k", mode("plan"), Some("other")).await;
        assert_eq!(
            wrong.unwrap_err().to_string(),
            "Cannot update settings for provider 'other' because agent k is now using 'fake'"
        );
        let missing = agents.change("x", mode("plan"), None).await;
        assert!(matches!(missing, Err(AgentError::NotFound(_))));
        assert!(agents.change("k", mode("no"), None).await.is_err());
        assert_eq!(agents.get("k").await.unwrap(), before);

        let quiet = agents.change("k", mode("plan"), Some("fake")).await;
        assert_eq!(quiet.unwrap(), None);
        let level = Change::Thinking(Some("most".into()));
        let notice = agents.change("k", level, None).await.unwrap();
        assert_eq!(notice, Some("later"));

        let agent = agents.restart().await.get("k").await.unwrap();
        assert_eq!(agent.config.mode.as_deref(), Some("plan"));
        assert_eq!(agent.config.thinking.as_deref(), Some("high"));
        assert!(agent.updated_at > before.updated_at);
    }

    #[tokio::test]
    async fn an_option_that_is_taken_away_leaves_the_users_usual_one() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        let options = |value: Value| Change::Options(value.as_object().cloned().unwrap());
        let change = options(json!({ "usual": 2, "own": 3 }));
        agents.change("k", change, None).await.unwrap();
        let agent = agents.get("k").await.unwrap();
        assert_eq!(Value::from(agent.options), json!({ "usual": 2, "own": 3 }));

        let change = options(json!({ "usual": null, "own": null }));
        agents.change("k", change, None).await.unwrap();
        let agent = agents.get("k").await.unwrap();
        assert_eq!(Value::from(agent.options), json!({ "usual": 1 }));
        assert_eq!(agent.config.provider_options, None);
        let given = Value::from(agent.session.facts);
        assert_eq!(given, json!({ "usual": 1, "own": null }));
    }

    #[test]
    fn a_later_change_always_has_a_later_time() {
        let next = now_after("2999-12-31T23:59:59.999Z");
        assert_eq!(next, "3000-01-01T00:00:00.000Z");
    }

    #[tokio::test]
    async fn a_provider_can_begin_a_turn_by_itself() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "own", None, When::Instead).await.unwrap();
        let metrics = vec![Metric::new("Cost", "$1")];
        while agents.get("k").await.unwrap().metrics != metrics {
            tokio::task::yield_now().await;
        }
        let agent = agents.get("k").await.unwrap();
        assert_eq!(agent.status(), Status::Idle);
        assert_eq!(agent.last_turn(), Some("own-turn"));
        assert_eq!(agent.session.mode.as_deref(), Some("plan"));

        let agent = agents.restart().await.get("k").await.unwrap();
        assert_eq!(agent.session.mode.as_deref(), Some("plan"));
        assert_eq!(agent.metrics, metrics);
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
                .read(&id, Part::Latest, None, 0, false, true)
                .await
                .unwrap()
                .page
                .entries
                .len(),
            2
        );
        let changed = agents.send(&id, "other", Some("m1"), When::Instead).await;
        assert!(matches!(changed, Err(AgentError::KeyConflict)));
    }

    #[tokio::test]
    async fn a_waiting_message_with_a_picture_can_be_sent_again() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "work", None, When::Instead).await.unwrap();
        let waiting = async || {
            let words = Words {
                text: "look".into(),
                pictures: vec![("image/png".into(), "aW1hZ2U=".into())],
                attached: vec![],
            };
            agents.send("k", words, Some("m"), When::Next).await
        };
        let first = waiting().await.unwrap();
        assert!(first.is_some());
        assert_eq!(waiting().await.unwrap(), first);
        assert_eq!(agents.storage.waiting.all().unwrap().len(), 1);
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
            .read(&id, Part::After(1), Some("old"), 0, false, true)
            .await
            .unwrap();
        assert!(old.page.stale && old.page.entries.len() == 2);
        let ahead = agents
            .read(&id, Part::After(9), None, 0, false, true)
            .await
            .unwrap();
        assert!(ahead.page.gap && ahead.page.entries.len() == 2);
        let next = agents
            .read(&id, Part::After(1), Some(&old.page.epoch), 0, false, true)
            .await
            .unwrap();
        assert!(!next.page.stale && !next.page.gap && next.page.entries.len() == 1);
    }

    async fn texts(agents: &Agents, id: &str) -> Vec<String> {
        let reading = agents
            .read(id, Part::Latest, None, 0, false, true)
            .await
            .unwrap();
        let text = |entry: Entry| match entry.item {
            Item::UserMessage { text, .. } => format!("> {text}"),
            Item::AssistantMessage { text, .. } => text,
            Item::ToolCall(call) => {
                format!(
                    "@ {}",
                    call.agent_message.unwrap()["text"].as_str().unwrap()
                )
            }
            other => panic!("unexpected {other:?}"),
        };
        reading.page.entries.into_iter().map(text).collect()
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
        // The provider gets a mark after each, because it gets them in one message.
        let both = "a\n\n<paseo-message kind=\"user-message\" message-id=\"a\" length=\"1\"/>\n\n\
                    b\n\n<paseo-message kind=\"user-message\" message-id=\"b\" length=\"1\"/>";
        let want = ["> work", "> c", "c", "> a", "> b", both];
        assert_eq!(texts(&agents, &id).await, want);
    }

    /// The letters in the conversation, once there are so many.
    async fn letters(agents: &Agents, id: &str, count: usize) -> Vec<String> {
        for _ in 0..600 {
            let reading = agents
                .read(id, Part::Latest, None, 0, false, true)
                .await
                .unwrap();
            let calls = reading
                .page
                .entries
                .into_iter()
                .filter_map(|row| match row.item {
                    Item::ToolCall(call) => Some(call),
                    _ => None,
                });
            let texts: Vec<_> = calls
                .map(|call| serde_json::to_value(call).unwrap().to_string())
                .collect();
            if texts.len() >= count {
                agents.finish(id, None).await.unwrap();
                return texts;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{id} did not get {count} letters");
    }

    #[tokio::test]
    async fn an_agent_hears_of_the_agents_that_it_follows() {
        let mut test = agents().await;
        let mut followers = test.0.tell_followers("here".into()).await.unwrap();
        for id in ["lead", "worker", "helper"] {
            create(&test, id, "fake").await.unwrap();
        }
        for followed in ["worker", "helper"] {
            let follow = Follow {
                follower: "lead".into(),
                followed: followed.into(),
                ..Follow::default()
            };
            followers.follow(follow).await.unwrap().unwrap();
        }
        test.send("worker", "hello", None, When::Now).await.unwrap();
        let got = letters(&test, "lead", 1).await;
        assert!(
            got[0].contains("Agent worker") && got[0].contains("hello"),
            "{got:?}"
        );
        let told = || async { followers.call(|_| ()).await.unwrap() };
        while test
            .storage
            .subscriptions
            .all()
            .unwrap()
            .iter()
            .all(|one| one.last.is_none())
        {
            told().await;
        }
        // While it follows others and they work, it is not finished.
        test.send("worker", "work", None, When::Now).await.unwrap();
        while test.get("lead").await.unwrap().waits_for() == 0 {
            told().await;
        }

        // The end of the daemon is no news, and nothing comes twice after it.
        followers.stop();
        test = test.restart().await;
        followers = test.0.tell_followers("here".into()).await.unwrap();
        test.send("helper", "work", None, When::Now).await.unwrap();
        let sender = Sender::Agent(letters::From {
            agent: "lead".into(),
            server: None,
            title: None,
        });
        let next = test.send_from("helper", "too late", Some(sender), None, When::Next);
        assert!(next.await.unwrap().is_some());
        test.archive("helper").await.unwrap();
        let got = letters(&test, "lead", 2).await;
        // One notice, about the message that was lost with the agent.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(letters(&test, "lead", 2).await, got);
        assert!(
            got[1].contains("Agent helper (work) was archived before your queued"),
            "{got:?}"
        );
        let left = test.storage.subscriptions.all().unwrap();
        assert_eq!(left.len(), 1, "{left:?}");

        test.archive("lead").await.unwrap();
        followers.call(|_| ()).await.unwrap();
        followers.call(|_| ()).await.unwrap();
        assert!(test.storage.subscriptions.all().unwrap().is_empty());
        assert!(test.get("lead").await.unwrap().archived_at.is_some());
    }

    #[tokio::test]
    async fn a_quick_answer_comes_after_the_message_that_joined() {
        let agents = agents().await;
        let id = create(&agents, "q", "fake").await.unwrap().id;
        agents.send(&id, "work", None, When::Now).await.unwrap();
        agents.send(&id, "quick", None, When::Now).await.unwrap();
        let limit = Some(Duration::from_secs(5));
        let finish = agents.finish(&id, limit).await.unwrap();
        assert!(!finish.timed_out);
        let all: String = (0..200).map(|number| format!("{number} ")).collect();
        assert_eq!(texts(&agents, &id).await, ["> work", "> quick", &*all]);
    }

    #[tokio::test]
    async fn a_message_keeps_its_sender_while_it_waits() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        let sender = Sender::Agent(letters::From {
            agent: "other".into(),
            server: None,
            title: Some("Lead".into()),
        });
        let waiting = |id: &str, text: &str, sender| WaitingMessage {
            target: None,
            id: id.into(),
            text: text.into(),
            attached: vec![],
            sender,
            fingerprint: None,
            haste: None,
            mode: None,
            held: false,
            brings_back: true,
            interrupted: false,
        };
        for message in [
            waiting("1", "hello", Some(sender.clone())),
            waiting("2", "/status", None),
            waiting("3", "/not a command", Some(sender.clone())),
        ] {
            agents
                .storage
                .waiting
                .add(&id, &message, None, "now")
                .unwrap();
        }
        let listed = agents.waiting(&id).await.unwrap();
        assert_eq!(listed[0].sender, Some(sender));

        let agents = agents.restart().await;
        while !agents.waiting(&id).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        agents.finish(&id, None).await.unwrap();
        let reading = agents.read(&id, Part::Latest, None, 0, false, true).await;
        let rows: Vec<_> = reading.unwrap().page.entries.into_iter().collect();
        let rows = rows.iter().map(|row| match &row.item {
            Item::ToolCall(call) => {
                let from = call.agent_message.as_ref().unwrap();
                format!(
                    "{} {} {}",
                    from["sender"]["title"], call.call_id, from["text"]
                )
            }
            // The provider here answers with what it got.
            Item::AssistantMessage { text, .. } => text.lines().next().unwrap().into(),
            Item::UserMessage { text, .. } => format!("> {text}"),
            other => panic!("unexpected {other:?}"),
        });
        // The user's command goes alone. An agent cannot send one.
        assert_eq!(
            rows.collect::<Vec<_>>(),
            [
                "\"Lead\" paseo-agent-message:1 \"hello\"",
                "hello",
                "> /status",
                "/status",
                "\"Lead\" paseo-agent-message:3 \"/not a command\"",
                "/not a command",
            ]
        );
    }

    /// Sends a message of another agent. Returns how it gets past the end of the turn.
    async fn told(agents: &Agents, id: &str, text: &str, when: When) -> Option<Haste> {
        let sender = Some(agents.sender("other").await);
        let sent = agents.send_from(id, text, sender, None, when).await;
        sent.unwrap().unwrap().haste
    }

    #[tokio::test(start_paused = true)]
    async fn messages_from_agents_wait_for_each_other() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        assert_eq!(told(&agents, &id, "one", When::Next).await, None);
        let begin = tokio::time::Instant::now();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(told(&agents, &id, "two", When::Next).await, None);
        assert_eq!(agents.waiting(&id).await.unwrap().len(), 2);
        agents.finish(&id, None).await.unwrap();
        let took = begin.elapsed().as_millis();
        assert!((3000..3500).contains(&took), "{took}");
        let rows = texts(&agents, &id).await;
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows[2].contains("one") && rows[2].contains("two"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_message_from_an_agent_joins_a_turn_or_replaces_it() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "work", None, When::Now).await.unwrap();
        let joined = told(&agents, &id, "also", When::Now).await;
        assert_eq!(joined, Some(Haste::Join));
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(agents.waiting(&id).await.unwrap().is_empty());
        assert!(agents.get(&id).await.unwrap().turn().is_some());

        let replaces = told(&agents, &id, "instead", When::Instead).await;
        assert_eq!(replaces, Some(Haste::Replace));
        agents.finish(&id, None).await.unwrap();
        let rows = texts(&agents, &id).await;
        assert!(rows.last().unwrap().contains("instead"), "{rows:?}");
    }

    #[tokio::test]
    async fn a_waiting_message_can_be_taken_back_or_hurried() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "work", None, When::Now).await.unwrap();
        for text in ["a", "b", "not now", "d"] {
            let sent = agents.send(&id, text, Some(text), When::Next).await;
            assert!(sent.unwrap().is_some());
        }
        let back = agents.withdraw(&id, "b").await.unwrap().unwrap();
        assert_eq!((&*back.text, back.leaving), ("b", false));
        let gone = agents.withdraw(&id, "b").await.unwrap();
        assert_eq!(gone, Err(NotWaiting::Unknown));
        let gone = agents.hurry(&id, "b", When::Now).await.unwrap();
        assert_eq!(gone, Err(NotWaiting::Unknown));

        // Both go together. The turn does not take them, so they replace it.
        let given = agents.hurry(&id, "not now", When::Now).await.unwrap();
        assert_eq!(given.unwrap(), ["a", "not now"]);
        agents.finish(&id, None).await.unwrap();
        let mut rows = texts(&agents, &id).await;
        let both = rows.remove(3);
        assert!(both.starts_with("a\n\n<") && both.contains("\n\nnot now\n\n<"));
        assert_eq!(rows, ["> work", "> a", "> not now", "> d", "d"]);
    }

    #[tokio::test]
    async fn a_provider_that_is_switched_off_gets_no_agent() {
        let agents = agents().await;
        let refused = create(&agents, "k", "off").await;
        assert!(matches!(refused, Err(AgentError::Disabled(_))));
        let found = agents.earlier(None, None, None, 9, |_| true).await;
        assert!(
            found
                .sessions
                .iter()
                .all(|(provider, _)| provider == "fake")
        );
    }

    #[tokio::test]
    async fn new_settings_count_for_agents_that_are_already_there() {
        let agents = agents().await;
        create(&agents, "a", "fake").await.unwrap();
        let replace = async |known: Providers| {
            let made = Ok::<_, AgentError>(Known::new(known));
            agents.replace_providers(|| made).await.unwrap();
        };
        let fake = |disabled| -> Arc<dyn Provider> { Arc::new(Fake { disabled }) };
        let missing = async || {
            agents
                .find("a")
                .await
                .unwrap()
                .state
                .lock()
                .await
                .agent
                .provider_missing
        };

        // Its conversation is open, so it goes on, also without a provider that could open it again.
        for known in [
            Providers::new(),
            IndexMap::from([("fake".into(), fake(true))]),
        ] {
            replace(known).await;
            assert!(!missing().await);
            agents.send("a", "hi", None, When::Next).await.unwrap();
            agents.finish("a", None).await.unwrap();
            let error = agents.refresh("a").await.unwrap_err();
            assert!(matches!(error, AgentError::NoClient(_)), "{error}");
            let error = create(&agents, "b", "fake").await.unwrap_err();
            let refused = matches!(error, AgentError::NoProvider(_) | AgentError::Disabled(_));
            assert!(refused, "{error}");
        }

        agents.archive("a").await.unwrap();
        replace(Providers::new()).await;
        assert!(missing().await);
        replace(IndexMap::from([("fake".into(), fake(false))])).await;
        assert!(!missing().await);
        agents.refresh("a").await.unwrap();
    }

    #[tokio::test]
    async fn an_earlier_conversation_becomes_an_agent_once() {
        let agents = agents().await;
        let import = agents.read_past("fake", "2", "/").await.unwrap();
        assert_eq!(import.title.as_deref(), Some("hello"));
        let plan = Plan {
            id: "k".into(),
            cwd: "/".into(),
            ..Plan::default()
        };
        let (agent, rows) = agents.import(import, plan).await.unwrap();
        assert_eq!((&*agent.session.id, rows), ("2", 2));
        agents.send("k", "more", None, When::Now).await.unwrap();
        agents.finish("k", None).await.unwrap();
        let want = ["> hello\nthere", "hi", "> more", "more"];
        assert_eq!(texts(&agents, "k").await, want);
        let again = agents.read_past("fake", "2", "/").await.err();
        assert!(matches!(again, Some(AgentError::AlreadyImported(_))));

        let list = async |query| {
            let found = agents.earlier(None, None, query, 2, |_| true).await;
            let ids = found.sessions.into_iter().map(|(_, session)| session.id);
            (ids.collect::<Vec<_>>(), found.imported)
        };
        assert_eq!(list(None).await, (vec!["3".into(), "1".into()], 1));
        assert_eq!(list(Some("number 1")).await, (vec!["1".into()], 0));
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
        assert!(!agents.has_work(&id).await.unwrap());
        let (sender, mut ends) = mpsc::unbounded_channel();
        agents.updates.listen(move |update| {
            if let Update::Stream(stream) = &**update
                && let crate::updates::News::Ended { next_turn, .. } = &stream.news
            {
                sender.send(*next_turn).unwrap();
            }
            true
        });
        agents.send(&id, "go", None, When::Instead).await.unwrap();
        agents.finish(&id, None).await.unwrap();
        let want = ["> work", "> go", "go", "> later", "later"];
        assert_eq!(texts(&agents, &id).await, want);
        // Who follows the agent has to see that it is not done after the first one.
        assert_eq!(
            [ends.recv().await, ends.recv().await],
            [Some(true), Some(false)]
        );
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

    #[tokio::test]
    async fn a_message_right_after_the_end_of_a_conversation_opens_it_again() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "last", None, When::Instead).await.unwrap();
        // This stops the turn first, and the provider ends the conversation with it.
        agents.send(&id, "hi", None, When::Instead).await.unwrap();
        let agent = agents.finish(&id, None).await.unwrap().agent;
        assert_eq!(failure(&agent), None);
        assert_eq!(texts(&agents, &id).await, ["> last", "> hi", "hi"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_provider_that_ignores_a_stop_does_not_keep_the_agent_busy() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "deaf", None, When::Instead).await.unwrap();
        agents.cancel(&id).await.unwrap();
        assert!(agents.get(&id).await.unwrap().turn().is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_that_the_provider_does_not_stop_goes_on() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents
            .send(&id, "stubborn", None, When::Instead)
            .await
            .unwrap();
        let why = |refused: Result<_, AgentError>| refused.map(drop).unwrap_err().to_string();
        let cannot = |action| {
            format!(
                "Cannot {action} agent k because its active run cancellation was not acknowledged"
            )
        };
        assert_eq!(why(agents.cancel(&id).await.map(|()| None)), cannot("stop"));
        let replaced = agents.send(&id, "go", None, When::Instead).await;
        assert_eq!(why(replaced), cannot("replace"));
        assert_eq!(
            why(agents.refresh(&id).await.map(|_| None)),
            cannot("reload")
        );
        assert!(agents.get(&id).await.unwrap().turn().is_some());
        assert_eq!(texts(&agents, &id).await, ["> stubborn"]);
    }

    #[tokio::test(start_paused = true)]
    async fn nobody_waits_forever_for_a_turn_to_begin() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        let sent = agents.send(&id, "slow", None, When::Instead).await;
        let why = "fake run did not start within 120 seconds (phase: run start)";
        assert_eq!(sent.unwrap_err().to_string(), why);
        // The provider takes the message after all.
        assert!(agents.get(&id).await.unwrap().turn().is_some());
        let agent = agents.finish(&id, None).await.unwrap().agent;
        assert_eq!(failure(&agent), None);
        assert_eq!(texts(&agents, &id).await, ["> slow", "slow"]);
    }

    #[tokio::test]
    async fn a_turn_that_ended_after_all_counts_as_stopped() {
        let agents = agents().await;
        let id = create(&agents, "k", "fake").await.unwrap().id;
        agents.send(&id, "late", None, When::Instead).await.unwrap();
        agents.cancel(&id).await.unwrap();
        assert!(agents.get(&id).await.unwrap().turn().is_none());
    }

    async fn helper(agents: &Agents, id: &str, workspace: &str, parent: &str) {
        let labels = json!({ "paseo.parent-agent-id": parent });
        let plan = Plan {
            id: id.into(),
            provider: "fake".into(),
            cwd: "/".into(),
            workspace_id: Some(workspace.into()),
            labels: labels.as_object().cloned().unwrap(),
            ..Plan::default()
        };
        agents.create(plan).await.unwrap();
    }

    #[tokio::test]
    async fn an_archived_agent_stops_and_takes_its_helpers_along() {
        let agents = agents().await;
        helper(&agents, "top", "w", "").await;
        helper(&agents, "helper", "w", "top").await;
        helper(&agents, "its-helper", "w", "helper").await;
        helper(&agents, "elsewhere", "v", "top").await;
        agents
            .send("top", "work", None, When::Instead)
            .await
            .unwrap();
        agents.send("top", "later", None, When::Next).await.unwrap();

        let at = agents.archive("top").await.unwrap();
        assert_eq!(agents.archive("top").await.unwrap(), at);
        let agents = agents.restart().await;
        for id in ["top", "helper", "its-helper"] {
            let agent = agents.get(id).await.unwrap();
            assert_eq!(agent.archived_at.as_ref(), Some(&at), "{id}");
            assert_eq!((agent.status(), agent.turn()), (Status::Closed, None));
        }
        assert!(agents.waiting("top").await.unwrap().is_empty());
        let left = agents.all(false).await;
        assert_eq!((left.len(), &*left[0].id), (1, "elsewhere"));
        assert_eq!(left[0].parent(), None);

        let nobody = agents.archive("nobody").await.unwrap_err();
        assert_eq!(nobody.to_string(), "archiveAgent: agentId must be a UUID");
    }

    #[tokio::test]
    async fn a_message_brings_an_archived_agent_back_if_its_provider_can_open_it() {
        let agents = agents().await;
        let first = create(&agents, "k", "fake").await.unwrap();
        agents.archive("k").await.unwrap();
        agents.send("k", "hi", None, When::Next).await.unwrap();
        while texts(&agents, "k").await.len() < 2 {
            tokio::task::yield_now().await;
        }
        let agent = agents.get("k").await.unwrap();
        assert_eq!(agent.archived_at, None);
        assert_eq!(agent.session.id, first.session.id);

        let at = agents.archive("k").await.unwrap();
        let live = agents.find("k").await.unwrap();
        live.state.lock().await.agent.cwd = "/missing".into();
        assert!(agents.send("k", "hi", None, When::Now).await.is_err());
        let agent = agents.get("k").await.unwrap();
        assert_eq!(agent.archived_at, Some(at));

        agents.unarchive("k").await.unwrap();
        assert_eq!(agents.restart().await.all(false).await.len(), 1);
    }

    #[tokio::test]
    async fn the_conversation_of_an_archived_agent_is_only_in_memory_until_everything_is_saved() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "hi", None, When::Instead).await.unwrap();
        agents.finish("k", None).await.unwrap();
        let before = texts(&agents, "k").await;
        let live = agents.find("k").await.unwrap();
        assert!(live.state.lock().await.is_read());

        agents.archive("k").await.unwrap();
        assert!(!live.state.lock().await.is_read());
        assert_eq!(texts(&agents, "k").await, before);
        assert!(!live.state.lock().await.is_read(), "somebody only read it");
    }

    #[tokio::test]
    async fn the_conversation_of_an_archived_agent_stays_in_memory_if_the_disk_refuses_it() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        let database = rusqlite::Connection::open(agents.1.0.join("paseo.db")).unwrap();
        for change in ["INSERT", "UPDATE"] {
            let refuse = format!(
                "CREATE TRIGGER refuse_{change} BEFORE {change} ON timeline_rows \
                 BEGIN SELECT RAISE(ABORT, 'refused'); END"
            );
            database.execute_batch(&refuse).unwrap();
        }
        agents.send("k", "hi", None, When::Instead).await.unwrap();
        agents.finish("k", None).await.unwrap();
        let before = texts(&agents, "k").await;
        assert!(!before.is_empty());

        agents.archive("k").await.unwrap();
        for _ in 0..2 {
            assert_eq!(texts(&agents, "k").await, before);
        }
    }

    #[tokio::test]
    async fn an_agent_that_is_opened_anew_keeps_its_conversation() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "hi", None, When::Instead).await.unwrap();
        agents.finish("k", None).await.unwrap();
        agents.archive("k").await.unwrap();
        for _ in 0..2 {
            // The provider's own copy does not have the message that is here.
            let refreshed = agents.refresh("k").await.unwrap();
            assert_eq!((refreshed.rows, refreshed.diverged), (2, true));
        }
        agents.send("k", "more", None, When::Now).await.unwrap();
        agents.finish("k", None).await.unwrap();
        assert_eq!(texts(&agents, "k").await, ["> hi", "hi", "> more", "more"]);
        assert_eq!(agents.get("k").await.unwrap().archived_at, None);
    }

    #[tokio::test]
    async fn a_deleted_agent_leaves_nothing() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "work", None, When::Now).await.unwrap();
        agents.send("k", "later", None, When::Next).await.unwrap();
        for _ in 0..2 {
            agents.delete("k").await.unwrap();
        }
        assert!(agents.get("k").await.is_err());
        let agents = agents.restart().await;
        assert_eq!(agents.all(true).await.len(), 0);
        assert!(agents.storage.waiting.all().unwrap().is_empty());
        // The same id begins with nothing.
        create(&agents, "k", "fake").await.unwrap();
        assert!(texts(&agents, "k").await.is_empty());
    }

    #[tokio::test]
    async fn an_agent_is_renamed_and_labelled() {
        let agents = agents().await;
        let before = create(&agents, "k", "fake").await.unwrap();
        let labels = json!({ "area": "docs" });
        let labels = labels.as_object().unwrap();
        agents.describe("k", Some("New"), labels).await.unwrap();
        // Only what is on the disk counts, also without an orderly end.
        let saved = Storage::open(&agents.1.0).unwrap().records.load().unwrap();
        assert_eq!(saved[0].title.as_deref(), Some("New"));
        let agents = agents.restart().await;
        let after = agents.get("k").await.unwrap();
        assert_eq!(after.title.as_deref(), Some("New"));
        assert_eq!(&after.labels, labels);
        assert!(after.updated_at > before.updated_at);
        assert_eq!(agents.named("New").await.unwrap(), "k");
    }

    #[tokio::test]
    async fn importing_the_conversation_of_an_archived_agent_brings_it_back() {
        let agents = agents().await;
        helper(&agents, "k", "w", "gone").await;
        agents.send("k", "hi", None, When::Now).await.unwrap();
        agents.finish("k", None).await.unwrap();
        let session = agents.get("k").await.unwrap().session.id;
        agents.archive("k").await.unwrap();
        let other = agents.read_past("fake", &session, "/tmp").await.err();
        assert!(matches!(other, Some(AgentError::OtherFolder(_))));

        let import = agents.read_past("fake", &session, "/").await.unwrap();
        let plan = Plan {
            workspace_id: Some("v".into()),
            ..Plan::default()
        };
        let (agent, rows) = agents.import(import, plan).await.unwrap();
        assert_eq!((&*agent.id, rows), ("k", 2));
        assert_eq!(agent.workspace_id.as_deref(), Some("v"));
        assert_eq!((agent.parent(), &agent.archived_at), (None, &None));
    }

    #[tokio::test]
    async fn an_interrupted_agent_goes_on_once_and_before_what_waits() {
        for (chosen, workspace, expected) in [
            (Some("go on\n"), "w", vec!["go on\n", "next"]),
            (Some("go on\n"), "archived", vec!["next"]),
            (None, "w", vec!["next"]),
        ] {
            let agents = agents().await;
            let plan = Plan {
                id: "k".into(),
                provider: "fake".into(),
                cwd: "/".into(),
                workspace_id: Some(workspace.into()),
                ..Plan::default()
            };
            agents.create(plan).await.unwrap();
            create(&agents, "idle", "fake").await.unwrap();
            agents.send("k", "work", None, When::Now).await.unwrap();
            agents.send("k", "next", None, When::Next).await.unwrap();
            agents.note_interrupted().await;

            let agents = agents.restart().await;
            assert!(agents.get("k").await.unwrap().interrupted);
            let workspaces = ["w".to_owned()].into();
            agents.go_on(chosen, &workspaces).await;
            let written = async || {
                let read = agents.read("k", Part::Latest, None, 0, false, true).await;
                let rows = read.unwrap().page.entries.into_iter();
                let users = rows.filter_map(|entry| match entry.item {
                    Item::UserMessage { text, .. } => Some(text),
                    _ => None,
                });
                users.skip(1).collect::<Vec<_>>()
            };
            let done = async {
                while written().await.len() < expected.len() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(5), done)
                .await
                .unwrap();
            assert_eq!(written().await, expected);
            agents.finish("k", None).await.unwrap();
            assert_eq!(agents.get("idle").await.unwrap().status(), Status::Closed);

            // It goes on once, not after every start.
            let agents = agents.restart().await;
            assert!(!agents.get("k").await.unwrap().interrupted);
        }
    }

    #[tokio::test]
    async fn rows_go_out_before_what_came_after_them() {
        let agents = agents().await;
        let (sender, rows) = std::sync::mpsc::channel();
        agents.updates.listen(move |update| {
            if let Update::Stream(stream) = &**update
                && let crate::updates::News::Row { item, .. } = &stream.news
                && let Item::AssistantMessage { text, .. } = item
            {
                sender.send(text.clone()).unwrap();
            }
            true
        });
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "used", None, When::Now).await.unwrap();
        agents.finish("k", None).await.unwrap();
        assert_eq!(rows.try_iter().collect::<Vec<_>>(), ["used"; 3]);
    }

    #[tokio::test]
    async fn helpers_are_kept_put_away_and_stopped_with_the_conversation() {
        let agents = agents().await;
        create(&agents, "k", "fake").await.unwrap();
        agents.send("k", "help", None, When::Instead).await.unwrap();
        agents.finish("k", None).await.unwrap();
        // Sorted, because both can start in the same millisecond.
        let ids = async |agents: &Agents, archived_too| -> Vec<_> {
            let found = agents.subagents("k", archived_too).await.unwrap();
            let shown = |one: Subagent| format!("{} {:?}", one.id, one.status);
            let mut found: Vec<_> = found.into_iter().map(shown).collect();
            found.sort();
            found
        };
        assert_eq!(
            ids(&agents, false).await,
            ["busy Running", "done Completed"]
        );
        assert!(
            agents
                .get("k")
                .await
                .unwrap()
                .subagents_work_since
                .is_some()
        );
        let said = agents.read_subagent("k", "done", Part::Latest, None, 0);
        let said = said.await.unwrap().page;
        assert_eq!(said.entries.len(), 1);
        assert_eq!(said.entries[0].item.streamed_text(), Some("helphelp"));
        let all = Selection::default();
        let archived = agents.archive_subagents("k", &all).await.unwrap();
        assert_eq!(
            (archived.changed.len(), &*archived.skipped),
            (1, &["busy".to_owned()][..])
        );

        let agents = agents.restart().await;
        assert_eq!(ids(&agents, false).await, ["busy Canceled"]);
        assert!(
            agents
                .get("k")
                .await
                .unwrap()
                .subagents_work_since
                .is_none()
        );
        let away = agents.read_subagent("k", "done", Part::Latest, None, 0);
        assert!(away.await.unwrap().about.archived_at.is_some());
        agents
            .send("k", "again", None, When::Instead)
            .await
            .unwrap();
        agents.finish("k", None).await.unwrap();
        assert_eq!(ids(&agents, false).await, ["busy Canceled", "done Running"]);
        let missing = agents.read_subagent("k", "other", Part::Latest, None, 0);
        assert!(matches!(missing.await, Err(AgentError::NoSubagent)));
    }
}
