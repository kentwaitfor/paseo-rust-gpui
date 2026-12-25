//! What the screens need of a daemon.

use std::pin::Pin;
use std::sync::Arc;

use gpui::{App, Task};
use paseo_client::directory::{ArchiveWish, Choice, Notice};
use paseo_client::prompts::When;
use paseo_client::subagents::SubagentKey;
use paseo_client::{Failure, directory, terminals};
use paseo_protocol::{
    ActiveTurnBehavior, AgentPermissionResponse, SessionInboundMessage, SubscribeTerminalRequest,
    SubscribeTerminalResponsePayload, TerminalDefaultColors, TerminalStreamExitPayload,
};
use paseo_terminal::session::Abilities;

/// What a daemon says to something. Whoever asks lets this run to its end.
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, Failure>>>>;

/// What came of taking back a message that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Withdrawn {
    /// It does not wait any more. This is its text.
    Text(String),
    /// The agent gets it already.
    TooLate,
    /// Something else is done with it right now.
    Busy,
}

/// Whether the provider still has the chat of an agent as the daemon knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    Same,
    /// The daemon loaded the agent again, and left its chat as it was.
    Diverged,
}

pub trait Daemon {
    /// The user looks at the chat with this agent, and at no other. What its provider started comes
    /// to [`Screens::follow_subagents`](crate::Screens::follow_subagents) from now on.
    fn view(&self, agent: Option<&str>);
    /// These have a tab. The chats of all others can go.
    fn keep_open(&self, agents: Vec<String>);
    fn load_older(&self, agent: &str);
    /// The user looks at the chat of this subagent of a provider, and at no other. What is in it
    /// comes to [`Screens::follow_subagents`](crate::Screens::follow_subagents).
    fn view_subagent(&self, subagent: Option<&SubagentKey>);
    fn load_older_of_subagent(&self, subagent: &SubagentKey);
    /// Tries again to load a chat.
    fn retry(&self, agent: &str);
    /// The user has seen that the agent is done or has failed.
    fn clear_attention(&self, agent: &str);
    /// Tells which terminals a workspace has, now and after each change, until the task is dropped.
    fn list_terminals(
        &self,
        place: terminals::Place,
        hear: Hear<terminals::List>,
        cx: &mut App,
    ) -> Task<()>;
    /// Starts the user's shell in a new terminal. `None` if the daemon made none and does not say
    /// why. An error is for the user to read, here and below.
    fn create_terminal(
        &self,
        place: terminals::Place,
        colors: TerminalDefaultColors,
        cx: &mut App,
    ) -> Task<Result<Option<terminals::Terminal>, String>>;
    fn rename_terminal(&self, id: &str, title: &str, cx: &mut App) -> Task<Result<(), String>>;
    /// Ends the program in it. The terminal comes back if that fails.
    fn close_terminal(&self, id: &str);
    /// As above, but if it fails they come back only with the next change.
    fn close_terminals(&self, ids: Vec<String>);
    /// Follows what a terminal shows, until the task is dropped.
    fn attach(
        &self,
        terminal: SubscribeTerminalRequest,
        hear: Hear<FromTerminal>,
        cx: &mut App,
    ) -> Task<()>;
    /// Something for a terminal. It keeps its place among these and what [`Self::attach`] asks.
    fn tell_terminal(&self, message: SessionInboundMessage);
    fn send(&self, agent: &str, text: String, when: When) -> Answer<()>;
    /// Stops the agent's turn.
    fn stop(&self, agent: &str) -> Answer<()>;
    /// Answers what the agent asked the user.
    fn answer(&self, agent: &str, request: &str, response: AgentPermissionResponse) -> Answer<()>;
    /// Archives an agent, or makes it active again. It shows in the directory at once, and is as
    /// before if the daemon says no. It goes on if the answer is dropped.
    fn archive(&self, wish: ArchiveWish) -> Answer<History>;
    /// The same for several agents, with as few requests as possible.
    fn archive_all(&self, wishes: Vec<ArchiveWish>) -> Vec<Answer<History>>;
    /// Archives what the provider of an agent started, but for what still runs. They are gone at
    /// once, and come back if the daemon says no.
    ///
    /// `starter` is the subagent whose list they are in, if all that are done there are archived.
    fn archive_subagents(&self, agent: &str, ids: Vec<String>, starter: Option<&str>)
    -> Answer<()>;
    /// Makes an agent that another one started stand for itself.
    fn detach(&self, agent: &str) -> Answer<()>;
    /// Takes back a message that waits. If `at_once`, it is gone from the list before the daemon
    /// agrees.
    fn withdraw(&self, agent: &str, message: &str, at_once: bool) -> Answer<Withdrawn>;
    /// Sends a message that waits before its turn comes. False if there was nothing to send.
    fn send_now(&self, agent: &str, message: &str, if_working: ActiveTurnBehavior) -> Answer<bool>;
    /// Chooses something for an agent, such as another model. The provider can have something to say
    /// about it.
    fn choose(&self, agent: &str, choice: Choice) -> Answer<Option<Notice>>;
    /// Tells [`Screens::follow_providers`](crate::Screens::follow_providers) from now on which
    /// providers there are for agents in this folder, and in no other.
    fn follow_providers(&self, folder: Option<&str>);
    /// Tries again to load the messages that wait.
    fn retry_queue(&self, agent: &str);
}

/// Gets what comes later.
pub type Hear<T> = Box<dyn FnMut(T, &mut App)>;

#[derive(Debug, Clone)]
pub enum FromTerminal {
    Answer(SubscribeTerminalResponsePayload),
    /// It can't be followed, for this reason. Nothing more comes.
    Refused(String),
    Ended(TerminalStreamExitPayload),
    /// What the program wrote, as `paseo-terminal` reads it.
    Frame(Arc<[u8]>),
}

/// All that is known of a daemon, but for the chats and the terminals.
#[derive(Debug, Clone, Default)]
pub struct Told {
    /// The id that it gives itself. `None` as long as it is away. What it said about itself before
    /// still counts then.
    pub host: Option<String>,
    pub is_connected: bool,
    /// Whether it says when a workspace was made and last used.
    pub has_times: bool,
    /// Whether it keeps messages until the agent is done with its turn.
    pub has_queue: bool,
    /// Whether it can add a workspace to a project without Git, and to none.
    pub adds_workspaces: bool,
    pub adds_loose_workspaces: bool,
    /// Whether it can make a subagent stand for itself.
    pub detaches: bool,
    /// Whether it tells what the subagents of a provider say and do.
    pub shows_subagents: bool,
    /// What it can do with terminals.
    pub terminals: Abilities,
    pub directory: directory::Shown,
}
