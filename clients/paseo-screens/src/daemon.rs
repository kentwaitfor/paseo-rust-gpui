//! What the screens need of a daemon.

use std::collections::{BTreeMap, BTreeSet};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Task};
use paseo_changes::{Comparison, Diff, File as ChangedFile};
use paseo_chat::find::Page;
use paseo_chat::outline::Prompts;
use paseo_client::chat::Place;
use paseo_client::checkouts::branches::{NotSwitched, Stash};
use paseo_client::checkouts::checks::{About, Telling};
use paseo_client::checkouts::{
    Action, ActionKind, Activity, CheckoutStatus, Commits, Fetched, Progress, PullRequestStatus,
};
use paseo_client::creation::{Boundary, NewAgent};
use paseo_client::directory::{Agent, ArchiveWish, Choice, Notice, Wanted};
use paseo_client::files::folders::{Change as FileChange, Folders, Found, Listed, NotChanged};
use paseo_client::files::open::{News, Trouble, Version};
use paseo_client::files::{FileRead, Folder, Read, ReadFile};
use paseo_client::prompts::{Draft, When};
use paseo_client::references::Found as Reference;
use paseo_client::resume::NoCommand;
use paseo_client::subagents::SubagentKey;
use paseo_client::upload::File;
use paseo_client::{Failure, directory, terminals};
use paseo_composer::profiles::roster::Change;
use paseo_composer::{Available, Setup};
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachment, AgentAttachmentText, AgentPermissionResponse,
    AgentRewindMode, AgentSnapshotPayload, CheckoutCheckDetails,
    ListCommandsResponsePayloadCommandsItem, QueuedProviderSwitch, SessionInboundMessage,
    SubscribeTerminalRequest, SubscribeTerminalResponsePayload, TerminalDefaultColors,
    TerminalStreamExitPayload, UploadedFileAttachment,
};
use paseo_terminal::profiles::{Launch, Profile};
use paseo_terminal::session::Abilities;
use paseo_ui::download;
use paseo_workspaces::{
    Abilities as WorkspaceAbilities, AgentId, AgentKey, Folder as FolderId, HostId, OnHost,
    TerminalId, adding, importing,
};

use crate::adding::AddsProjects;
use crate::away::KnowsArchived;
use crate::changing::ChangesWorkspaces;
use crate::importing::ImportsSessions;
use crate::labels::LabelsWorkspaces;
use crate::removing::RemovesProjects;
use crate::workspace_archives::ArchivesWorkspaces;

use crate::background_work::BackgroundWork;
use crate::center::SearchesArchive;
use crate::setups::{PreparesWorktrees, SetupAbilities};
use crate::workspaces::{Machine, Workspaces};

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

/// Whether the provider still has the chat of an agent as the daemon knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    Same,
    /// The daemon loaded the agent again, and left its chat as it was.
    Diverged,
}

