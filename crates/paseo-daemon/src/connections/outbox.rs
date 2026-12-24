//! The one queue of messages to a client. Answers and updates share it, so that they arrive in
//! the order in which they happened.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use paseo_core::agents::notices::Presence;
use paseo_core::agents::{Agent, Reach};
use paseo_core::timeline::epoch_for;
use paseo_protocol::{
    ActivityLogMessage, ActivityLogPayload, ActivityLogPayloadType,
    AgentBackgroundWorkUpdateMessage, AgentBackgroundWorkUpdateMessagePayload,
    AgentTimelineReplacementMessage, AgentTimelineReplacementMessagePayload,
    AgentTimelineRewindMessage, AgentTimelineRewindMessagePayload, AgentUpdateMessage,
    AgentUpdateMessagePayload, AgentUpdateMessagePayloadRemove, AgentUpdateMessagePayloadUpsert,
    ClientHeartbeatMessage, CreationSnapshotKind, CreationSnapshotWorkspace, DaemonClientsChanged,
    DaemonClientsChangedPayload, DaemonFrame, DaemonSessionSummary,
    FetchAgentsRequestMessageFilter, FetchAgentsResponseMessagePayloadEntriesItem as AgentEntry,
    ProjectUpdateMessage, ProjectUpdateMessagePayload, ProjectUpdateMessagePayloadRemove,
    ProjectUpdateMessagePayloadUpsert, SessionEventSubscription as Event, SessionOutboundMessage,
    WorkspaceProjectDescriptorPayload, WorkspaceUpdateMessage, WorkspaceUpdateMessagePayload,
    WorkspaceUpdateMessagePayloadRemove, WorkspaceUpdateMessagePayloadUpsert, encode,
};
use tokio::sync::{Notify, mpsc, oneshot};
use uuid::Uuid;

use super::lists::{self, List};
use super::provider_requests::{Form, Old};
use super::server_info::{self, session};
use super::sessions::Session;
use super::wire;
use super::{
    Daemon, agent_requests, describe_agent, describe_client, projectless, provider_requests,
    settings, subagent_requests,
};
use crate::updates::{
    News, Notice, Retired, Stream, SubagentNews, SubagentUpdate, Update, Updates,
};
use crate::workspaces::{Directory, Filter};

/// Messages a slow client may be behind. After that it is cut off, and reads the conversation
/// again when it comes back, so that it cannot fill the daemon's memory.
const LIMIT: usize = 4096;

pub enum Outgoing {
    Text(Waiting),
    Update(Arc<Update>),
    /// Bytes, and whom to tell when they are out.
    Bytes(Vec<u8>, oneshot::Sender<()>),
    /// Answered when its turn comes, with the text of the request.
    List(Box<List>, String),
}

/// A message that waits for its turn. It counts as waiting until this is dropped.
pub struct Waiting {
    text: String,
    size: usize,
    all: Arc<AtomicUsize>,
}

impl Waiting {
    /// `None` if too much waits already.
    fn new(text: String, all: &Arc<AtomicUsize>) -> Option<Self> {
        let size = text.len();
        let one = Self {
            text,
            size,
            all: Arc::clone(all),
        };
        let before = all.fetch_add(size, Ordering::Relaxed);
        (before + size <= wire::LARGEST).then_some(one)
    }

    /// Leaves the message without its text. It still counts.
    pub fn take(&mut self) -> String {
        std::mem::take(&mut self.text)
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.all.fetch_sub(self.size, Ordering::Relaxed);
    }
}

#[derive(Clone)]
pub struct Outbox {
    /// How many bytes wait.
    waiting: Arc<AtomicUsize>,
    /// Told once if the client is too far behind.
    behind: Arc<Notify>,
    /// The name of this connection.
    pub id: Uuid,
    pub session: Arc<Session>,
    /// How it wants lists of providers.
    pub form: Form,
    queue: mpsc::Sender<Outgoing>,
    wanted: Arc<Mutex<Wanted>>,
}

/// What the client asked to hear about.
#[derive(Default)]
struct Wanted {
    agents: Vec<WantedAgents>,
    timelines: Vec<(String, HashSet<String>)>,
    workspaces: Vec<WantedWorkspaces>,
    queues: Vec<WantedQueue>,
    events: Vec<(String, Vec<Event>)>,
    /// The subscriptions to notices about agents that may also notify the user.
    notifying: Vec<String>,
    /// Where the user is, once the client has said it.
    presence: Option<Presence>,
    /// Creations, by kind and by the key that the client gave them.
    creations: Vec<(String, CreationSnapshotKind, String)>,
    /// Lists of clients, and whether they have programs too.
    clients: Vec<(String, bool)>,
    /// Dropped when the client wants no more news of a file.
    files: Vec<(String, oneshot::Sender<()>)>,
}

