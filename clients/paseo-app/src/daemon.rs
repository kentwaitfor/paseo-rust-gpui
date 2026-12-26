//! The daemon that the app connects to when it starts.

mod finding;
#[cfg(all(test, not(target_family = "wasm")))]
mod finding_tests;
mod folder;
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
mod local;
#[cfg(all(test, not(target_family = "wasm")))]
mod relay_tests;
pub(crate) mod report;
mod ways;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, AsyncWindowContext, BackgroundExecutor, Context, Entity, FutureExt, Task, WeakEntity,
    Window,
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
use paseo_client::hello::{self, ClientId, Introduction, Rejection};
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
    Connection, Direct, Endpoint, Offer, Password, Reached, Refusal, Registry, Relayed, ServerId,
    Target, best_reason, describe_failure,
};
use paseo_hosts_view::{AddHost, Connecting, Trust, Trusted, names::TRUST};
use paseo_network::{
    Archiving, Client, Delivered, Event, Followed, FollowedConfig, LookAgain, NewTerminal, News,
    Queue, Shows, Status, Viewer,
};
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachmentText, AgentPermissionResponse, AgentRewindMode,
    AgentSnapshotPayload, ListCommandsResponsePayloadCommandsItem, SessionInboundMessage,
    SessionOutboundMessage, SubscribeTerminalRequest, TerminalDefaultColors,
    UploadedFileAttachment, WSClientType,
};
use paseo_screens::{
    Answer, Available, Can, Checkout, Daemon, Delivery, Fetched, FromCheckout, FromTerminal, Hear,
    History, OpenFile, Page, Prompts, Screens, Setup, Switched, Told, Tree, Waited, Web, Withdrawn,
};
use paseo_settings_view::{
    Host, HostChange, Known, Problem, Reach, SettingsScreen, SetupAgain, Speed, Updates, Way,
};
use paseo_terminal::profiles::{Launch, Profile};
use paseo_terminal::session::Abilities;
use paseo_ui::download::Progress;
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::storage::Storage;
use paseo_workspaces::{adding, importing};
use web_time::Instant;

use crate::download;
use crate::host_config::{providers as host_providers, settings as host_settings};
use crate::hosts::{Destination, Hosts};
use crate::profiles;
use crate::project_config::{Remote, projects};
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
    pub(crate) client: Client,
    viewer: Viewer,
    pub(crate) cx: AsyncWindowContext,
    /// They come right after this.
    pub(crate) screens: OnceCell<WeakEntity<Screens>>,
    waiting: RefCell<Option<Waiting>>,
    /// Follows the providers for the agent whose chat is to see.
    providers: RefCell<Option<Task<()>>>,
    /// The one of a provider whose chat is to see.
    subagent: RefCell<Option<SubagentKey>>,
    /// And those for the sheet for importing a session.
    importable: RefCell<Option<Task<()>>>,
    pub(crate) looks_again: LookAgain,
}

/// The prompts that wait for the agent whose chat is to see.
struct Waiting {
    agent: String,
    queue: Queue,
    _follow: Task<()>,
}

impl Connected {
    /// Shows the prompts that wait for this agent, and no others.
    fn follow_queue(self: &Rc<Self>, agent: &str) {
        let queue = self.client.queue(agent);
        let (own, id, mut changes) = (Rc::downgrade(self), agent.to_owned(), queue.clone());
        let follow = self.cx.spawn(async move |cx| {
            let mut next = Some(changes.shown());
            while let Some(shown) = next {
                let Some(own) = own.upgrade() else { break };
                if let Some(screens) = own.screens.get() {
                    // There may be no window any more.
                    let _ = screens.update_in(cx, |screens, window, cx| {
                        screens.follow_queue(&id, shown, window, cx);
                    });
                }
                drop(own);
                next = changes.changed().await;
            }
        });
        self.waiting.replace(Some(Waiting {
            agent: agent.to_owned(),
            queue,
            _follow: follow,
        }));
    }

    fn follow_providers(self: &Rc<Self>, folder: &str) {
        let own = folder.to_owned();
        let follow = self.follow_catalog(Some(folder), move |screens, catalog, window, cx| {
            screens.follow_providers(&own, catalog, window, cx);
        });
        self.providers.replace(Some(follow));
    }

