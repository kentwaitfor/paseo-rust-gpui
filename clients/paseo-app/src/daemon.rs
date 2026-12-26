//! The daemon that the app connects to when it starts.

mod finding;
#[cfg(all(test, not(target_family = "wasm")))]
mod finding_tests;
mod folder;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod local;
#[cfg(all(test, unix))]
mod local_tests;
mod refused;
#[cfg(all(test, not(target_family = "wasm")))]
mod refused_tests;
#[cfg(all(test, not(target_family = "wasm")))]
mod relay_tests;
pub(crate) mod report;
mod ways;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, AsyncWindowContext, BackgroundExecutor, Context, Entity, FutureExt, Subscription, Task,
    WeakEntity, Window,
};
use jiff::Zoned;
use paseo_client::Failure;
use paseo_client::address::{Address, PublicKey, Ssh};
use paseo_client::chat::Place;
use paseo_client::checkouts::branches::{self, lists_worktrees};
use paseo_client::checkouts::checks::Telling;
use paseo_client::checkouts::lists_commits;
use paseo_client::connection::State;
use paseo_client::creation::{Boundary, NewAgent};
use paseo_client::directory::{ArchiveWish, Choice, Notice, WishNews};
use paseo_client::files::folders::{Folders, Found};
use paseo_client::files::open::{News as FileNews, Trouble, Version};
use paseo_client::files::{FileRead, Folder, Read, ReadFile};
use paseo_client::hello::{self, ClientId, Introduction, Rejection, ServerInfo};
use paseo_client::presence::Focus;
use paseo_client::prompts::{Draft, When};
use paseo_client::providers::Catalog;
use paseo_client::references::{Found as Reference, readable};
use paseo_client::resume::{self, NoCommand};
use paseo_client::subagents::SubagentKey;
use paseo_client::terminals;
use paseo_client::upload::File;
use paseo_composer::profiles::roster::Change;
use paseo_hosts::way_finder::{Probe, WayFinder};
use paseo_hosts::{
    Connection, Direct, Endpoint, Offer, Password, Reached, Refusal, Refusals, Registry, Relayed,
    ServerId, Target, best_reason, describe_failure,
};
use paseo_hosts_view::{AddHost, Connecting, Trust, Trusted, names::TRUST};
use paseo_network::{
    Archiving, Client, Delivered, Event, Followed as FollowedDirectory, FollowedConfig, LookAgain,
    NewTerminal, News, Queue, Shelf, Shows, Status, Viewer,
};
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachmentText, AgentPermissionResponse, AgentRewindMode,
    AgentSnapshotPayload, FetchAgentRequestMessage, ListCommandsResponsePayloadCommandsItem,
    SessionInboundMessage, SessionOutboundMessage, SubscribeTerminalRequest, TerminalDefaultColors,
    UploadedFileAttachment, WSClientType,
};
use paseo_screens::SetupAbilities;
use paseo_screens::{
    Answer, Available, Can, Checkout, Daemon, Delivery, Fetched, FromCheckout, FromTerminal, Hear,
    History, OpenFile, Page, Prompts, Screens, Setup, Switched, Told, Tree, Waited, Web, Withdrawn,
};
use paseo_settings_view::{
    Host, HostChange, Known, Problem, ProjectStore, Projects, Reach, SettingsScreen, SetupAgain,
    Speed, Updates, Way,
};
use paseo_terminal::profiles::{Launch, Profile};
use paseo_terminal::session::Abilities;
use paseo_ui::download::Progress;
use paseo_ui::shell::{Asked, ProjectSettingsWanted, RefusalWanted, Shell};
use paseo_ui::storage::Storage;
use paseo_workspaces::{
    AgentId, ByHost, Folder as FolderId, HostId, OnHost, TerminalId, adding, importing,
};
use web_time::Instant;

use crate::download;
use crate::host_config::{providers as host_providers, settings as host_settings};
use crate::hosts::{Destination, Hosts};
use crate::icons::CUSTOM_ICONS;
use crate::presence;
use crate::profiles;
use crate::project_config::{Overheard, Remote, projects};
use crate::say;
use crate::setup::Guide;
use crate::workspaces::describe;
use crate::{Kept, background_work};
use folder::{ShownCheckout, ShownTree};

/// A page connects to the daemon that it came from.
#[cfg(target_family = "wasm")]
pub(crate) fn nearest(_: &Kept) -> Option<Connection> {
    let page = web_sys::window()?.location();
    let use_tls = page.protocol().ok()? == "https:";
    let port = page.port().ok().filter(|port| !port.is_empty());
    let port = port.unwrap_or_else(|| if use_tls { "443" } else { "80" }.into());
    let endpoint = Endpoint::read(&format!("{}:{port}", page.hostname().ok()?))?;
    Some(Direct { endpoint, use_tls }.into())
}

/// The port's own daemon on this machine, or what `PASEO_LOCAL_DAEMON` names, such as
/// `127.0.0.1:6869`. As in Paseo, an app that starts a daemon looks for no other one.
#[cfg(not(target_family = "wasm"))]
#[cfg_attr(target_os = "ios", expect(unused_variables, reason = "it starts none"))]
pub(crate) fn nearest(kept: &Kept) -> Option<Connection> {
    #[cfg(not(target_os = "ios"))]
    if kept.local.is_some() {
        return None;
    }
    let place = std::env::var("PASEO_LOCAL_DAEMON").unwrap_or_else(|_| "127.0.0.1:6869".into());
    let endpoint = Endpoint::read(&place)?;
    let use_tls = false;
    Some(Direct { endpoint, use_tls }.into())
}

/// `server` is who is there, if that is known.
pub(crate) fn address(connection: &Connection, server: Option<&ServerId>) -> Option<Address> {
    let connection = match connection {
        Connection::Tcp(direct) => direct,
        Connection::Socket(path) => return Some(Address::at_socket(path.as_str())),
        // Browsers and phones can't start a program.
        Connection::Ssh(_) if cfg!(any(target_family = "wasm", target_os = "ios")) => return None,
        Connection::Ssh(way) => {
            let ssh = Ssh::new(way.host.as_str(), way.ssh_port, way.daemon_port).ok()?;
            return Some(Address::through_ssh(ssh));
        }
        Connection::Relay(relayed) => {
            let relay = relayed.endpoint.to_string();
            let key = PublicKey::read(relayed.key.as_str()).ok()?;
            return Address::at_relay(&relay, relayed.uses_tls(), relayed.place(server?), key).ok();
        }
    };
    let scheme = if connection.use_tls { "wss" } else { "ws" };
    format!("{scheme}://{}/ws", connection.endpoint)
        .parse()
        .ok()
}

const CLIENT_ID: &str = "@paseo:client-id-v1";

/// A daemon knows the app by it after a new start. As Paseo's, it is made once and then kept.
fn client_id(storage: &dyn Storage) -> ClientId {
    let kept = storage.read(CLIENT_ID).and_then(|id| ClientId::new(&id));
    kept.unwrap_or_else(|| {
        let id = format!("cid_{}", uuid::Uuid::new_v4().simple());
        storage.write(CLIENT_ID, &id);
        ClientId::new(&id).expect("not empty")
    })
}

fn introduction(storage: &dyn Storage, password: Option<&Password>) -> Introduction {
    let id = client_id(storage);
    let kind = if cfg!(target_os = "ios") {
        WSClientType::Mobile
    } else {
        WSClientType::Browser
    };
    let mut introduction = Introduction::new(id, kind);
    introduction.password =
        password.and_then(|password| hello::Password::new(password.reveal().into()));
    introduction.abilities.archived_subagents = true;
    introduction.app_version = Some(env!("CARGO_PKG_VERSION").into());
    introduction
}

/// The daemon as the screens see it.
pub(crate) struct Connected {
    pub(crate) host: HostId,
    /// What the app keeps of it.
    known: RefCell<paseo_hosts::Host>,
    /// The kind of machine that it runs on, as it said last.
    kind: RefCell<Option<String>>,
    /// Whether it was reached since the app started.
    was_reached: Cell<bool>,
    /// The user wants to try again, and the daemon has not refused the app since.
    tried_again: Cell<bool>,
    /// How it is reached now.
    connection: RefCell<Connection>,
    pub(crate) client: Client,
    directory: FollowedDirectory,
    config: FollowedConfig,
    viewer: Viewer,
    pub(crate) cx: AsyncWindowContext,
    pub(crate) screens: WeakEntity<Screens>,
    /// By the agents whose chats are to see.
    waiting: RefCell<BTreeMap<AgentId, Waiting>>,
    /// Follow the providers for these agents, by their folders.
    providers: RefCell<BTreeMap<FolderId, Task<()>>>,
    /// Those of providers whose chats are to see.
    subagents: RefCell<BTreeSet<SubagentKey>>,
    /// And those for the sheet for importing a session.
    importable: RefCell<Option<Task<()>>>,
    pub(crate) looks_again: LookAgain,
}

/// The prompts that wait for an agent.
struct Waiting {
    queue: Queue,
    _follow: Task<()>,
}

impl Connected {
    /// Shows the prompts that wait for this agent.
    fn follow_queue(self: &Rc<Self>, agent: &AgentId) -> Waiting {
        let queue = self.client.queue(agent.as_str());
        let (own, mut changes) = (Rc::downgrade(self), queue.clone());
        let key = OnHost::new(self.host.clone(), agent.clone());
        let follow = self.cx.spawn(async move |cx| {
            let mut next = Some(changes.shown());
            while let Some(shown) = next {
                let Some(own) = own.upgrade() else { break };
                // There may be no window any more.
                let _ = own.screens.update_in(cx, |screens, window, cx| {
                    screens.follow_queue(&key, shown, window, cx);
                });
                drop(own);
                next = changes.changed().await;
            }
        });
        Waiting {
            queue,
            _follow: follow,
        }
    }

    fn follow_providers(self: &Rc<Self>, folder: &FolderId) -> Task<()> {
        let own = OnHost::new(self.host.clone(), folder.clone());
        self.follow_catalog(
            Some(folder.as_str()),
            move |screens, catalog, window, cx| {
                screens.follow_providers(own.clone(), catalog, window, cx);
            },
        )
    }

    pub(crate) fn follow_importable(self: &Rc<Self>, folder: Option<Option<&str>>) {
        let follow = folder.map(|folder| {
            let own = folder.map(str::to_owned);
            let host = self.host.clone();
            self.follow_catalog(folder, move |screens, catalog, window, cx| {
                screens.follow_session_providers(&host, own.clone(), &catalog, window, cx);
            })
        });
        self.importable.replace(follow);
    }