pub trait Daemon:
    AddsProjects
    + ArchivesWorkspaces
    + BackgroundWork
    + ChangesWorkspaces
    + ImportsSessions
    + KnowsArchived
    + LabelsWorkspaces
    + PreparesWorktrees
    + RemovesProjects
    + SearchesArchive
    + Workspaces
{
    /// The user looks at the chats with these agents, and at no others. What their providers started comes
    /// to [`Screens::follow_subagents`](crate::Screens::follow_subagents) from now on, and what they run
    /// in the background to [`Screens::follow_background_work`](crate::Screens::follow_background_work).
    fn view(&self, agents: &BTreeSet<AgentId>);
    /// These have a tab. The chats of all others can go.
    fn keep_open(&self, agents: Vec<AgentId>);
    fn load_older(&self, agent: &AgentId);
    /// The user looks at the chats of these subagents of providers, and at no others. What is in them
    /// comes to [`Screens::follow_subagents`](crate::Screens::follow_subagents).
    fn view_subagents(&self, subagents: &BTreeSet<SubagentKey>);
    fn load_older_of_subagent(&self, subagent: &SubagentKey);
    /// Tries again to load a chat.
    fn retry(&self, agent: &AgentId);
    /// The user has seen that the agent is done or has failed.
    fn clear_attention(&self, agent: &AgentId) -> Answer<()>;
    /// Starts an agent with its first prompt, and tells its ID.
    fn start_agent(&self, new: NewAgent) -> Answer<String>;
    /// Gets what a new agent has to know to go on from a chat.
    fn fork_context(&self, agent: &AgentId, boundary: Boundary) -> Answer<AgentAttachmentText>;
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
    fn rename_terminal(
        &self,
        id: &TerminalId,
        title: &str,
        cx: &mut App,
    ) -> Task<Result<(), String>>;
    /// Ends the program in it. The terminal comes back if that fails.
    fn close_terminal(&self, id: &TerminalId);
    /// As above, but if it fails they come back only with the next change.
    fn close_terminals(&self, ids: Vec<TerminalId>);
    /// Starts a script of a workspace. Gives the ID of its terminal, if there is one.
    fn start_script(&self, workspace: &str, script: &str) -> Answer<Option<String>>;
    /// Ends a script by the terminal that it runs in.
    fn stop_script(&self, script: &str, terminal: &TerminalId) -> Answer<()>;
    /// Follows what a terminal shows, until the task is dropped.
    fn attach(
        &self,
        terminal: SubscribeTerminalRequest,
        hear: Hear<FromTerminal>,
        cx: &mut App,
    ) -> Task<()>;
    /// Something for a terminal. It keeps its place among these and what [`Self::attach`] asks.
    fn tell_terminal(&self, message: SessionInboundMessage);
    fn send(
        &self,
        agent: &AgentId,
        draft: Draft,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>>;
    /// Stops the agent's turn.
    fn stop(&self, agent: &AgentId) -> Answer<()>;
    /// Answers what the agent asked the user.
    fn answer(
        &self,
        agent: &AgentId,
        request: &str,
        response: AgentPermissionResponse,
    ) -> Answer<()>;
    /// Lets the agent go back to before a message. The chat follows when the daemon tells it.
    fn rewind(&self, agent: &AgentId, message: &str, mode: AgentRewindMode) -> Answer<()>;
    /// Looks for a text in all of an agent's chat. The next page starts at the cursor.
    fn search(&self, agent: &AgentId, query: &str, cursor: Option<i64>) -> Answer<Page>;
    /// All prompts of an agent's chat, also those that are not loaded.
    fn list_prompts(&self, agent: &AgentId) -> Answer<Prompts>;
    /// Gets the end of a chat whose newer pages are not loaded. The chat itself tells when that is over.
    fn return_to_end(&self, agent: &AgentId);
    /// Gets the part of a chat around this place. The chat itself tells when that is over.
    fn jump(&self, agent: &AgentId, to: Place);
    /// Archives an agent, or makes it active again. It shows in the directory at once, and is as
    /// before if the daemon says no. It goes on if the answer is dropped.
    fn archive(&self, wish: ArchiveWish) -> Answer<History>;
    /// The same for several agents, with as few requests as possible.
    fn archive_all(&self, wishes: Vec<ArchiveWish>) -> Vec<Answer<History>>;
    /// Archives what the provider of an agent started, but for what still runs. They are gone at
    /// once, and come back if the daemon says no.
    ///
    /// `starter` is the subagent whose list they are in, if all that are done there are archived.
    fn archive_subagents(
        &self,
        agent: &AgentId,
        ids: Vec<String>,
        starter: Option<&str>,
    ) -> Answer<()>;
    /// Lets the daemon load an agent again, and gets what is new in its chat.
    fn reload(&self, agent: &AgentId) -> Answer<History>;
    fn rename_agent(&self, agent: &AgentId, name: &str) -> Answer<()>;
    /// The command that goes on with an agent's chat in a terminal, without Paseo.
    fn resume_command(&self, agent: &AgentSnapshotPayload) -> Result<String, NoCommand>;
    /// Makes an agent that another one started stand for itself.
    fn detach(&self, agent: &AgentId) -> Answer<()>;
    /// Takes back a message that waits. If `at_once`, it is gone from the list before the daemon
    /// agrees.
    fn withdraw(&self, agent: &AgentId, message: &str, at_once: bool) -> Answer<Withdrawn>;
    /// Sends a message that waits before its turn comes. False if there was nothing to send.
    fn send_now(
        &self,
        agent: &AgentId,
        message: &str,
        if_working: ActiveTurnBehavior,
    ) -> Answer<bool>;
    /// Chooses something for an agent, such as another model. The provider can have something to say
    /// about it.
    fn choose(&self, agent: &AgentId, choice: Choice) -> Answer<Option<Notice>>;
    /// Tells [`Screens::follow_providers`](crate::Screens::follow_providers) from now on which
    /// providers there are for agents in these folders, and in no others.
    fn follow_providers(&self, folders: &BTreeSet<FolderId>);
    /// Looks again whether a provider works for agents in this folder.
    fn retry_provider(&self, folder: &FolderId, provider: &str) -> Answer<()>;
    /// Asks which options an agent would have.
    fn options(&self, setup: Setup) -> Answer<Available>;
    /// The commands that the provider of an agent knows.
    fn list_commands(
        &self,
        agent: &AgentId,
        setup: Option<&Setup>,
    ) -> Answer<Vec<ListCommandsResponsePayloadCommandsItem>>;
    /// Files and folders in a folder that fit a text, best first.
    fn search_files(&self, folder: &str, text: &str) -> Answer<Vec<Found>>;
    /// The path from a folder on of a file in it whose path ends with a text. `None` if there is none.
    fn find_file(&self, folder: &str, ending: &str) -> Answer<Option<String>>;
    /// What is in a folder. It fails if the path does not lead to one.
    fn list_folder(&self, workspace: &str, path: &str) -> Answer<Folder>;
    /// Tells the address that the repository of a folder comes from, now and after each change, until
    /// the task is dropped. `None` if there is none.
    fn follow_remote(&self, folder: &str, hear: Hear<Option<String>>, cx: &mut App) -> Task<()>;
    /// As above, where it is hosted, such as "gitlab". `None` if the daemon does not say it.
    fn follow_forge(&self, folder: &str, hear: Hear<Option<String>>, cx: &mut App) -> Task<()>;
    /// Issues and change requests in the repository of a folder that fit a text.
    fn search_references(&self, folder: &str, text: &str) -> Answer<Vec<Reference>>;
    /// Keeps files on its machine, so that they can go with a message.
    fn keep_files(&self, files: Vec<File>) -> Answer<Vec<UploadedFileAttachment>>;
    /// Gets a file from its machine.
    fn read_file(&self, file: ReadFile) -> Answer<Read>;
    /// Tries again to load the messages that wait.
    fn retry_queue(&self, agent: &AgentId);
    /// Gives a file to the daemon, which tells where it keeps it.
    fn send_file(&self, file: File, cx: &mut App) -> Task<Result<String, String>>;
    /// One that no profile has yet.
    fn new_profile_id(&self) -> String;
    /// Changes which agent profiles there are. False if there is nothing to change, or if the daemon
    /// has not told its settings yet.
    fn change_profiles(&self, change: Change) -> Answer<bool>;
    /// Opens a file, and tells what becomes of it for as long as it is open. It is not asked for
    /// before somebody looks at it.
    fn open_file(&self, file: ReadFile, hear: Hear<News>, cx: &mut App) -> Rc<dyn OpenFile>;
    /// Keeps a file on this device, where the user wants it, and tells how far that is. It is done
    /// once the file is here, also if the user is still asked where to put it.
    fn download(
        &self,
        file: ReadFile,
        hear: Hear<download::Progress>,
        cx: &mut App,
    ) -> Task<Result<(), String>>;
    /// Tells what is known of the folders of a workspace. None is asked for before somebody lists it.
    fn folders(&self, workspace: &str, hear: Hear<Folders>, cx: &mut App) -> Rc<dyn Tree>;
    /// Follows how a folder is checked out.
    fn checkout(&self, folder: &str, hear: Hear<FromCheckout>, cx: &mut App) -> Rc<dyn Checkout>;
}

/// The folders of a workspace. All paths are from there on. What becomes known of them is told
/// before the answer to any of these, and not after this is dropped.
pub trait Tree {
    fn list(&self, folder: &str, cx: &mut App) -> Task<Listed>;
    /// Whoever refreshes lists the others again.
    fn forget_all_but(&self, folders: Vec<String>);
    /// Says where the file or folder is now, once the folder that it is in was listed again.
    fn change(&self, change: FileChange, cx: &mut App) -> Task<Result<String, NotChanged>>;
    fn search(&self, text: &str, at_most: u32, cx: &mut App) -> Task<Result<Vec<Found>, String>>;
}

/// A folder as Git sees it. It is followed until this is dropped.
pub trait Checkout {
    /// Follows also what changed, for as long as somebody sees it.
    fn look(&self, at: Option<Look>, cx: &mut App);
    /// Follows also which commits there are, for as long as somebody wants to know.
    fn list_commits(&self, wants: bool, cx: &mut App);
    /// Follows also what people wrote about the pull request, for as long as somebody wants to know.
    fn follow_activity(&self, wants: bool, cx: &mut App);
    /// More about a check, or about a pipeline and its jobs. `None` if it is gone.
    fn tell_check(
        &self,
        about: About,
        cx: &mut App,
    ) -> Task<Result<Option<CheckoutCheckDetails>, String>>;
    /// What a commit changed in a file. `None` if the daemon has no text of it to show.
    fn file_in_commit(
        &self,
        sha: &str,
        path: &str,
        cx: &mut App,
    ) -> Task<Result<Option<ChangedFile>, String>>;
    /// Ends when it is done and all that is followed is up to date.
    fn run(&self, action: Action, cx: &mut App) -> Task<Result<(), String>>;
    fn branches(&self, cx: &mut App) -> Task<Result<Vec<String>, String>>;
    fn switch(&self, branch: &str, cx: &mut App) -> Task<Result<(), NotSwitched>>;
    /// Puts everything aside that is not committed. `branch` is where it belongs.
    fn put_aside(&self, branch: Option<&str>, cx: &mut App) -> Task<Result<(), String>>;
    /// What was put aside on a branch.
    fn stash_of(&self, branch: &str, cx: &mut App) -> Task<Result<Option<Stash>, String>>;
    fn bring_back(&self, stash: Stash, cx: &mut App) -> Task<Result<(), String>>;
    /// Whole references that fit a text and can be the base.
    fn bases(&self, text: &str, cx: &mut App) -> Task<Result<Vec<String>, String>>;
    /// Gives a workspace in this folder another base.
    fn set_base(&self, workspace_id: &str, base: &str, cx: &mut App) -> Task<Result<(), String>>;
}

/// Which changes somebody sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub comparison: Comparison,
    pub ignores_spaces: bool,
}

