//! What the screens need of a daemon.

use std::pin::Pin;

use paseo_client::directory::{Choice, Notice};
use paseo_client::files::{Read, ReadFile};
use paseo_client::prompts::{Draft, When};
use paseo_client::upload::File;
use paseo_client::{Failure, directory};
use paseo_composer::{Available, Setup};
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachment, AgentPermissionResponse, AgentRewindMode,
    QueuedProviderSwitch, UploadedFileAttachment,
};

/// What a daemon says to something. Whoever asks lets this run to its end.
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, Failure>>>>;

/// What came of a message.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivery {
    pub result: Result<(), Failure>,
    /// This can also be if the message failed.
    pub switched: Switched,
}

/// Whether an agent goes on with another provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    No,
    /// It will, once the message had its turn.
    Later,
    To(String),
}

/// A message that waited.
#[derive(Debug, Clone, PartialEq)]
pub struct Waited {
    pub text: String,
    pub attachments: Vec<AgentAttachment>,
    pub switch: Option<QueuedProviderSwitch>,
}

/// What came of taking back a message that waits.
#[derive(Debug, Clone, PartialEq)]
pub enum Withdrawn {
    /// It does not wait any more. This is what it said.
    Message(Box<Waited>),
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
    fn send(
        &self,
        agent: &str,
        draft: Draft,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>>;
    /// Stops the agent's turn.
    fn stop(&self, agent: &str) -> Answer<()>;
    /// Answers what the agent asked the user.
    fn answer(&self, agent: &str, request: &str, response: AgentPermissionResponse) -> Answer<()>;
    /// Lets the agent go back to before a message. The chat follows when the daemon tells it.
    fn rewind(&self, agent: &str, message: &str, mode: AgentRewindMode) -> Answer<()>;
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
    /// Looks again whether a provider works for agents in this folder.
    fn retry_provider(&self, folder: &str, provider: &str) -> Answer<()>;
    /// Asks which options an agent would have.
    fn options(&self, setup: Setup) -> Answer<Available>;
    /// Keeps files on its machine, so that they can go with a message.
    fn keep_files(&self, files: Vec<File>) -> Answer<Vec<UploadedFileAttachment>>;
    /// Gets a file from its machine.
    fn read_file(&self, file: ReadFile) -> Answer<Read>;
    /// Tries again to load the messages that wait.
    fn retry_queue(&self, agent: &str);
}

/// All that is known of a daemon, but for the chats.
#[derive(Debug, Clone, Default)]
pub struct Told {
    /// The id that it gives itself. `None` until it was there for the first time.
    pub host: Option<String>,
    pub is_connected: bool,
    /// Whether it says when a workspace was made and last used.
    pub has_times: bool,
    /// Whether it keeps messages until the agent is done with its turn.
    pub has_queue: bool,
    /// Whether an agent can go on with another provider.
    pub switches_providers: bool,
    /// Whether it can add a workspace to a project without Git, and to none.
    pub adds_workspaces: bool,
    pub adds_loose_workspaces: bool,
    pub directory: directory::Shown,
}
