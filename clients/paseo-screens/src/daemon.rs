//! What the screens need of a daemon.

use paseo_client::directory;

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
}

/// All that is known of a daemon, but for the chats.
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
    pub directory: directory::Shown,
}