    /// Tells the screens the providers for a folder, until the task is dropped.
    fn follow_catalog(
        self: &Rc<Self>,
        folder: Option<&str>,
        tell: impl Fn(&mut Screens, Catalog, &mut Window, &mut Context<Screens>) + 'static,
    ) -> Task<()> {
        let mut providers = self.client.providers(folder);
        let own = Rc::downgrade(self);
        self.cx.spawn(async move |cx| {
            while let Some(told) = providers.changed().await {
                let Some(own) = own.upgrade() else { break };
                match told {
                    Ok(catalog) => {
                        // There may be no window any more.
                        let _ = own.screens.update_in(cx, |screens, window, cx| {
                            tell(screens, catalog, window, cx);
                        });
                    }
                    Err(why) => say(&format!("The daemon did not tell its providers: {why}")),
                }
            }
        })
    }

    fn queue(&self, agent: &AgentId) -> Option<Queue> {
        let waiting = self.waiting.borrow();
        Some(waiting.get(agent)?.queue.clone())
    }
}

/// What becomes of an agent that is archived or made active again.
fn archived(mut wish: Archiving) -> Answer<History> {
    Box::pin(async move {
        let mut history = History::Same;
        while let Some(news) = wish.next().await {
            match news {
                WishNews::Diverged => history = History::Diverged,
                WishNews::Refused(why) => {
                    say(&format!("An agent was not archived, or is so still: {why}"));
                    return Err(why);
                }
                WishNews::Done | WishNews::Over => {}
            }
        }
        Ok(history)
    })
}

/// The screens and the task that follows the queue both need the same one.
pub(crate) struct Shared(pub(crate) Rc<Connected>);

impl std::ops::Deref for Shared {
    type Target = Connected;

    fn deref(&self) -> &Connected {
        &self.0
    }
}

impl Daemon for Shared {
    fn reach_again(&self) {
        self.tried_again.set(true);
        self.client.came_to_front();
    }

    fn view(&self, agents: &BTreeSet<AgentId>) {
        let ids = || agents.iter().map(ToString::to_string);
        self.viewer.show(ids());
        self.client.follow_background_work(ids().collect());
        let mut waiting = self.waiting.borrow_mut();
        waiting.retain(|agent, _| agents.contains(agent));
        for agent in agents {
            waiting.entry(agent.clone()).or_insert_with(|| {
                self.client.follow_subagents(agent.as_str());
                self.0.follow_queue(agent)
            });
        }
    }

    fn set_focus(&self, focus: Focus) {
        self.client.set_focus(focus);
    }

    fn keep_open(&self, agents: Vec<AgentId>) {
        self.client
            .keep_open(agents.iter().map(ToString::to_string));
    }

    fn load_older(&self, agent: &AgentId) {
        self.client.load_older(agent.as_str());
    }

    fn view_subagents(&self, subagents: &BTreeSet<SubagentKey>) {
        let before = self.subagents.replace(subagents.clone());
        for left in before.difference(subagents) {
            self.client.close_subagent(left.clone());
        }
        for new in subagents.difference(&before) {
            self.client.open_subagent(new.clone());
        }
    }

    fn load_older_of_subagent(&self, subagent: &SubagentKey) {
        self.client.load_older_of_subagent(subagent.clone());
    }

    fn retry(&self, agent: &AgentId) {
        self.client.retry_chat(agent.as_str());
    }

    fn clear_attention(&self, agent: &AgentId) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move { client.clear_attention(&agent).await })
    }

    fn list_terminals(
        &self,
        place: terminals::Place,
        mut hear: Hear<terminals::List>,
        cx: &mut App,
    ) -> Task<()> {
        let mut terminals = self.client.terminals(place);
        cx.spawn(async move |cx| {
            while let Some(list) = terminals.changed().await {
                cx.update(|cx| hear(list, cx));
            }
        })
    }

    fn attach(
        &self,
        terminal: SubscribeTerminalRequest,
        mut hear: Hear<FromTerminal>,
        cx: &mut App,
    ) -> Task<()> {
        let mut subscription = self.client.subscribe(terminal);
        cx.spawn(async move |cx| {
            while let Some(event) = subscription.next().await {
                if let Some(told) = from_terminal(event) {
                    cx.update(|cx| hear(told, cx));
                }
            }
        })
    }

    fn tell_terminal(&self, message: SessionInboundMessage) {
        self.client.tell_now(message);
    }

    fn start_agent(&self, new: NewAgent) -> Answer<String> {
        let client = self.client.clone();
        Box::pin(async move { client.start_agent(new).await.map(|agent| agent.id) })
    }

    fn send(
        &self,
        agent: &AgentId,
        mut draft: Draft,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        let server = client.status().server;
        let attachments = draft.attachments.into_iter();
        let attachments = attachments.map(|one| readable(one, server.as_deref()));
        draft.attachments = attachments.collect();
        let wanted = draft.switch.as_ref().map(|switch| switch.provider.clone());
        Box::pin(async move {
            let sent = match when {
                When::Now(if_working) => client.send_prompt(&agent, draft, if_working).await,
                When::Later => {
                    let queued = client.queue_prompt(&agent, draft).await;
                    queued.map(|()| Delivered {
                        waits: true,
                        agent: None,
                    })
                }
            };
            let (result, switched) = match sent {
                Ok(sent) if sent.waits => (Ok(()), Switched::Later),
                Ok(sent) => {
                    let provider = sent.agent.map(|agent| agent.provider).or(wanted);
                    (Ok(()), provider.map_or(Switched::No, Switched::To))
                }
                Err(undelivered) => {
                    let agent = undelivered.agent;
                    let provider = agent.map(|agent| agent.provider);
                    let switched = provider.map_or(Switched::No, Switched::To);
                    (Err(undelivered.failure), switched)
                }
            };
            Delivery { result, switched }
        })
    }

    fn stop(&self, agent: &AgentId) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move { client.stop_agent(&agent).await })
    }

    fn answer(
        &self,
        agent: &AgentId,
        request: &str,
        response: AgentPermissionResponse,
    ) -> Answer<()> {
        let client = self.client.clone();
        let (agent, request) = (agent.to_string(), request.to_owned());
        Box::pin(async move { client.answer_request(&agent, &request, response).await })
    }

    fn fork_context(&self, agent: &AgentId, boundary: Boundary) -> Answer<AgentAttachmentText> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move {
            let fork = client.fork_context(&agent, boundary).await?;
            Ok(fork.attachment)
        })
    }

    fn archive(&self, wish: ArchiveWish) -> Answer<History> {
        archived(self.client.archive(wish))
    }

    fn archive_all(&self, wishes: Vec<ArchiveWish>) -> Vec<Answer<History>> {
        let all = self.client.archive_all(wishes).into_iter();
        all.map(archived).collect()
    }

    fn archive_subagents(
        &self,
        agent: &AgentId,
        ids: Vec<String>,
        starter: Option<&str>,
    ) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        let starter = starter.map(str::to_owned);
        Box::pin(async move {
            let starter = starter.as_deref();
            client.archive_subagents(&agent, ids, starter).await
        })
    }

    fn reload(&self, agent: &AgentId) -> Answer<History> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move {
            Ok(match client.reload_agent(&agent).await? {
                true => History::Diverged,
                false => History::Same,
            })
        })
    }

    fn rename_agent(&self, agent: &AgentId, name: &str) -> Answer<()> {
        let (client, agent, name) = (self.client.clone(), agent.to_string(), name.to_owned());
        Box::pin(async move { client.rename_agent(&agent, &name).await })
    }

    fn resume_command(&self, agent: &AgentSnapshotPayload) -> Result<String, NoCommand> {
        let config = self.client.daemon_config().shown().config;
        let settings = config.and_then(|config| config.providers.clone());
        resume::of_agent(agent, &settings.unwrap_or_default())
    }

    fn detach(&self, agent: &AgentId) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move { client.detach_agent(&agent).await })
    }

    fn rewind(&self, agent: &AgentId, message: &str, mode: AgentRewindMode) -> Answer<()> {
        let client = self.client.clone();
        let (agent, message) = (agent.to_string(), message.to_owned());
        Box::pin(async move { client.rewind(&agent, &message, mode).await })
    }

    fn search(&self, agent: &AgentId, query: &str, cursor: Option<i64>) -> Answer<Page> {
        let client = self.client.clone();
        let (agent, query) = (agent.to_string(), query.to_owned());
        Box::pin(async move {
            let found = client.search_chat(&agent, &query, cursor).await?;
            Ok(found.into())
        })
    }

    fn list_prompts(&self, agent: &AgentId) -> Answer<Prompts> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move { Ok(client.list_prompts(&agent).await?.into()) })
    }

    fn return_to_end(&self, agent: &AgentId) {
        self.client.return_to_end(agent.as_str());
    }

    fn jump(&self, agent: &AgentId, to: Place) {
        self.client.jump(agent.as_str(), to);
    }

    fn withdraw(&self, agent: &AgentId, message: &str, at_once: bool) -> Answer<Withdrawn> {
        let (queue, message) = (self.queue(agent), message.to_owned());
        let shows = if at_once {
            Shows::AtOnce
        } else {
            Shows::OnceAgreed
        };
        Box::pin(async move {
            let Some(queue) = queue else {
                return Ok(Withdrawn::Busy);
            };
            let Some(result) = queue.withdraw(&message, shows).await else {
                return Ok(Withdrawn::Busy);
            };
            Ok(match result? {
                Ok(item) => Withdrawn::Message(Box::new(Waited {
                    text: item.text,
                    attachments: item.attachments.unwrap_or_default(),
                    switch: item.provider_switch,
                })),
                Err(_) => Withdrawn::TooLate,
            })
        })
    }

    fn send_now(
        &self,
        agent: &AgentId,
        message: &str,
        if_working: ActiveTurnBehavior,
    ) -> Answer<bool> {
        let (queue, message) = (self.queue(agent), message.to_owned());
        Box::pin(async move {
            let Some(queue) = queue else { return Ok(false) };
            let result = queue.promote(&message, if_working).await;
            Ok(result.transpose()?.is_some_and(|sent| sent.is_ok()))
        })
    }

    fn choose(&self, agent: &AgentId, choice: Choice) -> Answer<Option<Notice>> {
        let (client, agent) = (self.client.clone(), agent.to_string());
        Box::pin(async move { client.choose(&agent, choice).await })
    }

    fn follow_providers(&self, folders: &BTreeSet<FolderId>) {
        let mut providers = self.providers.borrow_mut();
        providers.retain(|folder, _| folders.contains(folder));
        for folder in folders {
            let own = providers.entry(folder.clone());
            own.or_insert_with(|| self.0.follow_providers(folder));
        }
    }

    fn retry_provider(&self, folder: &FolderId, provider: &str) -> Answer<()> {
        let (client, folder) = (self.client.clone(), folder.to_string());
        let provider = provider.to_owned();
        Box::pin(async move { client.retry_provider(&folder, provider).await })
    }

    fn options(&self, setup: Setup) -> Answer<Available> {
        let client = self.client.clone();
        Box::pin(async move { available(&client, setup).await })
    }

    fn keep_files(&self, files: Vec<File>) -> Answer<Vec<UploadedFileAttachment>> {
        let client = self.client.clone();
        Box::pin(async move { client.attach_files(files).await })
    }

    fn list_commands(
        &self,
        agent: &AgentId,
        setup: Option<&Setup>,
    ) -> Answer<Vec<ListCommandsResponsePayloadCommandsItem>> {
        let (client, agent, setup) = (self.client.clone(), agent.to_string(), setup.cloned());
        Box::pin(async move { client.list_commands(&agent, setup).await })
    }

    fn search_files(&self, folder: &str, text: &str) -> Answer<Vec<Found>> {
        // As many as Paseo asks for.
        const MOST: u32 = 50;
        let (folders, text) = (self.client.folders(folder), text.to_owned());
        Box::pin(async move { folders.search(&text, MOST).await })
    }

    fn find_agent(&self, agent: &AgentId) -> Answer<Option<String>> {
        let (client, agent_id) = (self.client.clone(), agent.to_string());
        Box::pin(async move {
            let question = FetchAgentRequestMessage {
                r#type: Default::default(),
                request_id: String::new(),
                agent_id,
            };
            let answer = client.ask(question).await?;
            let said = &answer.payload;
            match said.error.clone().filter(|why| !why.is_empty()) {
                Some(why) => Err(Failure::Refused {
                    error: why,
                    code: None,
                    request: Some("fetch_agent_request".into()),
                    in_answer: true,
                }),
                None => Ok(said.agent.as_ref().and_then(|own| own.workspace_id.clone())),
            }
        })
    }

    fn find_file(&self, folder: &str, ending: &str) -> Answer<Option<String>> {
        let (folders, ending) = (self.client.folders(folder), ending.to_owned());
        Box::pin(async move { folders.search_ending(&ending).await })
    }

    fn list_folder(&self, workspace: &str, path: &str) -> Answer<Folder> {
        let (client, workspace, path) =
            (self.client.clone(), workspace.to_owned(), path.to_owned());
        Box::pin(async move { client.list_folder(&workspace, &path).await })
    }

    fn follow_remote(
        &self,
        folder: &str,
        mut hear: Hear<Option<String>>,
        cx: &mut App,
    ) -> Task<()> {
        let mut status = self.client.checkout(folder).status();
        cx.spawn(async move |cx| {
            let mut next = Some(status.shown());
            while let Some(shown) = next {
                if let Some(status) = shown.value {
                    let git = status.git.as_ref();
                    let remote = git.and_then(|git| git.remote_url.clone());
                    cx.update(|cx| hear(remote, cx));
                }
                next = status.changed().await;
            }
        })
    }

    fn follow_forge(&self, folder: &str, mut hear: Hear<Option<String>>, cx: &mut App) -> Task<()> {
        let mut pull = self.client.checkout(folder).pull_request();
        cx.spawn(async move |cx| {
            let mut next = Some(pull.shown());
            while let Some(shown) = next {
                if let Some(pull) = shown.value {
                    cx.update(|cx| hear(pull.forge.clone(), cx));
                }
                next = pull.changed().await;
            }
        })
    }

    fn search_references(&self, folder: &str, text: &str) -> Answer<Vec<Reference>> {
        let client = self.client.clone();
        let (folder, text) = (folder.to_owned(), text.to_owned());
        Box::pin(async move { client.search_references(&folder, &text).await })
    }

    fn read_file(&self, file: ReadFile) -> Answer<Read> {
        let client = self.client.clone();
        Box::pin(async move { client.read_file(file).await })
    }

    fn retry_queue(&self, agent: &AgentId) {
        if let Some(queue) = self.queue(agent) {
            queue.retry();
        }
    }

    fn new_profile_id(&self) -> String {
        profiles::new_id()
    }

    fn change_profiles(&self, change: Change) -> Answer<bool> {
        profiles::change(&self.client, change)
    }

    fn create_terminal(
        &self,
        place: terminals::Place,
        launch: Option<Launch>,
        colors: TerminalDefaultColors,
        cx: &mut App,
    ) -> Task<Result<Option<terminals::Terminal>, String>> {
        let client = self.client.clone();
        let mut new = NewTerminal {
            colors: Some(colors),
            ..NewTerminal::default()
        };
        if let Some(launch) = launch {
            new.name = Some(launch.name);
            new.command = Some(launch.command);
            new.args = Some(launch.args);
        }
        cx.spawn(async move |_| client.create_terminal(&place, new).await.map_err(why))
    }

    fn rename_terminal(
        &self,
        id: &TerminalId,
        title: &str,
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        let (client, id, title) = (self.client.clone(), id.to_string(), title.to_owned());
        cx.spawn(async move |_| client.rename_terminal(&id, &title).await.map_err(why))
    }

    fn send_file(&self, file: File, cx: &mut App) -> Task<Result<String, String>> {
        let client = self.client.clone();
        cx.spawn(async move |_| {
            let file = client.send_file(file).await.map_err(why)?;
            Ok(file.path)
        })
    }

    fn close_terminal(&self, id: &TerminalId) {
        let (client, id) = (self.client.clone(), id.to_string());
        self.do_and_say("A terminal was not closed", async move {
            client.close_terminal(&id).await
        });
    }

    fn close_terminals(&self, ids: Vec<TerminalId>) {
        let client = self.client.clone();
        let ids = ids.iter().map(ToString::to_string).collect();
        self.do_and_say("Terminals were not closed", async move {
            client.close_terminals(ids).await
        });
    }

    fn start_script(&self, workspace: &str, script: &str) -> Answer<Option<String>> {
        let client = self.client.clone();
        let (workspace, script) = (workspace.to_owned(), script.to_owned());
        Box::pin(async move { client.start_script(&workspace, &script).await })
    }

    fn stop_script(&self, script: &str, terminal: &TerminalId) -> Answer<()> {
        let client = self.client.clone();
        let (script, terminal) = (script.to_owned(), terminal.to_string());
        Box::pin(async move { client.stop_script(&script, &terminal).await })
    }
    fn open_file(
        &self,
        file: ReadFile,
        mut hear: Hear<FileNews>,
        cx: &mut App,
    ) -> Rc<dyn OpenFile> {
        let (file, mut news) = self.client.open_file(&file.workspace, &file.path);
        let hearing = cx.spawn(async move |cx| {
            while let Some(news) = news.next().await {
                cx.update(|cx| hear(news, cx));
            }
        });
        Rc::new(OpenedFile {
            file,
            _hearing: hearing,
        })
    }

    fn download(
        &self,
        file: ReadFile,
        hear: Hear<Progress>,
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        download::download(self.client.clone(), file, hear, cx)
    }

    fn folders(&self, workspace: &str, hear: Hear<Folders>, cx: &mut App) -> Rc<dyn Tree> {
        Rc::new(ShownTree::new(&self.client, workspace, hear, cx))
    }

    fn checkout(&self, folder: &str, hear: Hear<FromCheckout>, cx: &mut App) -> Rc<dyn Checkout> {
        Rc::new(ShownCheckout::new(&self.client, folder, hear, cx))
    }
}