    pub(crate) fn follow_importable(self: &Rc<Self>, folder: Option<Option<&str>>) {
        let follow = folder.map(|folder| {
            let own = folder.map(str::to_owned);
            self.follow_catalog(folder, move |screens, catalog, window, cx| {
                screens.follow_session_providers(own.clone(), &catalog, window, cx);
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
                        if let Some(screens) = own.screens.get() {
                            // There may be no window any more.
                            let _ = screens.update_in(cx, |screens, window, cx| {
                                tell(screens, catalog, window, cx);
                            });
                        }
                    }
                    Err(why) => say(&format!("The daemon did not tell its providers: {why}")),
                }
            }
        })
    }

    fn queue(&self, agent: &str) -> Option<Queue> {
        let waiting = self.waiting.borrow();
        let own = waiting.as_ref().filter(|own| own.agent == agent)?;
        Some(own.queue.clone())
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
    fn view(&self, agent: Option<&str>) {
        self.viewer.show(agent.map(Into::into));
        self.client.follow_background_work(agent);
        match agent {
            Some(agent) => {
                self.0.follow_queue(agent);
                self.client.follow_subagents(agent);
            }
            None => drop(self.waiting.take()),
        }
    }

    fn keep_open(&self, agents: Vec<String>) {
        self.client.keep_open(agents);
    }

    fn load_older(&self, agent: &str) {
        self.client.load_older(agent);
    }

    fn view_subagent(&self, subagent: Option<&SubagentKey>) {
        let left = self.subagent.replace(subagent.cloned());
        if let Some(left) = left {
            self.client.close_subagent(left);
        }
        if let Some(subagent) = subagent {
            self.client.open_subagent(subagent.clone());
        }
    }

    fn load_older_of_subagent(&self, subagent: &SubagentKey) {
        self.client.load_older_of_subagent(subagent.clone());
    }

    fn retry(&self, agent: &str) {
        self.client.retry_chat(agent);
    }

    fn clear_attention(&self, agent: &str) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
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
        agent: &str,
        mut draft: Draft,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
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

    fn stop(&self, agent: &str) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
        Box::pin(async move { client.stop_agent(&agent).await })
    }

    fn answer(&self, agent: &str, request: &str, response: AgentPermissionResponse) -> Answer<()> {
        let client = self.client.clone();
        let (agent, request) = (agent.to_owned(), request.to_owned());
        Box::pin(async move { client.answer_request(&agent, &request, response).await })
    }

    fn fork_context(&self, agent: &str, boundary: Boundary) -> Answer<AgentAttachmentText> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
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
        agent: &str,
        ids: Vec<String>,
        starter: Option<&str>,
    ) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
        let starter = starter.map(str::to_owned);
        Box::pin(async move {
            let starter = starter.as_deref();
            client.archive_subagents(&agent, ids, starter).await
        })
    }

    fn reload(&self, agent: &str) -> Answer<History> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
        Box::pin(async move {
            Ok(match client.reload_agent(&agent).await? {
                true => History::Diverged,
                false => History::Same,
            })
        })
    }

    fn rename_agent(&self, agent: &str, name: &str) -> Answer<()> {
        let (client, agent, name) = (self.client.clone(), agent.to_owned(), name.to_owned());
        Box::pin(async move { client.rename_agent(&agent, &name).await })
    }

    fn resume_command(&self, agent: &AgentSnapshotPayload) -> Result<String, NoCommand> {
        let config = self.client.daemon_config().shown().config;
        let settings = config.and_then(|config| config.providers.clone());
        resume::of_agent(agent, &settings.unwrap_or_default())
    }

    fn detach(&self, agent: &str) -> Answer<()> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
        Box::pin(async move { client.detach_agent(&agent).await })
    }

    fn rewind(&self, agent: &str, message: &str, mode: AgentRewindMode) -> Answer<()> {
        let client = self.client.clone();
        let (agent, message) = (agent.to_owned(), message.to_owned());
        Box::pin(async move { client.rewind(&agent, &message, mode).await })
    }

    fn search(&self, agent: &str, query: &str, cursor: Option<i64>) -> Answer<Page> {
        let client = self.client.clone();
        let (agent, query) = (agent.to_owned(), query.to_owned());
        Box::pin(async move {
            let found = client.search_chat(&agent, &query, cursor).await?;
            Ok(found.into())
        })
    }

    fn list_prompts(&self, agent: &str) -> Answer<Prompts> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
        Box::pin(async move { Ok(client.list_prompts(&agent).await?.into()) })
    }

    fn return_to_end(&self, agent: &str) {
        self.client.return_to_end(agent);
    }

    fn jump(&self, agent: &str, to: Place) {
        self.client.jump(agent, to);
    }

    fn withdraw(&self, agent: &str, message: &str, at_once: bool) -> Answer<Withdrawn> {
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

    fn send_now(&self, agent: &str, message: &str, if_working: ActiveTurnBehavior) -> Answer<bool> {
        let (queue, message) = (self.queue(agent), message.to_owned());
        Box::pin(async move {
            let Some(queue) = queue else { return Ok(false) };
            let result = queue.promote(&message, if_working).await;
            Ok(result.transpose()?.is_some_and(|sent| sent.is_ok()))
        })
    }

    fn choose(&self, agent: &str, choice: Choice) -> Answer<Option<Notice>> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
        Box::pin(async move { client.choose(&agent, choice).await })
    }

    fn follow_providers(&self, folder: Option<&str>) {
        match folder {
            Some(folder) => self.0.follow_providers(folder),
            None => drop(self.providers.take()),
        }
    }

    fn retry_provider(&self, folder: &str, provider: &str) -> Answer<()> {
        let (client, folder) = (self.client.clone(), folder.to_owned());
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
        agent: &str,
        setup: Option<&Setup>,
    ) -> Answer<Vec<ListCommandsResponsePayloadCommandsItem>> {
        let (client, agent, setup) = (self.client.clone(), agent.to_owned(), setup.cloned());
        Box::pin(async move { client.list_commands(&agent, setup).await })
    }

    fn search_files(&self, folder: &str, text: &str) -> Answer<Vec<Found>> {
        // As many as Paseo asks for.
        const MOST: u32 = 50;
        let (folders, text) = (self.client.folders(folder), text.to_owned());
        Box::pin(async move { folders.search(&text, MOST).await })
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

    fn retry_queue(&self, agent: &str) {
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

    fn rename_terminal(&self, id: &str, title: &str, cx: &mut App) -> Task<Result<(), String>> {
        let (client, id, title) = (self.client.clone(), id.to_owned(), title.to_owned());
        cx.spawn(async move |_| client.rename_terminal(&id, &title).await.map_err(why))
    }

    fn send_file(&self, file: File, cx: &mut App) -> Task<Result<String, String>> {
        let client = self.client.clone();
        cx.spawn(async move |_| {
            let file = client.send_file(file).await.map_err(why)?;
            Ok(file.path)
        })
    }

    fn close_terminal(&self, id: &str) {
        let (client, id) = (self.client.clone(), id.to_owned());
        self.do_and_say("A terminal was not closed", async move {
            client.close_terminal(&id).await
        });
    }

    fn close_terminals(&self, ids: Vec<String>) {
        let client = self.client.clone();
        self.do_and_say("Terminals were not closed", async move {
            client.close_terminals(ids).await
        });
    }

    fn start_script(&self, workspace: &str, script: &str) -> Answer<Option<String>> {
        let client = self.client.clone();
        let (workspace, script) = (workspace.to_owned(), script.to_owned());
        Box::pin(async move { client.start_script(&workspace, &script).await })
    }

    fn stop_script(&self, script: &str, terminal: &str) -> Answer<()> {
        let client = self.client.clone();
        let (script, terminal) = (script.to_owned(), terminal.to_owned());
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

/// `is_near` if the daemon is on this machine.
fn told(
    client: &Client,
    is_near: bool,
    machine: paseo_screens::Machine,
    directory: &Followed,
    config: &FollowedConfig,
) -> Told {
    let config = config.shown().config;
    let profiles = config
        .as_ref()
        .and_then(|config| config.terminal_profiles.as_deref());
    let status = client.status();
    let server = status.server.as_ref();
    let can = |feature: &str| server.is_some_and(|server| server.can(feature));
    Told {
        machine,
        host: server.map(|server| server.server_id.clone()),
        is_connected: status.state == State::Connected,
        name: server.and_then(|server| server.hostname.clone()),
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
        profiles: Profile::all(profiles),
        url_host: client.address().direct_host().map(Into::into),
        archive: paseo_command_center_contents::Can::of(can),
        directory: directory.shown(),
        can: Can {
            change_files: can("fsEntryOps"),
            duplicate_files: can("fsEntryDuplicate"),
            list_commits: server.is_some_and(|server| lists_commits(server)),
            refresh: can("checkoutRefresh"),
            discard: can("checkoutDiscardChanges"),
            set_base: server.is_some_and(|server| branches::sets_base(server)),
            set_auto_merge: can("checkoutForgeSetAutoMerge") || can("checkoutGithubSetAutoMerge"),
            use_other_forges: can("forgeProviders"),
            tell_checks: server.map(|server| Telling::of(server)).unwrap_or_default(),
        },
    }
}

/// Puts the screens into the shell, and shows in them what comes from the daemon, as long as the
/// tasks are kept.
fn show_screens(
    shell: &Entity<Shell>,
    client: &Client,
    is_near: bool,
    machine: paseo_screens::Machine,
    window: &mut Window,
    cx: &mut App,
) -> [Task<()>; 9] {
    let labels = client.workspace_labels();
    let connected = Rc::new(Connected {
        client: client.clone(),
        viewer: client.viewer(),
        cx: window.to_async(cx),
        screens: OnceCell::new(),
        waiting: RefCell::default(),
        providers: RefCell::default(),
        subagent: RefCell::default(),
        importable: RefCell::default(),
        looks_again: labels.looks_again(),
    });
    let daemon = Rc::new(Shared(connected.clone()));
    let screens = shell.update(cx, |shell, cx| {
        Screens::open(shell, daemon, Rc::new(Internet), now, window, cx)
    });
    let screens = screens.downgrade();
    let _ = connected.screens.set(screens.clone());

    let (own, view, here) = (client.clone(), screens.clone(), machine.clone());
    let (mut directory, config) = (client.directory(), client.daemon_config());
    let directories = window.spawn(cx, async move |cx| {
        while directory.changed().await.is_some() {
            let told = told(&own, is_near, here.clone(), &directory, &config);
            // There may be no window any more.
            let _ = view.update_in(cx, |view, window, cx| view.follow(told, window, cx));
        }
    });

    let (own, view, here) = (client.clone(), screens.clone(), machine.clone());
    let (directory, mut config) = (client.directory(), client.daemon_config());
    let configs = window.spawn(cx, async move |cx| {
        while config.changed().await.is_some() {
            let told = told(&own, is_near, here.clone(), &directory, &config);
            let _ = view.update_in(cx, |view, window, cx| view.follow(told, window, cx));
        }
    });

    let (own, view) = (client.clone(), screens.clone());
    let (directory, config) = (client.directory(), client.daemon_config());
    let mut news = client.follow();
    let states = window.spawn(cx, async move |cx| {
        // It may be connected already.
        let mut has_changed = true;
        loop {
            if has_changed {
                let told = told(&own, is_near, machine.clone(), &directory, &config);
                let _ = view.update_in(cx, |view, window, cx| view.follow(told, window, cx));
            }
            let Some(news) = news.recv().await else {
                break;
            };
            has_changed = matches!(news, News::State(_));
        }
    });

    let kept = profiles::follow(client, &screens, window, cx);
    let providers = profiles::follow_providers(client, &screens, window, cx);
    let background_work = background_work::follow(client, &screens, window, cx);
    let (mut subagents, view) = (client.subagents(), screens.clone());
    let subagents = window.spawn(cx, async move |cx| {
        while let Some(shown) = subagents.changed().await {
            let _ = view.update_in(cx, |view, window, cx| {
                view.follow_subagents(shown, window, cx);
            });
        }
    });

    let mut chats = client.chats();
    let chats = window.spawn(cx, async move |cx| {
        while let Some(shown) = chats.changed().await {
            let _ = screens.update_in(cx, |view, window, cx| view.follow_chats(shown, window, cx));
        }
    });
    let labels = connected.follow_labels(labels);
    [
        directories,
        configs,
        states,
        kept,
        providers,
        background_work,
        subagents,
        chats,
        labels,
    ]
}

/// A daemon that the app is connected to, or tries to reach.
struct Link {
    client: Client,
    server: Option<ServerId>,
    connection: Connection,
    password: Option<Password>,
    /// When it was connected last.
    online: Option<String>,
    /// The list of hosts had it once. When it is no longer there, the link ends.
    is_known: bool,
    finder: WayFinder,
    /// On its way to a better connection.
    going: Task<()>,
    _listen: [Task<()>; 3],
}

impl Drop for Link {
    fn drop(&mut self) {
        self.client.close();
    }
}

/// Which [`Link`] it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct LinkId(usize);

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

/// Reaches the daemons that the app knows. The screens show the first one that answers, and one that
/// the user adds takes its place.
pub(crate) struct Daemons {
    shell: WeakEntity<Shell>,
    settings: Entity<SettingsScreen>,
    guide: Entity<Guide>,
    /// The link to the daemon that the setup is for.
    set_up: Option<LinkId>,
    storage: Rc<dyn Storage>,
    /// The same for all windows.
    hosts: Entity<Hosts>,
    /// The host of the workspace that was open last. At the start, only this one is shown.
    last: Option<ServerId>,
    links: BTreeMap<LinkId, Link>,
    /// When this window opened.
    started: Instant,
    next: LinkId,
    shown: Option<(LinkId, [Task<()>; 9])>,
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
            // The screens, the settings or the menu for help hear it.
            Asked::AddProject
            | Asked::NewWorkspace
            | Asked::DisplayPreferences
            | Asked::OpenSettings
            | Asked::AgentProfiles
            | Asked::ToggleSettings
            | Asked::Diagnostics
            | Asked::TerminalProfiles => {}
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
            cx.background_executor().timer(Duration::from_millis(50))
        })
        .detach();
        // This window or another one changed them.
        cx.observe_in(&kept.hosts, window, |daemons, _, window, cx| {
            daemons.follow_hosts(window, cx);
        })
        .detach();
        // A connection may have died unnoticed while nobody looked.
        cx.observe_window_activation(window, |daemons, window, _| {
            if window.is_window_active() {
                for link in daemons.links.values() {
                    link.client.came_to_front();
                }
            }
        })
        .detach();
        let mut daemons = Self {
            shell: shell.downgrade(),
            settings,
            guide,
            set_up: None,
            hosts: kept.hosts.clone(),
            storage: kept.storage.clone(),
            links: BTreeMap::new(),
            started: cx.background_executor().now(),
            next: LinkId(0),
            shown: None,
            pages: None,
            last: None,
            wanted: None,
            #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
            local: local::Follows::new(kept.local.clone(), window, cx),
        };
        let last = paseo_screens::last_host(&*kept.storage);
        let hosts = daemons.hosts.read(cx);
        let places = hosts.places(near, last.as_deref());
        let last = last.and_then(|last| hosts.find(&last));
        daemons.last = last.map(|host| host.server_id().clone());
        if places.is_empty() {
            say("There is no daemon to connect to yet.");
        }
        for place in places {
            daemons.reach_out(place, window, cx);
        }
        daemons.tell_settings(cx);
        #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
        daemons.follow_local(cx);
        daemons
    }

    /// Whether the logo, or why there is no daemon, has to stay until the app's own one is there.
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    fn waits_for_local(&self, cx: &App) -> bool {
        self.local.waits(cx)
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
            server,
            connection,
            password,
            online: None,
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
        let may_show = self.shown.is_none() && self.is_first(link, cx);
        let version = server.and_then(|server| server.version.clone());
        say(&format!(
            "Daemon {}: {state:?}",
            version.unwrap_or_default()
        ));
        match state {
            State::Connected => {
                if let Some(link) = self.links.get_mut(&id) {
                    link.online = Some(crate::hosts::now());
                }
                self.keep(id, cx);
                self.set_up(id, cx);
                if may_show {
                    self.show(id, window, cx);
                }
                self.show_wanted(window, cx);
            }
            // It goes on trying, and leaves the welcome behind when it connects.
            State::Disconnected { .. } if may_show && !self.waits_for_local(cx) => {
                let _ = self.shell.update(cx, |shell, cx| shell.welcome(cx));
            }
            // The setup can't be decided then.
            State::Disconnected { .. } if self.waits_for_setup(id, cx) => {
                let _ = self.shell.update(cx, |shell, cx| shell.start(cx));
            }
            State::Idle | State::Connecting { .. } | State::Disconnected { .. } | State::Closed => {
            }
        }
        self.tell_finder(id, window, cx);
        self.tell_settings(cx);
    }

    /// Tells the settings about the daemon that the screens show, or about the first known one.
    fn tell_settings(&mut self, cx: &mut Context<Self>) {
        let hosts = self.hosts.read(cx);
        let shown = self.shown.as_ref().map(|(id, _)| *id);
        let mut reached = shown.into_iter().chain(self.links.keys().copied());
        let found = reached.find_map(|id| {
            let link = self.links.get(&id)?;
            Some((id, link, hosts.at(&link.connection)?))
        });
        let host = found.map(|(_, link, known)| host(known, &link.client));
        let known = hosts.all().iter();
        let known = known.map(|host| {
            let is_it = |link: &&Link| {
                let at = hosts.at(&link.connection);
                at.is_some_and(|at| at.server_id() == host.server_id())
            };
            known_host(host, self.links.values().find(is_it))
        });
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
        self.settings.update(cx, |settings, cx| {
            settings.set_project_store(Some(Rc::new(Remote(client))), cx);
        });
        let settings = self.settings.downgrade();
        cx.spawn(async move |_, cx| {
            let mut next = Some(directory.shown());
            while let Some(shown) = next {
                let projects = projects(server.as_str(), &name, &shown);
                let told = settings.update(cx, |settings, cx| settings.set_projects(projects, cx));
                if told.is_err() {
                    break;
                }
                next = directory.changed().await;
            }
        })
    }

    /// Whether this is what to show at the start.
    fn is_first(&self, link: &Link, cx: &App) -> bool {
        let Some(last) = &self.last else {
            return true;
        };
        let host = self.hosts.read(cx).at(&link.connection);
        host.is_some_and(|host| host.server_id() == last)
    }

    /// Does what the pages of the hosts in the settings ask for.
    fn change(&mut self, change: HostChange, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(change, HostChange::Add) {
            return self.ask_how(window, cx);
        }
        if let HostChange::Show(host) = change {
            self.wanted = Some(host);
            return self.show_wanted(window, cx);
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

    /// The link to this host, on any of its ways.
    fn link_to(&self, host: &ServerId, cx: &App) -> Option<&Link> {
        self.links.values().find(|link| {
            let at = self.hosts.read(cx).at(&link.connection);
            at.is_some_and(|at| at.server_id() == host)
        })
    }

    /// Ends the links to what is no longer in the list, and reaches out to what is new there.
    /// Another daemon is shown if the shown one is gone.
    fn follow_hosts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hosts = self.hosts.read(cx);
        self.links.retain(|_, link| {
            let is_there = hosts.at(&link.connection).is_some();
            let stays = is_there || !link.is_known;
            link.is_known = is_there;
            stays
        });
        // A host can still have another way.
        for host in hosts.all().to_vec() {
            if self.link_to(host.server_id(), cx).is_none() {
                self.reach_out((&host).into(), window, cx);
            }
        }
        self.leave(window, cx);
        self.tell_settings(cx);
    }

    /// Shows another daemon if the link to the shown one has ended.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .shown
            .as_ref()
            .is_none_or(|(id, _)| self.links.contains_key(id))
        {
            return;
        }
        self.shown = None;
        self.last = None;
        let connected = self
            .links
            .iter()
            .find(|(_, link)| link.client.status().state == State::Connected);
        if let Some(id) = connected.map(|(id, _)| *id) {
            self.show(id, window, cx);
        } else {
            let _ = self.shell.update(cx, |shell, cx| shell.forget(cx));
        }
    }

    /// Connects, and goes on trying.
    fn reach_out(&mut self, place: Destination, window: &Window, cx: &Context<Self>) {
        if let Some(address) = address(&place.connection, place.server.as_ref()) {
            let introduction = introduction(&*self.storage, place.password.as_ref());
            let client = Client::start(address, introduction);
            self.follow(client.clone(), place, window, cx);
            client.came_to_front();
        }
    }

    /// Keeps where the daemon is for the next start.
    fn keep(&mut self, id: LinkId, cx: &mut Context<Self>) {
        let Some(link) = self.links.get_mut(&id) else {
            return;
        };
        let Some(server) = link.client.status().server else {
            return;
        };
        // The relay finds a daemon by this name, and its key shows that it is the right one.
        let is_relayed = matches!(link.connection, Connection::Relay(_));
        let paired = link.server.clone().filter(|_| is_relayed);
        if let Some(server_id) = paired.or_else(|| ServerId::new(&server.server_id)) {
            link.is_known = true;
            // Only the newer encryption lets a daemon in.
            if let Connection::Relay(relayed) = &mut link.connection {
                relayed.is_protected = true;
            }
            let reached = Reached {
                server_id,
                label: server.hostname.clone(),
                connection: link.connection.clone(),
                password: link.password.clone(),
            };
            self.hosts.update(cx, |hosts, cx| {
                hosts.change(|hosts, now| hosts.keep(reached, now), cx);
            });
        }
    }

    /// Shows this one in place of any other. The links to other known hosts stay.
    fn show(&mut self, id: LinkId, window: &mut Window, cx: &mut Context<Self>) {
        let hosts = self.hosts.read(cx);
        let host_of = |link: &Link| {
            let host = hosts.at(&link.connection)?;
            Some(host.server_id().clone())
        };
        let own = self.links.get(&id).and_then(host_of);
        self.links.retain(|other, link| {
            *other == id || host_of(link).is_some_and(|host| Some(&host) != own.as_ref())
        });
        let (Some(link), Some(shell)) = (self.links.get(&id), self.shell.upgrade()) else {
            return;
        };
        let machine = describe(
            &link.client,
            self.hosts.read(cx).at(&link.connection),
            &link.connection,
        );
        let is_near = is_near(&link.connection);
        let screens = show_screens(&shell, &link.client, is_near, machine, window, cx);
        self.shown = Some((id, screens));
        if !self.waits_for_setup(id, cx) {
            shell.update(cx, |shell, cx| shell.start(cx));
        }
        self.tell_settings(cx);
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
    fn show_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        if self.shown.as_ref().is_none_or(|(shown, _)| *shown != id) {
            self.show(id, window, cx);
        }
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

    /// Whether the logo stays until it is known if the setup opens.
    fn waits_for_setup(&self, id: LinkId, cx: &App) -> bool {
        self.set_up == Some(id) && self.guide.read(cx).is_deciding(cx)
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
                    daemons.set_up(id, cx);
                    let _ = form.update(cx, |form, cx| form.succeed(cx));
                    daemons.show(id, window, cx);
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
pub(crate) fn machine(status: &Status) -> Option<&str> {
    let server = status.server.as_ref()?;
    server.all.get("machineKind")?.as_str()
}

/// A host for the settings, with what is known of the daemon from its link.
fn known_host(host: &paseo_hosts::Host, link: Option<&Link>) -> Known {
    let status = link.map(|link| link.client.status());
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
        detected: status.as_ref().and_then(machine).map(str::to_owned),
        reach,
        version: status
            .as_ref()
            .and_then(|status| status.server.as_ref()?.version.clone()),
        ways: ways.collect(),
        problem,
    }
}

fn host(known: &paseo_hosts::Host, client: &Client) -> Host {
    let status = client.status();
    let server = status.server.as_ref();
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
        machine: known.appearance().machine_or(machine(&status)),
        reach: reach_of(&status),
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
}