pub struct WantedAgents {
    pub subscription: String,
    pub reach: Reach,
    /// The name of the count, if the client keeps a numbered copy.
    pub count: Option<String>,
    pub filter: Option<FetchAgentsRequestMessageFilter>,
    /// The agents that the client has, so that it only hears of the end of those. `None` if it
    /// got only a part of the list.
    pub held: Option<HashSet<String>>,
}

impl WantedAgents {
    /// `None` if the client does not have the agent, so that its end is no news.
    fn remove(&mut self, agent: &str, seq: Option<i64>) -> Option<DaemonFrame> {
        if self.held.as_mut().is_some_and(|held| !held.remove(agent)) {
            return None;
        }
        let remove = AgentUpdateMessagePayloadRemove {
            subscription_id: Some(self.subscription.clone()),
            kind: Default::default(),
            agent_id: agent.into(),
            generation: self.count.clone(),
            seq: seq.filter(|_| self.count.is_some()),
        };
        let payload = AgentUpdateMessagePayload::Remove(Box::new(remove));
        Some(agent_update(payload))
    }

    fn upsert(&mut self, entry: AgentEntry, seq: Option<i64>) -> DaemonFrame {
        if let Some(held) = &mut self.held {
            held.insert(entry.agent.id.clone());
        }
        let upsert = AgentUpdateMessagePayloadUpsert {
            subscription_id: Some(self.subscription.clone()),
            kind: Default::default(),
            agent: entry.agent,
            project: Some(entry.project),
            generation: self.count.clone(),
            seq,
        };
        agent_update(AgentUpdateMessagePayload::Upsert(Box::new(upsert)))
    }
}

fn agent_update(payload: AgentUpdateMessagePayload) -> DaemonFrame {
    let message = AgentUpdateMessage {
        r#type: Default::default(),
        payload,
    };
    session(SessionOutboundMessage::AgentUpdate(Box::new(message)))
}

struct WantedQueue {
    subscription: String,
    agent: String,
    /// The number of the last change that the client heard about.
    told: u64,
}

struct WantedWorkspaces {
    subscription: String,
    filter: Filter,
    count: Option<String>,
    /// The workspaces that the client has, so that it only hears of the end of those.
    held: HashSet<String>,
    /// What the client heard last, so that it hears only about changes.
    told: HashMap<String, CreationSnapshotWorkspace>,
}

/// A workspace is not in the list any more.
#[derive(Clone, Default)]
struct Gone {
    /// The last one of this project went with it.
    empty: Option<WorkspaceProjectDescriptorPayload>,
    /// This project is gone too.
    project: Option<String>,
}

impl WantedWorkspaces {
    fn remove(&mut self, id: &str, gone: Gone, seq: i64) -> DaemonFrame {
        self.held.remove(id);
        self.told.remove(id);
        let remove = WorkspaceUpdateMessagePayloadRemove {
            subscription_id: Some(self.subscription.clone()),
            kind: Default::default(),
            id: id.into(),
            empty_project: gone.empty,
            removed_project_id: gone.project,
            seq: self.count.as_ref().map(|_| seq),
            generation: self.count.clone(),
        };
        workspace_update(WorkspaceUpdateMessagePayload::Remove(Box::new(remove)))
    }
}

fn workspace_update(payload: WorkspaceUpdateMessagePayload) -> DaemonFrame {
    let message = WorkspaceUpdateMessage {
        r#type: Default::default(),
        payload,
    };
    session(SessionOutboundMessage::WorkspaceUpdate(Box::new(message)))
}

pub struct Inbox {
    pub queue: mpsc::Receiver<Outgoing>,
    /// Told once if the client is too far behind.
    pub behind: Arc<Notify>,
}

impl Outbox {
    pub fn new(updates: &Updates, session: Arc<Session>, form: Form) -> (Self, Inbox) {
        let (queue, receiver) = mpsc::channel(LIMIT);
        let behind = Arc::new(Notify::new());
        let (listener, late) = (queue.downgrade(), Arc::clone(&behind));
        updates.listen(move |update| {
            // The connection owns the queue. Without it there is nobody to tell.
            let Some(queue) = listener.upgrade() else {
                return false;
            };
            match queue.try_send(Outgoing::Update(Arc::clone(update))) {
                Ok(()) => true,
                Err(error) => {
                    if matches!(error, mpsc::error::TrySendError::Full(_)) {
                        late.notify_one();
                    }
                    false
                }
            }
        });
        let outbox = Self {
            id: Uuid::new_v4(),
            session,
            form,
            queue,
            waiting: Arc::default(),
            behind: Arc::clone(&behind),
            wanted: Arc::default(),
        };
        (
            outbox,
            Inbox {
                queue: receiver,
                behind,
            },
        )
    }