struct OpenedFile {
    file: paseo_network::OpenFile,
    _hearing: Task<()>,
}

impl OpenFile for OpenedFile {
    fn look(&self, looks: bool) {
        self.file.look(looks);
    }

    fn retry(&self) {
        self.file.retry();
    }

    fn read(&self, cx: &mut App) -> Task<Result<FileRead, String>> {
        let read = self.file.read_bytes();
        cx.spawn(async move |_| {
            read.await.map_err(|trouble| match trouble {
                Trouble::Failed(failure) => why(failure),
                trouble => trouble.to_string(),
            })
        })
    }

    fn write(&self, text: &str, force: bool, cx: &mut App) -> Task<Result<Version, Trouble>> {
        let written = self.file.write_text(text.to_owned(), force);
        cx.spawn(async move |_| written.await)
    }
}

impl Connected {
    /// The user learns of it in another way, or not at all, as in Paseo.
    fn do_and_say(
        &self,
        problem: &'static str,
        work: impl Future<Output = Result<(), Failure>> + 'static,
    ) {
        let work = async move {
            if let Err(why) = work.await {
                say(&format!("{problem}: {why}"));
            }
        };
        self.cx.spawn(async move |_| work.await).detach();
    }
}

/// The options of an agent, and what is chosen for them.
pub(crate) async fn available(client: &Client, setup: Setup) -> Result<Available, Failure> {
    let said = client.provider_controls(setup).await?;
    Ok(Available {
        controls: said.controls.unwrap_or_default(),
        options: said.options.into_iter().flatten().collect(),
    })
}

/// What the user reads. The daemon's own words are enough.
pub(crate) fn why(failure: Failure) -> String {
    match failure {
        Failure::Refused { error, .. } => error,
        failure => failure.to_string(),
    }
}

fn from_terminal(event: Result<Event<SubscribeTerminalRequest>, Failure>) -> Option<FromTerminal> {
    Some(match event {
        Ok(Event::Snapshot(answer)) => FromTerminal::Answer(answer.payload.clone()),
        Ok(Event::Update(message)) => match &*message {
            SessionOutboundMessage::TerminalStreamExit(exit) => {
                FromTerminal::Ended(exit.payload.clone())
            }
            _ => return None,
        },
        Ok(Event::Bytes(frame)) => FromTerminal::Frame(frame),
        Err(failure) => FromTerminal::Refused(why(failure)),
    })
}

/// Whether the app can look at the daemon's folders by itself.
fn is_near(connection: &Connection) -> bool {
    let is_desktop = cfg!(not(any(target_family = "wasm", target_os = "ios")));
    is_desktop
        && match connection {
            Connection::Tcp(direct) => direct.endpoint.is_loopback(),
            Connection::Socket(_) => true,
            Connection::Relay(_) | Connection::Ssh(_) => false,
        }
}

struct Internet;

impl Web for Internet {
    fn load(&self, address: &str) -> Fetched {
        let loading = paseo_network::load(address);
        // The text shows that there is no picture, and an address may be private, so nothing is said.
        Box::pin(async move { loading.await.ok().map(Into::into) })
    }
}

/// The time zone is asked for each time, because people travel.
fn now(_: &App) -> Zoned {
    Zoned::now()
}

impl Connected {
    /// Tells the screens all that is known of the daemon, but for the chats and the terminals.
    fn tell(&self, cx: &mut AsyncWindowContext) {
        let told = self.told();
        // There may be no window any more.
        let _ = self.screens.update_in(cx, |screens, window, cx| {
            screens.follow(&self.host, told, window, cx);
        });
    }

    /// The user may call it something else now, or it may be reached another way.
    fn describe(
        &self,
        known: &paseo_hosts::Host,
        connection: &Connection,
        window: &mut Window,
        cx: &mut App,
    ) {
        if *self.known.borrow() == *known && *self.connection.borrow() == *connection {
            return;
        }
        self.known.replace(known.clone());
        self.connection.replace(connection.clone());
        let told = self.told();
        // They may be gone already.
        let _ = self.screens.update(cx, |screens, cx| {
            screens.follow(&self.host, told, window, cx);
        });
    }

