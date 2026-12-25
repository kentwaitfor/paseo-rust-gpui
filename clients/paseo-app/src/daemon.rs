//! The daemon that the app connects to when it starts.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, ForegroundExecutor, Task, Window};
use jiff::Zoned;
use paseo_client::Failure;
use paseo_client::address::Address;
use paseo_client::connection::State;
use paseo_client::directory;
use paseo_client::files::open::{News as FileNews, Trouble};
use paseo_client::files::{FileRead, Read, ReadFile};
use paseo_client::hello::{ClientId, Introduction};
use paseo_client::terminals;
use paseo_network::{Client, Event, NewTerminal, News, Viewer};
use paseo_protocol::{
    ClearAgentAttentionMessage, ClearAgentAttentionMessageAgentId, SessionInboundMessage,
    SessionOutboundMessage, SubscribeTerminalRequest, TerminalDefaultColors, WSClientType,
};
use paseo_screens::{Daemon, FromTerminal, Hear, OpenFile, Screens, Told};
use paseo_terminal::session::Abilities;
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
    executor: ForegroundExecutor,
}

impl Daemon for Connected {
    fn view(&self, agent: Option<&str>) {
        self.viewer.show(agent.map(Into::into));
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
        self.executor
            .spawn(async move {
                if let Err(why) = client.tell(message).await {
                    say(&format!("The daemon was not told what was seen: {why}"));
                }
            })
            .detach();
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

    fn create_terminal(
        &self,
        place: terminals::Place,
        colors: TerminalDefaultColors,
        cx: &mut App,
    ) -> Task<Result<Option<terminals::Terminal>, String>> {
        let client = self.client.clone();
        let new = NewTerminal {
            colors: Some(colors),
            ..NewTerminal::default()
        };
        cx.spawn(async move |_| client.create_terminal(&place, new).await.map_err(why))
    }

    fn rename_terminal(&self, id: &str, title: &str, cx: &mut App) -> Task<Result<(), String>> {
        let (client, id, title) = (self.client.clone(), id.to_owned(), title.to_owned());
        cx.spawn(async move |_| client.rename_terminal(&id, &title).await.map_err(why))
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

    fn read_file(&self, file: ReadFile, cx: &mut App) -> Task<Result<Arc<[u8]>, String>> {
        let client = self.client.clone();
        cx.spawn(async move |_| match client.read_file(file).await {
            Ok(Read::File(file)) => Ok(file.bytes),
            Ok(Read::Same(_)) => Err("The file was not sent".into()),
            Err(failure) => Err(why(failure)),
        })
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
        self.executor.spawn(work).detach();
    }
}

/// What the user reads. The daemon's own words are enough.
fn why(failure: Failure) -> String {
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
        adds_workspaces: can("workspaceMultiplicity"),
        adds_loose_workspaces: can("projectlessWorkspaces"),
        terminals: Abilities {
            restores: can("terminal-restore-modes"),
            owns_sizes: can("terminal-size-ownership"),
            owns_colors: can("terminal-palette-ownership"),
        },
        directory,
    }
}

/// Puts the screens into the shell, and shows in them what comes from the daemon.
fn show_screens(shell: &Entity<Shell>, client: &Client, window: &mut Window, cx: &mut App) {
    let daemon = Rc::new(Connected {
        client: client.clone(),
        viewer: client.viewer(),
        executor: cx.foreground_executor().clone(),
    });
    let screens = shell.update(cx, |shell, cx| {
        Screens::open(shell, daemon, now, window, cx)
    });
    let screens = screens.downgrade();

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
