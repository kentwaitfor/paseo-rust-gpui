//! Tells connections what changed, in the order in which it happened.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use paseo_core::agents::letters::Sender;
use paseo_core::agents::news::End;
use paseo_core::agents::subagents::Subagent;
use paseo_core::agents::{Agent, Answer, Going, Outcome, Reason, Request};
use paseo_core::timeline::{Item, Metric, Retirement};
use paseo_protocol::CreationSnapshot;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::catalogs::Offer;

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Agent(Box<Agent>),
    /// The agent with this id was deleted.
    Removed {
        agent: String,
        workspace: Option<String>,
    },
    Stream(Box<Stream>),
    /// What goes on in the background of an agent is not as before.
    Background {
        agent: String,
        items: Vec<Going>,
    },
    /// Something new about a helper that an agent's provider started.
    Subagent(Box<SubagentUpdate>),
    /// The workspace with this id was opened or put away, or its repository changed.
    Workspace(String),
    /// The project with this id is new, not as before, or gone.
    Project(String),
    /// A project was removed, after its workspaces were put away.
    ProjectRemoved {
        project: String,
        workspaces: Vec<String>,
    },
    /// The messages that wait for the agent are not as before.
    Queue {
        agent: String,
        /// Who wrote those that will reach it without the user. `None` is the user.
        senders: Vec<Option<Sender>>,
    },
    /// A message came into the agent's queue. The user is `None`.
    Message {
        agent: String,
        sender: Option<Sender>,
    },
    /// The agent with this id is about to be archived or deleted.
    Leaves(String),
    /// The agent could not be deleted.
    Stays(String),
    Left(Box<Departure>),
    /// The user should look at an agent.
    Notice(Box<Notice>),
    /// The user went back to an earlier message, so the end of a conversation is gone.
    Retired(Retired),
    /// The daemon's settings are not as before.
    Settings,
    /// What the providers offer in a folder is not as before.
    Providers(Box<Offer>),
    /// The daemon has a password now, or has none any more.
    Password,
    /// A client came or went.
    Clients,
    /// The creation of a workspace or an agent came further.
    Creation(Box<CreationSnapshot>),
    /// No news. It only shows how far each connection came.
    Mark(Mark),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Retired {
    pub agent: String,
    pub epoch: String,
    /// How often this happened in the conversation so far.
    pub count: usize,
    pub retirement: Retirement,
    /// The connection that asked for it.
    pub by: Option<Uuid>,
}

/// An agent that was archived or deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct Departure {
    pub agent: String,
    pub title: Option<String>,
    pub end: End,
    /// The agent that did it, if it was one.
    pub by: Option<String>,
    /// It was in the middle of something, or messages waited for it.
    pub worked: bool,
    /// The messages that it never got, by their ids.
    pub missed: Vec<(String, Option<Sender>)>,
}

/// Dropped by a connection that has told everything that came before it.
#[derive(Debug, Clone)]
pub struct Mark {
    _held: mpsc::Sender<()>,
}

/// Marks say nothing, so they are all the same.
impl PartialEq for Mark {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub agent: String,
    pub workspace: String,
    pub reason: Reason,
    pub text: String,
    pub at: String,
    /// The connection that notifies the user. The first one that handles the notice decides, and
    /// the others go by that.
    pub notifies: OnceLock<Option<Uuid>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubagentUpdate {
    /// The agent that it helps, and the workspace of that agent.
    pub agent: String,
    pub workspace: Option<String>,
    pub id: String,
    pub news: SubagentNews,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SubagentNews {
    Described(Box<Subagent>),
    /// Something that it said or did.
    Row {
        provider: String,
        item: Item,
        at: String,
        seq: u64,
        epoch: String,
    },
    Removed,
}

/// Something new in an agent's conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub agent: String,
    pub provider: String,
    /// Rows that the daemon adds itself belong to no turn.
    pub turn: Option<String>,
    pub at: String,
    pub news: News,
}

#[derive(Debug, Clone, PartialEq)]
pub enum News {
    Started,
    /// The provider can go back to the conversation from now on, under this name.
    Saved(String),
    Row {
        item: Item,
        seq: u64,
        epoch: String,
        /// How often the user went back before this row.
        retirements: usize,
    },
    Ended {
        outcome: Outcome,
        metrics: Vec<Metric>,
        /// Another turn follows at once.
        next_turn: bool,
    },
    Asked(Box<Request>),
    Answered {
        request: String,
        answer: Answer,
    },
}

/// Takes an update without waiting. `false` means that it takes no more.
type Listener = Box<dyn Fn(&Arc<Update>) -> bool + Send>;

#[derive(Default)]
pub struct Updates {
    listeners: Mutex<Vec<Listener>>,
}

impl Updates {
    pub fn listen(&self, listener: impl Fn(&Arc<Update>) -> bool + Send + 'static) {
        self.lock().push(Box::new(listener));
    }

    pub fn publish(&self, update: Update) {
        let update = Arc::new(update);
        self.lock().retain(|listener| listener(&update));
    }

    /// Waits until every connection has told its client what was published before.
    pub async fn told(&self) {
        let (held, mut all) = mpsc::channel(1);
        self.publish(Update::Mark(Mark { _held: held }));
        // Nobody sends anything, so this ends when the last one drops its mark.
        let _ = all.recv().await;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Listener>> {
        // A listener that panicked leaves the list whole.
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn told_waits_for_the_slowest_connection() {
        let updates = Updates::default();
        updates.told().await;
        let (queue, mut waiting) = mpsc::unbounded_channel();
        updates.listen(move |update| queue.send(Arc::clone(update)).is_ok());
        updates.publish(Update::Settings);
        let told = updates.told();
        tokio::pin!(told);
        let soon = Duration::from_secs(1);
        assert!(tokio::time::timeout(soon, &mut told).await.is_err());
        drop(waiting.recv().await);
        assert!(tokio::time::timeout(soon, &mut told).await.is_err());
        drop(waiting.recv().await);
        told.await;
    }
}