    fn reach(&self, status: &Status) -> paseo_screens::Reach {
        use paseo_screens::Reach;

        if status.state == State::Connected {
            self.was_reached.set(true);
        }
        if let Some(why) = &status.rejection {
            let (known, message) = (self.known.borrow(), why.message.as_deref());
            let refusal = Refusal::new(&why.reason, &why.accepts, message, known.label());
            return Reach::Refused(refusal);
        }
        match &status.state {
            State::Connected => Reach::Online,
            State::Idle | State::Connecting { .. } => Reach::Connecting,
            State::Closed => Reach::Offline,
            State::Disconnected { .. } if !self.was_reached.get() => Reach::Connecting,
            State::Disconnected { reason, .. } => {
                let why = reason.clone().or_else(|| status.last_error.clone());
                why.map_or(Reach::Offline, Reach::Failed)
            }
        }
    }

    pub(crate) fn told(&self) -> Told {
        let config = self.config.shown().config;
        let profiles = config
            .as_ref()
            .and_then(|config| config.terminal_profiles.as_deref());
        let status = self.client.status();
        if let Some(kind) = status.server.as_deref().and_then(machine) {
            self.kind.replace(Some(kind.to_owned()));
        }
        let connection = self.connection.borrow();
        let is_near = is_near(&connection);
        let known = self.known.borrow();
        let kind = self.kind.borrow();
        let server = status.server.as_ref();
        let can = |feature: &str| server.is_some_and(|server| server.can(feature));
        Told {
            machine: describe(kind.as_deref(), &known, &connection, is_near),
            host: server.map(|server| server.server_id.clone()),
            is_connected: status.state == State::Connected,
            reach: self.reach(&status),
            name: Some(known.label().to_owned()),
            has_times: can("workspaceSortTimes"),
            has_queue: can("agentMessageQueue"),
            switches_providers: can("providerSwitching"),
            lists_prompts: can("agentTimelinePromptIndex"),
            keeps_profiles: can("agentProfiles") && can("agentConfigApply"),
            forks_by_row: can("agentForkContextCursor"),
            adds_workspaces: can("workspaceMultiplicity"),
            adds_loose_workspaces: can("projectlessWorkspaces"),
            lists_worktrees: server.is_some_and(|server| lists_worktrees(server)),
            chooses_actions: can("worktreeRefActions"),
            detaches: can("agentDetach"),
            shows_subagents: can("projectedSubagentTimeline"),
            terminals: Abilities {
                restores: can("terminal-restore-modes"),
                owns_sizes: can("terminal-size-ownership"),
                owns_colors: can("terminal-palette-ownership"),
            },
            projects: adding::Abilities {
                adds: can("projectAdd") && can("stableProjectIdentity"),
                browses: is_near,
                clones: can("projectGithubClone"),
                searches_repositories: can("workspaceGithubRepositorySearch"),
                creates_folders: can("projectCreateDirectory"),
            },
            sessions: importing::Abilities {
                lists: can("providersSnapshot"),
                searches: can("importSessionSearch"),
                fills_workspaces: can("importSessionWorkspaceTarget"),
            },
            workspaces: paseo_workspaces::Abilities {
                pins: can("workspacePinning"),
                marks_unread: can("workspaceMarkUnread"),
                archives: can("workspaceArchiveWarnings") && can("workspaceArchiveUndo"),
                tells_losses: can("workspaceArchiveWarnings"),
                removes_projects: can("projectRemove"),
                opens_folders: is_near,
            },
            has_labels: can("workspaceLabels"),
            has_custom_icons: server.map(|server| server.can(CUSTOM_ICONS)),
            profiles: Profile::all(profiles),
            url_host: self.client.address().direct_host().map(Into::into),
            archive: paseo_command_center_contents::Can::of(can),
            directory: self.directory.shown(),
            can: Can {
                change_files: can("fsEntryOps"),
                duplicate_files: can("fsEntryDuplicate"),
                list_commits: server.is_some_and(|server| lists_commits(server)),
                refresh: can("checkoutRefresh"),
                discard: can("checkoutDiscardChanges"),
                set_base: server.is_some_and(|server| branches::sets_base(server)),
                set_auto_merge: can("checkoutForgeSetAutoMerge")
                    || can("checkoutGithubSetAutoMerge"),
                use_other_forges: can("forgeProviders"),
                tell_checks: server.map(|server| Telling::of(server)).unwrap_or_default(),
            },
            setups: SetupAbilities {
                observes: can("workspaceSetupObservation"),
                runs: can("workspaceSetupRun"),
            },
        }
    }
}

/// A daemon that the app is connected to, or tries to reach.
struct Link {
    client: Client,
    /// Whom it was made for. Nothing if nobody knows yet who is there.
    host: Option<ServerId>,
    connection: Connection,
    password: Option<Password>,
    /// When it was connected last.
    online: Option<String>,
    /// What the daemon said about itself when it was reached last.
    said: Option<Arc<ServerInfo>>,
    /// The list of hosts had it once. When it is no longer there, the link ends.
    is_known: bool,
    finder: WayFinder,
    /// On its way to a better connection.
    going: Task<()>,
    _listen: [Task<()>; 3],
}

impl Link {
    /// What the daemon says about itself. As in Paseo, that still counts while it is away.
    fn server(&self) -> Option<Arc<ServerInfo>> {
        self.client.status().server.or_else(|| self.said.clone())
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.client.close();
    }
}

/// Which [`Link`] it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct LinkId(usize);

/// The screens in the shell, and what tells them about each daemon.
struct Shown {
    screens: Entity<Screens>,
    hosts: ByHost<Followed>,
    /// That of the open workspace. The settings show the same.
    host: Option<HostId>,
    _look: Subscription,
}

fn host_id(id: &ServerId) -> HostId {
    HostId(id.as_str().to_owned())
}

/// How a daemon is reached, and what tells the screens about it for as long as this is kept.
struct Followed {
    link: LinkId,
    own: Rc<Connected>,
    _tasks: [Task<()>; 9],
}

/// Puts the screens into the shell. They have no daemon yet.
fn open_screens(shell: &Entity<Shell>, window: &mut Window, cx: &mut App) -> Entity<Screens> {
    let screens = shell.update(cx, |shell, cx| {
        Screens::open(shell, Rc::new(Internet), now, window, cx)
    });
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    screens.update(cx, |screens, cx| {
        screens.use_programs(Rc::new(crate::programs::Installed::default()), cx);
    });
    screens
}

/// Shows in the screens what comes from a daemon, as long as the result is kept.
fn follow_host(
    screens: &Entity<Screens>,
    known: paseo_hosts::Host,
    id: LinkId,
    link: &Link,
    window: &mut Window,
    cx: &mut App,
) -> Followed {
    let client = &link.client;
    let labels = client.workspace_labels();
    let host = host_id(known.server_id());
    let connected = Rc::new(Connected {
        host: host.clone(),
        known: RefCell::new(known),
        kind: RefCell::default(),
        was_reached: Cell::default(),
        tried_again: Cell::default(),
        connection: RefCell::new(link.connection.clone()),
        client: client.clone(),
        directory: client.directory(),
        config: client.daemon_config(),
        viewer: client.viewer(),
        cx: window.to_async(cx),
        screens: screens.downgrade(),
        waiting: RefCell::default(),
        providers: RefCell::default(),
        subagents: RefCell::default(),
        importable: RefCell::default(),
        looks_again: labels.looks_again(),
    });
    let daemon = Rc::new(Shared(connected.clone()));
    screens.update(cx, |screens, cx| {
        screens.add_host(host.clone(), daemon, cx);
    });
    let screens = screens.downgrade();

    let (own, mut directory) = (connected.clone(), client.directory());
    let directories = window.spawn(cx, async move |cx| {
        while directory.changed().await.is_some() {
            own.tell(cx);
        }
    });
    let (own, mut config) = (connected.clone(), client.daemon_config());
    let configs = window.spawn(cx, async move |cx| {
        while config.changed().await.is_some() {
            own.tell(cx);
        }
    });
    let (own, mut news) = (connected.clone(), client.follow());
    let states = window.spawn(cx, async move |cx| {
        // It may be connected already.
        own.tell(cx);
        while let Some(news) = news.recv().await {
            if matches!(news, News::State(_)) {
                own.tell(cx);
            }
        }
    });

    let kept = profiles::follow(&connected, &screens, window, cx);
    let providers = profiles::follow_providers(&connected, &screens, window, cx);
    let background_work = background_work::follow(&connected, &screens, window, cx);
    let (mut subagents, view, of) = (client.subagents(), screens.clone(), host.clone());
    let subagents = window.spawn(cx, async move |cx| {
        while let Some(shown) = subagents.changed().await {
            let _ = view.update_in(cx, |view, window, cx| {
                view.follow_subagents(&of, shown, window, cx);
            });
        }
    });

    let mut chats = client.chats();
    let chats = window.spawn(cx, async move |cx| {
        while let Some(shown) = chats.changed().await {
            let _ = screens.update_in(cx, |view, window, cx| {
                view.follow_chats(&host, shown, window, cx);
            });
        }
    });
    let labels = connected.follow_labels(labels);
    Followed {
        link: id,
        own: connected,
        _tasks: [
            directories,
            configs,
            states,
            kept,
            providers,
            background_work,
            subagents,
            chats,
            labels,
        ],
    }
}

/// How long a daemon has to answer.
const PATIENCE: Duration = Duration::from_secs(6);
const RELAY_PATIENCE: Duration = Duration::from_secs(10);
const SSH_PATIENCE: Duration = Duration::from_secs(15);

fn patience_for(way: &Connection) -> Duration {
    match way {
        Connection::Relay(_) => RELAY_PATIENCE,
        Connection::Ssh(_) => SSH_PATIENCE,
        Connection::Tcp(_) | Connection::Socket(_) => PATIENCE,
    }
}

/// The way of the last pairing link that the user trusted in a form.
type Agreed = Rc<RefCell<Option<(ServerId, Relayed)>>>;

/// What a form wants to reach.
struct Attempt {
    /// What to call the daemon while its own name isn't known.
    name: String,
    by: By,
    place: Destination,
}

/// How the user said where the daemon is, which decides how a failure is told.
enum By {
    /// An address, without the password.
    Uri(String),
    Link,
    Ssh,
}

impl By {
    /// Without a `reason`, there was nothing to even try.
    fn describe(&self, reason: Option<&str>, last: Option<&str>) -> String {
        let best = || reason.map(|reason| best_reason(reason, last));
        match self {
            Self::Uri(uri) => {
                let reasons: Vec<_> = reason.into_iter().chain(last).collect();
                describe_failure(uri, &reasons)
            }
            Self::Link => best().unwrap_or_else(|| "Invalid pairing link".into()),
            Self::Ssh => match best() {
                Some(detail) => format!("Unable to connect over SSH. {detail}"),
                None => "Unable to save".into(),
            },
        }
    }
}