/// What is known of a checkout now.
#[derive(Debug, Clone)]
pub enum FromCheckout {
    Status(Fetched<CheckoutStatus>),
    PullRequest(Fetched<PullRequestStatus>),
    Commits(Fetched<Commits>),
    /// What people wrote about the pull request, and what of it to show.
    Activity(Fetched<Activity>, Option<Arc<Activity>>),
    Changes(Diff),
    /// Of the actions that are not idle.
    Progress(BTreeMap<ActionKind, Progress>),
}

/// A file that is open until this is dropped.
pub trait OpenFile {
    /// Whether somebody can see it. Whoever comes back is told what changed meanwhile.
    fn look(&self, looks: bool);
    /// Looks again after a failure.
    fn retry(&self);
    fn read(&self, cx: &mut App) -> Task<Result<FileRead, String>>;
    /// Without `force`, this only goes over the version that was read or written last. A write that
    /// was asked for is still done after this is dropped.
    fn write(&self, text: &str, force: bool, cx: &mut App) -> Task<Result<Version, Trouble>>;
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
    pub machine: Machine,
    pub is_connected: bool,
    /// What its machine is called.
    pub name: Option<String>,
    /// Whether it says when a workspace was made and last used.
    pub has_times: bool,
    /// Whether it keeps messages until the agent is done with its turn.
    pub has_queue: bool,
    /// Whether an agent can go on with another provider.
    pub switches_providers: bool,
    /// Whether it lists the prompts of a chat, for the outline beside it.
    pub lists_prompts: bool,
    /// Whether it keeps agent profiles, and an agent can go on with one.
    pub keeps_profiles: bool,
    /// Whether it forks a chat after any row, and not only after a reply with an ID.
    pub forks_by_row: bool,
    /// Whether it can add a workspace to a project without Git, and to none.
    pub adds_workspaces: bool,
    pub adds_loose_workspaces: bool,
    /// Whether it lists the worktrees of a repository.
    pub lists_worktrees: bool,
    /// Whether it can both start a new branch from a base and work on the base itself.
    pub chooses_actions: bool,
    /// Whether it can make a subagent stand for itself.
    pub detaches: bool,
    /// Whether it tells what the subagents of a provider say and do.
    pub shows_subagents: bool,
    /// What it can do with terminals.
    pub terminals: Abilities,
    /// What it can do for new projects.
    pub projects: adding::Abilities,
    /// And with the sessions of its providers.
    pub sessions: importing::Abilities,
    pub workspaces: WorkspaceAbilities,
    /// Whether its workspaces can have labels.
    pub has_labels: bool,
    /// What the user can start in a new terminal.
    pub profiles: Vec<Profile>,
    /// The machine that it runs on as a URL has it, if the app reaches it directly.
    pub url_host: Option<String>,
    /// What it can do with folders.
    pub can: Can,
    /// What it can do with its archive.
    pub archive: paseo_command_center_contents::Can,
    pub setups: SetupAbilities,
    pub directory: directory::Shown,
}