    /// Waits for space. If the client is gone, the message has nowhere to go and is dropped.
    pub async fn send(&self, message: SessionOutboundMessage) {
        self.frame(session(message)).await;
    }

    /// The message as this client knows it. `None` if it has no right to hear it.
    pub fn fit(&self, mut frame: DaemonFrame) -> Option<DaemonFrame> {
        if let DaemonFrame::Session(session) = &mut frame {
            if !self.form.rows.fit(&mut session.message) {
                return None;
            }
            if !self.session.rights().allow_answer(&session.message) {
                return None;
            }
            if !self.form.projectless {
                projectless::leave_out(&mut session.message);
            }
        }
        Some(frame)
    }

    /// Sends a message, unless the client has no right to hear it.
    pub async fn frame(&self, frame: DaemonFrame) {
        let Some(frame) = self.fit(frame) else {
            return;
        };
        let text = match encode(&frame) {
            Ok(text) if text.len() <= wire::LARGEST => text,
            Ok(text) => return tracing::error!(size = text.len(), "a message is too large"),
            Err(error) => return tracing::error!(%error, "a message does not fit the protocol"),
        };
        match Waiting::new(text, &self.waiting) {
            Some(text) => {
                let _ = self.queue.send(Outgoing::Text(text)).await;
            }
            None => self.behind.notify_one(),
        }
    }

    /// Returns when the bytes are out, or `false` if the client is gone.
    pub async fn bytes(&self, bytes: Vec<u8>) -> bool {
        let (sender, out) = oneshot::channel();
        let sent = self.queue.send(Outgoing::Bytes(bytes, sender)).await;
        sent.is_ok() && out.await.is_ok()
    }

    /// Tells a client that asked for it about an error, beside the answer to its request.
    pub async fn log(&self, content: &str) {
        for subscription_id in self.followers(Event::ActivityLog) {
            let payload = ActivityLogPayload {
                subscription_id,
                id: Uuid::new_v4().to_string(),
                timestamp: format!("{:.3}", jiff::Timestamp::now()),
                r#type: ActivityLogPayloadType::Error,
                content: content.into(),
                metadata: None,
            };
            let message = ActivityLogMessage {
                r#type: Default::default(),
                payload,
            };
            self.send(SessionOutboundMessage::ActivityLog(Box::new(message)))
                .await;
        }
    }

    /// Waits until the client is gone.
    pub async fn gone(&self) {
        self.queue.closed().await;
    }

    pub async fn list(&self, list: List, text: String) {
        let _ = self.queue.send(Outgoing::List(Box::new(list), text)).await;
    }

    /// Old clients have one subscription of a kind, and change it by asking for another one.
    fn make_room<T>(&self, subscriptions: &mut Vec<T>) {
        if self.form.old.is_some() {
            subscriptions.clear();
        }
    }

    pub fn follow_agents(&self, wanted: WantedAgents) {
        let mut all = self.wanted();
        self.make_room(&mut all.agents);
        all.agents.push(wanted);
    }

    pub fn follow_queue(&self, subscription: String, agent: String, told: u64) {
        self.wanted().queues.push(WantedQueue {
            subscription,
            agent,
            told,
        });
    }

    pub fn follow_events(&self, subscription: String, events: Vec<Event>, notifies: bool) {
        let mut wanted = self.wanted();
        self.make_room(&mut wanted.events);
        if notifies && events.contains(&Event::AgentAttentionRequired) {
            wanted.notifying.push(subscription.clone());
        }
        wanted.events.push((subscription, events));
    }

    /// Notes what the client says about its user.
    pub fn see(&self, seen: ClientHeartbeatMessage) {
        let at = seen.last_activity_at.parse::<jiff::Timestamp>().ok();
        self.wanted().presence = Some(Presence {
            visible: seen.app_visible,
            agent: seen.focused_agent_id,
            active_at: at.map(|at| at.as_millisecond()),
        });
    }

    /// Where the user is. `None` if this client does not notify them.
    pub fn presence(&self) -> Option<Presence> {
        let wanted = self.wanted();
        let notifies = match self.form.old {
            Some(_) => !wanted.agents.is_empty(),
            None => !wanted.notifying.is_empty(),
        };
        let presence = wanted.presence.as_ref();
        presence.filter(|_| notifies).cloned()
    }

    pub fn follow_creation(&self, subscription: String, kind: CreationSnapshotKind, key: String) {
        self.wanted().creations.push((subscription, kind, key));
    }

    /// How many subscriptions the client has, and to how many kinds of things.
    pub fn followed(&self) -> (usize, usize) {
        let wanted = self.wanted();
        let kinds = [
            wanted.agents.len(),
            wanted.timelines.len(),
            wanted.workspaces.len(),
            wanted.queues.len(),
            wanted.events.len(),
            wanted.creations.len(),
            wanted.clients.len(),
            wanted.files.len(),
        ];
        let used = kinds.iter().filter(|count| **count > 0);
        (kinds.iter().sum(), used.count())
    }