/// How long the logo stays for a daemon that is there but does not tell its projects. As in Paseo.
const SETUP_WAIT: Duration = Duration::from_secs(3);

/// The logo stays until it is known if the setup opens, but not for ever.
#[derive(Default)]
struct SetupWait {
    ends: Option<Task<()>>,
    is_over: bool,
}

/// Reaches the daemons that the app knows, and tells the screens about all of them.
pub(crate) struct Daemons {
    shell: WeakEntity<Shell>,
    settings: Entity<SettingsScreen>,
    guide: Entity<Guide>,
    setup_wait: SetupWait,
    /// The link to the daemon that the setup is for.
    set_up: Option<LinkId>,
    storage: Rc<dyn Storage>,
    /// What the hosts told before. `None` if nothing can be kept.
    shelf: Option<Shelf>,
    /// The same for all windows.
    hosts: Entity<Hosts>,
    links: BTreeMap<LinkId, Link>,
    /// When this window opened.
    started: Instant,
    next: LinkId,
    shown: Option<Shown>,
    /// The hosts that refuse the app.
    refusals: Refusals<Rejection>,
    /// The sheet about one of them.
    refused: Option<refused::Sheet>,
    /// The host whose settings the user asked for, in place of that of the open workspace.
    settings_of: Option<HostId>,
    /// Whose projects and own settings the settings show, and what follows them.
    pages: Option<(LinkId, [Task<()>; 4])>,
    /// The page of this host opens in the settings as soon as it is connected.
    wanted: Option<ServerId>,
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    local: local::Follows,
}