impl Told {
    /// Whether this is what that daemon told.
    pub(crate) fn is_of(&self, host: &HostId) -> bool {
        self.host.as_ref() == Some(&host.0)
    }

    /// What this daemon calls it. `None` if it belongs to another one.
    pub(crate) fn own<'a, T>(&self, key: &'a OnHost<T>) -> Option<&'a T> {
        self.is_of(key.host()).then(|| key.id())
    }

    pub(crate) fn agent(&self, key: &AgentKey) -> Option<&Agent> {
        self.directory.agents.get(self.own(key)?.as_str())
    }

    /// Whether the agent is about to be archived, or to be active again.
    pub(crate) fn archiving(&self, key: &AgentKey) -> Option<Wanted> {
        let own = self.own(key)?.as_str();
        self.directory.archiving.get(own).copied()
    }
}

/// What a daemon can do with folders. Older ones can't do all of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is told and used by itself"
)]
pub struct Can {
    pub change_files: bool,
    pub duplicate_files: bool,
    pub list_commits: bool,
    /// Read everything about a checkout again.
    pub refresh: bool,
    pub discard: bool,
    pub set_base: bool,
    pub set_auto_merge: bool,
    /// Work with others than GitHub.
    pub use_other_forges: bool,
    /// Tell more about the checks of a pull request.
    pub tell_checks: Telling,
}