    pub fn follow_clients(&self, subscription: String, programs: bool) {
        self.wanted().clients.push((subscription, programs));
    }

    /// The clients of the daemon, as this one sees them.
    pub fn clients(&self, daemon: &Daemon, programs: bool) -> Vec<DaemonSessionSummary> {
        let all = daemon.sessions.all();
        let all = all.iter().map(|session| &**session);
        describe_client::clients(all, &self.session.id, programs)
    }

    /// What it returns ends when the client wants no more news under this name.
    pub fn follow_file(&self, subscription: String) -> oneshot::Receiver<()> {
        let (wanted, ended) = oneshot::channel();
        let files = &mut self.wanted().files;
        files.retain(|(id, _)| *id != subscription);
        files.push((subscription, wanted));
        ended
    }

    pub fn follow_timelines(&self, subscription: String, agents: HashSet<String>) {
        let mut wanted = self.wanted();
        self.make_room(&mut wanted.timelines);
        wanted.timelines.push((subscription, agents));
    }

    pub fn follow_workspaces(
        &self,
        subscription: String,
        filter: Filter,
        count: Option<String>,
        held: HashSet<String>,
    ) {
        let mut wanted = self.wanted();
        self.make_room(&mut wanted.workspaces);
        wanted.workspaces.push(WantedWorkspaces {
            subscription,
            filter,
            count,
            held,
            told: HashMap::new(),
        });
    }

    pub fn release(&self, subscription: &str) {
        let mut wanted = self.wanted();
        wanted.agents.retain(|one| one.subscription != subscription);
        wanted.queues.retain(|one| one.subscription != subscription);
        wanted.events.retain(|(id, _)| id != subscription);
        wanted.notifying.retain(|id| id != subscription);
        wanted.creations.retain(|(id, ..)| id != subscription);
        wanted.clients.retain(|(id, _)| id != subscription);
        wanted.timelines.retain(|(id, _)| id != subscription);
        wanted.files.retain(|(id, _)| id != subscription);
        wanted
            .workspaces
            .retain(|wanted| wanted.subscription != subscription);
    }

    /// The messages an update becomes for this client, one for each subscription.
    pub async fn messages(&self, update: &Update, daemon: &Daemon) -> Vec<DaemonFrame> {
        match update {
            Update::Agent(agent) => {
                let mut messages = self.agent(agent, daemon).await;
                // A workspace shows what its agents do.
                if let Some(workspace) = &agent.workspace_id {
                    messages.extend(self.workspace(workspace, daemon).await);
                }
                messages
            }
            Update::Removed { agent, workspace } => {
                let mut messages = self.removed(agent, daemon).await;
                if let Some(workspace) = workspace {
                    messages.extend(self.workspace(workspace, daemon).await);
                }
                messages
            }
            Update::Workspace(id) => self.workspace(id, daemon).await,
            Update::Project(id) => self.project(id, daemon).await,
            Update::ProjectRemoved {
                project,
                workspaces,
            } => self.removed_project(project, workspaces, daemon).await,
            Update::Queue { agent, .. } => self.queue(agent, daemon).await,
            // These are for agents that follow other agents.
            Update::Message { .. } | Update::Leaves(_) | Update::Stays(_) | Update::Left(_) => {
                vec![]
            }
            Update::Settings => {
                let wanted = self.followers(Event::StatusDaemonConfigChanged);
                let told = wanted.into_iter();
                told.filter_map(|id| settings::changed(&daemon.settings, id))
                    .collect()
            }
            Update::Providers(offer) => {
                let wanted = self.followers(Event::ProvidersSnapshotUpdate).into_iter();
                let changed = |id| provider_requests::changed(offer, self.form, id);
                wanted.map(changed).map(session).collect()
            }
            Update::Mark(_) => Vec::new(),
            Update::Password => {
                let wanted = self.followers(Event::StatusServerInfo).into_iter();
                wanted
                    .map(|id| server_info::message(daemon, &self.session, id))
                    .collect()
            }
            Update::Retired(retired) => self.retired(retired, daemon).await,
            Update::Clients => {
                let wanted = self.wanted().clients.clone();
                let message = |(subscription_id, programs)| {
                    let payload = DaemonClientsChangedPayload {
                        subscription_id,
                        sessions: self.clients(daemon, programs),
                    };
                    let changed = DaemonClientsChanged {
                        r#type: Default::default(),
                        payload,
                    };
                    session(SessionOutboundMessage::DaemonClientsChanged(Box::new(
                        changed,
                    )))
                };
                wanted.into_iter().map(message).collect()
            }
            Update::Creation(at) => {
                let wanted = self.wanted();
                let creations = wanted.creations.iter();
                let followers = creations
                    .filter(|(_, kind, key)| (*kind, key) == (at.kind, &at.idempotency_key));
                let message = |(id, ..): &(String, _, _)| {
                    session(agent_requests::creation_update(
                        (**at).clone(),
                        Some(id.clone()),
                    ))
                };
                followers.map(message).collect()
            }
            Update::Notice(notice) => match self.form.old {
                Some(old) => self.old_notice(old, notice, daemon).await,
                None => self.notice(notice, daemon),
            },
            Update::Background { agent, items } => {
                let message = |subscription_id| {
                    let payload = AgentBackgroundWorkUpdateMessagePayload {
                        subscription_id,
                        agent_id: agent.clone(),
                        items: describe_agent::background(items),
                    };
                    let message = AgentBackgroundWorkUpdateMessage {
                        r#type: Default::default(),
                        payload,
                    };
                    let message = Box::new(message);
                    session(SessionOutboundMessage::AgentBackgroundWorkUpdate(message))
                };
                let followers = self.followers(Event::AgentBackgroundWorkUpdate);
                followers.into_iter().map(message).collect()
            }
            Update::Subagent(update) => self.subagent(update, daemon).await,
            Update::Stream(news) => {
                let events = self.events(news);
                let mut wanted: Vec<_> = {
                    let wanted = self.wanted();
                    let wanted = wanted.timelines.iter();
                    let wanted = wanted.filter(|(_, ids)| ids.contains(&news.agent));
                    wanted.map(|(id, _)| Some(id.clone())).collect()
                };
                let unasked = self.form.old.is_some_and(|old| !old.asks_for_conversations);
                if wanted.is_empty() && unasked {
                    wanted.push(None);
                }
                let message = |id| match describe_agent::stream(news, id, self.form.rewinds) {
                    Ok(message) => Some(session(SessionOutboundMessage::AgentStream(Box::new(
                        message,
                    )))),
                    Err(error) => {
                        tracing::error!(%error, agent = news.agent, "news does not fit the protocol");
                        None
                    }
                };
                wanted
                    .into_iter()
                    .filter_map(message)
                    .chain(events)
                    .collect()
            }
        }
    }

