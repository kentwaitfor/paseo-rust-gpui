//! The daemon that the app connects to when it starts.

use std::cell::{OnceCell, RefCell};
use std::pin::Pin;
use std::rc::Rc;

use gpui::{App, AsyncWindowContext, Entity, Task, WeakEntity, Window};
use jiff::Zoned;
use paseo_client::address::Address;
use paseo_client::connection::State;
use paseo_client::directory::{self, Choice, Notice};
use paseo_client::files::{Read, ReadFile};
use paseo_client::hello::{ClientId, Introduction};
use paseo_client::prompts::{Draft, When};
use paseo_client::upload::File;
use paseo_network::{Client, Delivered, News, Queue, Shows, Viewer};
use paseo_protocol::{
    ActiveTurnBehavior, AgentPermissionResponse, AgentRewindMode, ClearAgentAttentionMessage,
    ClearAgentAttentionMessageAgentId, SessionInboundMessage, UploadedFileAttachment, WSClientType,
};
use paseo_screens::{
    Answer, Available, Daemon, Delivery, Fetched, Screens, Setup, Switched, Told, Waited, Web,
    Withdrawn,
};
use paseo_ui::shell::Shell;
use paseo_ui::storage::Storage;

use crate::say;

/// A page connects to the daemon that it came from.
#[cfg(target_family = "wasm")]
fn address() -> Option<Address> {
    let page = web_sys::window()?.location();
    let scheme = match page.protocol().ok()?.as_str() {
        "https:" => "wss",
        _ => "ws",
    };
    format!("{scheme}://{}/ws", page.host().ok()?).parse().ok()
}

/// The port's own daemon on this machine, or what `PASEO_LOCAL_DAEMON` names, such as
/// `127.0.0.1:6869`.
#[cfg(not(target_family = "wasm"))]
fn address() -> Option<Address> {
    let place = std::env::var("PASEO_LOCAL_DAEMON").unwrap_or_else(|_| "127.0.0.1:6869".into());
    format!("ws://{place}/ws").parse().ok()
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

fn introduction(storage: &dyn Storage) -> Introduction {
    let id = client_id(storage);
    let kind = if cfg!(target_os = "ios") {
        WSClientType::Mobile
    } else {
        WSClientType::Browser
    };
    let mut introduction = Introduction::new(id, kind);
    introduction.app_version = Some(env!("CARGO_PKG_VERSION").into());
    introduction
}

/// The daemon as the screens see it.
struct Connected {
    client: Client,
    viewer: Viewer,
    cx: AsyncWindowContext,
    /// They come right after this.
    screens: OnceCell<WeakEntity<Screens>>,
    waiting: RefCell<Option<Waiting>>,
    /// Follows the providers for the agent whose chat is to see.
    providers: RefCell<Option<Task<()>>>,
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
        let mut providers = self.client.providers(Some(folder));
        let (own, folder) = (Rc::downgrade(self), folder.to_owned());
        let follow = self.cx.spawn(async move |cx| {
            while let Some(told) = providers.changed().await {
                let Some(own) = own.upgrade() else { break };
                match told {
                    Ok(catalog) => {
                        if let Some(screens) = own.screens.get() {
                            // There may be no window any more.
                            let _ = screens.update_in(cx, |screens, window, cx| {
                                screens.follow_providers(&folder, catalog, window, cx);
                            });
                        }
                    }
                    Err(why) => say(&format!("The daemon did not tell its providers: {why}")),
                }
            }
        });
        self.providers.replace(Some(follow));
    }

    fn queue(&self, agent: &str) -> Option<Queue> {
        let waiting = self.waiting.borrow();
        let own = waiting.as_ref().filter(|own| own.agent == agent)?;
        Some(own.queue.clone())
    }
}

/// The screens and the task that follows the queue both need the same one.
struct Shared(Rc<Connected>);

impl std::ops::Deref for Shared {
    type Target = Connected;

    fn deref(&self) -> &Connected {
        &self.0
    }
}

impl Daemon for Shared {
    fn view(&self, agent: Option<&str>) {
        self.viewer.show(agent.map(Into::into));
        match agent {
            Some(agent) => self.0.follow_queue(agent),
            None => drop(self.waiting.take()),
        }
    }

    fn keep_open(&self, agents: Vec<String>) {
        self.client.keep_open(agents);
    }

    fn load_older(&self, agent: &str) {
        self.client.load_older(agent);
    }

    fn retry(&self, agent: &str) {
        self.client.retry_chat(agent);
    }

    fn clear_attention(&self, agent: &str) {
        let client = self.client.clone();
        let seen = ClearAgentAttentionMessage {
            r#type: Default::default(),
            agent_id: ClearAgentAttentionMessageAgentId::Text(agent.into()),
            request_id: None,
        };
        let message = SessionInboundMessage::ClearAgentAttention(Box::new(seen));
        self.cx
            .spawn(async move |_| {
                if let Err(why) = client.tell(message).await {
                    say(&format!("The daemon was not told what was seen: {why}"));
                }
            })
            .detach();
    }

