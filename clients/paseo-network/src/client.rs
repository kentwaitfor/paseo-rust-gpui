//! What an app uses.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use paseo_changes::{Diff, Wish};
use paseo_client::address::Address;
use paseo_client::background_work::{self, BackgroundWork};
use paseo_client::chat::Place;
use paseo_client::chats::{self, Around, Chats};
use paseo_client::checkouts::{self, Checkouts};
use paseo_client::connection::{Effect, MeasurementId, QuestionId, SocketId, SubscriptionId};
use paseo_client::daemon_config::{self, DaemonConfig};
use paseo_client::directory::{self, Directory, Intent, IntentId, StopId, WishId, WishNews};
use paseo_client::files::open::OpenFiles;
use paseo_client::files::{self, Folder, Read, ReadFile};
use paseo_client::hello::Rejection;
use paseo_client::hello::{Introduction, ServerInfo};
use paseo_client::presence::{Focus, Presence};
use paseo_client::prompts::{Draft, check_size};
use paseo_client::subagents::{self, Subagents};
use paseo_client::synced::{Collection, Lists, Overlay, OverlayId, Resource, Shown, WatchId};
use paseo_client::terminals::{self, Terminals};
use paseo_client::time::Moment;
use paseo_client::upload::File;
use paseo_client::{Ask, Connection, Failure, Question, Settings, State};
use paseo_protocol::{
    AgentSnapshotPayload, CreationSnapshotWorkspace, FileUploadRequest, FileUploadResponsePayload,
    MutableDaemonConfig, MutableDaemonConfigPatch, RefreshAgentRequestMessage,
    SessionInboundMessage, SessionOutboundMessage, SubscribeTerminalResponsePayload,
    UploadedFileAttachment, WorkspaceProjectDescriptorPayload,
};
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, WeakUnboundedSender, unbounded_channel,
};
use tokio::sync::{oneshot, watch};
use web_time::{Instant, SystemTime, UNIX_EPOCH};

use crate::archiving::Wishes;
use crate::changes::{Beside, Views};
use crate::network::{Network, Report, Reports, Socket};
use crate::prompts::refused;
use crate::providers::Held;
use crate::shelf::{Answer, Kept};
use crate::tunnel::{Steps, Tunnel};

/// How many bytes may wait in the socket before a file has to.
const ENOUGH_WAITS: usize = 1024 * 1024;
/// How long until the next look whether the socket has room again.
const ROOM_AGAIN: Duration = Duration::from_millis(10);

/// A connection to one daemon. Copies share it, and it closes when the last one is gone.
#[derive(Clone)]
pub struct Client {
    address: watch::Receiver<Address>,
    pub(crate) orders: UnboundedSender<Order>,
    status: watch::Receiver<Status>,
    directory: watch::Receiver<directory::Shown>,
    chats: watch::Receiver<chats::Shown>,
    pub(crate) held: Arc<Held>,
    pub(crate) checkouts: watch::Receiver<checkouts::Shown>,
    pub(crate) terminals: watch::Receiver<terminals::Shown>,
    pub(crate) subagents: watch::Receiver<subagents::Shown>,
    pub(crate) background_work: watch::Receiver<background_work::Shown>,
    config: watch::Receiver<daemon_config::Shown>,
}

/// How the connection is right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub state: State,
    /// What the daemon said about itself, while connected.
    pub server: Option<Arc<ServerInfo>>,
    pub last_error: Option<String>,
    /// Why the daemon does not take the app in.
    pub rejection: Option<Rejection>,
    /// How long the daemon took to answer the last regular check.
    pub round_trip: Option<Duration>,
    /// It was connected before, or is now.
    pub was_reached: bool,
}

impl Status {
    /// The daemon never answered, and nothing says that it doesn't want the app. As in Paseo, the app still only waits
    /// for it then, and has nothing to complain about.
    pub fn is_awaited(&self) -> bool {
        let is_down = matches!(self.state, State::Disconnected { .. });
        is_down && !self.was_reached && self.rejection.is_none()
    }
}

/// Everything that happens, in the order in which it happens.
#[derive(Debug, Clone)]
pub enum News {
    State(State),
    Message(Arc<SessionOutboundMessage>),
    Bytes(Arc<[u8]>),
    /// For the log: something from the daemon could not be read in full.
    Unreadable(String),
}