    /// A client that does not know this hears that the numbering is a new one, or gets the whole
    /// conversation again.
    async fn retired(&self, retired: &Retired, daemon: &Daemon) -> Vec<DaemonFrame> {
        let agent_id = &retired.agent;
        let is_old = self.form.old.is_some();
        let epoch = epoch_for(&retired.epoch, retired.count, self.form.rewinds);
        let followers: Vec<_> = {
            let wanted = self.wanted();
            let timelines = wanted.timelines.iter();
            let followers = timelines.filter(|(_, ids)| ids.contains(agent_id));
            followers.map(|(id, _)| Some(id.clone())).collect()
        };
        if self.form.rewinds {
            let number = |seq| i64::try_from(seq).unwrap_or(i64::MAX);
            let rewind = |subscription_id| {
                let payload = AgentTimelineRewindMessagePayload {
                    subscription_id,
                    agent_id: agent_id.clone(),
                    epoch: epoch.clone(),
                    seq: number(retired.retirement.seq),
                    retire_from_seq: number(retired.retirement.retire_from_seq),
                };
                session(SessionOutboundMessage::AgentTimelineRewind(Box::new(
                    AgentTimelineRewindMessage {
                        r#type: Default::default(),
                        payload,
                    },
                )))
            };
            return followers.into_iter().map(rewind).collect();
        }
        // An old client that went back itself reads the conversation again by itself.
        let hears = self.form.replacements && retired.by != Some(self.id);
        if !is_old || self.form.replacements {
            let replacement = |subscription_id| {
                let payload = AgentTimelineReplacementMessagePayload {
                    subscription_id,
                    agent_id: agent_id.clone(),
                    epoch: epoch.clone(),
                };
                session(SessionOutboundMessage::AgentTimelineReplacement(Box::new(
                    AgentTimelineReplacementMessage {
                        r#type: Default::default(),
                        payload,
                    },
                )))
            };
            let followers = followers.into_iter().filter(|_| !is_old || hears);
            return followers.map(replacement).collect();
        }
        let rows = daemon.agents.look(agent_id, |agent, history| {
            let news = history.entries().iter().map(|entry| Stream {
                agent: agent.id.clone(),
                provider: entry.provider.clone(),
                turn: entry.turn_id.clone(),
                at: entry.timestamp.clone(),
                news: News::Row {
                    item: entry.item.clone(),
                    seq: entry.seq_end,
                    epoch: retired.epoch.clone(),
                    retirements: retired.count,
                },
            });
            news.collect::<Vec<_>>()
        });
        let rows = rows.await.unwrap_or_default().into_iter();
        rows.filter_map(|row| describe_agent::stream(&row, None, false).ok())
            .map(|row| session(SessionOutboundMessage::AgentStream(Box::new(row))))
            .collect()
    }

