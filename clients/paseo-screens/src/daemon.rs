//! What the screens need of a daemon.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Task};
use paseo_client::files::open::News;
use paseo_client::files::{FileRead, ReadFile};
use paseo_client::{directory, terminals};
use paseo_protocol::{
    SessionInboundMessage, SubscribeTerminalRequest, SubscribeTerminalResponsePayload,
    TerminalDefaultColors, TerminalStreamExitPayload,
};
use paseo_terminal::session::Abilities;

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
    /// Opens a file, and tells what becomes of it for as long as it is open. It is not asked for
    /// before somebody looks at it.
    fn open_file(&self, file: ReadFile, hear: Hear<News>, cx: &mut App) -> Rc<dyn OpenFile>;
    /// Reads a file only once.
    fn read_file(&self, file: ReadFile, cx: &mut App) -> Task<Result<Arc<[u8]>, String>>;
}

/// A file that is open until this is dropped.
pub trait OpenFile {
    /// Whether somebody can see it. Whoever comes back is told what changed meanwhile.
    fn look(&self, looks: bool);
    /// Looks again after a failure.
    fn retry(&self);
    fn read(&self, cx: &mut App) -> Task<Result<FileRead, String>>;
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
    /// Whether it can add a workspace to a project without Git, and to none.
    pub adds_workspaces: bool,
    pub adds_loose_workspaces: bool,
    /// What it can do with terminals.
    pub terminals: Abilities,
    pub directory: directory::Shown,
}
