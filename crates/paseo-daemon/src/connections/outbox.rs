//! The one queue of messages to a client. Answers and updates share it, so that they arrive in
//! the order in which they happened.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use paseo_core::agents::Agent;
use paseo_protocol::{
    AgentUpdateMessage, AgentUpdateMessagePayload, AgentUpdateMessagePayloadUpsert,
    CreationSnapshotWorkspace, DaemonFrame, SessionOutboundMessage, WorkspaceUpdateMessage,
    WorkspaceUpdateMessagePayload, WorkspaceUpdateMessagePayloadUpsert,
};
use tokio::sync::{Notify, mpsc};

use super::provider_requests::Form;
use super::server_info::session;
use super::{Daemon, describe, describe_agent};
use crate::updates::{Update, Updates};
use crate::workspaces::{Directory, Filter};

/// Messages a slow client may be behind. After that it is cut off, and reads the conversation
/// again when it comes back, so that it cannot fill the daemon's memory.
const LIMIT: usize = 4096;

pub enum Outgoing {
    Frame(Box<DaemonFrame>),
    Update(Arc<Update>),
}

#[derive(Clone)]
pub struct Outbox {
    /// The name that the client gave itself.
    pub client: Arc<str>,
    /// How it wants lists of providers.
    pub form: Form,
    queue: mpsc::Sender<Outgoing>,
    wanted: Arc<Mutex<Wanted>>,
}

/// What the client asked to hear about.
#[derive(Default)]
struct Wanted {
    agents: Vec<String>,
    timelines: Vec<(String, HashSet<String>)>,
    workspaces: Vec<WantedWorkspaces>,
}

struct WantedWorkspaces {
    subscription: String,
    filter: Filter,
    /// What the client heard last, so that it hears only about changes.
    told: HashMap<String, CreationSnapshotWorkspace>,
}

pub struct Inbox {
    pub queue: mpsc::Receiver<Outgoing>,
    /// Told once if the client is too far behind.
    pub behind: Arc<Notify>,
}

impl Outbox {
    pub fn new(updates: &Updates, client: String, form: Form) -> (Self, Inbox) {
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
            client: client.into(),
            form,
            queue,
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

    pub async fn frame(&self, frame: DaemonFrame) {
        let _ = self.queue.send(Outgoing::Frame(Box::new(frame))).await;
    }

    /// Waits until the client is gone.
    pub async fn gone(&self) {
        self.queue.closed().await;
    }

    pub fn follow_agents(&self, subscription: String) {
        self.wanted().agents.push(subscription);
    }

    pub fn follow_timelines(&self, subscription: String, agents: HashSet<String>) {
        self.wanted().timelines.push((subscription, agents));
    }

    pub fn follow_workspaces(&self, subscription: String, filter: Filter) {
        self.wanted().workspaces.push(WantedWorkspaces {
            subscription,
            filter,
            told: HashMap::new(),
        });
    }

    pub fn release(&self, subscription: &str) {
        let mut wanted = self.wanted();
        wanted.agents.retain(|id| id != subscription);
        wanted.timelines.retain(|(id, _)| id != subscription);
        wanted
            .workspaces
            .retain(|wanted| wanted.subscription != subscription);
    }

    /// The messages an update becomes for this client, one for each subscription.
    pub async fn messages(&self, update: &Update, daemon: &Daemon) -> Vec<DaemonFrame> {
        match update {
            Update::Agent(agent) => {
                let mut messages = self.agent(agent, &daemon.workspaces).await;
                // A workspace shows what its agents do.
                if let Some(workspace) = &agent.workspace_id {
                    messages.extend(self.workspace(workspace, daemon).await);
                }
                messages
            }
            Update::Workspace(id) => self.workspace(id, daemon).await,
            Update::Stream(news) => {
                let wanted = self.wanted();
                let wanted = wanted
                    .timelines
                    .iter()
                    .filter(|(_, ids)| ids.contains(&news.agent));
                let message = |(id, _): &(String, _)| match describe_agent::stream(news, id) {
                    Ok(message) => Some(session(SessionOutboundMessage::AgentStream(Box::new(
                        message,
                    )))),
                    Err(error) => {
                        tracing::error!(%error, agent = news.agent, "news does not fit the protocol");
                        None
                    }
                };
                wanted.filter_map(message).collect()
            }
        }
    }

    async fn agent(&self, agent: &Agent, workspaces: &Directory) -> Vec<DaemonFrame> {
        let subscriptions = self.wanted().agents.clone();
        if subscriptions.is_empty() {
            return vec![];
        }
        let place = placement(workspaces, agent.workspace_id.as_deref()).await;
        let described = describe_agent::agent(agent);
        let message = |id| {
            let upsert = AgentUpdateMessagePayloadUpsert {
                subscription_id: Some(id),
                kind: Default::default(),
                agent: described.clone(),
                project: Some(place.clone()),
                generation: None,
                seq: None,
            };
            session(SessionOutboundMessage::AgentUpdate(Box::new(
                AgentUpdateMessage {
                    r#type: Default::default(),
                    payload: AgentUpdateMessagePayload::Upsert(Box::new(upsert)),
                },
            )))
        };
        subscriptions.into_iter().map(message).collect()
    }

    async fn workspace(&self, id: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        if self.wanted().workspaces.is_empty() {
            return vec![];
        }
        let Some(entry) = daemon.workspaces.find(id).await else {
            return vec![];
        };
        let saved = entry.workspace.clone();
        let described = describe::listed(entry, &daemon.agents.all(false).await);
        let mut messages = vec![];
        for wanted in &mut self.wanted().workspaces {
            if !wanted.filter.fits(&saved) || wanted.told.get(id) == Some(&described) {
                continue;
            }
            wanted.told.insert(id.to_owned(), described.clone());
            let upsert = WorkspaceUpdateMessagePayloadUpsert {
                subscription_id: Some(wanted.subscription.clone()),
                kind: Default::default(),
                workspace: described.clone(),
                generation: None,
                seq: None,
            };
            messages.push(session(SessionOutboundMessage::WorkspaceUpdate(Box::new(
                WorkspaceUpdateMessage {
                    r#type: Default::default(),
                    payload: WorkspaceUpdateMessagePayload::Upsert(Box::new(upsert)),
                },
            ))));
        }
        messages
    }

    fn wanted(&self) -> std::sync::MutexGuard<'_, Wanted> {
        // Every change to the lists is a single step, so they are whole after a panic.
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub async fn placement(
    workspaces: &Directory,
    workspace: Option<&str>,
) -> Option<paseo_protocol::ProjectPlacementPayload> {
    let entry = workspaces.find(workspace?).await?;
    super::describe::placement(&entry)
}