    async fn agent(&self, agent: &Agent, daemon: &Daemon) -> Vec<DaemonFrame> {
        let (counted, plain) = {
            let wanted = self.wanted();
            let mut agents = wanted.agents.iter();
            let counted = agents.clone().any(|one| one.count.is_some());
            (counted, agents.any(|one| one.count.is_none()))
        };
        if !counted && !plain {
            return vec![];
        }
        let place = agent.workspace_id.as_deref();
        let hidden = match &agent.workspace_id {
            Some(id) => daemon.workspaces.hidden().await.contains(id),
            None => false,
        };
        let placed = daemon.workspaces.has(place).await;
        let entry = agent_requests::entry(daemon, agent).await;
        let workspace = match place {
            Some(id) => daemon.workspaces.find(id).await,
            None => None,
        };
        let workspace = workspace.as_ref();
        // The numbered list has the agent as it is now, which can be newer than this update.
        let (numbered, seq) = match counted {
            true => daemon.lists.agent(daemon, &agent.id).await,
            false => (None, 0),
        };
        let mut messages = vec![];
        for one in &mut self.wanted().agents {
            let seen = one.reach.has(agent.visibility, hidden);
            messages.extend(if one.count.is_some() {
                match numbered.clone().filter(|_| seen) {
                    Some(entry) => Some(one.upsert(entry, Some(seq))),
                    None => one.remove(&agent.id, Some(seq)),
                }
            } else {
                let filter = one.filter.as_ref();
                let fits = agent_requests::fits(daemon, filter, agent)
                    && agent_requests::closeness(filter, agent, workspace).is_some();
                if seen && placed && fits {
                    Some(one.upsert(entry.clone(), None))
                } else {
                    one.remove(&agent.id, None)
                }
            });
        }
        messages
    }

    async fn removed(&self, agent: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let (_, seq) = daemon.lists.agent(daemon, agent).await;
        let mut wanted = self.wanted();
        let agents = wanted.agents.iter_mut();
        agents
            .filter_map(|one| one.remove(agent, Some(seq)))
            .collect()
    }

    async fn queue(&self, agent: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let followed: Vec<_> = {
            let wanted = self.wanted();
            let queues = wanted.queues.iter().filter(|queue| queue.agent == agent);
            queues
                .map(|queue| (queue.subscription.clone(), queue.told))
                .collect()
        };
        let mut messages = vec![];
        for (subscription, told) in followed {
            let Some(news) = daemon.lists.queue_news(daemon, agent, told).await else {
                continue;
            };
            let (last, message) = daemon.lists.queue_message(news, &subscription);
            let mut wanted = self.wanted();
            let mut queues = wanted.queues.iter_mut();
            if let Some(queue) = queues.find(|queue| queue.subscription == subscription) {
                queue.told = last;
            }
            messages.push(session(message));
        }
        messages
    }

    async fn workspace(&self, id: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        if self.wanted().workspaces.is_empty() {
            return vec![];
        }
        let Some(entry) = daemon.workspaces.find(id).await else {
            return vec![];
        };
        let (described, seq) = daemon.lists.workspace(daemon, id).await;
        let mut messages = vec![];
        let Some(described) = described else {
            let empty = match entry.project {
                Some(project) => {
                    let filter = Filter {
                        project: Some(project.project_id),
                        ..Filter::default()
                    };
                    daemon.workspaces.empty_projects(&filter).await.pop()
                }
                None => None,
            };
            let gone = Gone {
                empty: empty.as_ref().map(lists::project),
                project: None,
            };
            for wanted in &mut self.wanted().workspaces {
                if wanted.held.contains(id) {
                    messages.push(wanted.remove(id, gone.clone(), seq));
                }
            }
            return messages;
        };
        for wanted in &mut self.wanted().workspaces {
            if !wanted.filter.fits(&entry) || wanted.told.get(id) == Some(&described) {
                continue;
            }
            wanted.told.insert(id.to_owned(), described.clone());
            wanted.held.insert(id.to_owned());
            let upsert = WorkspaceUpdateMessagePayloadUpsert {
                subscription_id: Some(wanted.subscription.clone()),
                kind: Default::default(),
                workspace: described.clone(),
                seq: wanted.count.as_ref().map(|_| seq),
                generation: wanted.count.clone(),
            };
            let payload = WorkspaceUpdateMessagePayload::Upsert(Box::new(upsert));
            messages.push(workspace_update(payload));
        }
        messages
    }

