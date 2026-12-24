//! The one queue of messages to a client. Answers and updates share it, so that they arrive in
//! the order in which they happened.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use paseo_protocol::{
    AgentUpdateMessage, AgentUpdateMessagePayload, AgentUpdateMessagePayloadUpsert, DaemonFrame,
    SessionOutboundMessage,
};
use tokio::sync::{Notify, mpsc};

use super::describe_agent;
use super::server_info::session;
use crate::updates::{Update, Updates};
use crate::workspaces::Directory;

/// Messages a slow client may be behind. After that it is cut off, and reads the conversation
/// again when it comes back, so that it cannot fill the daemon's memory.
const LIMIT: usize = 4096;

pub enum Outgoing {
    Frame(Box<DaemonFrame>),
    Update(Arc<Update>),
}

#[derive(Clone)]
pub struct Outbox {
    queue: mpsc::Sender<Outgoing>,
    wanted: Arc<Mutex<Wanted>>,
}

/// What the client asked to hear about.
#[derive(Default)]
struct Wanted {
    agents: Vec<String>,
    timelines: Vec<(String, HashSet<String>)>,
}

pub struct Inbox {
    pub queue: mpsc::Receiver<Outgoing>,
    /// Told once if the client is too far behind.
    pub behind: Arc<Notify>,
}

impl Outbox {
    pub fn new(updates: &Updates) -> (Self, Inbox) {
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

    pub fn release(&self, subscription: &str) {
        let mut wanted = self.wanted();
        wanted.agents.retain(|id| id != subscription);
        wanted.timelines.retain(|(id, _)| id != subscription);
    }

    /// The messages an update becomes for this client, one for each subscription.
    pub async fn messages(&self, update: &Update, workspaces: &Directory) -> Vec<DaemonFrame> {
        match update {
            Update::Agent(agent) => {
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
