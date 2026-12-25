//! What the screens need of a daemon.

use std::pin::Pin;
use std::sync::Arc;

use gpui::{App, Task};
use paseo_client::prompts::When;
use paseo_client::upload::File;
use paseo_client::{Failure, directory, terminals};
use paseo_protocol::{
    ActiveTurnBehavior, AgentPermissionResponse, SessionInboundMessage, SubscribeTerminalRequest,
    SubscribeTerminalResponsePayload, TerminalDefaultColors, TerminalStreamExitPayload,
};
use paseo_terminal::profiles::{Launch, Profile};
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

pub trait Daemon {
    /// The user looks at the chat with this agent, and at no other.
    fn view(&self, agent: Option<&str>);
    /// These have a tab. The chats of all others can go.
    fn keep_open(&self, agents: Vec<String>);
    fn load_older(&self, agent: &str);
    /// Tries again to load a chat.
    fn retry(&self, agent: &str);
    /// The user has seen that the agent is done or has failed.
    fn clear_attention(&self, agent: &str);
    fn send(&self, agent: &str, text: String, when: When) -> Answer<()>;
    /// Stops the agent's turn.
    fn stop(&self, agent: &str) -> Answer<()>;
    /// Answers what the agent asked the user.
    fn answer(&self, agent: &str, request: &str, response: AgentPermissionResponse) -> Answer<()>;
    /// Takes back a message that waits. If `at_once`, it is gone from the list before the daemon
    /// agrees.
    fn withdraw(&self, agent: &str, message: &str, at_once: bool) -> Answer<Withdrawn>;
    /// Sends a message that waits before its turn comes. False if there was nothing to send.
    fn send_now(&self, agent: &str, message: &str, if_working: ActiveTurnBehavior) -> Answer<bool>;
    /// Tries again to load the messages that wait.
    fn retry_queue(&self, agent: &str);
    /// Tells which terminals a workspace has, now and after each change, until the task is dropped.
    fn list_terminals(
        &self,
        place: terminals::Place,
        hear: Hear<terminals::List>,
        cx: &mut App,
    ) -> Task<()>;
    /// Starts something in a new terminal, or the user's shell. `None` if the daemon made none and does not say
    /// why. An error is for the user to read, here and below.
    fn create_terminal(
        &self,
        place: terminals::Place,
        launch: Option<Launch>,
        colors: TerminalDefaultColors,
        cx: &mut App,
    ) -> Task<Result<Option<terminals::Terminal>, String>>;
    fn rename_terminal(&self, id: &str, title: &str, cx: &mut App) -> Task<Result<(), String>>;
    /// Ends the program in it. The terminal comes back if that fails.
    fn close_terminal(&self, id: &str);
    /// As above, but if it fails they come back only with the next change.
    fn close_terminals(&self, ids: Vec<String>);
    /// Starts a script of a workspace. Gives the ID of its terminal, if there is one.
    fn start_script(&self, workspace: &str, script: &str) -> Answer<Option<String>>;
    /// Ends a script by the terminal that it runs in.
    fn stop_script(&self, script: &str, terminal: &str) -> Answer<()>;
    /// Follows what a terminal shows, until the task is dropped.
    fn attach(
        &self,
        terminal: SubscribeTerminalRequest,
        hear: Hear<FromTerminal>,
        cx: &mut App,
    ) -> Task<()>;
    /// Something for a terminal. It keeps its place among these and what [`Self::attach`] asks.
    fn tell_terminal(&self, message: SessionInboundMessage);
    /// Gives a file to the daemon, which tells where it keeps it.
    fn send_file(&self, file: File, cx: &mut App) -> Task<Result<String, String>>;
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
    /// What it can do with terminals.
    pub terminals: Abilities,
    /// What the user can start in a new terminal.
    pub profiles: Vec<Profile>,
    /// The machine that it runs on as a URL has it, if the app reaches it directly.
    pub machine: Option<String>,
    pub directory: directory::Shown,
}