    async fn removed_project(
        &self,
        project: &str,
        workspaces: &[String],
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        let mut messages = vec![];
        // Without a workspace, the project stands for one.
        let itself = [project.to_owned()];
        let ids = if workspaces.is_empty() {
            &itself
        } else {
            workspaces
        };
        for id in ids {
            let (_, seq) = daemon.lists.workspace(daemon, id).await;
            let gone = Gone {
                empty: None,
                project: Some(project.into()),
            };
            let mut wanted = self.wanted();
            let wanted = wanted.workspaces.iter_mut();
            messages.extend(wanted.map(|wanted| wanted.remove(id, gone.clone(), seq)));
        }
        messages
    }

    /// The names of the subscriptions to an event. Old clients get it once, without a name.
    fn followers(&self, event: Event) -> Vec<Option<String>> {
        let wanted = self.wanted();
        let wanted = wanted.events.iter();
        let mut wanted = wanted.filter(|(_, events)| events.contains(&event));
        match self.form.old {
            None => wanted.map(|(id, _)| Some(id.clone())).collect(),
            Some(old) if wanted.next().is_some() || old.gets(event) => vec![None],
            Some(_) => vec![],
        }
    }

    /// Tells the client that the user should look at an agent. One subscription at most notifies.
    fn notice(&self, notice: &Notice, daemon: &Daemon) -> Vec<DaemonFrame> {
        let mut notifies = daemon.screens.notifies(notice) == Some(self.id);
        let server = &daemon.identity.server_id;
        let mut messages = vec![];
        for id in self.followers(Event::AgentAttentionRequired) {
            let may = id
                .as_ref()
                .is_none_or(|id| self.wanted().notifying.contains(id));
            let notify = notifies && may;
            notifies &= !notify;
            let message = describe_agent::notice(notice, id, notify, server);
            let message = Box::new(message);
            messages.push(session(SessionOutboundMessage::AgentAttentionRequired(
                message,
            )));
        }
        messages
    }

    /// Old clients hear this about the agents in their list, also without asking for it. Those that
    /// get every conversation hear it as a part of the conversation.
    async fn old_notice(&self, old: Old, notice: &Notice, daemon: &Daemon) -> Vec<DaemonFrame> {
        // The connection that notifies the user is decided for every client.
        let notifies = daemon.screens.notifies(notice) == Some(self.id);
        let Ok(agent) = daemon.agents.get(&notice.agent).await else {
            return vec![];
        };
        if !self.lists(&agent, daemon).await {
            return vec![];
        }
        let server = &daemon.identity.server_id;
        let message = if old.asks_for_conversations {
            let message = describe_agent::notice(notice, None, notifies, server);
            SessionOutboundMessage::AgentAttentionRequired(Box::new(message))
        } else {
            let message = describe_agent::old_notice(notice, &agent.provider, notifies, server);
            SessionOutboundMessage::AgentStream(Box::new(message))
        };
        vec![session(message)]
    }

    /// Whether the client follows a list with this agent in it.
    async fn lists(&self, agent: &Agent, daemon: &Daemon) -> bool {
        let place = agent.workspace_id.as_deref();
        let Some(workspace) = place else {
            return false;
        };
        let hidden = daemon.workspaces.hidden().await.contains(workspace);
        let placed = daemon.workspaces.has(place).await;
        let workspace = daemon.workspaces.find(workspace).await;
        placed
            && self.wanted().agents.iter().any(|one| {
                let filter = one.filter.as_ref();
                one.reach.has(agent.visibility, hidden)
                    && agent_requests::fits(daemon, filter, agent)
                    && agent_requests::closeness(filter, agent, workspace.as_ref()).is_some()
            })
    }

    /// What news about a conversation means for clients that only wait for certain events.
    async fn subagent(&self, update: &SubagentUpdate, daemon: &Daemon) -> Vec<DaemonFrame> {
        let workspace = update.workspace.as_deref();
        let mut wanted = self.followers(Event::AgentProviderSubagentsUpdate);
        if !self.form.projectless && !wanted.is_empty() {
            let entry = match workspace {
                Some(id) => daemon.workspaces.find(id).await,
                None => None,
            };
            if entry.is_some_and(|entry| entry.project.is_none()) {
                wanted.clear();
            }
        }
        let message = |id| match subagent_requests::update(update, id, self.form.subagents) {
            Ok(message) => message.map(session),
            Err(error) => {
                tracing::error!(%error, agent = update.agent, "a helper does not fit the protocol");
                None
            }
        };
        let mut messages: Vec<_> = wanted.into_iter().filter_map(message).collect();
        // A workspace shows that they work.
        if let Some(workspace) = workspace
            && !matches!(update.news, SubagentNews::Row { .. })
        {
            messages.extend(self.workspace(workspace, daemon).await);
        }
        messages
    }