/// Connects, and stays connected while the app runs. The shell shows the logo until the first time.
pub(crate) fn connect(
    shell: &Entity<Shell>,
    settings: Entity<SettingsScreen>,
    guide: Entity<Guide>,
    kept: &Kept,
    near: Option<Connection>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Daemons> {
    let again = guide.clone();
    cx.subscribe(&settings, move |_, _: &SetupAgain, cx| {
        again.update(cx, |guide, cx| guide.reopen(cx));
    })
    .detach();
    let daemons = cx.new(|cx| Daemons::new(shell, settings.clone(), guide, kept, near, window, cx));
    // It knows the settings, so the settings must not keep it: a closed window would stay connected.
    let changing = daemons.downgrade();
    window
        .subscribe(&settings, cx, move |_, change: &HostChange, window, cx| {
            let _ = changing.update(cx, |daemons, cx| daemons.change(change.clone(), window, cx));
        })
        .detach();
    let wanting = daemons.clone();
    window
        .subscribe(shell, cx, move |shell, wanted, window, cx| {
            wanting.update(cx, |daemons, cx| {
                daemons.show_project(&shell, wanted, window, cx);
            });
        })
        .detach();
    let refused = daemons.clone();
    window
        .subscribe(shell, cx, move |_, wanted: &RefusalWanted, window, cx| {
            refused.update(cx, |daemons, cx| daemons.want_refusal(wanted, window, cx));
        })
        .detach();
    // The settings must not keep it either.
    let looking = daemons.downgrade();
    // The settings came or went, or show another host.
    let look = move |window: &mut Window, cx: &mut App| {
        let _ = looking.update(cx, |daemons, cx| daemons.show_refusal(window, cx));
    };
    let looked = look.clone();
    window
        .observe(shell, cx, move |_, window, cx| look(window, cx))
        .detach();
    window
        .observe(&settings, cx, move |_, window, cx| looked(window, cx))
        .detach();
    let own = daemons.clone();
    // The shell keeps them.
    window
        .subscribe(shell, cx, move |_, asked, window, cx| match asked {
            Asked::DirectConnection => daemons.update(cx, |daemons, cx| {
                daemons.ask_where(window, cx);
            }),
            Asked::RemoteSsh => daemons.update(cx, |daemons, cx| {
                daemons.ask_for_ssh(window, cx);
            }),
            Asked::PairingLink => daemons.update(cx, |daemons, cx| {
                daemons.ask_for_link(window, cx);
            }),
            // The settings hear it too, and are about the open workspace again.
            Asked::OpenSettings
            | Asked::AgentProfiles
            | Asked::ToggleSettings
            | Asked::DaemonSettings
            | Asked::TerminalProfiles => {
                daemons.update(cx, |daemons, cx| daemons.settle_on(None, cx));
            }
            // The screens, the usage or the menu for help hear it.
            Asked::AddProject
            | Asked::NewWorkspace
            | Asked::DisplayPreferences
            | Asked::Diagnostics
            | Asked::Usage => {}
        })
        .detach();
    own
}

impl Daemons {
    fn new(
        shell: &Entity<Shell>,
        settings: Entity<SettingsScreen>,
        guide: Entity<Guide>,
        kept: &Kept,
        near: Option<Connection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_app_quit(|daemons, cx| {
            for link in daemons.links.values() {
                link.client.hurry_archiving();
            }
            // The connections need a moment to send it. GPUI waits no longer than a little more.
            let sent = cx.background_executor().timer(Duration::from_millis(50));
            let kept = daemons.write_kept();
            async move {
                kept.await;
                sent.await;
            }
        })
        .detach();
        // This window or another one changed them.
        cx.observe_in(&kept.hosts, window, |daemons, _, window, cx| {
            daemons.follow_hosts(window, cx);
        })
        .detach();
        // A connection may have died unnoticed while nobody looked.
        cx.observe_window_activation(window, |daemons, window, cx| {
            if window.is_window_active() {
                for link in daemons.links.values() {
                    link.client.came_to_front();
                }
            } else {
                // A phone can end the app at any time then.
                cx.foreground_executor()
                    .spawn(daemons.write_kept())
                    .detach();
            }
        })
        .detach();
        presence::follow(shell, window, cx);
        let mut daemons = Self {
            shell: shell.downgrade(),
            settings,
            guide,
            setup_wait: SetupWait::default(),
            set_up: None,
            shelf: kept.shelf.clone(),
            hosts: kept.hosts.clone(),
            storage: kept.storage.clone(),
            links: BTreeMap::new(),
            started: cx.background_executor().now(),
            next: LinkId(0),
            shown: None,
            refusals: Refusals::default(),
            refused: None,
            settings_of: None,
            pages: None,
            wanted: None,
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            local: local::Follows::new(kept.local.clone(), window, cx),
        };
        // This tells at once if it does not work.
        cx.foreground_executor()
            .spawn(daemons.write_kept())
            .detach();
        let last = paseo_screens::last_host(&*kept.storage);
        let hosts = daemons.hosts.read(cx);
        let places = hosts.places(near, last.as_deref());
        let knows_last = last.is_some_and(|last| hosts.find(&last).is_some());
        if places.is_empty() {
            say("There is no daemon to connect to yet.");
        }
        for place in places {
            daemons.reach_out(place, window, cx);
        }
        daemons.follow_hosts(window, cx);
        // As in Paseo, the workspace that was open last is there before its host is.
        if knows_last && !daemons.waits_for_local(cx) {
            let _ = daemons.shell.update(cx, |shell, cx| shell.start(cx));
        }
        daemons.start(cx);
        #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
        daemons.follow_local(cx);
        daemons
    }

    pub(crate) fn each(&self, tell: impl Fn(&Client)) {
        self.links.values().for_each(|link| tell(&link.client));
    }

    /// Writes what the hosts told and is not on the disk yet.
    fn write_kept(&self) -> impl Future<Output = ()> + use<> {
        let shelf = self.shelf.clone();
        async move {
            let Some(shelf) = shelf else { return };
            if let Err(error) = shelf.flush().await {
                say(&format!("Can't keep what the daemons told: {error}"));
            }
        }
    }

    /// Leaves the logo for the page for a new workspace, as soon as there is a host to make one on.
    /// As in Paseo, none of them has to be there for that, but the app's own daemon has its time to
    /// start.
    fn start(&mut self, cx: &mut Context<Self>) {
        if self.hosts.read(cx).all().is_empty() || self.waits_for_local(cx) {
            self.setup_wait.ends = None;
            return;
        }
        if self.waits_for_setup(cx) {
            // It goes on while other hosts come and go.
            self.setup_wait.ends.get_or_insert_with(|| {
                cx.spawn(async move |daemons, cx| {
                    cx.background_executor().timer(SETUP_WAIT).await;
                    let _ = daemons.update(cx, |daemons, cx| {
                        daemons.setup_wait.is_over = true;
                        daemons.start(cx);
                    });
                })
            });
            return;
        }
        self.setup_wait.ends = None;
        let _ = self.shell.update(cx, |shell, cx| shell.start(cx));
    }

    /// Whether the logo, or why there is no daemon, has to stay until the app's own one is there.
    /// As in Paseo, any other daemon that answers is enough.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    fn waits_for_local(&self, cx: &App) -> bool {
        self.local.waits(cx) && !self.has_answer()
    }

    #[cfg(any(target_family = "wasm", target_os = "ios"))]
    #[expect(clippy::unused_self, reason = "the desktop app has one")]
    const fn waits_for_local(&self, _: &App) -> bool {
        false
    }
    fn follow(
        &mut self,
        client: Client,
        place: Destination,
        window: &Window,
        cx: &Context<Self>,
    ) -> LinkId {
        let Destination {
            server,
            connection,
            password,
        } = place;
        let id = self.next;
        self.next = LinkId(id.0 + 1);
        presence::begin(&client, window);
        let mut news = client.follow();
        let listen = cx.spawn_in(window, async move |daemons, cx| {
            while let Some(news) = news.recv().await {
                match news {
                    // There may be no window any more.
                    News::State(state) => {
                        let _ = daemons.update_in(cx, |daemons, window, cx| {
                            daemons.hear(id, &state, window, cx);
                        });
                    }
                    News::Unreadable(what) => {
                        say("The daemon sent something that can't be read.");
                        crate::say_aside(&what);
                    }
                    News::Message(_) | News::Bytes(_) => {}
                }
            }
        });
        // How long the daemon takes to answer is told by no news.
        let watched = client.clone();
        let measure = cx.spawn(async move |daemons, cx| {
            let mut known = watched.status().round_trip;
            while let Some(status) = watched.until(|status| status.round_trip != known).await {
                known = status.round_trip;
                if daemons
                    .update(cx, |daemons, cx| daemons.tell_settings(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let link = Link {
            is_known: self.hosts.read(cx).at(&connection).is_some(),
            client,
            host: server,
            connection,
            password,
            online: None,
            said: None,
            finder: WayFinder::default(),
            going: Task::ready(()),
            _listen: [listen, measure, Self::keep_finding(id, window, cx)],
        };
        self.links.insert(id, link);
        id
    }

    fn hear(&mut self, id: LinkId, state: &State, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.links.get(&id) else {
            return;
        };
        let server = link.client.status().server;
        let version = server.and_then(|server| server.version.clone());
        say(&format!(
            "Daemon {}: {state:?}",
            version.unwrap_or_default()
        ));
        self.hear_refusal(id, state, cx);
        match state {
            State::Connected => {
                if let Some(link) = self.links.get_mut(&id) {
                    link.online = Some(crate::hosts::now());
                    link.said = link.client.status().server;
                }
                self.arrive(id, window, cx);
                self.show_wanted(cx);
            }
            // It goes on trying, and leaves the welcome behind when it connects.
            State::Disconnected { .. } if self.hosts.read(cx).all().is_empty() => {
                if self.is_alone() && !self.waits_for_local(cx) {
                    let _ = self.shell.update(cx, |shell, cx| shell.welcome(cx));
                }
            }
            State::Disconnected { .. } => self.start(cx),
            State::Idle | State::Connecting { .. } | State::Closed => {}
        }
        self.tell_finder(id, window, cx);
        self.tell_settings(cx);
        self.show_refusal(window, cx);
    }

    /// The hosts that the app keeps, in its order.
    pub(crate) fn connected(&self, cx: &App) -> Vec<Rc<Connected>> {
        let hosts = self
            .hosts
            .read(cx)
            .all()
            .iter()
            .map(|host| host_id(host.server_id()));
        let shown = self.shown.as_ref();
        let own = |host| Some(shown?.hosts.at(&host)?.own.clone());
        hosts.filter_map(own).collect()
    }

    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    fn has_answer(&self) -> bool {
        let mut links = self.links.values();
        links.any(|link| link.client.status().state == State::Connected)
    }

    /// Whether no daemon can be reached.
    fn is_alone(&self) -> bool {
        let mut links = self.links.values();
        links.all(|link| {
            matches!(
                link.client.status().state,
                State::Disconnected { .. } | State::Closed
            )
        })
    }

    /// A daemon is connected.
    fn arrive(&mut self, id: LinkId, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(id, cx);
        self.set_up(id, cx);
        self.follow_hosts(window, cx);
        self.start(cx);
    }

    /// Makes that the screens know just the hosts that the app keeps, each one over one link.
    fn follow_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_refusals(cx);
        let registry = self.hosts.read(cx);
        if let Some(shelf) = &self.shelf {
            shelf.set_hosts(registry.ids());
        }
        self.links.retain(|_, link| {
            let host = registry.at(&link.connection);
            let stays = host.is_some() || !link.is_known;
            link.is_known = host.is_some();
            // A link says who it is when it begins, so another password needs another one.
            let is_old = host.is_some_and(|host| host.password() != link.password.as_ref())
                && link.client.status().state != State::Connected;
            stays && !is_old
        });
        let hosts = registry.all().to_vec();
        if hosts.is_empty() {
            if self.shown.take().is_some() {
                let _ = self.shell.update(cx, |shell, cx| shell.forget(cx));
            }
            self.tell_settings(cx);
            return;
        }
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let shown = self.shown.take();
        let mut shown = shown.unwrap_or_else(|| Self::open_screens(&shell, window, cx));
        for host in &hosts {
            let key = host_id(host.server_id());
            let now = shown.hosts.at(&key).map(|own| own.link);
            let link = self.best_link(host.server_id(), now, cx);
            let link = link.or_else(|| self.reach_out(host.into(), window, cx));
            let Some((id, link)) = link.and_then(|id| Some((id, self.links.get(&id)?))) else {
                continue;
            };
            if now == Some(id) {
                continue;
            }
            // The old one ends first, so that it says nothing more.
            shown.hosts.remove(&key);
            let own = follow_host(&shown.screens, host.clone(), id, link, window, cx);
            shown.hosts.insert(key, own);
        }
        let kept: Vec<_> = hosts.iter().map(|host| host_id(host.server_id())).collect();
        let all = shown.hosts.iter().map(|(host, _)| host);
        let gone: Vec<_> = all.filter(|host| !kept.contains(host)).cloned().collect();
        for host in gone {
            shown.hosts.remove(&host);
            shown.screens.update(cx, |screens, cx| {
                screens.remove_host(&host, window, cx);
            });
        }
        shown
            .screens
            .update(cx, |screens, cx| screens.forget_gone_hosts(cx));
        self.shown = Some(shown);
        self.describe_hosts(window, cx);
        self.tell_settings(cx);
    }

    /// Tells the screens what the hosts are called and how they are reached now.
    fn describe_hosts(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else {
            return;
        };
        for (host, followed) in shown.hosts.iter() {
            let known = self.hosts.read(cx).find(&host.0).cloned();
            let link = self.links.get(&followed.link);
            if let Some((known, link)) = known.zip(link) {
                followed.own.describe(&known, &link.connection, window, cx);
            }
        }
    }

    fn open_screens(shell: &Entity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Shown {
        let screens = open_screens(shell, window, cx);
        let look = cx.observe_in(&screens, window, |daemons, screens, window, cx| {
            let host = screens.read(cx).open_host();
            if let Some(shown) = &mut daemons.shown
                && shown.host != host
            {
                shown.host = host;
                daemons.tell_settings(cx);
            }
            daemons.show_refusal(window, cx);
        });
        Shown {
            screens,
            hosts: ByHost::default(),
            host: None,
            _look: look,
        }
    }

    /// Of several ways to a host, the one that is used `now` stays for as long as it works.
    fn best_link(&self, host: &ServerId, now: Option<LinkId>, cx: &App) -> Option<LinkId> {
        let mut links = self.links_to(host, cx);
        // The one that is used now comes first.
        links.sort_by_key(|id| Some(*id) != now);
        let is_there = |id: &&LinkId| {
            let link = self.links.get(id);
            link.is_some_and(|link| link.client.status().state == State::Connected)
        };
        links.iter().find(is_there).or(links.first()).copied()
    }

    /// Whose settings there are to see. `None` for the host of the open workspace.
    fn settle_on(&mut self, host: Option<HostId>, cx: &mut Context<Self>) {
        if self.settings_of != host {
            self.settings_of = host;
            self.tell_settings(cx);
        }
    }

    /// Opens the settings of a project.
    fn show_project(
        &mut self,
        shell: &Entity<Shell>,
        wanted: &ProjectSettingsWanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settle_on(Some(HostId(wanted.host.clone())), cx);
        self.settings.update(cx, |settings, cx| {
            settings.start_over(cx);
            settings.open_project(wanted.project.clone(), cx);
        });
        let settings = self.settings.clone().into();
        shell.update(cx, |shell, cx| shell.show_in_front(settings, window, cx));
    }

    /// Tells the settings about the daemon of the open workspace, or about the first known one.
    fn tell_settings(&mut self, cx: &mut Context<Self>) {
        let hosts = self.hosts.read(cx);
        let shown = self.shown.as_ref().and_then(|shown| {
            let host = self.settings_of.as_ref().or(shown.host.as_ref())?;
            Some(shown.hosts.at(host)?.link)
        });
        let mut reached = shown.into_iter().chain(self.links.keys().copied());
        let found = reached.find_map(|id| {
            let link = self.links.get(&id)?;
            Some((id, link, hosts.at(&link.connection)?))
        });
        let host = found.map(|(_, link, known)| host(known, link));
        let known = hosts.all().iter();
        let known = known.map(|host| known_host(host, self.link_to(host.server_id(), cx)));
        let known = known.collect();
        let of = found.map(|(id, link, known)| {
            let name = known.label().to_owned();
            (id, link.client.clone(), known.server_id().clone(), name)
        });
        self.settings.update(cx, |settings, cx| {
            settings.set_host(host, cx);
            settings.set_known(known, cx);
        });
        // The menu for help shows them too.
        cx.notify();
        let followed = self.pages.as_ref().map(|(id, _)| *id);
        if followed != of.as_ref().map(|(id, ..)| *id) {
            self.pages = of.map(|(id, client, server, name)| {
                let config = self.follow_config(client.clone(), cx);
                let providers = self.follow_own_providers(&client, cx);
                let kept = profiles::show(&client, &self.settings.read(cx).profiles(), cx);
                let projects = self.follow_projects(client, server, name, cx);
                (id, [config, providers, kept, projects])
            });
            if self.pages.is_none() {
                self.settings.update(cx, |settings, cx| {
                    settings.set_host_store(None, cx);
                    settings.set_project_store(None, cx);
                    let page = settings.profiles();
                    page.update(cx, |page, cx| page.set_store(None, cx));
                });
            }
        }
    }

    /// Shows the daemon's own settings, as long as the task is kept.
    fn follow_config(&self, client: Client, cx: &mut Context<Self>) -> Task<()> {
        let mut config = client.daemon_config();
        let store = Rc::new(Remote(client.clone()));
        self.settings.update(cx, |settings, cx| {
            settings.set_host_store(Some(store), cx);
        });
        let settings = self.settings.downgrade();
        cx.spawn(async move |_, cx| {
            let mut next = Some(config.shown());
            while let Some(shown) = next {
                if let Some(config) = shown.config {
                    let own = host_settings(&config, client.status().server.as_deref());
                    let told = settings.update(cx, |settings, cx| {
                        settings.set_host_settings(own, cx);
                    });
                    if told.is_err() {
                        break;
                    }
                }
                next = config.changed().await;
            }
        })
    }

    /// Shows the providers of this daemon in the settings, as long as the task is kept.
    fn follow_own_providers(&self, client: &Client, cx: &mut Context<Self>) -> Task<()> {
        let mut providers = client.providers(None);
        let settings = self.settings.downgrade();
        cx.spawn(async move |_, cx| {
            while let Some(told) = providers.changed().await {
                let told = settings.update(cx, |settings, cx| {
                    if let Ok(told) = &told {
                        settings.set_catalog(told, cx);
                    }
                    let told = told.map(|told| host_providers(&told)).map_err(why);
                    settings.set_providers(told, cx);
                });
                if told.is_err() {
                    break;
                }
            }
        })
    }

    /// Shows the projects of this daemon in the settings, as long as the task is kept.
    fn follow_projects(
        &self,
        client: Client,
        server: ServerId,
        name: String,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let mut directory = client.directory();
        let screens = self.shown.as_ref().map(|shown| shown.screens.downgrade());
        let store: Rc<dyn ProjectStore> = match screens {
            Some(screens) => Rc::new(Overheard {
                store: Remote(client.clone()),
                host: HostId(server.as_str().into()),
                screens,
            }),
            None => Rc::new(Remote(client.clone())),
        };
        self.settings.update(cx, |settings, cx| {
            settings.set_project_store(Some(store), cx);
        });
        let settings = self.settings.downgrade();
        cx.spawn(async move |_, cx| {
            let mut next = Some(directory.shown());
            while let Some(shown) = next {
                let takes_icons = client
                    .status()
                    .server
                    .is_some_and(|own| own.can(CUSTOM_ICONS));
                let projects = Projects {
                    takes_icons,
                    ..projects(server.as_str(), &name, &shown)
                };
                let told = settings.update(cx, |settings, cx| settings.set_projects(projects, cx));
                if told.is_err() {
                    break;
                }
                next = directory.changed().await;
            }
        })
    }

    /// Does what the pages of the hosts in the settings ask for.
    fn change(&mut self, change: HostChange, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(change, HostChange::Add) {
            return self.ask_how(window, cx);
        }
        if let HostChange::Show(host) = change {
            self.wanted = Some(host);
            return self.show_wanted(cx);
        }
        let edit = |hosts: &mut Registry, now: &str| match change {
            HostChange::Add | HostChange::Show(_) => {}
            HostChange::Rename(id, name) => hosts.rename(&id, &name, now),
            HostChange::Look(id, look) => hosts.change_look(&id, look, now),
            HostChange::Remove(id) => hosts.remove(&id),
            HostChange::RemoveWay(id, connection) => {
                hosts.remove_connection(&id, &connection, now);
            }
        };
        self.hosts.update(cx, |hosts, cx| hosts.change(edit, cx));
    }

    /// The links to a host, on any of its ways.
    fn links_to(&self, host: &ServerId, cx: &App) -> Vec<LinkId> {
        let hosts = self.hosts.read(cx);
        let links = self.links.iter().filter(|(_, link)| {
            let at = hosts.at(&link.connection);
            at.is_some_and(|at| at.server_id() == host)
        });
        links.map(|(id, _)| *id).collect()
    }

    /// The one that is used, if there are several.
    fn link_to(&self, host: &ServerId, cx: &App) -> Option<&Link> {
        let shown = self.shown.as_ref();
        let now = shown.and_then(|shown| Some(shown.hosts.at(&host_id(host))?.link));
        self.links.get(&self.best_link(host, now, cx)?)
    }

    /// Connects, and goes on trying. A known host shows first what it told before, and another daemon
    /// at its address does not count.
    fn reach_out(
        &mut self,
        place: Destination,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<LinkId> {
        let known = self.hosts.read(cx).at(&place.connection);
        let known = known.map(|host| host.server_id().clone());
        let address = address(&place.connection, place.server.as_ref())?;
        let introduction = introduction(&*self.storage, place.password.as_ref());
        let mut settings = Client::settings(address, introduction);
        settings.server_id = known.as_ref().map(|known| known.as_str().to_owned());
        let client = match self.shelf.as_ref().zip(known.as_ref()) {
            Some((shelf, known)) => Client::start_kept(settings, shelf.of(known.as_str())),
            None => Client::start_with(settings),
        };
        let server = known.or_else(|| place.server.clone());
        let place = Destination { server, ..place };
        let id = self.follow(client.clone(), place, window, cx);
        client.came_to_front();
        Some(id)
    }

    /// Keeps where the daemon is for the next start.
    fn keep(&mut self, id: LinkId, cx: &mut Context<Self>) {
        let Some(link) = self.links.get_mut(&id) else {
            return;
        };
        let Some(server) = link.client.status().server else {
            return;
        };
        // As in Paseo, a host stays the same if another daemon takes its place while the app runs.
        // The relay finds a daemon by its name, and its key shows that it is the right one.
        let host = link.host.clone();
        if let Some(server_id) = host.or_else(|| ServerId::new(&server.server_id)) {
            link.host = Some(server_id.clone());
            link.is_known = true;
            // Only the newer encryption lets a daemon in.
            if let Connection::Relay(relayed) = &mut link.connection {
                relayed.is_protected = true;
            }
            let reached = Reached {
                server_id: server_id.clone(),
                label: server.hostname.clone(),
                connection: link.connection.clone(),
                password: link.password.clone(),
            };
            let client = link.client.clone();
            self.hosts.update(cx, |hosts, cx| {
                hosts.change(|hosts, now| hosts.keep(reached, now), cx);
            });
            if let Some(shelf) = &self.shelf {
                shelf.set_hosts(self.hosts.read(cx).ids());
                client.keep_in(shelf.of(server_id.as_str()));
            }
        }
    }

    /// The other links to the same host go.
    fn prefer(&mut self, id: LinkId, cx: &App) {
        let Some(link) = self.links.get(&id) else {
            return;
        };
        if let Some(host) = self.hosts.read(cx).at(&link.connection) {
            let mut others = self.links_to(host.server_id(), cx);
            others.retain(|other| *other != id);
            self.links.retain(|id, _| !others.contains(id));
        }
    }

    /// Whoever added a host in the settings goes on with its page.
    fn show_in_settings(&self, id: LinkId, cx: &mut Context<Self>) {
        let shell = self.shell.upgrade();
        let is_open = shell.is_some_and(|shell| shell.read(cx).has_front());
        let link = self.links.get(&id).filter(|_| is_open);
        if let Some(host) = link.and_then(|link| self.hosts.read(cx).at(&link.connection)) {
            let host = host.server_id().clone();
            self.settings
                .update(cx, |settings, cx| settings.show_host(host, cx));
        }
    }

    /// Goes to the host that the user turned on, once it is connected.
    fn show_wanted(&mut self, cx: &mut Context<Self>) {
        let is_it = |link: &Link| {
            let at = self.hosts.read(cx).at(&link.connection);
            let is_there = link.client.status().state == State::Connected;
            is_there && at.map(paseo_hosts::Host::server_id) == self.wanted.as_ref()
        };
        let mut links = self.links.iter();
        let Some(id) = links.find(|(_, link)| is_it(link)).map(|(id, _)| *id) else {
            return;
        };
        self.wanted = None;
        self.show_in_settings(id, cx);
    }

    /// The setup is for the first known host.
    fn set_up(&mut self, id: LinkId, cx: &mut Context<Self>) {
        let Some(link) = self.links.get(&id) else {
            return;
        };
        let hosts = self.hosts.read(cx);
        let host = hosts.at(&link.connection);
        let is_first = host.is_some() && host == hosts.all().first();
        if is_first && self.set_up != Some(id) {
            self.set_up = Some(id);
            let client = link.client.clone();
            self.guide.update(cx, |guide, cx| guide.follow(client, cx));
        }
    }

    /// Whether the logo stays until it is known if the setup opens. Nobody finds that out while its
    /// host is away.
    fn waits_for_setup(&self, cx: &App) -> bool {
        let Some(host) = self.hosts.read(cx).all().first() else {
            return false;
        };
        let is_away = |id: &LinkId| {
            let link = self.links.get(id);
            link.is_none_or(|link| {
                let state = link.client.status().state;
                matches!(state, State::Disconnected { .. } | State::Closed)
            })
        };
        let links = self.links_to(host.server_id(), cx);
        !self.setup_wait.is_over
            && self.guide.read(cx).is_deciding(cx)
            && !links.iter().all(is_away)
    }

    /// Opens the form for a direct connection.
    fn ask_where(&self, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| AddHost::new(window, cx));
        self.open_form(form, window, cx);
    }

    /// Connects once. The form hears how that went.
    fn try_out<F: Connecting>(
        &self,
        form: &Entity<F>,
        target: Target,
        agreed: &Agreed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::Direct {
                uri,
                endpoint,
                use_tls,
                password,
            } => {
                let password = password.and_then(|password| password.trimmed());
                let attempt = Attempt {
                    name: endpoint.to_string(),
                    by: By::Uri(uri),
                    place: Destination {
                        password,
                        ..Connection::Tcp(Direct { endpoint, use_tls }).into()
                    },
                };
                self.dial(form, attempt, window, cx);
            }
            Target::Ssh { way, password } => {
                let attempt = Attempt {
                    name: way.host.as_str().to_owned(),
                    by: By::Ssh,
                    place: Destination {
                        password,
                        ..Connection::Ssh(way).into()
                    },
                };
                self.dial(form, attempt, window, cx);
            }
            Target::Relay { link, password } => {
                let Ok(offer) = link.parse::<Offer>() else {
                    form.update(cx, |form, cx| form.fail("Invalid pairing link", cx));
                    return;
                };
                self.pair(form, &offer, password, agreed, window, cx);
            }
        }
    }

    /// Follows a pairing link once the user trusts it. One form asks only once about the same way.
    fn pair<F: Connecting>(
        &self,
        form: &Entity<F>,
        offer: &Offer,
        password: Option<Password>,
        agreed: &Agreed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hosts = self.hosts.read(cx);
        let kept = || hosts.password_for(offer).cloned();
        let way = (offer.server_id.clone(), Relayed::from(offer));
        let attempt = Attempt {
            name: offer.server_id.as_str().to_owned(),
            by: By::Link,
            place: Destination {
                server: Some(way.0.clone()),
                connection: way.1.clone().into(),
                password: password.or_else(|| offer.password.clone()).or_else(kept),
            },
        };
        let question = hosts.question(offer);
        let question = question.filter(|_| agreed.borrow().as_ref() != Some(&way));
        let Some(question) = question else {
            self.dial(form, attempt, window, cx);
            return;
        };
        let trust = cx.new(|_| Trust(question));
        let is_answered = Rc::new(Cell::new(false));
        let (asking, agreed, answered) = (form.clone(), agreed.clone(), is_answered.clone());
        let mut attempt = Some(attempt);
        cx.subscribe_in(
            &trust,
            window,
            move |daemons, _, _: &Trusted, window, cx| {
                answered.set(true);
                *agreed.borrow_mut() = Some(way.clone());
                if let Some(attempt) = attempt.take() {
                    daemons.dial(&asking, attempt, window, cx);
                }
            },
        )
        .detach();
        let asking = form.downgrade();
        cx.observe_release(&trust, move |_, _, cx| {
            if !is_answered.get() {
                // The form may be gone, too.
                let _ = asking.update(cx, |form, cx| form.cancel(cx));
            }
        })
        .detach();
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_sheet(TRUST, trust, window, cx));
    }

    fn dial<F: Connecting>(
        &self,
        form: &Entity<F>,
        attempt: Attempt,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Attempt { name, by, place } = attempt;
        let Some(address) = address(&place.connection, place.server.as_ref()) else {
            let why = by.describe(None, None);
            form.update(cx, |form, cx| form.fail(why, cx));
            return;
        };
        let patience = patience_for(&place.connection);
        let introduction = introduction(&*self.storage, place.password.as_ref());
        let client = Client::start(address, introduction);
        client.set_reconnects(false);
        let form = form.downgrade();
        cx.spawn_in(window, async move |daemons, cx| {
            let answer = reach(&client, patience, cx.background_executor()).await;
            let _ = daemons.update_in(cx, |daemons, window, cx| match answer {
                Ok(()) => {
                    client.set_reconnects(true);
                    let id = daemons.follow(client, place, window, cx);
                    daemons.keep(id, cx);
                    daemons.prefer(id, cx);
                    let _ = form.update(cx, |form, cx| form.succeed(cx));
                    daemons.arrive(id, window, cx);
                    daemons.show_in_settings(id, cx);
                }
                Err(failure) => {
                    client.close();
                    let _ = form.update(cx, |form, cx| match failure {
                        Unreached::Refused(why) => {
                            let message = why.message.as_deref();
                            let refusal = Refusal::new(&why.reason, &why.accepts, message, &name);
                            form.refuse(refusal, window, cx);
                        }
                        Unreached::Failed { reason, last } => {
                            form.fail(by.describe(Some(&reason), last.as_deref()), cx);
                        }
                    });
                }
            });
        })
        .detach();
    }
}

fn reach_of(status: &Status) -> Reach {
    match &status.state {
        _ if status.is_awaited() => Reach::Connecting,
        State::Connected => Reach::Online,
        State::Idle | State::Connecting { .. } => Reach::Connecting,
        State::Disconnected { .. } | State::Closed => Reach::Offline,
    }
}

/// The kind of machine that the daemon says it runs on.
pub(crate) fn machine(server: &ServerInfo) -> Option<&str> {
    server.all.get("machineKind")?.as_str()
}

/// A host for the settings, with what is known of the daemon from its link.
fn known_host(host: &paseo_hosts::Host, link: Option<&Link>) -> Known {
    let status = link.map(|link| link.client.status());
    let server = link.and_then(Link::server);
    let reach = status.as_ref().map_or(Reach::Offline, reach_of);
    let label = host.label();
    let problem = status.as_ref().filter(|_| reach == Reach::Offline);
    let problem = problem.and_then(|status| match (&status.rejection, &status.last_error) {
        (Some(why), _) => {
            let message = why.message.as_deref();
            let refusal = Refusal::new(&why.reason, &why.accepts, message, label);
            Some(Problem::Refused(refusal))
        }
        (None, Some(error)) if !error.trim().is_empty() => {
            Some(Problem::Failed(error.trim().to_owned().into()))
        }
        (None, _) => None,
    });
    let ways = host.connections().iter().map(|connection| {
        // The nearest daemon can have another name for the same place.
        let used = link
            .is_some_and(|link| link.connection == *connection || host.connections().len() == 1);
        let trip = status.as_ref().and_then(|status| status.round_trip);
        let speed = match (used, reach, trip) {
            (false, _, _) => match link.and_then(|link| link.finder.probe(connection)) {
                Some(Probe::Available(took)) => {
                    Speed::Microseconds(took.as_micros().try_into().unwrap_or(u64::MAX))
                }
                Some(Probe::Unavailable) => {
                    if matches!(problem, Some(Problem::Refused(_))) {
                        Speed::Unknown
                    } else {
                        Speed::TimedOut
                    }
                }
                Some(Probe::Pending) | None if link.is_some() => Speed::Measuring,
                Some(Probe::Pending) | None => Speed::Unknown,
            },
            (true, Reach::Online, Some(trip)) => {
                Speed::Microseconds(trip.as_micros().try_into().unwrap_or(u64::MAX))
            }
            (true, Reach::Connecting, _) if status.as_ref().is_some_and(Status::is_awaited) => {
                Speed::TimedOut
            }
            (true, Reach::Online | Reach::Connecting, _) => Speed::Measuring,
            // Paseo doesn't call it a timeout when the daemon refuses the app.
            (true, Reach::Offline, _) if matches!(problem, Some(Problem::Refused(_))) => {
                Speed::Unknown
            }
            (true, Reach::Offline, _) => Speed::TimedOut,
        };
        Way {
            connection: connection.clone(),
            speed,
            is_active: used && reach == Reach::Online,
        }
    });
    Known {
        id: host.server_id().clone(),
        label: label.to_owned().into(),
        appearance: host.appearance().clone(),
        detected: server.as_deref().and_then(machine).map(str::to_owned),
        reach,
        version: server.and_then(|server| server.version.clone()),
        ways: ways.collect(),
        problem,
    }
}

fn host(known: &paseo_hosts::Host, link: &Link) -> Host {
    let server = link.server();
    let server = server.as_deref();
    let has = |feature| server.is_some_and(|server| server.can(feature));
    let managed = server.and_then(|server| server.all.get("desktopManaged"));
    let is_managed = managed.and_then(serde_json::Value::as_bool) == Some(true);
    let version = server.and_then(|server| server.version.as_deref());
    let updates = match version {
        Some(version) if is_other_version(version) && is_managed => Updates::ByDesktopApp,
        Some(version) if is_other_version(version) && has("daemonSelfUpdate") => Updates::ByItself,
        _ => Updates::No,
    };
    Host {
        id: known.server_id().clone(),
        label: known.label().to_owned().into(),
        machine: known.appearance().machine_or(server.and_then(machine)),
        reach: reach_of(&link.client.status()),
        has_mcp_server: has("mcpServer"),
        has_skills: has("skillManagement"),
        keeps_profiles: has("agentProfiles") && has("agentConfigApply"),
        keeps_terminals: has("terminalsSurviveRestart"),
        updates,
    }
}

/// Whether a daemon is of another version of Paseo than the one this app follows. What stands
/// after it, as in `0.22.4-alpha.1`, only counts the steps of the port.
fn is_other_version(daemon: &str) -> bool {
    fn followed(version: &str) -> &str {
        let version = version.trim();
        let version = version.strip_prefix(['v', 'V']).unwrap_or(version);
        version.split('-').next().unwrap_or(version)
    }
    let daemon = followed(daemon);
    !daemon.is_empty() && daemon != followed(env!("CARGO_PKG_VERSION"))
}

/// Why a daemon could not be added.
enum Unreached {
    Refused(Rejection),
    /// With all that is known of it.
    Failed {
        reason: String,
        /// What the connection itself remembers.
        last: Option<String>,
    },
}

async fn reach(
    client: &Client,
    patience: Duration,
    executor: &BackgroundExecutor,
) -> Result<(), Unreached> {
    let reason = match client.connect().with_timeout(patience, executor).await {
        Ok(Ok(())) if client.status().server.is_some() => return Ok(()),
        Ok(Ok(())) => "Missing server info message".into(),
        Ok(Err(Failure::Rejected(why))) => return Err(Unreached::Refused(why)),
        Ok(Err(failure)) => failure.to_string(),
        Err(_) => "Connection timed out".into(),
    };
    let last = client.status().last_error;
    Err(Unreached::Failed { reason, last })
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    fn found(id: &str, port: u16) -> Reached {
        Reached {
            server_id: ServerId::new(id).unwrap(),
            label: None,
            connection: Connection::Tcp(Direct {
                endpoint: Endpoint::read(&format!("127.0.0.1:{port}")).unwrap(),
                use_tls: false,
            }),
            password: None,
        }
    }

    #[test]
    fn a_failure_over_ssh_says_what_the_program_said() {
        let why = "Failed to connect to Remote SSH host box: socket hang up: Permission denied";
        let told = By::Ssh.describe(Some(why), None);
        assert_eq!(told, format!("Unable to connect over SSH. {why}"));
        assert_eq!(By::Ssh.describe(None, None), "Unable to save");
    }

    #[test]
    fn all_windows_know_the_same_hosts() {
        // The connections run on it. Nobody listens at these ports.
        let network = tokio::runtime::Runtime::new().unwrap();
        let _guard = network.enter();
        let mut app = gpui::TestAppContext::single();
        let kept = crate::tests::start(&mut app);
        let windows = [(); 2].map(|()| crate::tests::open(&kept, &mut app));
        let reached = |app: &gpui::TestAppContext| {
            windows.each_ref().map(|(_, daemons)| {
                daemons
                    .read_with(app, |daemons, cx| {
                        let ids = ["one", "two"].map(|id| ServerId::new(id).unwrap());
                        ids.map(|id| daemons.link_to(&id, cx).is_some())
                    })
                    .unwrap()
            })
        };
        let change = |app: &mut gpui::TestAppContext, change: &dyn Fn(&mut Registry, &str)| {
            kept.hosts.update(app, |hosts, cx| hosts.change(change, cx));
            app.run_until_parked();
        };
        assert_eq!(reached(&app), [[false, false]; 2]);
        change(&mut app, &|hosts, now| {
            hosts.keep(found("one", 1), now);
            hosts.keep(found("two", 2), now);
        });
        assert_eq!(reached(&app), [[true, true]; 2]);

        // As if the user removed it on the settings page of the first window.
        let one = ServerId::new("one").unwrap();
        let (window, daemons) = &windows[0];
        app.update_window(*window, |_, window, cx| {
            let gone = HostChange::Remove(one.clone());
            daemons
                .update(cx, |daemons, cx| daemons.change(gone, window, cx))
                .unwrap();
        })
        .unwrap();
        app.run_until_parked();
        assert_eq!(reached(&app), [[false, true]; 2]);
        for (_, daemons) in &windows {
            let links = daemons.read_with(&app, |daemons, _| daemons.links.len());
            assert_eq!(links.unwrap(), 1, "the link has ended");
        }
    }

    #[test]
    fn the_id_stays_after_a_new_start() {
        let storage = Memory::default();
        let first = client_id(&storage);
        assert_eq!(client_id(&storage), first);
        storage.write(CLIENT_ID, " ");
        assert_ne!(client_id(&storage), first);
    }

    #[test]
    fn what_a_daemon_said_counts_while_it_is_away() {
        let connection = Connection::Tcp(Direct {
            endpoint: paseo_hosts::Endpoint::read("127.0.0.1:1").unwrap(),
            use_tls: false,
        });
        let mut hosts = paseo_hosts::Registry::default();
        let reached = Reached {
            server_id: ServerId::new("one").unwrap(),
            label: None,
            connection: connection.clone(),
            password: None,
        };
        hosts.keep(reached, &crate::hosts::now());
        let introduction = Introduction::new(ClientId::new("test").unwrap(), WSClientType::Cli);
        let address = address(&connection, None).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _inside = runtime.enter();
        let mut link = Link {
            // Nobody asks it to connect.
            client: Client::start_with(paseo_client::Settings::new(address, introduction, || {
                "q".into()
            })),
            host: None,
            connection,
            password: None,
            online: None,
            said: None,
            is_known: true,
            finder: WayFinder::default(),
            going: Task::ready(()),
            _listen: [(); 3].map(|()| Task::ready(())),
        };
        let known = &hosts.hosts()[0];
        assert_eq!(known_host(known, Some(&link)).version, None);

        let all =
            serde_json::json!({ "machineKind": "laptop", "features": { "skillManagement": true } });
        link.said = Some(Arc::new(ServerInfo {
            server_id: "one".into(),
            hostname: None,
            version: Some("0.8.0".into()),
            all: all.as_object().unwrap().clone(),
        }));
        let shown = known_host(known, Some(&link));
        assert_eq!(shown.version.as_deref(), Some("0.8.0"));
        assert_eq!(shown.detected.as_deref(), Some("laptop"));
        assert!(shown.reach != Reach::Online);
        assert!(host(known, &link).has_skills);
    }
}
