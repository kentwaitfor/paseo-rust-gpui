//! Tells connections what changed, in the order in which it happened.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use paseo_core::agents::{Agent, Answer, Going, Outcome, Reason, Request};
use paseo_core::timeline::{Item, Metric};
use paseo_protocol::CreationSnapshot;
use uuid::Uuid;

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
    /// The workspace with this id was opened or put away, or its repository changed.
    Workspace(String),
    /// The project with this id is new, not as before, or gone.
    Project(String),
    /// A project was removed, after its workspaces were put away.
    ProjectRemoved {
        project: String,
        workspaces: Vec<String>,
    },
    /// The messages that wait for the agent with this id are not as before.
    Queue(String),
    /// The user should look at an agent.
    Notice(Box<Notice>),
    /// The daemon's settings are not as before.
    Settings,
    /// A client came or went.
    Clients,
    /// The creation of a workspace or an agent came further.
    Creation(Box<CreationSnapshot>),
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

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Listener>> {
        // A listener that panicked leaves the list whole.
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}