type ListWork = Box<dyn FnOnce(&mut Lists, &mut Connection, Moment) + Send>;
type DirectoryWork = Box<dyn FnOnce(&mut Directory, &mut Connection, Moment) + Send>;
type ChatWork = Box<dyn FnOnce(&mut Chats, &mut Around<'_>) + Send>;
type FileWork = Box<dyn FnOnce(&mut OpenFiles, &mut Connection, Moment) + Send>;
type CheckoutWork = Box<dyn FnOnce(&mut Checkouts, &mut Connection, Moment) + Send>;
type TerminalWork = Box<dyn FnOnce(&mut Terminals, &mut Connection, Moment) + Send>;
type InBackground = Box<dyn FnOnce(&mut BackgroundWork, &mut Connection, Moment) + Send>;
type PresenceWork = Box<dyn FnOnce(&mut Presence, &mut Connection, Moment) + Send>;
type SubagentWork = Box<dyn FnOnce(&mut Subagents, &mut Connection, Moment) + Send>;
type Answered = oneshot::Sender<Result<Arc<SessionOutboundMessage>, Failure>>;

pub(crate) enum Order {
    Connect(oneshot::Sender<Result<(), Failure>>),
    CameToFront,
    SetReconnects(bool),
    MoveTo(Address, oneshot::Sender<Result<(), Failure>>),
    KeepIn(Kept),
    Close,
    Ask(Question, Answered),
    Upload(File, Answered),
    ReadFile(ReadFile, oneshot::Sender<Result<Read, Failure>>),
    Tell(
        Box<SessionInboundMessage>,
        oneshot::Sender<Result<(), Failure>>,
    ),
    SendBytes(Vec<u8>, oneshot::Sender<Result<(), Failure>>),
    Measure(Duration, oneshot::Sender<Result<Duration, Failure>>),
    Subscribe(Question, Ticket, UnboundedSender<Heard>),
    Unsubscribe(Ticket),
    Follow(UnboundedSender<News>),
    WithLists(ListWork),
    /// Somebody wants the directory, or does not any more.
    WantDirectory(bool),
    WithDirectory(DirectoryWork),
    Archive(Wishes),
    HurryArchiving,
    WithChats(ChatWork),
    ReloadChat(String, oneshot::Sender<Result<(), Failure>>),
    WithCheckouts(CheckoutWork),
    WithFiles(FileWork),
    WatchChanges(Ticket, Wish, watch::Sender<Diff>),
    SetChanges(Ticket, Wish),
    UnwatchChanges(Ticket),
    WithTerminals(TerminalWork),
    WithSubagents(SubagentWork),
    WithBackgroundWork(InBackground),
    WithPresence(PresenceWork),
    FollowConfig,
    ChangeConfig(daemon_config::Change, daemon_config::Written),
}

/// Names a subscription before the connection knows of it.
pub(crate) type Ticket = uuid::Uuid;

pub(crate) enum Heard {
    Snapshot(Arc<SessionOutboundMessage>),
    Update(Arc<SessionOutboundMessage>),
    Bytes(Arc<[u8]>),
    Refused(Failure),
}

impl Client {
    /// Starts a client on the Tokio runtime around the call, or on the page. It does nothing before
    /// [`Client::connect`] or [`Client::came_to_front`].
    pub fn start(address: Address, introduction: Introduction) -> Self {
        Self::start_with(Self::settings(address, introduction))
    }

    /// The usual ones, for [`Client::start_kept`].
    pub fn settings(address: Address, introduction: Introduction) -> Settings {
        Settings::new(address, introduction, new_id)
    }

    pub fn start_with(settings: Settings) -> Self {
        Self::spawn(settings, None)
    }

    /// Starts a client that first shows what is kept of its daemon, and keeps what is new. It takes
    /// no other daemon at that address.
    pub fn start_kept(mut settings: Settings, kept: Kept) -> Self {
        settings.server_id = Some(kept.host.to_string());
        Self::spawn(settings, Some(kept))
    }

    #[cfg(not(target_family = "wasm"))]
    fn spawn(settings: Settings, kept: Option<Kept>) -> Self {
        let (client, driver) = Driver::new(settings, crate::native::Native, kept);
        tokio::spawn(driver.run());
        client
    }

    #[cfg(target_family = "wasm")]
    fn spawn(settings: Settings, kept: Option<Kept>) -> Self {
        let (client, driver) = Driver::new(settings, crate::browser::Browser, kept);
        wasm_bindgen_futures::spawn_local(driver.run());
        client
    }

    /// Where it looks for the daemon now.
    pub fn address(&self) -> Address {
        self.address.borrow().clone()
    }

    /// Waits until it is connected, or until nothing tries any more.
    pub async fn connect(&self) -> Result<(), Failure> {
        self.order(Order::Connect).await
    }

    /// Call this when the user comes back to the app, or the network does.
    pub fn came_to_front(&self) {
        let _ = self.orders.send(Order::CameToFront);
    }

    /// What the user is with in the app. The daemon hears it at once, and whether they are there
    /// again and again.
    pub fn set_focus(&self, focus: Focus) {
        self.with_presence(|presence, connection, now| {
            presence.set_focus(now, connection, focus);
        });
    }

    /// Call this whenever the user presses, types or scrolls, or comes to the window.
    pub fn did_something(&self) {
        self.with_presence(|presence, connection, now| presence.did_something(now, connection));
    }

    /// Whether anything of the app is to see on the screen. Until this is called, it counts as so.
    pub fn set_visible(&self, is_visible: bool) {
        self.with_presence(move |presence, connection, now| {
            presence.set_visible(now, connection, is_visible);
        });
    }

    /// How long nobody used the computer, whichever app they were in.
    pub fn set_idle(&self, idle: Duration) {
        self.with_presence(move |presence, _, now| presence.set_idle(now, idle));
    }

    fn with_presence(
        &self,
        act: impl FnOnce(&mut Presence, &mut Connection, Moment) + Send + 'static,
    ) {
        let _ = self.orders.send(Order::WithPresence(Box::new(act)));
    }

    /// Whether to connect again by itself after a loss.
    pub fn set_reconnects(&self, reconnects: bool) {
        let _ = self.orders.send(Order::SetReconnects(reconnects));
    }

    /// Goes another way to the same daemon, for all copies. Until that way is open, nothing changes,
    /// and nothing does if it fails or nobody waits for this any more.
    pub async fn move_to(&self, address: Address) -> Result<(), Failure> {
        self.order(|done| Order::MoveTo(address, done)).await
    }

    /// Keeps what is known of its daemon from now on, for one that was not known before. It does
    /// nothing if something is kept already.
    pub fn keep_in(&self, kept: Kept) {
        let _ = self.orders.send(Order::KeepIn(kept));
    }

    /// Closes it for all copies, and for good.
    pub fn close(&self) {
        let _ = self.orders.send(Order::Close);
    }

    /// Whether it is a copy of this one.
    pub fn is_same(&self, other: &Self) -> bool {
        self.orders.same_channel(&other.orders)
    }

    pub fn status(&self) -> Status {
        self.status.borrow().clone()
    }

    /// Waits for a status, unless it is already so. `None` if the client closes first.
    pub async fn until(&self, wanted: impl FnMut(&Status) -> bool) -> Option<Status> {
        let mut status = self.status.clone();
        let found = status.wait_for(wanted).await.ok()?;
        Some(found.clone())
    }

    /// All news from now on. The daemon does not wait for the reader, so read them swiftly.
    pub fn follow(&self) -> UnboundedReceiver<News> {
        let (sender, news) = unbounded_channel();
        let _ = self.orders.send(Order::Follow(sender));
        news
    }

    pub async fn ask<A: Ask>(&self, asked: A) -> Result<Reply<A>, Failure> {
        self.ask_any(asked.into()).await.map(Reply::new)
    }

    /// For questions whose kind is only known when the program runs.
    pub(crate) async fn ask_any(
        &self,
        question: Question,
    ) -> Result<Arc<SessionOutboundMessage>, Failure> {
        self.order(|answered| Order::Ask(question, answered)).await
    }

    /// Tells the daemon something that has no answer.
    pub async fn tell(&self, message: SessionInboundMessage) -> Result<(), Failure> {
        let message = Box::new(message);
        self.order(|done| Order::Tell(message, done)).await
    }

    /// As [`Self::tell`], for messages that are of no use later. It goes out before all that
    /// follows, and nobody hears whether it did.
    pub fn tell_now(&self, message: SessionInboundMessage) {
        let (done, _) = oneshot::channel();
        let _ = self.orders.send(Order::Tell(Box::new(message), done));
    }

    pub async fn send_bytes(&self, bytes: Vec<u8>) -> Result<(), Failure> {
        self.order(|done| Order::SendBytes(bytes, done)).await
    }

    /// Asks for a state and its updates, over all connections to come.
    pub fn subscribe<A: Ask>(&self, asked: A) -> Subscription<A> {
        let ticket = Ticket::new_v4();
        let (sender, heard) = unbounded_channel();
        let _ = self
            .orders
            .send(Order::Subscribe(asked.into(), ticket, sender));
        Subscription {
            ticket,
            heard,
            orders: self.orders.downgrade(),
            asked: PhantomData,
        }
    }

    /// Keeps a list up to date for as long as somebody has it, over all connections to come.
    pub fn sync<R: Resource>(&self, list: R) -> Synced<R> {
        let (sender, shown) = watch::channel(Shown::default());
        let (tell_id, id) = oneshot::channel();
        let watched = list.clone();
        self.with_lists(move |lists, connection, now| {
            let id = lists.watch(now, connection, watched, move |shown| {
                sender.send_replace(shown.clone());
            });
            // If nobody has it any more, it is dropped below.
            let _ = tell_id.send(id);
        });
        Synced {
            list,
            shown,
            id: Some(id),
            orders: self.orders.downgrade(),
        }
    }

    /// Reads a list once.
    pub async fn read<R: Resource>(&self, list: R) -> Result<Arc<Collection<R>>, Failure> {
        let (sender, answer) = oneshot::channel();
        self.with_lists(move |lists, connection, now| {
            lists.read(now, connection, list, move |read| {
                let _ = sender.send(read);
            });
        });
        answer.await.unwrap_or(Err(Failure::Closed))
    }

    /// Shows a change to a list before the daemon agrees to it.
    pub fn show_early<R: Resource>(&self, list: R, overlay: Overlay<R>) -> Early<R> {
        let (tell_id, id) = oneshot::channel();
        let shown_on = list.clone();
        self.with_lists(move |lists, connection, now| {
            let _ = tell_id.send(lists.overlay(now, connection, shown_on, overlay));
        });
        Early {
            list,
            id,
            orders: self.orders.downgrade(),
        }
    }

    /// Keeps the projects, workspaces and agents of the daemon up to date for as long as somebody
    /// has this, over all connections to come.
    pub fn directory(&self) -> Followed {
        let _ = self.orders.send(Order::WantDirectory(true));
        Followed {
            shown: self.directory.clone(),
            orders: self.orders.downgrade(),
        }
    }

    /// What is known of the directory right now. It does not ask for it.
    pub fn known_directory(&self) -> directory::Shown {
        self.directory.borrow().clone()
    }

    /// Shows what the user wants of a workspace, before the daemon follows.
    pub fn intend(&self, workspace: &str, intent: Intent) -> Intended {
        let (tell_id, id) = oneshot::channel();
        let workspace = workspace.to_owned();
        let act: DirectoryWork = Box::new(move |directory, _, _| {
            let _ = tell_id.send(directory.intend(&workspace, intent));
        });
        let _ = self.orders.send(Order::WithDirectory(act));
        Intended {
            id,
            orders: self.orders.downgrade(),
        }
    }

    /// The chats that somebody opened, and the directory that they need.
    pub fn chats(&self) -> FollowedChats {
        FollowedChats {
            shown: self.chats.clone(),
            _directory: self.directory(),
        }
    }

    /// The settings of the daemon. The first call makes the client keep them up to date, over all
    /// connections to come.
    pub fn daemon_config(&self) -> FollowedConfig {
        let _ = self.orders.send(Order::FollowConfig);
        FollowedConfig {
            shown: self.config.clone(),
        }
    }

    /// Changes the settings of the daemon, once the changes before this one are written. `change`
    /// gets the newest settings, and says nothing if there is nothing to do any more. False if
    /// nothing was written, also because the settings are not known yet.
    pub async fn change_daemon_config(
        &self,
        change: impl FnOnce(&MutableDaemonConfig) -> Option<MutableDaemonConfigPatch> + Send + 'static,
    ) -> Result<bool, Failure> {
        let (sender, written) = oneshot::channel();
        let tell = Box::new(move |result| {
            // Nobody may wait for it any more.
            let _ = sender.send(result);
        });
        let _ = self
            .orders
            .send(Order::ChangeConfig(Box::new(change), tell));
        written.await.unwrap_or(Err(Failure::Closed))
    }

    /// For a part of the interface that shows chats.
    pub fn viewer(&self) -> Viewer {
        Viewer {
            name: new_id(),
            directory: self.directory(),
        }
    }

    /// Closes every chat that has no tab any more. It opens none.
    pub fn keep_open(&self, tabs: impl IntoIterator<Item = String>) {
        let tabs: BTreeSet<_> = tabs.into_iter().collect();
        self.with_chats(move |chats, around| chats.keep_open(around, &tabs));
    }

    /// Whether the user can see the app. Until this is called, it counts as seen.
    pub fn set_in_front(&self, is_in_front: bool) {
        self.with_chats(move |chats, around| chats.set_in_front(around, is_in_front));
        if !is_in_front {
            self.hurry_archiving();
        }
    }

    /// Tries again to bring a chat up to date, after it failed.
    pub fn retry_chat(&self, agent: &str) {
        let agent = agent.to_owned();
        self.with_chats(move |chats, around| chats.retry(around, &agent));
    }

    /// Asks for older rows, unless there are none or that runs already.
    pub fn load_older(&self, agent: &str) {
        let agent = agent.to_owned();
        self.with_chats(move |chats, around| {
            chats.load_older(around, &agent);
        });
    }

    /// Asks for the rows around an old prompt, which can leave a gap after them.
    pub fn jump(&self, agent: &str, to: Place) {
        let agent = agent.to_owned();
        self.with_chats(move |chats, around| chats.jump(around, &agent, to));
    }

    /// Asks for the newest rows, which take the place of the pages in between.
    pub fn return_to_end(&self, agent: &str) {
        let agent = agent.to_owned();
        self.with_chats(move |chats, around| chats.return_to_end(around, &agent));
    }

    /// Shows a prompt before the daemon has it. This sends nothing.
    pub(crate) fn show_prompt(&self, agent: &str, id: &str, draft: Draft) {
        let (agent, id) = (agent.to_owned(), id.to_owned());
        self.with_chats(move |chats, around| chats.send(around, &agent, &id, &draft));
    }

    /// Takes back a prompt that the daemon did not take.
    pub(crate) fn take_back_prompt(&self, agent: &str, id: &str) {
        let (agent, id) = (agent.to_owned(), id.to_owned());
        self.with_chats(move |chats, _| chats.unsend(&agent, &id));
    }

    /// Shows an agent as stopping until this is dropped.
    pub(crate) fn show_stop(&self, agent: &str) -> Stopping {
        let (tell_id, id) = oneshot::channel();
        let stopped = agent.to_owned();
        self.with_directory(move |directory| {
            let _ = tell_id.send(directory.stop_agent(&stopped));
        });
        Stopping {
            agent: agent.into(),
            id: Some(id),
            client: self.clone(),
        }
    }

    pub(crate) fn accept_project(&self, said: WorkspaceProjectDescriptorPayload) {
        self.with_directory(move |directory| directory.accept_project(said));
    }

    pub(crate) fn accept_agent(&self, said: AgentSnapshotPayload) {
        self.with_directory(move |directory| directory.accept_agent(said));
    }

    pub(crate) fn accept_workspace(&self, said: CreationSnapshotWorkspace, will_work: bool) {
        self.with_directory(move |directory| directory.accept_workspace(said, will_work));
    }

    /// Sends a file, which the daemon keeps. Fails if it is too large.
    pub async fn send_file(&self, file: File) -> Result<UploadedFileAttachment, Failure> {
        check_size(&file)?;
        let answer = self.order(|answered| Order::Upload(file, answered)).await;
        let answer = Reply::<FileUploadRequest>::new(answer?);
        let FileUploadResponsePayload { file, error, .. } = &answer.payload;
        match (file, error.as_deref()) {
            (Some(file), None | Some("")) => Ok(file.clone()),
            (_, error) => {
                let error = error.filter(|error| !error.is_empty());
                let error = error.unwrap_or("Upload failed.").to_owned();
                Err(refused::<FileUploadRequest>(error))
            }
        }
    }

    /// Reads a file of a workspace.
    pub async fn read_file(&self, wanted: ReadFile) -> Result<Read, Failure> {
        self.order(|read| Order::ReadFile(wanted, read)).await
    }

    /// What is in a folder of a workspace.
    pub async fn list_folder(&self, workspace: &str, path: &str) -> Result<Folder, Failure> {
        let answer = self.ask(files::list(workspace, path)).await?;
        files::listed(&answer.payload)
    }

    fn with_directory(&self, act: impl FnOnce(&mut Directory) + Send + 'static) {
        self.with_directory_connected(move |directory, _, _| act(directory));
    }

    pub(crate) fn with_directory_connected(
        &self,
        act: impl FnOnce(&mut Directory, &mut Connection, Moment) + Send + 'static,
    ) {
        let _ = self.orders.send(Order::WithDirectory(Box::new(act)));
    }

    /// Waits until everything asked for so far shows.
    pub(crate) async fn settled(&self) -> Result<(), Failure> {
        let (tell, told) = oneshot::channel();
        self.with_chats(move |_, _| {
            let _ = tell.send(());
        });
        told.await.map_err(|_| Failure::Closed)
    }

    /// Lets the daemon load an agent again, so that it knows of new skills, tools or a new sign-in. Its chat stays, with
    /// what is new in it. `true` if the provider has another history than the daemon, which then keeps its own.
    pub async fn reload_agent(&self, agent: &str) -> Result<bool, Failure> {
        let question = RefreshAgentRequestMessage {
            r#type: Default::default(),
            agent_id: agent.into(),
            request_id: String::new(),
        };
        let answer = self.ask(question).await?;
        let has_diverged = answer.payload.extra.get("historyDiverged") == Some(&true.into());
        self.order(|done| Order::ReloadChat(agent.into(), done))
            .await?;
        Ok(has_diverged)
    }

    fn with_chats(&self, act: impl FnOnce(&mut Chats, &mut Around<'_>) + Send + 'static) {
        let _ = self.orders.send(Order::WithChats(Box::new(act)));
    }

    pub(crate) fn with_terminals(
        &self,
        act: impl FnOnce(&mut Terminals, &mut Connection, Moment) + Send + 'static,
    ) {
        let _ = self.orders.send(Order::WithTerminals(Box::new(act)));
    }

    pub(crate) fn with_background_work(
        &self,
        act: impl FnOnce(&mut BackgroundWork, &mut Connection, Moment) + Send + 'static,
    ) {
        let _ = self.orders.send(Order::WithBackgroundWork(Box::new(act)));
    }

    pub(crate) fn with_subagents(
        &self,
        act: impl FnOnce(&mut Subagents, &mut Connection, Moment) + Send + 'static,
    ) {
        let _ = self.orders.send(Order::WithSubagents(Box::new(act)));
    }

    fn with_lists(&self, act: impl FnOnce(&mut Lists, &mut Connection, Moment) + Send + 'static) {
        let _ = self.orders.send(Order::WithLists(Box::new(act)));
    }

    /// Measures how long the daemon takes to answer. It never ends the connection.
    pub async fn measure(&self, patience: Duration) -> Result<Duration, Failure> {
        self.order(|done| Order::Measure(patience, done)).await
    }

    async fn order<T>(
        &self,
        order: impl FnOnce(oneshot::Sender<Result<T, Failure>>) -> Order,
    ) -> Result<T, Failure> {
        let (sender, answer) = oneshot::channel();
        let _ = self.orders.send(order(sender));
        // It only goes unanswered if nothing runs the client any more.
        answer.await.unwrap_or(Err(Failure::Closed))
    }
}

/// The answer to a request.
pub struct Reply<A> {
    message: Arc<SessionOutboundMessage>,
    asked: PhantomData<fn(A)>,
}

impl<A: Ask> Reply<A> {
    pub(crate) fn new(message: Arc<SessionOutboundMessage>) -> Self {
        debug_assert!(A::answer(&message).is_some());
        Self {
            message,
            asked: PhantomData,
        }
    }
}

impl<A: Ask> Deref for Reply<A> {
    type Target = A::Answer;

    fn deref(&self) -> &A::Answer {
        A::answer(&self.message).expect("only its own kind of message answers a request")
    }
}

impl<A> fmt::Debug for Reply<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}

/// A state and its updates. Dropping it ends it.
pub struct Subscription<A> {
    ticket: Ticket,
    heard: UnboundedReceiver<Heard>,
    orders: WeakUnboundedSender<Order>,
    asked: PhantomData<fn(A)>,
}

#[derive(Debug)]
pub enum Event<A> {
    /// The state from which the updates go on. It comes again after each lost connection.
    Snapshot(Reply<A>),
    Update(Arc<SessionOutboundMessage>),
    /// Bytes for a terminal, in their place among the messages.
    Bytes(Arc<[u8]>),
}

impl<A: Ask> Subscription<A> {
    /// Waits for what comes next. `None` if the client is closed. After a failure nothing more
    /// comes.
    pub async fn next(&mut self) -> Option<Result<Event<A>, Failure>> {
        Some(match self.heard.recv().await? {
            Heard::Snapshot(message) => Ok(Event::Snapshot(Reply::new(message))),
            Heard::Update(message) => Ok(Event::Update(message)),
            Heard::Bytes(bytes) => Ok(Event::Bytes(bytes)),
            Heard::Refused(failure) => Err(failure),
        })
    }
}

impl<A> Drop for Subscription<A> {
    fn drop(&mut self) {
        if let Some(orders) = self.orders.upgrade() {
            let _ = orders.send(Order::Unsubscribe(self.ticket));
        }
    }
}

/// A list that stays the same as the daemon's. Dropping it ends that.
pub struct Synced<R: Resource> {
    list: R,
    shown: watch::Receiver<Shown<R>>,
    /// Comes once the client got to it.
    id: Option<oneshot::Receiver<WatchId>>,
    orders: WeakUnboundedSender<Order>,
}

impl<R: Resource> Synced<R> {
    pub fn shown(&self) -> Shown<R> {
        self.shown.borrow().clone()
    }

    /// Has what is to see, for those who can't wait with [`Synced::changed`].
    pub(crate) fn changes(&self) -> watch::Receiver<Shown<R>> {
        self.shown.clone()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Shown<R>> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }

    /// Tries again now, if the last attempt failed.
    pub fn retry(&self) {
        let list = self.list.clone();
        order_later(&self.orders, |lists, connection, now| {
            lists.retry(now, connection, list);
        });
    }
}

impl<R: Resource> Drop for Synced<R> {
    fn drop(&mut self) {
        let Some(mut id) = self.id.take() else {
            return;
        };
        order_later(&self.orders, move |lists, connection, now| {
            // Orders keep their order, so the one that sends it is done.
            if let Ok(id) = id.try_recv() {
                lists.unwatch(now, connection, id);
            }
        });
    }
}

/// A change that is shown before the daemon agrees to it. It stays until one of these is called.
#[must_use = "tell it what the daemon said"]
pub struct Early<R: Resource> {
    list: R,
    id: oneshot::Receiver<OverlayId>,
    orders: WeakUnboundedSender<Order>,
}

impl<R: Resource> Early<R> {
    /// The daemon agreed. The change is shown until the list itself has it.
    pub fn agreed(self) {
        self.end(Lists::agreed);
    }

    /// The daemon did not agree.
    pub fn undo(self) {
        self.end(Lists::undo);
    }

    fn end(mut self, end: fn(&mut Lists, Moment, &mut Connection, R, OverlayId)) {
        order_later(&self.orders, move |lists, connection, now| {
            if let Ok(id) = self.id.try_recv() {
                end(lists, now, connection, self.list, id);
            }
        });
    }
}

/// The projects, workspaces and agents of a daemon.
pub struct Followed {
    shown: watch::Receiver<directory::Shown>,
    orders: WeakUnboundedSender<Order>,
}

impl Followed {
    pub fn shown(&self) -> directory::Shown {
        self.shown.borrow().clone()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<directory::Shown> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }

    /// Asks for what is new again, for example after a failure.
    pub fn refresh(&self) {
        if let Some(orders) = self.orders.upgrade() {
            let _ = orders.send(Order::WithDirectory(Box::new(
                |directory, connection, now| {
                    directory.refresh(now, connection);
                },
            )));
        }
    }
}

impl Drop for Followed {
    fn drop(&mut self) {
        if let Some(orders) = self.orders.upgrade() {
            let _ = orders.send(Order::WantDirectory(false));
        }
    }
}

/// The chats that somebody opened.
pub struct FollowedChats {
    shown: watch::Receiver<chats::Shown>,
    /// It says which agents are archived and which turns run.
    _directory: Followed,
}

impl FollowedChats {
    pub fn shown(&self) -> chats::Shown {
        self.shown.borrow().clone()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<chats::Shown> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }
}

/// The settings of a daemon.
pub struct FollowedConfig {
    shown: watch::Receiver<daemon_config::Shown>,
}

impl FollowedConfig {
    pub fn shown(&self) -> daemon_config::Shown {
        self.shown.borrow().clone()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<daemon_config::Shown> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }
}

/// A part of the interface that shows chats. Dropping it hides them. They stay up to date until
/// [`Client::keep_open`] closes them.
pub struct Viewer {
    name: String,
    directory: Followed,
}

impl Viewer {
    /// Opens these chats, and hides the others that it showed.
    pub fn show(&self, agents: impl IntoIterator<Item = String>) {
        let Some(orders) = self.directory.orders.upgrade() else {
            return;
        };
        let (name, agents) = (self.name.clone(), agents.into_iter().collect::<Vec<_>>());
        let act: ChatWork = Box::new(move |chats, around| chats.show(around, &name, agents));
        let _ = orders.send(Order::WithChats(act));
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        self.show([]);
    }
}

/// Something the user wants of a workspace. It counts until one of these is called.
#[must_use = "tell it what the daemon said"]
pub struct Intended {
    id: oneshot::Receiver<IntentId>,
    orders: WeakUnboundedSender<Order>,
}

impl Intended {
    pub fn agreed(self) {
        self.end(Directory::agreed);
    }

    /// Everything is as before. This is also for an archive that somebody canceled.
    pub fn refused(self) {
        self.end(Directory::refused);
    }

    fn end(mut self, end: fn(&mut Directory, &IntentId)) {
        let Some(orders) = self.orders.upgrade() else {
            return;
        };
        let act: DirectoryWork = Box::new(move |directory, _, _| {
            // Orders keep their order, so the one that sends it is done.
            if let Ok(id) = self.id.try_recv() {
                end(directory, &id);
            }
        });
        let _ = orders.send(Order::WithDirectory(act));
    }
}

/// An agent shows as stopping until this is dropped.
pub(crate) struct Stopping {
    agent: String,
    id: Option<oneshot::Receiver<StopId>>,
    client: Client,
}

impl Drop for Stopping {
    fn drop(&mut self) {
        let Some(mut id) = self.id.take() else {
            return;
        };
        let agent = std::mem::take(&mut self.agent);
        self.client.with_directory(move |directory| {
            // Orders keep their order, so the one that sends it is done.
            if let Ok(id) = id.try_recv() {
                directory.agent_stopped(&agent, id);
            }
        });
    }
}

fn order_later(
    orders: &WeakUnboundedSender<Order>,
    act: impl FnOnce(&mut Lists, &mut Connection, Moment) + Send + 'static,
) {
    if let Some(orders) = orders.upgrade() {
        let _ = orders.send(Order::WithLists(Box::new(act)));
    }
}

/// Since 1970.
pub(crate) fn wall_time() -> Duration {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default()
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn moment(started: Instant) -> Moment {
    Moment {
        steady: started.elapsed(),
        wall: wall_time(),
    }
}

/// Runs a connection: carries out its effects and tells it what happens.
struct Driver<N: Network> {
    connection: Connection,
    lists: Lists,
    directory: Directory,
    chats: Chats,
    checkouts: Checkouts,
    files: OpenFiles,
    changes: Views,
    terminals: Terminals,
    subagents: Subagents,
    background_work: BackgroundWork,
    presence: Presence,
    config: DaemonConfig,
    /// How many want the directory.
    wanting: usize,
    /// Who hears what becomes of agents to archive.
    wishing: HashMap<WishId, UnboundedSender<WishNews>>,
    shown: watch::Sender<directory::Shown>,
    shown_chats: watch::Sender<chats::Shown>,
    shown_checkouts: watch::Sender<checkouts::Shown>,
    shown_terminals: watch::Sender<terminals::Shown>,
    shown_subagents: watch::Sender<subagents::Shown>,
    shown_background_work: watch::Sender<background_work::Shown>,
    shown_config: watch::Sender<daemon_config::Shown>,
    network: N,
    started: Instant,
    links: HashMap<SocketId, Link<N::Socket>>,
    /// The way to go once it is open.
    next: Option<Next>,
    reports: UnboundedSender<(SocketId, Report)>,
    reported: UnboundedReceiver<(SocketId, Report)>,
    orders: UnboundedReceiver<Order>,
    status: watch::Sender<Status>,
    shown_address: watch::Sender<Address>,
    connecting: Vec<oneshot::Sender<Result<(), Failure>>>,
    asked: HashMap<QuestionId, Answered>,
    reading: HashMap<QuestionId, oneshot::Sender<Result<Read, Failure>>>,
    measuring: HashMap<MeasurementId, oneshot::Sender<Result<Duration, Failure>>>,
    reloading: HashMap<u64, oneshot::Sender<Result<(), Failure>>>,
    tickets: HashMap<Ticket, SubscriptionId>,
    subscribed: HashMap<SubscriptionId, UnboundedSender<Heard>>,
    /// The numbers under which the daemon sends terminals over this connection.
    slots: HashMap<i64, SubscriptionId>,
    followers: Vec<UnboundedSender<News>>,
    /// Where the directory and the chats are kept, if they are.
    kept: Option<Kept>,
    answers: UnboundedSender<Answer>,
    answered: UnboundedReceiver<Answer>,
}

struct Next {
    socket: SocketId,
    address: Address,
    done: oneshot::Sender<Result<(), Failure>>,
}

/// A WebSocket.
struct Link<S> {
    socket: S,
    /// There if a relay is between.
    tunnel: Option<Tunnel>,
}

impl<S> Link<S> {
    fn wake_at(&self) -> Option<Duration> {
        self.tunnel.as_ref()?.wake_at()
    }
}

impl<N: Network> Driver<N> {
    fn new(settings: Settings, network: N, kept: Option<Kept>) -> (Client, Self) {
        let (sender, orders) = unbounded_channel();
        let (reports, reported) = unbounded_channel();
        let (status, watched) = watch::channel(Status {
            state: State::Idle,
            server: None,
            last_error: None,
            rejection: None,
            round_trip: None,
            was_reached: false,
        });
        let (shown, directory) = watch::channel(directory::Shown::default());
        let (shown_chats, chats) = watch::channel(chats::Shown::default());
        let (shown_checkouts, checkouts) = watch::channel(checkouts::Shown::default());
        let (shown_terminals, terminals) = watch::channel(terminals::Shown::default());
        let (shown_subagents, subagents) = watch::channel(subagents::Shown::default());
        let (shown_background_work, background_work) =
            watch::channel(background_work::Shown::default());
        let (shown_config, config) = watch::channel(daemon_config::Shown::default());
        let (shown_address, address) = watch::channel(settings.address.clone());
        let (answers, answered) = unbounded_channel();
        let started = Instant::now();
        let mut driver = Self {
            presence: Presence::new(moment(started)),
            connection: Connection::new(settings),
            lists: Lists::default(),
            directory: Directory::default(),
            chats: Chats::default(),
            checkouts: Checkouts::default(),
            files: OpenFiles::default(),
            changes: Views::default(),
            wanting: 0,
            wishing: HashMap::new(),
            shown,
            shown_chats,
            shown_checkouts,
            terminals: Terminals::default(),
            shown_terminals,
            subagents: Subagents::default(),
            shown_subagents,
            background_work: BackgroundWork::default(),
            shown_background_work,
            config: DaemonConfig::default(),
            shown_config,
            network,
            started,
            links: HashMap::new(),
            next: None,
            reports,
            reported,
            orders,
            status,
            shown_address,
            connecting: vec![],
            asked: HashMap::new(),
            reading: HashMap::new(),
            measuring: HashMap::new(),
            reloading: HashMap::new(),
            tickets: HashMap::new(),
            subscribed: HashMap::new(),
            slots: HashMap::new(),
            followers: vec![],
            kept,
            answers,
            answered,
        };
        if let Some(kept) = &driver.kept {
            driver.directory.await_kept();
            driver.chats.read_from_disk();
            kept.read_directory(&driver.answers);
        }
        let client = Client {
            address,
            orders: sender,
            status: watched,
            directory,
            chats,
            held: Arc::default(),
            checkouts,
            terminals,
            subagents,
            background_work,
            config,
        };
        (client, driver)
    }

    fn now(&self) -> Moment {
        moment(self.started)
    }

    async fn run(mut self) {
        while self.connection.state() != &State::Closed {
            let (own, lists) = (self.connection.wake_at(), self.lists.wake_at());
            let checkouts = self.checkouts.wake_at();
            let tunnel = self.links.values().filter_map(Link::wake_at).min();
            let (directory, chats) = (self.directory.wake_at(), self.chats.wake_at());
            let presence = self.presence.wake_at();
            let wake = [own, lists, checkouts, directory, chats, tunnel, presence]
                .into_iter()
                .flatten()
                .min();
            let sleep = async {
                match wake {
                    Some(at) => {
                        let wait = at.saturating_sub(self.started.elapsed());
                        self.network.sleep(wait).await;
                    }
                    None => std::future::pending().await,
                }
            };
            let has_piece = self.connection.has_piece();
            let current = self.connection.socket();
            let link = current.and_then(|id| self.links.get(&id));
            let network = &self.network;
            let room = async move {
                match link {
                    Some(link) if has_piece => {
                        while link.socket.waiting() > ENOUGH_WAITS {
                            network.sleep(ROOM_AGAIN).await;
                        }
                    }
                    _ => std::future::pending().await,
                }
            };
            tokio::select! {
                // The clock last, so that a daemon that did answer is heard before it is given up.
                biased;
                order = self.orders.recv() => match order {
                    Some(order) => self.obey(order),
                    None => self.connection.close(),
                },
                Some(answer) = self.answered.recv() => self.restore(answer),
                Some((socket, report)) = self.reported.recv() => self.hear(socket, report),
                () = sleep => {
                    let now = self.now();
                    if wake == tunnel {
                        self.greet_again();
                    } else if wake == own {
                        self.connection.tick(now);
                    } else if wake == lists {
                        self.lists.tick(now, &mut self.connection);
                    } else if wake == checkouts {
                        self.checkouts.tick(now, &mut self.connection);
                    } else if wake == directory {
                        self.directory.tick(now, &mut self.connection);
                    } else if wake == presence {
                        self.presence.tick(now, &mut self.connection);
                    } else {
                        self.chats.tick(now);
                    }
                }
                // Last, so that a file does not hold up anything else.
                () = room => {
                    let now = self.now();
                    self.connection.send_piece(now);
                }
            }
            self.carry_out();
        }
    }

    fn obey(&mut self, order: Order) {
        let now = self.now();
        match order {
            Order::Connect(done) => {
                self.connecting.push(done);
                self.connection.connect(now);
            }
            Order::CameToFront => self.connection.came_to_front(now),
            Order::SetReconnects(reconnects) => self.connection.set_reconnects(reconnects),
            Order::MoveTo(address, done) => self.prepare(address, done),
            Order::KeepIn(kept) => self.keep_in(kept),
            Order::Close => self.connection.close(),
            Order::Ask(question, answered) => {
                let id = self.connection.ask(now, question);
                self.asked.insert(id, answered);
            }
            Order::ReadFile(wanted, read) => {
                let id = self.connection.read_file(now, wanted);
                self.reading.insert(id, read);
            }
            Order::Upload(file, answered) => {
                let id = self.connection.upload(now, &file);
                self.asked.insert(id, answered);
            }
            Order::Tell(message, done) => {
                let _ = done.send(self.connection.tell(*message));
            }
            Order::SendBytes(bytes, done) => {
                let _ = done.send(self.connection.send_bytes(bytes));
            }
            Order::Measure(patience, done) => match self.connection.measure(now, patience) {
                Ok(id) => {
                    self.measuring.insert(id, done);
                }
                Err(failure) => {
                    let _ = done.send(Err(failure));
                }
            },
            Order::Subscribe(question, ticket, heard) => {
                let id = self.connection.subscribe(now, question);
                self.tickets.insert(ticket, id);
                self.subscribed.insert(id, heard);
            }
            Order::Unsubscribe(ticket) => {
                if let Some(id) = self.tickets.remove(&ticket) {
                    self.subscribed.remove(&id);
                    self.connection.unsubscribe(now, id);
                }
            }
            Order::Follow(follower) => self.followers.push(follower),
            Order::WithLists(act) => act(&mut self.lists, &mut self.connection, now),
            Order::WantDirectory(wanted) => {
                self.wanting = if wanted {
                    self.wanting + 1
                } else {
                    self.wanting - 1
                };
                let wanted = self.wanting > 0;
                self.directory.set_wanted(now, &mut self.connection, wanted);
            }
            Order::WithCheckouts(act) => act(&mut self.checkouts, &mut self.connection, now),
            Order::WithFiles(act) => act(&mut self.files, &mut self.connection, now),
            Order::WatchChanges(ticket, wish, shows) => {
                let (changes, mut beside) = self.changes();
                changes.watch(&mut beside, ticket, wish, shows);
            }
            Order::SetChanges(ticket, wish) => {
                let (changes, mut beside) = self.changes();
                changes.set(&mut beside, ticket, wish);
            }
            Order::UnwatchChanges(ticket) => {
                let (changes, mut beside) = self.changes();
                changes.unwatch(&mut beside, ticket);
            }
            Order::WithDirectory(act) => act(&mut self.directory, &mut self.connection, now),
            Order::Archive(wishes) => {
                let (directory, connection) = (&mut self.directory, &mut self.connection);
                match wishes {
                    Wishes::One(wish, tell) => {
                        let id = directory.archive(now, connection, wish);
                        self.wishing.insert(id, tell);
                    }
                    Wishes::Several(all) => {
                        let (wishes, tell): (_, Vec<_>) = all.into_iter().unzip();
                        let ids = directory.archive_all(now, connection, wishes);
                        self.wishing.extend(ids.into_iter().zip(tell));
                    }
                }
            }
            Order::HurryArchiving => {
                self.directory.hurry_archiving(now, &mut self.connection);
            }
            Order::FollowConfig => self.config.follow(now, &mut self.connection),
            Order::ChangeConfig(change, written) => {
                self.config
                    .change(now, &mut self.connection, change, written);
            }
            Order::WithTerminals(act) => act(&mut self.terminals, &mut self.connection, now),
            Order::WithSubagents(act) => act(&mut self.subagents, &mut self.connection, now),
            Order::WithBackgroundWork(act) => {
                act(&mut self.background_work, &mut self.connection, now);
            }
            Order::WithPresence(act) => act(&mut self.presence, &mut self.connection, now),
            Order::WithChats(act) => {
                let mut around = Around {
                    now,
                    connection: &mut self.connection,
                    directory: &mut self.directory,
                };
                act(&mut self.chats, &mut around);
            }
            Order::ReloadChat(agent, done) => {
                let mut around = Around {
                    now,
                    connection: &mut self.connection,
                    directory: &mut self.directory,
                };
                let number = self.chats.reload(&mut around, &agent);
                self.reloading.insert(number, done);
            }
        }
    }

    /// The daemon at the other end of a relay did not answer the last hello.
    fn greet_again(&mut self) {
        let now = self.started.elapsed();
        let due = |(_, link): &(_, &mut Link<_>)| link.wake_at().is_some_and(|at| at <= now);
        let due = self.links.iter_mut().find(due);
        if let Some((id, tunnel)) = due.and_then(|(id, link)| Some((*id, link.tunnel.as_mut()?))) {
            let steps = tunnel.tick(now);
            self.take(id, steps);
        }
    }

    fn open(&mut self, socket: SocketId, address: &Address) {
        let reports = Reports {
            socket,
            to: self.reports.clone(),
        };
        let daemon = address.relayed_to();
        // The relay must not see it. It goes in the encrypted hello.
        let password = self.connection.settings().introduction.password.as_ref();
        let password = password.filter(|_| daemon.is_none());
        let link = Link {
            tunnel: daemon.copied().map(Tunnel::new),
            socket: self.network.open(address, password, reports),
        };
        self.links.insert(socket, link);
    }

    /// Opens another way beside the one in use.
    fn prepare(&mut self, address: Address, done: oneshot::Sender<Result<(), Failure>>) {
        self.give_up_next(Failure::Closed);
        let socket = self.connection.reserve();
        self.open(socket, &address);
        self.next = Some(Next {
            socket,
            address,
            done,
        });
    }

    fn give_up_next(&mut self, why: Failure) {
        if let Some(next) = self.next.take() {
            if let Some(link) = self.links.remove(&next.socket) {
                link.socket.close(1000, "Client closed");
            }
            let _ = next.done.send(Err(why));
        }
    }

    fn hear_next(&mut self, report: Report) {
        let reason = match report {
            Report::Opened => {
                if self.next.as_ref().is_some_and(|next| next.done.is_closed()) {
                    self.give_up_next(Failure::Closed);
                } else if let Some(next) = self.next.take() {
                    let now = self.now();
                    self.shown_address.send_replace(next.address.clone());
                    self.connection.take_over(now, next.address, next.socket);
                    let _ = next.done.send(Ok(()));
                }
                return;
            }
            // The daemon says nothing before the hello.
            Report::Received(_) => return,
            Report::Failed(reason) => reason,
            Report::Closed { reason, .. } => Some(reason),
        };
        let reason = reason.filter(|reason| !reason.is_empty());
        self.give_up_next(Failure::Lost {
            reason: reason.unwrap_or_else(|| "Transport error".into()),
            sent: false,
        });
    }

    fn hear(&mut self, socket: SocketId, report: Report) {
        let now = self.started.elapsed();
        match self.links.get_mut(&socket).map(|link| &mut link.tunnel) {
            Some(Some(tunnel)) => {
                let steps = tunnel.hear(now, report);
                self.take(socket, steps);
            }
            // We closed it, and the connection knows.
            None if self.connection.settings().address.relayed_to().is_some() => {}
            Some(None) | None => self.tell(socket, report),
        }
    }

    /// Does what the encryption wants.
    fn take(&mut self, socket: SocketId, steps: Steps) {
        let Steps { send, close, tell } = steps;
        if let Some(link) = self.links.get_mut(&socket)
            && let Some(frame) = send
        {
            link.socket.send(frame);
        }
        if let Some(close) = close
            && let Some(link) = self.links.remove(&socket)
        {
            link.socket.close(close.code, close.reason);
        }
        if let Some(report) = tell {
            self.tell(socket, report);
        }
    }

    fn tell(&mut self, socket: SocketId, report: Report) {
        if self.next.as_ref().is_some_and(|next| next.socket == socket) {
            self.hear_next(report);
            return;
        }
        let now = self.now();
        match report {
            Report::Opened => self.connection.opened(socket),
            Report::Received(frame) => self.connection.received(now, socket, frame),
            Report::Failed(reason) => self.connection.failed(now, socket, reason.as_deref()),
            Report::Closed { code, reason } => {
                self.links.remove(&socket);
                self.connection.closed(now, socket, code, &reason);
            }
        }
    }

    fn carry_out(&mut self) {
        loop {
            self.carry_out_effects();
            if !self.checkouts.take_changed() {
                break;
            }
            self.shown_checkouts
                .send_replace(self.checkouts.shown().clone());
            // Which changes there are to ask for depends on it.
            let (changes, mut beside) = self.changes();
            changes.follow_checkouts(&mut beside);
        }
        self.keep();
        self.publish();
        if self.directory.take_changed() {
            self.shown.send_replace(self.directory.shown().clone());
        }
        // The directory shows it before anybody hears of it.
        for (wish, news) in self.directory.take_wish_news() {
            let is_over = news == WishNews::Over;
            if let Some(tell) = self.wishing.get(&wish) {
                let _ = tell.send(news);
            }
            if is_over {
                self.wishing.remove(&wish);
            }
        }
        if self.chats.take_changed() {
            self.shown_chats
                .send_replace(self.chats.shown(&self.connection));
        }
        for (number, result) in self.chats.take_reloaded() {
            if let Some(done) = self.reloading.remove(&number) {
                let _ = done.send(result);
            }
        }
        self.changes.publish(&self.connection);
        if self.terminals.take_changed() {
            self.shown_terminals
                .send_replace(self.terminals.shown().clone());
        }
        if self.subagents.take_changed() {
            self.shown_subagents
                .send_replace(self.subagents.shown().clone());
        }
        if self.background_work.take_changed() {
            self.shown_background_work
                .send_replace(self.background_work.shown().clone());
        }
        if self.config.take_changed() {
            self.shown_config.send_replace(self.config.shown().clone());
        }
    }

    /// The views of changes, with what they need.
    fn changes(&mut self) -> (&mut Views, Beside<'_>) {
        let beside = Beside {
            now: self.now(),
            connection: &mut self.connection,
            checkouts: &mut self.checkouts,
        };
        (&mut self.changes, beside)
    }

    fn carry_out_effects(&mut self) {
        while let Some(effect) = self.connection.next_effect() {
            let now = self.now();
            let connection = &mut self.connection;
            let effect = self.presence.hear(now, connection, effect);
            let effect = self
                .lists
                .hear(now, connection, effect)
                .and_then(|effect| self.checkouts.hear(now, connection, effect))
                .and_then(|effect| self.files.hear(now, connection, effect))
                .and_then(|effect| self.changes.hear(now, connection, effect))
                .and_then(|effect| self.terminals.hear(now, connection, effect))
                .and_then(|effect| self.subagents.hear(now, connection, effect))
                .and_then(|effect| self.background_work.hear(now, connection, effect))
                .and_then(|effect| self.config.hear(now, connection, effect))
                .and_then(|effect| self.directory.hear(now, connection, effect));
            let mut around = Around {
                now,
                connection,
                directory: &mut self.directory,
            };
            self.chats.follow_directory(&mut around);
            let Some(effect) = effect.and_then(|effect| self.chats.hear(&mut around, effect))
            else {
                continue;
            };
            match effect {
                Effect::Open(socket) => {
                    let address = self.connection.settings().address.clone();
                    self.open(socket, &address);
                }
                Effect::Send(to, frame) => {
                    if let Some(link) = self.links.get_mut(&to) {
                        match &mut link.tunnel {
                            Some(tunnel) => {
                                let steps = tunnel.seal(frame);
                                self.take(to, steps);
                            }
                            None => link.socket.send(frame),
                        }
                    }
                }
                Effect::Close {
                    socket,
                    code,
                    reason,
                } => {
                    if let Some(link) = self.links.remove(&socket) {
                        link.socket.close(code, reason);
                    }
                }
                Effect::State(state) => {
                    // The status is there before the news of it.
                    self.publish();
                    self.spread(&News::State(state));
                }
                Effect::Settled(result) => {
                    for done in self.connecting.drain(..) {
                        let _ = done.send(result.clone());
                    }
                }
                Effect::Message(message) => self.spread(&News::Message(message)),
                Effect::Bytes(bytes) => {
                    let bytes: Arc<[u8]> = bytes.into();
                    self.tell_terminal(&bytes);
                    self.spread(&News::Bytes(bytes));
                }
                Effect::Answer(id, answer) => {
                    if let Some(answered) = self.asked.remove(&id) {
                        let _ = answered.send(answer);
                    }
                }
                Effect::File(id, file) => {
                    if let Some(read) = self.reading.remove(&id) {
                        let _ = read.send(file);
                    }
                }
                Effect::Measured(id, took) => {
                    if let Some(done) = self.measuring.remove(&id) {
                        let _ = done.send(took);
                    }
                }
                Effect::Snapshot(id, message) => {
                    if let Some(slot) = slot(&message) {
                        self.slots.insert(slot, id);
                    }
                    self.tell_subscriber(id, Heard::Snapshot(message));
                }
                Effect::Update(id, message) => self.tell_subscriber(id, Heard::Update(message)),
                Effect::Refused(id, failure) => {
                    self.tell_subscriber(id, Heard::Refused(failure));
                    self.subscribed.remove(&id);
                    self.tickets.retain(|_, one| *one != id);
                }
                // The lists, the directory and the chats heard it above.
                Effect::Interrupted => self.slots.clear(),
                Effect::Unreadable(what) => self.spread(&News::Unreadable(what)),
            }
        }
    }

    /// Shows what the store had.
    fn restore(&mut self, answer: Answer) {
        let now = self.now();
        match answer {
            Answer::Directory(kept) => self.directory.restore(now, &mut self.connection, kept),
            Answer::Chat(agent, kept) => {
                let mut around = Around {
                    now,
                    connection: &mut self.connection,
                    directory: &mut self.directory,
                };
                self.chats.restore(&mut around, &agent, kept.as_ref());
            }
        }
    }

    fn keep_in(&mut self, kept: Kept) {
        if self.kept.is_none() {
            self.connection.expect(kept.host.to_string());
            self.kept = Some(kept);
        }
    }

    /// Asks the store for what is missing, and gives it what is new.
    fn keep(&mut self) {
        let Some(kept) = &self.kept else {
            return;
        };
        for agent in self.chats.take_reads() {
            kept.read_chat(agent, &self.answers);
        }
        if let Some(news) = self.directory.take_unkept() {
            kept.put_directory(news);
        }
        kept.put_chats(self.chats.take_unkept(&self.directory));
    }

    fn publish(&self) {
        let connection = &self.connection;
        self.status.send_if_modified(|status| {
            let server = match (&status.server, connection.server()) {
                (Some(known), Some(server)) if **known == *server => Some(known.clone()),
                (_, server) => server.cloned().map(Arc::new),
            };
            let new = Status {
                state: connection.state().clone(),
                server,
                last_error: connection.last_error().map(String::from),
                rejection: connection.rejection().cloned(),
                round_trip: connection.round_trip(),
                was_reached: status.was_reached || *connection.state() == State::Connected,
            };
            let changed = *status != new;
            *status = new;
            changed
        });
    }

    fn spread(&mut self, news: &News) {
        self.followers
            .retain(|follower| follower.send(news.clone()).is_ok());
    }

    /// A frame begins with its kind and the number of the terminal. One about something else says
    /// nothing to who follows the terminal.
    fn tell_terminal(&self, frame: &Arc<[u8]>) {
        if let Some(slot) = frame.get(1)
            && let Some(id) = self.slots.get(&i64::from(*slot))
        {
            self.tell_subscriber(*id, Heard::Bytes(frame.clone()));
        }
    }

    fn tell_subscriber(&self, id: SubscriptionId, heard: Heard) {
        if let Some(subscriber) = self.subscribed.get(&id) {
            let _ = subscriber.send(heard);
        }
    }
}

/// The number that the daemon gave a terminal, if this is about one.
fn slot(message: &SessionOutboundMessage) -> Option<i64> {
    match message {
        SessionOutboundMessage::SubscribeTerminalResponse(answer) => match &answer.payload {
            SubscribeTerminalResponsePayload::Option(granted) => Some(granted.slot),
            SubscribeTerminalResponsePayload::Option_(_) => None,
        },
        _ => None,
    }
}