    fn send(
        &self,
        agent: &str,
        draft: Draft,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>> {
        let (client, agent) = (self.client.clone(), agent.to_owned());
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

    fn rewind(&self, agent: &str, message: &str, mode: AgentRewindMode) -> Answer<()> {
        let client = self.client.clone();
        let (agent, message) = (agent.to_owned(), message.to_owned());
        Box::pin(async move { client.rewind(&agent, &message, mode).await })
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
        Box::pin(async move {
            let said = client.provider_controls(setup).await?;
            Ok(Available {
                controls: said.controls.unwrap_or_default(),
                options: said.options.into_iter().flatten().collect(),
            })
        })
    }

    fn keep_files(&self, files: Vec<File>) -> Answer<Vec<UploadedFileAttachment>> {
        let client = self.client.clone();
        Box::pin(async move { client.attach_files(files).await })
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

fn told(client: &Client, directory: directory::Shown) -> Told {
    let status = client.status();
    let server = status.server.as_ref();
    let can = |feature| server.is_some_and(|server| server.can(feature));
    Told {
        host: server.map(|server| server.server_id.clone()),
        is_connected: status.state == State::Connected,
        has_times: can("workspaceSortTimes"),
        has_queue: can("agentMessageQueue"),
        switches_providers: can("providerSwitching"),
        adds_workspaces: can("workspaceMultiplicity"),
        adds_loose_workspaces: can("projectlessWorkspaces"),
        directory,
    }
}

/// Puts the screens into the shell, and shows in them what comes from the daemon.
fn show_screens(shell: &Entity<Shell>, client: &Client, window: &mut Window, cx: &mut App) {
    let connected = Rc::new(Connected {
        client: client.clone(),
        viewer: client.viewer(),
        cx: window.to_async(cx),
        screens: OnceCell::new(),
        waiting: RefCell::default(),
        providers: RefCell::default(),
    });
    let daemon = Rc::new(Shared(connected.clone()));
    let screens = shell.update(cx, |shell, cx| {
        Screens::open(shell, daemon, Rc::new(Internet), now, window, cx)
    });
    let screens = screens.downgrade();
    let _ = connected.screens.set(screens.clone());

    let (own, view) = (client.clone(), screens.clone());
    let mut directory = client.directory();
    window
        .spawn(cx, async move |cx| {
            while let Some(shown) = directory.changed().await {
                let told = told(&own, shown);
                // There may be no window any more.
                let _ = view.update_in(cx, |view, window, cx| view.follow(told, window, cx));
            }
        })
        .detach();

    let (own, view) = (client.clone(), screens.clone());
    let (directory, mut news) = (client.directory(), client.follow());
    window
        .spawn(cx, async move |cx| {
            while let Some(news) = news.recv().await {
                if matches!(news, News::State(_)) {
                    let told = told(&own, directory.shown());
                    let _ = view.update_in(cx, |view, window, cx| view.follow(told, window, cx));
                }
            }
        })
        .detach();

    let mut chats = client.chats();
    window
        .spawn(cx, async move |cx| {
            while let Some(shown) = chats.changed().await {
                let _ =
                    screens.update_in(cx, |view, window, cx| view.follow_chats(shown, window, cx));
            }
        })
        .detach();
}

/// Connects, and stays connected while the app runs. The shell shows the logo until the first time.
pub(crate) fn connect(
    shell: &Entity<Shell>,
    storage: &dyn Storage,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(address) = address() else {
        say("There is no daemon to connect to.");
        return;
    };
    let client = Client::start(address, introduction(storage));
    show_screens(shell, &client, window, cx);
    let mut news = client.follow();
    client.came_to_front();
    // A connection may have died unnoticed while nobody looked.
    let returning = client.clone();
    shell.update(cx, |_, cx| {
        cx.observe_window_activation(window, move |_, window, _| {
            if window.is_window_active() {
                returning.came_to_front();
            }
        })
        .detach();
    });
    let shell = shell.downgrade();
    cx.spawn(async move |cx| {
        while let Some(news) = news.recv().await {
            match news {
                News::State(state) => {
                    if state == State::Connected {
                        // There may be no window any more.
                        let _ = shell.update(cx, |shell, cx| shell.start(cx));
                    }
                    // It goes on trying, and leaves the welcome behind when it connects.
                    if matches!(state, State::Disconnected { .. }) {
                        let _ = shell.update(cx, |shell, cx| shell.welcome(cx));
                    }
                    let server = client.status().server;
                    let version = server.and_then(|server| server.version.clone());
                    say(&format!(
                        "Daemon {}: {state:?}",
                        version.unwrap_or_default()
                    ));
                }
                News::Unreadable(what) => say(&what),
                News::Message(_) | News::Bytes(_) => {}
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    #[test]
    fn the_id_stays_after_a_new_start() {
        let storage = Memory::default();
        let first = client_id(&storage);
        assert_eq!(client_id(&storage), first);
        storage.write(CLIENT_ID, " ");
        assert_ne!(client_id(&storage), first);
    }
}