    fn events(&self, news: &Stream) -> Vec<DaemonFrame> {
        let kind = match news.news {
            News::Asked(_) => Event::AgentPermissionRequest,
            News::Answered { .. } => Event::AgentPermissionResolved,
            _ => return vec![],
        };
        let message = |id| match describe_agent::event(news, id) {
            Ok(message) => message.map(session),
            Err(error) => {
                tracing::error!(%error, agent = news.agent, "an event does not fit the protocol");
                None
            }
        };
        self.followers(kind)
            .into_iter()
            .filter_map(message)
            .collect()
    }

    async fn project(&self, id: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let subscriptions = self.followers(Event::ProjectUpdate);
        if subscriptions.is_empty() {
            return vec![];
        }
        let (project, seq) = daemon.lists.project(daemon, id).await;
        let generation = Some(daemon.lists.count(Reach::Nothing));
        let message = |subscription_id: Option<String>| {
            let payload = match &project {
                Some(project) => ProjectUpdateMessagePayload::Upsert(Box::new(
                    ProjectUpdateMessagePayloadUpsert {
                        subscription_id: subscription_id.clone(),
                        kind: Default::default(),
                        project: project.clone(),
                        generation: generation.clone(),
                        seq: Some(seq),
                    },
                )),
                None => ProjectUpdateMessagePayload::Remove(Box::new(
                    ProjectUpdateMessagePayloadRemove {
                        subscription_id: subscription_id.clone(),
                        kind: Default::default(),
                        project_id: id.into(),
                        generation: generation.clone(),
                        seq: Some(seq),
                    },
                )),
            };
            let message = ProjectUpdateMessage {
                r#type: Default::default(),
                payload,
            };
            session(SessionOutboundMessage::ProjectUpdate(Box::new(message)))
        };
        subscriptions.into_iter().map(message).collect()
    }

    fn wanted(&self) -> std::sync::MutexGuard<'_, Wanted> {
        // Every change to the lists is a single step, so they are whole after a panic.
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Old {
    /// Whether it gets an event that it did not ask for.
    fn gets(self, event: Event) -> bool {
        match event {
            Event::ProjectUpdate => self.knows_projects && !self.asks_for_events,
            Event::AgentPermissionRequest
            | Event::AgentPermissionResolved
            | Event::ProvidersSnapshotUpdate => !self.asks_for_events,
            Event::AgentProviderSubagentsUpdate => self.knows_subagents,
            Event::ActivityLog | Event::StatusDaemonConfigChanged | Event::StatusServerInfo => true,
            // The daemon has no other events yet that such clients get unasked.
            _ => false,
        }
    }
}

pub async fn placement(
    workspaces: &Directory,
    workspace: Option<&str>,
) -> Option<paseo_protocol::ProjectPlacementPayload> {
    let entry = workspaces.find(workspace?).await?;
    super::describe::placement(&entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_clients_that_ask_for_it_get_the_log() {
        let updates = Updates::default();
        let (outbox, mut inbox) = Outbox::new(&updates, Session::of("c"), Form::default());
        outbox.follow_events("other".into(), vec![Event::AgentPermissionRequest], false);
        outbox.log("unheard").await;
        assert!(inbox.queue.try_recv().is_err());

        outbox.follow_events("mine".into(), vec![Event::ActivityLog], false);
        outbox.log("no such agent").await;
        let Ok(Outgoing::Text(mut text)) = inbox.queue.try_recv() else {
            panic!("nothing was logged");
        };
        let log: serde_json::Value = serde_json::from_str(&text.take()).unwrap();
        let payload = &log["message"]["payload"];
        assert_eq!(payload["subscriptionId"], "mine");
        assert_eq!(payload["content"], "no such agent");
        assert!(inbox.queue.try_recv().is_err());
    }

    #[test]
    fn an_old_client_has_one_subscription_of_a_kind() {
        for (old, expected) in [(Some(Old::default()), 2), (None, 4)] {
            let form = Form {
                old,
                ..Form::default()
            };
            let (outbox, _inbox) = Outbox::new(&Updates::default(), Session::of("c"), form);
            for name in ["first", "second"] {
                outbox.follow_timelines(name.into(), HashSet::new());
                outbox.follow_events(name.into(), vec![Event::ActivityLog], false);
            }
            assert_eq!(outbox.followed(), (expected, 2));
            let last = outbox.wanted().timelines.pop();
            assert_eq!(last.map(|(name, _)| name).as_deref(), Some("second"));
        }
    }

    #[test]
    fn what_waits_is_counted_until_it_is_gone() {
        let all = Arc::default();
        let half = || Waiting::new("a".repeat(wire::LARGEST / 2 + 1), &all);
        let first = half();
        assert!(first.is_some() && half().is_none());
        drop(first);
        assert!(half().is_some());
    }
}
