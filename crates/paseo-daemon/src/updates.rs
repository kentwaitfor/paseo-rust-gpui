//! Tells connections what changed, in the order in which it happened.

use std::sync::{Arc, Mutex, PoisonError};

use paseo_core::agents::Going;
use paseo_core::agents::letters::Sender;
use paseo_protocol::CreationSnapshot;
use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

use crate::agents::Snapshot;
use crate::catalogs::Offer;
use crate::program_updates::UpdateNews;
use crate::setups::SetupNews;
use crate::workspaces::LabelNews;

mod agents;
mod conversations;
mod terminals;

pub use agents::{Departure, Notice, SubagentNews, SubagentUpdate};
pub use conversations::{News, Retired, Stream};
pub use terminals::TerminalNotice;

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Agent(Snapshot),
    /// The same once more for the client that archived the agent, in the form of a saved one.
    AsSaved(Snapshot),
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
    /// The workspace with this id is new, and its first agent is about to start. Clients see it as running when they
    /// first hear of it, because it would be among those that are done until then.
    Expects(String),
    /// The workspace with this id comes back. Clients hear nothing of it until its agents are back too, so that they
    /// never show it without them.
    Returns(String),
    /// That is over. What it is like now follows.
    Returned(String),
    /// What Git says about this folder is not as before.
    Checkout(String),
    /// The project with this id is new, not as before, or gone.
    Project(String),
    /// A project was removed, after its workspaces were put away.
    ProjectRemoved {
        project: String,
        workspaces: Vec<String>,
    },
    /// A label is new, not as before, or gone.
    Label(Box<LabelNews>),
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
    /// The agent was gone already, and messages for it were still in the queue.
    Missed(Box<Departure>),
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
    /// The setup of a new worktree came further.
    Setup(Box<SetupNews>),
    /// The update of a provider's program came further.
    Program(Box<UpdateNews>),
    /// The terminals in this folder are not as before.
    Terminals {
        cwd: String,
    },
    /// The scripts of the workspace with this id are not as before.
    Scripts(String),
    /// Another terminal belongs to a script now.
    ScriptTerminals,
    /// The `paseo.json` in this folder is not as before.
    ProjectConfig(String),
    /// The user should look at a terminal.
    TerminalNotice(Box<TerminalNotice>),
    /// No news. It only shows how far each connection came.
    Mark(Mark),
}

/// Who tells the user of a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// They see it already.
    Nobody,
    /// The connection with this name.
    Client(Uuid),
    /// They are at none of the clients.
    Phones,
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

/// Takes an update without waiting. `false` means that it takes no more.
type Listener = Box<dyn Fn(&Arc<Update>) -> bool + Send>;

#[derive(Default)]
pub struct Updates {
    listeners: Mutex<Vec<Listener>>,
    /// Told when a client may look at another workspace.
    pub looks: Arc<Notify>,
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
