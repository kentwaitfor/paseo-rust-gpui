//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::poll_fn;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Poll, Waker};
use std::time::Duration;

use gpui::{
    ClipboardItem, Entity, Image as Clip, ImageFormat, Pixels, Point, Size, Task, point, px, size,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_attachments_view::names as attached;
use paseo_chat::find::{Hit, Role};
use paseo_chat::outline::Prompt as Listed;
use paseo_chat_view::names as chat;
use paseo_client::chat::{Content, Coverage, Image, Position, Prompt, Reply, Row, Time};
use paseo_client::chats::{self, Load, OpenChat, ShownChat, Status};
use paseo_client::creation::{Boundary, NewAgent};
use paseo_client::directory::{
    Agent, Agents, ArchiveWish, Choice, Notice, OpenTurn, Placement, Progress, Shown, Tone, Turn,
    Wanted, Workspaces,
};
use paseo_client::files::folders::Found;
use paseo_client::files::{AboutFile, FileKind, FileRead, Read, ReadFile};
use paseo_client::prompts::{Draft, When};
use paseo_client::providers::Catalog;
use paseo_client::questions::Failure;
use paseo_client::references::Found as Reference;
use paseo_client::subagents::SubagentKey;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_client::terminals::{List, Place, Terminal};
use paseo_client::upload::{File, LARGEST_FILE};
use paseo_composer_view::names as composer;
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachment, AgentAttachmentText, AgentPermissionResponse,
    AgentProfile, AgentRewindMode, ListCommandsResponsePayloadCommandsItem, SessionInboundMessage,
    SubscribeTerminalRequest, TerminalDefaultColors, TerminalInputMessage, UploadedFileAttachment,
};
use paseo_screens::{
    Answer, Available, Daemon, Delivery, Fetched, FromTerminal, Hear, History, Page, Prompts,
    Screens, SendBehavior, SendKey, Sending, Setup, Switched, Told, Waited, Web, Withdrawn, names,
};
use paseo_terminal::session::Abilities;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::find_bar;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::question::{NO, YES};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::{Memory, storage};
use paseo_ui::theme::Preference;

use paseo_ui::toast::{self, TOAST};
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{HostId, Layouts, Subject, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

#[path = "screens/subagents.rs"]
mod subagents;
#[path = "screens/tasks.rs"]
mod tasks;

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const PICTURE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#;
const TIME: &str = "2026-01-01T00:00:00.000Z";

/// Writes down what is asked of it, and says yes to everything unless it is `broken`.
struct Asked {
    notes: RefCell<Vec<String>>,
    folders: RefCell<Vec<Option<String>>>,
    lists: Heard<List>,
    terminals: Heard<FromTerminal>,
    /// By the folders, who wants to know about their repositories.
    remotes: Heard<Option<String>>,
    forges: Heard<Option<String>>,
    is_broken: Cell<bool>,
    /// What a provider says about the next choice.
    notice: Cell<Option<Notice>>,
    /// What the last new profile is made of.
    profile: RefCell<Option<AgentProfile>>,
    /// The commands of all agents, or why there are none.
    commands: RefCell<Result<Vec<String>, String>>,
    /// Who asked for them.
    asked_commands: RefCell<Vec<String>>,
    /// Its answers do not come.
    is_slow: Cell<bool>,
    /// It refuses to archive agents or to make them active again, for this reason.
    keeps_agents: RefCell<Option<&'static str>>,
    has_diverged: Cell<bool>,
    started: Rc<RefCell<Option<Started>>>,
    /// It makes no terminals and gives none a name, for this reason.
    refuses: RefCell<Option<String>>,
}

impl Default for Asked {
    fn default() -> Self {
        Self {
            notes: RefCell::default(),
            folders: RefCell::default(),
            lists: Heard::default(),
            terminals: Heard::default(),
            remotes: Heard::default(),
            forges: Heard::default(),
            is_broken: Cell::default(),
            notice: Cell::default(),
            profile: RefCell::default(),
            commands: RefCell::new(Ok(vec![])),
            asked_commands: RefCell::default(),
            is_slow: Cell::default(),
            refuses: RefCell::default(),
            started: Rc::default(),
        }
    }
}

/// What becomes of a new agent.
enum Started {
    Waits(Waker),
    Done(Result<String, Failure>),
}

/// How long the daemon takes to answer.
const WHILE: Duration = Duration::from_millis(100);

/// Who wants to hear what, by the workspace or the terminal.
type Heard<T> = Rc<RefCell<BTreeMap<String, Hear<T>>>>;

/// Listens until the task is dropped.
fn listen<T: 'static>(all: &Heard<T>, id: String, hear: Hear<T>, cx: &mut gpui::App) -> Task<()> {
    struct Listening<T>(Heard<T>, String);
    impl<T> Drop for Listening<T> {
        fn drop(&mut self) {
            self.0.borrow_mut().remove(&self.1);
        }
    }
    all.borrow_mut().insert(id.clone(), hear);
    let listening = Listening(all.clone(), id);
    cx.spawn(async move |_| {
        let _listening = listening;
        std::future::pending().await
    })
}

fn named(id: &str) -> Terminal {
    Terminal {
        id: id.into(),
        name: id.into(),
        title: None,
        mark: None,
    }
}

impl Asked {
    fn note(&self, what: String) {
        self.notes.borrow_mut().push(what);
    }

    fn take(&self) -> Vec<String> {
        self.notes.take()
    }

    fn answer<T: 'static>(&self, what: T) -> Answer<T> {
        let answer = match self.is_broken.get() {
            true => Err(Failure::TimedOut("It took too long".into())),
            false => Ok(what),
        };
        let is_slow = self.is_slow.get();
        Box::pin(async move {
            if is_slow {
                std::future::pending::<()>().await;
            }
            answer
        })
    }

    fn archived(&self) -> Answer<History> {
        let history = match self.has_diverged.get() {
            true => History::Diverged,
            false => History::Same,
        };
        let refusal = self.keeps_agents.borrow().map(|why| Failure::Refused {
            error: why.into(),
            code: None,
            request: None,
            in_answer: true,
        });
        Box::pin(async move { refusal.map_or(Ok(history), Err) })
    }

    fn answer_later<T: 'static>(&self, answer: T, cx: &gpui::App) -> Task<Result<T, String>> {
        let answer = match &*self.refuses.borrow() {
            Some(why) => Err(why.clone()),
            None => Ok(answer),
        };
        let wait = cx.background_executor().timer(WHILE);
        cx.spawn(async move |_| {
            wait.await;
            answer
        })
    }
}

impl Daemon for Asked {
    fn view(&self, agent: Option<&str>) {
        self.note(format!("view {}", agent.unwrap_or("nothing")));
    }

    fn keep_open(&self, agents: Vec<String>) {
        self.note(format!("keep {}", agents.join(" ")));
    }

    fn load_older(&self, agent: &str) {
        self.note(format!("older {agent}"));
    }

    fn view_subagent(&self, subagent: Option<&SubagentKey>) {
        let id = subagent.map_or("nothing", |subagent| &subagent.id);
        self.note(format!("view inside {id}"));
    }

    fn load_older_of_subagent(&self, subagent: &SubagentKey) {
        self.note(format!("older inside {}", subagent.id));
    }

    fn retry(&self, agent: &str) {
        self.note(format!("retry {agent}"));
    }

    fn clear_attention(&self, agent: &str) {
        self.note(format!("seen {agent}"));
    }

    fn list_terminals(&self, place: Place, hear: Hear<List>, cx: &mut gpui::App) -> Task<()> {
        listen(&self.lists, place.workspace, hear, cx)
    }

    fn create_terminal(
        &self,
        place: Place,
        _: TerminalDefaultColors,
        cx: &mut gpui::App,
    ) -> Task<Result<Option<Terminal>, String>> {
        self.note(format!("create in {}", place.workspace));
        self.answer_later(Some(named("new")), cx)
    }

    fn rename_terminal(
        &self,
        id: &str,
        title: &str,
        cx: &mut gpui::App,
    ) -> Task<Result<(), String>> {
        self.note(format!("rename {id} {title}"));
        self.answer_later((), cx)
    }

    fn close_terminal(&self, id: &str) {
        self.note(format!("close {id}"));
    }

    fn close_terminals(&self, ids: Vec<String>) {
        self.note(format!("close all {}", ids.join(" ")));
    }

    fn attach(
        &self,
        asked: SubscribeTerminalRequest,
        hear: Hear<FromTerminal>,
        cx: &mut gpui::App,
    ) -> Task<()> {
        self.note(format!("attach {}", asked.terminal_id));
        listen(&self.terminals, asked.terminal_id, hear, cx)
    }

    fn send_file(&self, file: File, cx: &mut gpui::App) -> Task<Result<String, String>> {
        self.note(format!("send {file:?}"));
        self.answer_later(format!("/kept/{}", file.name), cx)
    }

    fn tell_terminal(&self, message: SessionInboundMessage) {
        let SessionInboundMessage::TerminalInput(told) = message else {
            panic!("{message:?} is not for a terminal");
        };
        let id = &told.terminal_id;
        self.note(match &told.message {
            TerminalInputMessage::Input(input) => format!("type {id} {}", input.data),
            TerminalInputMessage::Resize(size) => {
                format!("resize {id} {:?}", size.intent.expect("an intent"))
            }
            TerminalInputMessage::Palette(_) => format!("colors {id}"),
            other => panic!("{other:?}"),
        });
    }

    fn start_agent(&self, new: NewAgent) -> Answer<String> {
        let text = |text: Option<String>| text.unwrap_or_else(|| "none".into());
        let (provider, prompt, folder) = (&new.provider, &new.prompt.text, &new.folder);
        let (workspace, model, mode) = (&new.workspace, text(new.model), text(new.mode));
        self.note(format!(
            "start {provider} {model} {mode} in {workspace} {folder}: {prompt}"
        ));
        for attachment in &new.prompt.attachments {
            if let AgentAttachment::Text(own) = attachment {
                self.note(format!("with {}", own.text));
            }
        }
        let started = self.started.clone();
        Box::pin(poll_fn(move |cx| {
            let waits = Started::Waits(cx.waker().clone());
            match started.replace(Some(waits)) {
                Some(Started::Done(result)) => Poll::Ready(result),
                _ => Poll::Pending,
            }
        }))
    }

    fn send(
        &self,
        agent: &str,
        draft: Draft,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>> {
        let how = if when == When::Later { "queue" } else { "send" };
        let Draft { text, switch, .. } = draft;
        let with = switch.as_ref().map(|switch| {
            let model = switch.model.as_deref().unwrap_or_default();
            format!(" with {} {model}", switch.provider)
        });
        let names = draft
            .pictures
            .iter()
            .filter_map(|picture| picture.name.clone());
        let others = draft.attachments.iter().map(|attachment| match attachment {
            AgentAttachment::UploadedFile(file) => file.file_name.clone(),
            _ => "something".into(),
        });
        let names: String = names
            .chain(others)
            .map(|name| format!(" + {name}"))
            .collect();
        let with = with.unwrap_or_default();
        self.note(format!("{how} {agent}: {text}{names}{with}"));
        let answer = self.answer(());
        Box::pin(async move {
            let result = answer.await;
            let switched = match switch.filter(|_| result.is_ok()) {
                None => Switched::No,
                Some(_) if when == When::Later => Switched::Later,
                Some(switch) => Switched::To(switch.provider),
            };
            Delivery { result, switched }
        })
    }

    fn options(&self, setup: Setup) -> Answer<Available> {
        self.note(format!("options of {}", setup.provider));
        let fast = json!([{ "type": "toggle", "key": "fast_mode", "label": "Fast" }]);
        self.answer(Available {
            controls: from(fast),
            options: setup.provider_options.into_iter().flatten().collect(),
        })
    }

    fn list_commands(&self, agent: &str) -> Answer<Vec<ListCommandsResponsePayloadCommandsItem>> {
        self.asked_commands.borrow_mut().push(agent.into());
        let answer = match &*self.commands.borrow() {
            Ok(names) => Ok(names
                .iter()
                .map(|name| json!({ "name": name, "description": "", "argumentHint": "" }))
                .map(from)
                .collect()),
            Err(why) => Err(Failure::TimedOut(why.clone())),
        };
        Box::pin(async { answer })
    }

    fn search_files(&self, folder: &str, text: &str) -> Answer<Vec<Found>> {
        self.note(format!("search {folder} for {text}"));
        self.answer(from(json!([
            { "path": "docs/best.md", "kind": "file" },
            { "path": "docs", "kind": "directory" },
        ])))
    }

    fn follow_remote(
        &self,
        folder: &str,
        hear: Hear<Option<String>>,
        cx: &mut gpui::App,
    ) -> Task<()> {
        listen(&self.remotes, folder.into(), hear, cx)
    }

    fn follow_forge(
        &self,
        folder: &str,
        hear: Hear<Option<String>>,
        cx: &mut gpui::App,
    ) -> Task<()> {
        listen(&self.forges, folder.into(), hear, cx)
    }

    fn search_references(&self, folder: &str, text: &str) -> Answer<Vec<Reference>> {
        self.note(format!("references in {folder} for {text:?}"));
        self.answer(from(json!([{
            "kind": "issue", "number": 7, "title": "Fix it", "body": null,
            "url": "https://example.com/a/b/issues/7",
        }])))
    }

    fn read_file(&self, file: ReadFile) -> Answer<Read> {
        let path = file.path;
        self.note(format!("read {path}"));
        let about = AboutFile {
            path,
            kind: FileKind::Image,
            mime: "image/svg+xml".into(),
            size: PICTURE.len() as u64,
            modified_at: String::new(),
            revision: None,
        };
        let bytes = Arc::from(PICTURE);
        self.answer(Read::File(FileRead { about, bytes }))
    }

    fn keep_files(&self, files: Vec<File>) -> Answer<Vec<UploadedFileAttachment>> {
        let names: Vec<_> = files.iter().map(|file| &*file.name).collect();
        self.note(format!("keep {}", names.join(" ")));
        self.answer(names.into_iter().map(kept).collect())
    }

    fn stop(&self, agent: &str) -> Answer<()> {
        self.note(format!("stop {agent}"));
        self.answer(())
    }

    fn answer(&self, agent: &str, request: &str, response: AgentPermissionResponse) -> Answer<()> {
        let what = match response {
            AgentPermissionResponse::Allow(_) => "allow",
            AgentPermissionResponse::Deny(_) => "deny",
        };
        self.note(format!("{what} {agent} {request}"));
        self.answer(())
    }

    fn archive_subagents(
        &self,
        agent: &str,
        ids: Vec<String>,
        starter: Option<&str>,
    ) -> Answer<()> {
        let starter = starter.map(|starter| format!(" in {starter}"));
        let starter = starter.unwrap_or_default();
        self.note(format!("archive of {agent}{starter}: {}", ids.join(" ")));
        self.answer(())
    }

    fn detach(&self, agent: &str) -> Answer<()> {
        self.note(format!("detach {agent}"));
        self.answer(())
    }

    fn search(&self, agent: &str, query: &str, cursor: Option<i64>) -> Answer<Page> {
        self.note(format!("search {agent} from {cursor:?}: {query}"));
        let hit = |seq| Hit {
            seq,
            role: Role::Assistant,
            count: 1,
        };
        self.answer(Page {
            epoch: "epoch".into(),
            hits: vec![hit(1), hit(9)],
            next: None,
        })
    }

    fn list_prompts(&self, agent: &str) -> Answer<Prompts> {
        self.note(format!("prompts of {agent}"));
        let prompt = |seq| Listed {
            seq,
            preview: format!("Prompt {seq}").into(),
        };
        self.answer(Prompts {
            epoch: "epoch".into(),
            prompts: [prompt(1), prompt(9)].into(),
        })
    }

    fn return_to_end(&self, agent: &str) {
        self.note(format!("end of {agent}"));
    }

    fn jump(&self, agent: &str, to: paseo_client::chat::Place) {
        self.note(format!("jump {agent} to {}", to.seq));
    }

    fn rewind(&self, agent: &str, message: &str, mode: AgentRewindMode) -> Answer<()> {
        self.note(format!("rewind {agent} to {message} with {mode:?}"));
        self.answer(())
    }

    fn fork_context(&self, agent: &str, boundary: Boundary) -> Answer<AgentAttachmentText> {
        self.note(format!("fork {agent} at {boundary:?}"));
        self.answer(from(json!({
            "type": "text", "mimeType": "text/plain", "text": "We talked", "title": "Our talk",
            "contextKind": "chat_history",
        })))
    }

    fn archive(&self, wish: ArchiveWish) -> Answer<History> {
        let was = if wish.was.is_some() { "" } else { " unknown" };
        self.note(match wish.wanted {
            Wanted::Archived => format!("archive{was} {}", wish.agent),
            Wanted::Active => format!("bring back{was} {}", wish.agent),
        });
        self.archived()
    }

    fn archive_all(&self, wishes: Vec<ArchiveWish>) -> Vec<Answer<History>> {
        assert!(wishes.iter().all(|wish| wish.at_once));
        let agents: Vec<_> = wishes.iter().map(|wish| &*wish.agent).collect();
        self.note(format!("archive all {}", agents.join(" ")));
        wishes.iter().map(|_| self.archived()).collect()
    }

    fn withdraw(&self, agent: &str, message: &str, at_once: bool) -> Answer<Withdrawn> {
        let how = if at_once { "cancel" } else { "edit" };
        self.note(format!("{how} {agent} {message}"));
        self.answer(match message {
            "late" => Withdrawn::TooLate,
            _ => Withdrawn::Message(Box::new(Waited {
                text: "waited".into(),
                attachments: match message {
                    "file" => vec![AgentAttachment::UploadedFile(Box::new(kept("old.csv")))],
                    _ => vec![],
                },
                switch: (message == "switches").then(|| from(json!({ "provider": "other" }))),
            })),
        })
    }

    fn send_now(&self, agent: &str, message: &str, behavior: ActiveTurnBehavior) -> Answer<bool> {
        let how = match behavior {
            ActiveTurnBehavior::Interrupt => "interrupt",
            ActiveTurnBehavior::Steer => "now",
        };
        self.note(format!("{how} {agent} {message}"));
        self.answer(true)
    }

    fn choose(&self, agent: &str, choice: Choice) -> Answer<Option<Notice>> {
        self.note(format!("choose {choice:?} for {agent}"));
        self.answer(self.notice.take())
    }

    fn follow_providers(&self, folder: Option<&str>) {
        self.folders.borrow_mut().push(folder.map(Into::into));
    }

    fn retry_provider(&self, folder: &str, provider: &str) -> Answer<()> {
        self.note(format!("retry {provider} in {folder}"));
        self.answer(())
    }

    fn retry_queue(&self, agent: &str) {
        self.note(format!("retry the queue of {agent}"));
    }

    fn new_profile_id(&self) -> String {
        "new".into()
    }

    fn add_profile(&self, profile: AgentProfile) -> Answer<bool> {
        self.note(format!("add profile {}", profile.id));
        self.profile.replace(Some(profile));
        self.answer(true)
    }

    fn remove_profile(&self, id: &str) -> Answer<bool> {
        self.note(format!("remove profile {id}"));
        self.answer(true)
    }
}

impl Web for Asked {
    fn load(&self, address: &str) -> Fetched {
        self.note(format!("load {address}"));
        Box::pin(async { Some(Arc::from(PICTURE)) })
    }
}

struct App {
    driver: Driver,
    screens: Entity<Screens>,
    asked: Rc<Asked>,
}

impl App {
    fn open(size: Size<Pixels>) -> Self {
        Self::open_again(size, &Rc::new(Memory::default()))
    }

    /// With what the app kept when it ran before.
    fn open_again(size: Size<Pixels>, kept: &Rc<Memory>) -> Self {
        let device = Device {
            storage: kept.clone(),
            ..Device::forgetful()
        };
        let asked = Rc::new(Asked::default());
        let handle = Rc::new(RefCell::new(None));
        let (daemon, out) = (asked.clone(), handle.clone());
        let driver = Driver::open_on(device, size, Preference::Auto, move |window, cx| {
            paseo_screens::init(cx);
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            let clock = |_: &gpui::App| Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC);
            let screens = Screens::open(&mut shell, daemon.clone(), daemon, clock, window, cx);
            out.replace(Some(screens));
            shell.start(cx);
            shell
        });
        let screens = handle.take().expect("it was opened");
        Self {
            driver,
            screens,
            asked,
        }
    }

    fn tell(&mut self, agents: Vec<Agent>) {
        self.tell_while(agents, true);
    }

    fn tell_while(&mut self, agents: Vec<Agent>, is_connected: bool) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected,
            has_times: true,
            terminals: Abilities {
                restores: true,
                owns_sizes: true,
                owns_colors: true,
            },
            has_queue: true,
            switches_providers: true,
            keeps_profiles: true,
            detaches: true,
            shows_subagents: true,
            directory: directory(agents),
            ..Told::default()
        });
    }

    fn follow(&mut self, told: Told) {
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| screens.follow(told, window, cx));
        });
    }

    fn load(&mut self, agent: &str, status: Status, is_synced: bool) {
        let mut open = OpenChat::default();
        open.is_synced = is_synced;
        self.follow_open(agent, status, open);
    }

    fn follow_open(&mut self, agent: &str, status: Status, open: OpenChat) {
        let chat = ShownChat {
            status,
            open: Some(Arc::new(open)),
        };
        let chats: chats::Shown = [(agent.to_owned(), chat)].into_iter().collect();
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| screens.follow_chats(chats, window, cx));
        });
    }

    /// The daemon names the terminals of a workspace.
    fn list(&mut self, workspace: &str, terminals: &[&str]) {
        let list = List {
            progress: Progress::Ready,
            terminals: terminals.iter().map(|id| named(id)).collect(),
        };
        let (lists, workspace) = (self.asked.lists.clone(), workspace.to_owned());
        // Nobody holds the window when a daemon tells something.
        self.driver
            .update(|_, cx| cx.defer(move |cx| tell(&lists, &workspace, list, cx)));
    }

    fn show(&mut self, terminal: &str, what: FromTerminal) {
        let terminals = self.asked.terminals.clone();
        self.driver
            .update(|_, cx| tell(&terminals, terminal, what, cx));
    }

    fn attached(&self) -> Vec<String> {
        self.asked.terminals.borrow().keys().cloned().collect()
    }

    fn open_chat(turn: Turn) -> Self {
        let mut app = Self::open(WIDE);
        let mut shown = agent("a", "one", &json!({}));
        shown.turn = turn;
        app.tell(vec![shown, agent("b", "one", &json!({}))]);
        app.driver.click(&row("one"));
        app.load("a", Status::Ready, true);
        app.asked.take();
        app
    }

    fn queue(&mut self, agent: &str, messages: &[&str]) {
        let items = messages.iter().map(|id| {
            from(json!({
                "id": id, "seq": 1, "enqueuedAt": TIME, "text": id, "held": false,
                "sender": { "kind": "user" }, "state": "queued",
            }))
        });
        let items: Vec<_> = items.collect();
        let about = from(json!({ "held": false }));
        let list = Collection::empty(about).with(|own, _| *own = items);
        let queue: synced::Shown<AgentQueue> = synced::Shown {
            status: synced::Status::Ready,
            list: Some(Arc::new(list)),
            ..synced::Shown::default()
        };
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_queue(agent, queue, window, cx)
            });
        });
    }

    /// What the box says to a screen reader.
    fn written(&mut self) -> String {
        let heard = self.driver.heard(&composer::TEXT).expect("a box");
        heard.value.unwrap_or_default()
    }

    /// The short message over the app.
    fn said(&mut self) -> String {
        let heard = self.driver.heard(&toast::TOAST);
        heard.and_then(|heard| heard.label).expect("a message")
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }
}

fn tell<T>(all: &Heard<T>, id: &str, what: T, cx: &mut gpui::App) {
    // Who hears it may stop or begin to listen.
    let mut hear = all.borrow_mut().remove(id).expect("somebody listens");
    all.borrow_mut().insert(id.into(), Box::new(|_, _| {}));
    hear(what, cx);
    if let Some(own) = all.borrow_mut().get_mut(id) {
        *own = hear;
    }
}

fn from<T: serde::de::DeserializeOwned>(said: Value) -> T {
    serde_json::from_value(said).expect("what a daemon says")
}

fn directory(agents: Vec<Agent>) -> Shown {
    let project = |id: &str| {
        from(json!({
            "projectId": id, "projectDisplayName": id, "projectRootPath": "/",
            "projectKind": "git", "projectCustomName": null,
        }))
    };
    let workspace = |id: &str| {
        from(json!({
            "id": id, "projectId": "repo", "projectDisplayName": "repo",
            "projectCustomName": null, "projectRootPath": "/", "workspaceDirectory": "/",
            "projectKind": "git", "workspaceKind": "local_checkout", "name": id,
            "status": "done", "statusEnteredAt": null, "activityAt": null, "diffStat": null,
            "archivingAt": null, "scripts": [], "createdAt": TIME,
        }))
    };
    Shown {
        archiving: Arc::default(),
        agents: agents.into_iter().collect::<Agents>(),
        workspaces: Workspaces::new([project("repo")], ["one", "two"].map(workspace)),
        agents_progress: Progress::Ready,
        workspaces_progress: Progress::Ready,
        ..Shown::default()
    }
}

/// A file that the daemon has.
fn kept(name: &str) -> UploadedFileAttachment {
    from(json!({
        "type": "uploaded_file", "id": name, "fileName": name, "mimeType": "text/csv", "size": 1,
        "path": format!("/there/{name}"),
    }))
}

fn agent(id: &str, workspace: &str, more: &Value) -> Agent {
    let mut said = json!({
        "id": id, "provider": "mock", "cwd": "/", "workspaceId": workspace, "model": null,
        "createdAt": TIME, "updatedAt": TIME, "lastUserMessageAt": null, "status": "idle",
        "capabilities": {
            "supportsStreaming": true, "supportsSessionPersistence": true,
            "supportsDynamicModes": true, "supportsMcpServers": true,
            "supportsReasoningStream": true, "supportsToolInvocations": true,
        },
        "currentModeId": null, "availableModes": [], "pendingPermissions": [],
        "persistence": null, "title": id, "labels": {},
    });
    let more = more.as_object().expect("fields").clone();
    said.as_object_mut().expect("an object").extend(more);
    Agent {
        said: from(said),
        placement: Placement::Unsaid,
        turn: Turn::default(),
        stopping: None,
    }
}

fn agents() -> Vec<Agent> {
    let none = json!({});
    vec![
        agent("a", "one", &none),
        agent("b", "one", &none),
        agent("c", "two", &none),
    ]
}

fn row(workspace: &str) -> Name {
    list::row(&WorkspaceKey {
        host: HostId("host".into()),
        id: workspace.into(),
    })
}

#[test]
fn a_press_on_a_workspace_opens_the_chat_of_its_first_agent() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    assert!(app.asked.take().is_empty());
    assert!(!app.is_there(&list::HEADER_TITLE));

    app.driver.click(&row("one"));
    assert_eq!(app.asked.take(), ["view a", "keep a b"]);
    assert!(app.is_there(&list::HEADER_TITLE));
    assert!(app.is_there(&agent_tab("b")));
    assert!(app.is_there(&names::CHAT_LOADING));

    app.load("a", Status::Ready, true);
    assert!(!app.is_there(&names::CHAT_LOADING));

    app.driver.click(&agent_tab("b"));
    assert_eq!(app.asked.take(), ["view b"]);
    app.driver.click(&row("two"));
    assert_eq!(app.asked.take(), ["view c", "keep a b c"]);
    // It comes back to the tab that was open.
    app.driver.click(&row("one"));
    assert_eq!(app.asked.take(), ["view b"]);
}

#[test]
fn a_chat_that_does_not_load_can_be_tried_again() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.asked.take();
    let why = Failure::TimedOut("It took too long".into());
    app.load("a", Status::Failed(why), false);
    assert!(app.is_there(&names::CHAT_FAILED));
    app.driver.click(&names::CHAT_RETRY);
    assert_eq!(app.asked.take(), ["retry a"]);
}

#[test]
fn an_agent_that_is_done_is_seen_when_the_user_comes() {
    let done = json!({ "requiresAttention": true, "attentionReason": "finished" });
    let asks = json!({ "requiresAttention": true, "attentionReason": "permission" });
    for (reason, clears) in [(done, true), (asks, false)] {
        let mut app = App::open(WIDE);
        app.tell(vec![agent("a", "one", &reason)]);
        app.driver.click(&row("one"));
        app.asked.take();
        app.load("a", Status::Pending, false);
        assert!(app.asked.take().is_empty(), "it is not up to date yet");
        app.load("a", Status::Ready, true);
        let wanted: &[&str] = if clears { &["seen a"] } else { &[] };
        assert_eq!(app.asked.take(), wanted);
        app.load("a", Status::Ready, true);
        assert!(app.asked.take().is_empty());
    }
}

#[test]
fn on_a_phone_the_sidebar_makes_room_for_the_workspace() {
    let mut app = App::open(PHONE);
    app.tell(agents());
    app.driver.click(&shell::MENU_BUTTON);
    app.driver.wait(Duration::from_secs(1));
    app.driver.click(&row("one"));
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&shell::SIDEBAR));
    assert!(app.is_there(&list::HEADER_TITLE));
    assert!(app.is_there(&names::CHAT_LOADING));
}

#[test]
fn everything_stays_while_the_daemon_is_away() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.asked.take();
    app.follow(Told {
        directory: Shown {
            agents_progress: Progress::default(),
            workspaces_progress: Progress::default(),
            ..directory(agents())
        },
        ..Told::default()
    });
    assert!(app.is_there(&row("one")));
    assert!(app.is_there(&row("two")));
    assert!(app.is_there(&list::HEADER_TITLE));
    assert_eq!(app.asked.take(), Vec::<String>::new());
}

#[test]
fn a_workspace_that_is_gone_closes() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.asked.take();
    app.follow(Told {
        host: Some("host".into()),
        directory: Shown {
            workspaces_progress: Progress::Ready,
            agents_progress: Progress::Ready,
            ..Shown::default()
        },
        ..Told::default()
    });
    assert_eq!(app.asked.take(), ["view nothing", "keep "]);
    assert!(!app.is_there(&list::HEADER_TITLE));
    assert!(!app.is_there(&list::HEADER_LOADING));
}

fn terminal(id: &str) -> Name {
    list::tab(&Subject::Terminal(id.into()))
}

fn granted(id: &str) -> FromTerminal {
    FromTerminal::Answer(from(
        json!({ "terminalId": id, "slot": 7, "error": null, "requestId": "1" }),
    ))
}

#[test]
fn a_terminal_is_followed_while_its_workspace_is_open() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.list("one", &["t", "u"]);
    assert_eq!(app.asked.take(), ["view a", "keep a b"]);

    app.driver.click(&terminal("t"));
    app.driver.wait(Duration::from_millis(150));
    let told = app.asked.take();
    assert!(told.contains(&"view nothing".into()), "{told:?}");
    assert!(told.contains(&"attach t".into()), "{told:?}");
    assert!(told.contains(&"resize t Claim".into()), "{told:?}");
    assert!(told.contains(&"colors t".into()), "{told:?}");
    assert!(app.is_there(&names::TERMINAL_LOADING));
    app.show("t", granted("t"));
    assert!(!app.is_there(&names::TERMINAL_LOADING));

    // It has the keyboard without a press.
    app.driver.type_text("ls");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["type t l", "type t s", "type t \r"]);

    // Behind another tab it goes on.
    app.driver.click(&terminal("u"));
    assert_eq!(app.attached(), ["t", "u"]);
    app.driver.click(&row("two"));
    app.driver.wait(Duration::from_millis(150));
    assert_eq!(app.attached(), [""; 0]);
    app.asked.take();
    app.driver.click(&row("one"));
    assert_eq!(app.attached(), ["t", "u"]);
}

#[test]
fn a_terminal_says_what_is_wrong() {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    app.driver.click(&row("one"));
    assert!(app.is_there(&names::WORKSPACE_LOADING));
    app.list("one", &["t"]);
    app.driver.wait(Duration::from_millis(150));
    app.show("t", granted("t"));
    app.tell_while(vec![], false);
    assert!(app.is_there(&names::TERMINAL_DISCONNECTED));
    assert_eq!(app.attached(), [""; 0]);
    app.tell(vec![]);
    app.driver.wait(Duration::from_millis(150));
    assert_eq!(app.attached(), ["t"]);
    assert!(app.is_there(&names::TERMINAL_LOADING));
    let end = json!({ "terminalId": "t" });
    app.show("t", granted("t"));
    assert!(!app.is_there(&names::TERMINAL_PROBLEM));
    app.show("t", FromTerminal::Ended(from(end)));
    assert!(app.is_there(&names::TERMINAL_PROBLEM));
    // The daemon does not have it any more.
    app.list("one", &[]);
    assert!(!app.is_there(&terminal("t")));
    assert!(!app.is_there(&names::TERMINAL_PROBLEM));
}

fn agent_tab(id: &str) -> Name {
    list::tab(&Subject::Agent(id.into()))
}

/// Workspace "one" with these terminals and no agents.
fn with_terminals(terminals: &[&str]) -> App {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    app.driver.click(&row("one"));
    app.list("one", terminals);
    app.driver.wait(Duration::from_millis(150));
    app.asked.take();
    app
}

/// Without what the terminal on the screen is told.
fn wanted(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| {
        ["create", "rename", "close"]
            .iter()
            .any(|start| told.starts_with(start))
    });
    told
}

#[test]
fn a_new_terminal_is_to_see_at_once() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.list("one", &["t"]);
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::NEW_TERMINAL);
    // A second press before it is there does nothing.
    app.driver.press("ctrl-shift-`");
    // Nor does its tab come before it is to see.
    app.list("one", &["t", "new"]);
    assert!(!app.is_there(&terminal("new")));
    assert_eq!(wanted(&app), ["create in one"]);
    app.driver.wait(WHILE);
    app.driver.wait(Duration::from_millis(150));
    assert!(app.is_there(&terminal("new")));
    assert_eq!(app.attached(), ["new"]);
    app.show("new", granted("new"));
    app.asked.take();
    app.driver.type_text("l");
    assert_eq!(app.asked.take(), ["type new l"]);
}

#[test]
fn a_terminal_that_can_t_be_made_says_why() {
    let mut app = with_terminals(&[]);
    app.asked.refuses.replace(Some("no such program".into()));
    app.driver.press("ctrl-shift-`");
    app.driver.wait(WHILE);
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&TOAST));
    // It can be tried again.
    app.asked.refuses.take();
    app.driver.press("ctrl-shift-`");
    app.driver.wait(WHILE);
    assert!(app.is_there(&terminal("new")));
}

#[test]
fn a_new_terminal_waits_for_the_daemon() {
    let mut app = with_terminals(&["t"]);
    app.tell_while(vec![], false);
    app.driver.press("ctrl-shift-`");
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&TOAST));
    assert!(wanted(&app).is_empty());
    app.tell(vec![]);
    assert_eq!(wanted(&app), ["create in one"]);
}

#[test]
fn a_terminal_closes_after_a_question() {
    let mut app = with_terminals(&["t", "u", "v"]);
    let cross = list::close_tab(&Subject::Terminal("u".into()));
    app.driver.hover(&terminal("u"));
    app.driver.click(&cross);
    assert_eq!(app.attached(), ["t"], "the press was not for the tab");
    app.driver.click(&NO);
    assert!(wanted(&app).is_empty());
    assert!(app.is_there(&terminal("u")));

    app.driver.click(&terminal("u"));
    app.driver.click(&cross);
    app.driver.press("enter");
    assert_eq!(wanted(&app), ["close u"]);
    assert!(!app.is_there(&terminal("u")));
    assert_eq!(app.attached(), ["t", "v"], "the one to the right is next");
    // The daemon could not close it.
    app.list("one", &["t", "u", "v"]);
    assert!(app.is_there(&terminal("u")));
}

#[test]
fn a_program_gets_keys_that_do_something_elsewhere() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.driver.press("tab shift-tab ctrl-b ctrl-w");
    let sent = ["\t", "\x1b[Z", "\x02", "\x17"].map(|keys| format!("type t {keys}"));
    assert_eq!(app.asked.take(), sent);
}

#[test]
fn the_keys_close_a_tab_but_not_while_a_terminal_has_the_keyboard() {
    if cfg!(target_os = "macos") {
        // Command is never for a terminal.
        return;
    }
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.driver.press("ctrl-w");
    assert!(!app.is_there(&YES));
    assert_eq!(app.asked.take(), ["type t \u{17}"]);
    app.driver.update(|window, cx| window.blur(cx));
    app.driver.press("ctrl-w");
    app.driver.click(&YES);
    assert_eq!(wanted(&app), ["close t"]);
}

#[test]
fn several_terminals_close_together() {
    let mut app = with_terminals(&["t", "u", "v"]);
    let own = Subject::Terminal("u".into());
    app.driver.right_click(&terminal("u"));
    app.driver.click(&list::tab_menu_item(&own, "close-others"));
    app.driver.click(&YES);
    assert_eq!(wanted(&app), ["close all t v"]);
    assert!(!app.is_there(&terminal("t")));
    assert!(app.is_there(&terminal("u")));
}

#[test]
fn an_agent_can_t_be_closed_yet() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.list("one", &["t", "u"]);
    app.asked.take();
    let own = Subject::Terminal("t".into());
    for item in ["close-left", "close-others"] {
        app.driver.right_click(&terminal("t"));
        app.driver.click(&list::tab_menu_item(&own, item));
        assert!(!app.is_there(&YES), "{item}");
        app.driver.press("escape");
    }
    assert!(!app.is_there(&list::close_tab(&Subject::Agent("a".into()))));
    app.driver.right_click(&agent_tab("b"));
    let own = Subject::Agent("b".into());
    app.driver.click(&list::tab_menu_item(&own, "close-right"));
    app.driver.click(&YES);
    assert_eq!(wanted(&app), ["close all t u"]);
}

#[test]
fn a_terminal_gets_another_name() {
    let mut app = with_terminals(&["t"]);
    let own = Subject::Terminal("t".into());
    let dialog = names::rename_terminal("t");
    let part = |part: &str| Name::of(dialog.as_str(), part);
    app.driver.right_click(&terminal("t"));
    app.driver.click(&list::tab_menu_item(&own, "rename"));
    app.driver.wait(Duration::from_millis(50));
    app.driver.wait(Duration::ZERO);
    // The old name is selected, so that this replaces it.
    app.asked.refuses.replace(Some("not now".into()));
    app.driver.type_text(" Tests ");
    app.driver.press("enter");
    app.driver.wait(WHILE);
    app.driver.wait(Duration::ZERO);
    assert_eq!(wanted(&app), ["rename t Tests"]);
    assert!(app.is_there(&part("error")));
    app.asked.refuses.take();
    app.driver.click(&part("submit"));
    app.driver.wait(WHILE);
    app.driver.wait(Duration::from_secs(1));
    assert_eq!(wanted(&app), ["rename t Tests"]);
    assert!(!app.is_there(&dialog));
}

#[test]
fn nothing_has_the_keyboard_after_the_menu_of_a_tab() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.asked.take();
    app.driver.right_click(&terminal("t"));
    app.driver.press("escape");
    app.driver.type_text("x");
    assert!(app.asked.take().is_empty());
    assert!(!app.driver.has_focus(&terminal("t")));
}

const SURFACE: Name = Name::new("terminal-surface");

/// One that takes what is typed.
fn with_terminal() -> App {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.asked.take();
    app
}

fn copy(app: &mut App, item: ClipboardItem) {
    app.driver.update(|_, cx| cx.write_to_clipboard(item));
}

#[test]
fn the_right_button_opens_a_menu_to_paste() {
    let mut app = with_terminal();
    copy(&mut app, ClipboardItem::new_string("a\nb".into()));
    app.driver.right_click(&SURFACE);
    // Nothing is selected, so the keyboard begins with the second one.
    app.driver.press("enter");
    let told = app.asked.take();
    assert!(told.contains(&"type t a\rb".into()), "{told:?}");
    assert!(!app.is_there(&names::TERMINAL_MENU));
    // The terminal goes on where it was.
    app.driver.type_text("x");
    assert_eq!(app.asked.take(), ["type t x"]);
}

fn paste_picture(app: &mut App, bytes: usize) {
    let picture = Clip::from_bytes(ImageFormat::Jpeg, vec![0; bytes]);
    copy(app, ClipboardItem::new_image(&picture));
    app.driver.right_click(&SURFACE);
    app.driver.click(&names::TERMINAL_PASTE);
}

fn sent_files(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| told.starts_with("send") || told.starts_with("type"));
    told
}

const NAME: &str = if cfg!(target_os = "macos") {
    "image.jpg"
} else {
    "clipboard.jpg"
};

#[test]
fn a_pasted_picture_becomes_the_path_of_a_file() {
    let mut app = with_terminal();
    paste_picture(&mut app, 1);
    paste_picture(&mut app, 2);
    let sent = |bytes| format!("send File({NAME}, image/jpeg, {bytes} bytes)");
    let typed = format!("type t '/kept/{NAME}' ");
    // One after the other.
    assert_eq!(sent_files(&app), [sent(1)]);
    assert!(app.is_there(&names::FILE_UPLOADING));
    app.driver.wait(WHILE);
    assert_eq!(sent_files(&app), [sent(2), typed.clone()]);
    app.driver.wait(WHILE);
    assert_eq!(sent_files(&app), [typed]);
    assert!(!app.is_there(&names::FILE_UPLOADING));
    assert!(app.is_there(&TOAST));
}

#[test]
fn a_picture_may_not_arrive() {
    let mut app = with_terminal();
    paste_picture(&mut app, LARGEST_FILE + 1);
    assert_eq!(sent_files(&app), [""; 0]);
    assert!(!app.is_there(&names::FILE_UPLOADING));
    assert!(app.is_there(&TOAST));

    // Ctrl+C drops all that wait.
    paste_picture(&mut app, 1);
    paste_picture(&mut app, 2);
    app.driver.press("ctrl-c");
    assert!(!app.is_there(&names::FILE_UPLOADING));
    app.driver.wait(WHILE * 3);
    assert_eq!(sent_files(&app).len(), 2);

    paste_picture(&mut app, 3);
    app.tell_while(vec![], false);
    app.driver.wait(WHILE);
    assert!(!app.is_there(&names::FILE_UPLOADING));
    assert!(app.is_there(&TOAST));
    assert_eq!(sent_files(&app).len(), 1);
}

#[test]
fn the_tabs_are_there_again_after_a_restart() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.list("one", &["t", "u"]);
    app.driver.click(&terminal("t"));
    drop(app);

    let mut app = App::open_again(WIDE, &kept);
    // Before the daemon says anything.
    assert!(app.is_there(&agent_tab("a")));
    assert!(app.is_there(&terminal("u")));
    app.tell(agents());
    // Somebody closed the other terminal in the meantime.
    app.list("one", &["t"]);
    assert!(app.is_there(&terminal("t")));
    assert!(!app.is_there(&terminal("u")));
    assert_eq!(app.attached(), ["t"]);
}

#[test]
fn a_message_goes_to_the_agent_whose_chat_is_open() {
    let mut app = App::open_chat(Turn::default());
    assert!(app.driver.has_focus(&composer::TEXT), "it gets the caret");
    app.driver.type_text("Hello");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: Hello"]);
    assert_eq!(app.written(), "");

    app.asked.is_broken.set(true);
    app.driver.type_text("Again");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: Again"]);
    assert_eq!(app.written(), "Again");
    assert!(app.is_there(&composer::ERROR));
}

#[test]
fn each_agent_has_a_box_of_its_own() {
    let mut app = App::open_chat(Turn::default());
    app.driver.type_text("To a");
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    assert_eq!(app.written(), "");
    app.driver.type_text("To b");
    app.load("a", Status::Ready, true);
    app.driver.click(&agent_tab("a"));
    assert_eq!(app.written(), "To a");
}

#[test]
fn what_was_written_is_kept_for_the_next_start() {
    let mut app = App::open_chat(Turn::default());
    app.driver.type_text("Unfinished");
    app.driver.wait(Duration::from_secs(1));
    let kept = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    let kept: Value = serde_json::from_str(&kept.expect("it is kept")).expect("JSON");
    let draft = &kept["state"]["drafts"]["agent:host:a"];
    assert_eq!(draft["input"]["text"], "Unfinished");

    app.driver.press("enter");
    app.driver.wait(Duration::from_secs(1));
    let kept = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    assert!(!kept.expect("it is kept").contains("agent:host:a"));
}

#[test]
fn escape_stops_the_agent_from_anywhere() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.driver.press("escape");
    assert_eq!(app.asked.take(), ["stop a"]);
    app.driver.click(&shell::SIDEBAR_USAGE);
    app.asked.is_broken.set(true);
    app.driver.press("escape");
    assert_eq!(app.asked.take(), ["stop a"]);
    assert_eq!(app.said(), "It took too long");
    assert!(!app.is_there(&composer::ERROR), "every message was sent");

    let mut app = App::open_chat(Turn::default());
    app.driver.press("escape");
    assert!(app.asked.take().is_empty());
}

#[test]
fn a_key_brings_the_caret_to_the_box() {
    let mut app = App::open_chat(Turn::default());
    app.driver.update(|window, cx| window.blur(cx));
    assert!(!app.driver.has_focus(&composer::TEXT));
    let key = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-l",
        Keyboard::Other => "ctrl-l",
    };
    app.driver.press(key);
    assert!(app.driver.has_focus(&composer::TEXT));
}

#[test]
fn messages_that_wait_can_be_changed_sent_and_taken_back() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.queue("b", &["other"]);
    assert!(!app.is_there(&composer::QUEUE), "it is for another agent");
    app.queue("a", &["one", "late"]);
    app.driver.click(&composer::send_now("one"));
    app.driver.click(&composer::cancel("one"));
    app.driver.click(&composer::edit("late"));
    let asked = ["now a one", "cancel a one", "edit a late"];
    assert_eq!(app.asked.take(), asked);
    assert_eq!(app.written(), "");
    assert_eq!(app.said(), "Message is already sending");
    app.driver.click(&composer::edit("one"));
    assert_eq!(app.written(), "waited");
}

/// Files of their own for a test, which are gone after it.
struct Files(PathBuf);

impl Files {
    fn new(test: &str, names: &[&str]) -> Self {
        let own = format!("paseo-screens-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(own);
        std::fs::create_dir_all(&folder).expect("a folder");
        for name in names {
            std::fs::write(folder.join(name), PICTURE).expect("a file");
        }
        Self(folder)
    }

    fn paths(&self, names: &[&str]) -> Option<Vec<PathBuf>> {
        Some(names.iter().map(|name| self.0.join(name)).collect())
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        // The system clears this folder too.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn files_go_to_the_daemon_at_once_and_pictures_with_the_message() {
    let files = Files::new("attach", &["a.csv", "b.png"]);
    let mut app = App::open_chat(Turn::default());
    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_FILE);
    app.driver.choose_files(files.paths(&["a.csv"]));
    assert_eq!(app.asked.take(), ["keep a.csv"]);
    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_PICTURE);
    app.driver.choose_files(files.paths(&["b.png"]));
    assert!(app.asked.take().is_empty());

    app.asked.is_broken.set(true);
    app.driver.click(&composer::SEND);
    assert_eq!(app.asked.take(), ["send a:  + b.png + a.csv"]);
    assert!(app.is_there(&composer::ERROR));
    app.asked.is_broken.set(false);
    app.driver.click(&composer::SEND);
    assert_eq!(
        app.asked.take(),
        ["send a:  + b.png + a.csv"],
        "all is back"
    );
    assert!(!app.is_there(&composer::TRAY));
}

#[test]
fn what_can_not_be_added_is_not() {
    let files = Files::new("refuse", &["a.csv"]);
    let mut app = App::open_chat(Turn::default());
    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_PICTURE);
    app.driver.choose_files(None);
    assert!(
        !app.is_there(&toast::TOAST),
        "the user thought better of it"
    );

    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_PICTURE);
    app.driver.choose_files(files.paths(&["a.csv"]));
    assert_eq!(app.said(), "Failed to select image");
    assert!(!app.is_there(&composer::TRAY));

    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_FILE);
    app.driver.choose_files(files.paths(&["gone.csv"]));
    assert!(app.asked.take().is_empty());
    assert!(!app.is_there(&composer::TRAY));
}

#[test]
fn a_message_from_the_queue_brings_its_files_back() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.queue("a", &["file"]);
    app.driver.click(&composer::edit("file"));
    app.asked.take();
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: waited + old.csv"]);
}

#[test]
fn what_an_agent_asks_is_answered_in_its_chat() {
    let question = json!({
        "id": "r", "provider": "mock", "name": "Ask", "kind": "question",
        "input": { "questions": [{
            "question": "Which one?", "header": "one", "options": [{ "label": "This" }],
            "multiSelect": false,
        }] },
    });
    let plan = json!({
        "id": "p", "provider": "mock", "name": "Plan", "kind": "plan", "input": { "plan": "Go" },
    });
    let asks = |requests: Value| agent("a", "one", &json!({ "pendingPermissions": requests }));
    let mut app = App::open(WIDE);
    app.tell(vec![asks(json!([plan, question]))]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    app.driver.wait(Duration::from_millis(16));
    app.asked.take();

    app.driver.click(&chat::approval_action("p", "accept"));
    assert_eq!(app.asked.take(), ["allow a p"]);
    app.tell(vec![asks(json!([question]))]);
    app.driver.wait(Duration::from_millis(16));
    assert!(!app.is_there(&chat::approval("p")));

    app.asked.is_broken.set(true);
    app.driver.click(&chat::dismiss_questions("r"));
    assert_eq!(app.asked.take(), ["deny a r"]);
    app.driver.wait(Duration::from_millis(16));
    assert!(app.is_there(&chat::questions_error("r")));
}

#[test]
fn another_mode_is_chosen_for_the_agent_whose_chat_is_to_see() {
    let modes = json!({
        "currentModeId": "plan",
        "availableModes": [{ "id": "plan", "label": "Plan" }, { "id": "build", "label": "Build" }],
    });
    let mut app = App::open(WIDE);
    app.tell(vec![agent("a", "one", &modes)]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    assert_eq!(
        app.asked.folders.take().len(),
        1,
        "it asks for the providers"
    );
    let model = |app: &mut App| app.driver.heard(&composer::MODEL).unwrap().label.unwrap();
    assert_eq!(model(&mut app), "Select model (Loading...)");
    let screens = app.screens.clone();
    app.driver.update(|window, cx| {
        let nothing = Vec::new().into();
        screens.update(cx, |own, cx| own.follow_providers("/", nothing, window, cx));
    });
    assert_eq!(model(&mut app), "Select model (Select model)");

    app.asked.take();
    app.driver.click(&composer::TEXT);
    app.asked.notice.set(Some(Notice {
        tone: Tone::Warning,
        text: "From the next turn on".into(),
    }));
    app.driver.press("shift-tab");
    assert_eq!(app.asked.take(), [r#"choose Mode("build") for a"#]);
    app.driver.wait(Duration::from_secs(4));
    assert_eq!(app.said(), "From the next turn on");
    app.driver.click(&composer::MODE);
    assert!(app.is_there(&paseo_ui::picker::PICKER));
}

impl App {
    /// Opens a chat whose agent can go on with another provider, and chooses a model of that.
    fn switching(turn: Turn) -> Self {
        let mut app = Self::open_chat(turn);
        let model = |provider: &str, id: &str| {
            let models = json!([{ "provider": provider, "id": id, "label": id }]);
            from(json!({ "provider": provider, "status": "ready", "models": models }))
        };
        let screens = app.screens.clone();
        app.driver.update(|window, cx| {
            let all = vec![model("mock", "small"), model("other", "large")].into();
            screens.update(cx, |own, cx| own.follow_providers("/", all, window, cx));
        });
        app.driver.click(&composer::MODEL);
        app.driver.click(&composer::provider("other"));
        app.driver.click(&composer::model("other", "large"));
        app.driver.wait(Duration::from_millis(16));
        app
    }

    fn model(&mut self) -> String {
        let heard = self.driver.heard(&composer::MODEL).expect("a button");
        heard.label.unwrap_or_default()
    }
}

#[test]
fn another_provider_goes_with_the_next_message() {
    let mut app = App::switching(Turn::default());
    assert_eq!(app.asked.take(), ["options of other"]);
    assert!(app.is_there(&composer::SWITCH));
    assert_eq!(app.model(), "Select model (large)");

    // Its options belong to it, and not to the agent yet.
    app.driver.click(&composer::option("fast_mode"));
    app.driver.wait(Duration::from_millis(16));
    assert_eq!(app.asked.take(), ["options of other"]);

    app.asked.is_broken.set(true);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Go");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: Go with other large"]);
    app.driver.wait(Duration::from_millis(16));
    assert!(app.is_there(&composer::SWITCH), "it failed");
    assert_eq!(app.written(), "Go");

    app.asked.is_broken.set(false);
    app.driver.press("enter");
    app.driver.wait(Duration::from_millis(16));
    assert_eq!(app.asked.take(), ["send a: Go with other large"]);
    assert!(!app.is_there(&composer::SWITCH));
}

#[test]
fn another_provider_can_be_cancelled() {
    let mut app = App::switching(Turn::default());
    app.driver.click(&composer::SWITCH_CANCEL);
    assert!(!app.is_there(&composer::SWITCH));
    assert_eq!(app.model(), "Select model (small)");
    app.asked.take();
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Go");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: Go"]);
}

#[test]
fn a_message_from_the_queue_brings_its_provider_back() {
    let mut app = App::open_chat(Turn::default());
    app.queue("a", &["switches"]);
    app.driver.click(&composer::edit("switches"));
    app.driver.wait(Duration::from_millis(16));
    assert_eq!(app.written(), "waited");
    assert!(app.is_there(&composer::SWITCH));
}

const OVER_THE_CHAT: Point<Pixels> = point(px(900.), px(300.));

impl App {
    fn drag(&mut self, files: Option<Vec<PathBuf>>) {
        self.driver.drag_files(files.expect("files"), OVER_THE_CHAT);
        self.driver.wait(Duration::from_millis(200));
    }

    fn drop(&mut self, files: Option<Vec<PathBuf>>) {
        self.drag(files);
        self.driver.drop_files(OVER_THE_CHAT);
        self.driver.wait(Duration::from_millis(200));
    }
}

#[test]
fn files_dropped_on_a_chat_go_into_its_box() {
    let files = Files::new("drop", &["a.csv", "b.png"]);
    let mut app = App::open_chat(Turn::default());
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    app.drag(files.paths(&["a.csv", "b.png"]));
    assert!(app.is_there(&shell::DROP_BACKDROP));
    app.driver.drop_files(OVER_THE_CHAT);
    app.driver.wait(Duration::from_millis(200));
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    assert_eq!(app.asked.take(), ["keep a.csv"]);
    app.driver.press("enter");
    assert_eq!(
        app.asked.take(),
        ["send a:  + b.png + a.csv"],
        "the box has the caret"
    );
}

#[test]
fn the_backdrop_goes_with_the_files() {
    let files = Files::new("leave", &["a.csv"]);
    let mut app = App::open_chat(Turn::default());
    app.drag(files.paths(&["a.csv"]));
    app.driver.move_files(point(px(20.), px(300.)));
    app.driver.wait(Duration::from_millis(200));
    assert!(!app.is_there(&shell::DROP_BACKDROP), "over the sidebar");
    app.driver.move_files(OVER_THE_CHAT);
    app.driver.wait(Duration::from_millis(200));
    assert!(app.is_there(&shell::DROP_BACKDROP));
    app.driver.take_files_away();
    app.driver.wait(Duration::from_millis(200));
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    assert!(app.asked.take().is_empty());
}

#[test]
fn a_box_that_sends_takes_no_files() {
    let files = Files::new("busy", &["a.csv"]);
    let mut app = App::open_chat(Turn::default());
    app.asked.is_slow.set(true);
    app.drop(files.paths(&["a.csv"]));
    assert_eq!(app.asked.take(), ["keep a.csv"]);
    app.drag(files.paths(&["a.csv"]));
    assert!(!app.is_there(&shell::DROP_BACKDROP));
    app.driver.drop_files(OVER_THE_CHAT);
    assert!(app.asked.take().is_empty());
}

#[test]
fn a_large_picture_goes_with_its_chat() {
    let files = Files::new("large", &["b.png"]);
    let mut app = App::open_chat(Turn::default());
    app.drop(files.paths(&["b.png"]));
    let tray = app.driver.find(&composer::TRAY).expect("the picture");
    let picture = tray.origin + point(px(16.), tray.size.height / 2.);
    app.driver.click_at(picture);
    assert!(app.is_there(&shell::LIGHTBOX));
    app.tell(vec![
        agent("a", "one", &json!({ "title": "Other" })),
        agent("b", "one", &json!({})),
    ]);
    assert!(app.is_there(&shell::LIGHTBOX), "the chat is still there");
    app.tell(vec![agent("b", "one", &json!({}))]);
    assert!(!app.is_there(&shell::LIGHTBOX));
}

const ROW: &str = "row";
const FRAME: Duration = Duration::from_millis(16);

/// A chat with a message that came with a picture and a file, and an agent that can go back.
fn open_rewindable() -> App {
    let mut app = App::open(WIDE);
    let mut own = agent("a", "one", &json!({}));
    own.said.capabilities.supports_rewind_conversation = Some(true);
    own.said.capabilities.supports_rewind_files = Some(true);
    app.tell(vec![own]);
    app.driver.click(&row("one"));
    let picture = json!({
        "id": "p", "fileName": "shot.svg", "mimeType": "image/svg+xml", "size": 1,
        "path": "/there/shot.svg",
    });
    let prompt = Prompt {
        text: "Before".into(),
        message_id: Some("m".into()),
        images: vec![Image::Uploaded(from(picture))],
        attachments: vec![AgentAttachment::UploadedFile(Box::new(kept("a.csv")))],
        ..Prompt::default()
    };
    show_row(&mut app, Content::Prompt(prompt));
    app.asked.take();
    app
}

/// The first row of a chat.
fn said(content: Content) -> Row {
    Row {
        id: ROW.into(),
        position: Some(Position {
            epoch: "epoch".into(),
            start: 1,
            seq: 1,
        }),
        turn: None,
        time: Time(0),
        metrics: vec![],
        content,
    }
}

/// Fills the chat with `a` with this alone.
fn show_row(app: &mut App, content: Content) {
    let mut open = OpenChat::default();
    open.is_synced = true;
    open.chat.rows.settled = [Arc::new(said(content))].into_iter().collect();
    app.follow_open("a", Status::Ready, open);
    app.driver.wait(Duration::from_millis(16));
}

#[test]
fn a_picture_of_the_web_is_loaded_once_it_is_to_see() {
    let mut app = App::open_chat(Turn::default());
    let text = "![A sun](https://example.com/sun.svg)";
    let reply = Reply {
        text: text.into(),
        message_id: None,
    };
    show_row(&mut app, Content::Reply(reply));
    assert_eq!(app.asked.take(), ["load https://example.com/sun.svg"]);
}

/// The key that looks for a text.
fn find(app: &mut App) {
    app.driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-f",
        Keyboard::Other => "ctrl-f",
    });
    app.driver.wait(FRAME);
}

/// A chat with the letters "Hello there" from the agent.
fn open_searchable() -> App {
    let mut app = App::open_chat(Turn::default());
    let reply = Reply {
        text: "Hello there".into(),
        message_id: None,
    };
    show_row(&mut app, Content::Reply(reply));
    app.asked.take();
    app
}

#[test]
fn the_daemon_looks_for_what_is_written_in_the_bar() {
    let mut app = open_searchable();
    app.driver.click(&composer::TEXT);
    find(&mut app);
    app.driver.type_text("hello");
    app.driver.wait(Duration::from_millis(130));
    assert_eq!(app.asked.take(), ["search a from None: hello"]);
    assert_eq!(app.written(), "", "the bar has the keyboard");
    app.driver.wait(WHILE);
    app.driver.wait(FRAME);
    let bar = app.driver.heard(&find_bar::Names::found(&chat::FIND));
    assert_eq!(bar.and_then(|bar| bar.value).as_deref(), Some("1 of 2"));

    app.driver.press("enter");
    app.driver.wait(FRAME);
    assert_eq!(app.asked.take(), ["jump a to 9"], "that part is not here");
}

#[test]
fn the_bar_stays_away_while_something_is_open_over_the_window() {
    let mut app = open_searchable();
    app.driver.right_click(&agent_tab("a"));
    find(&mut app);
    assert!(!app.is_there(&chat::FIND));
    app.driver.press("escape");
    find(&mut app);
    assert!(app.is_there(&chat::FIND));
}

#[test]
fn looking_for_a_text_ends_with_another_tab() {
    let mut app = open_searchable();
    let placed = |id: &str| agent(id, "one", &json!({}));
    app.tell(vec![placed("a"), placed("b")]);
    find(&mut app);
    assert!(app.is_there(&chat::FIND));
    app.driver.click(&agent_tab("b"));
    app.driver.click(&agent_tab("a"));
    assert!(!app.is_there(&chat::FIND));
}

#[test]
fn an_old_prompt_is_loaded_from_the_outline() {
    let mut app = App::open(size(px(1500.), px(800.)));
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        lists_prompts: true,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&row("one"));
    let open = |jumps: u64, jump: Load| {
        let mut open = OpenChat::default();
        let prompt = Prompt {
            text: "Before".into(),
            ..Prompt::default()
        };
        open.is_synced = true;
        open.chat.coverage = Some(Coverage {
            epoch: "epoch".into(),
            start: 1,
            end: 1,
            segment: None,
            islands: vec![],
        });
        open.chat.rows.settled = [Arc::new(said(Content::Prompt(prompt)))]
            .into_iter()
            .collect();
        (open.ended_jumps, open.jump) = (jumps, jump);
        open
    };
    app.follow_open("a", Status::Ready, open(0, Load::Idle));
    app.driver.wait(FRAME);
    app.driver.wait(FRAME);
    assert!(app.asked.take().contains(&"prompts of a".into()));
    app.driver.wait(WHILE);
    app.driver.wait(FRAME);
    app.driver.click(&chat::outline_tick(9));
    assert_eq!(app.asked.take(), ["jump a to 9"]);
    let failure = Load::Failed(Failure::TimedOut("Too late".into()));
    app.follow_open("a", Status::Ready, open(1, failure));
    assert_eq!(app.said(), "Couldn't load agent history");
}

fn rewind(app: &mut App, with: &Name) {
    app.driver.click(&chat::rewind(ROW));
    app.driver.click(with);
    app.driver.wait(Duration::from_millis(16));
}

#[test]
fn a_message_that_the_agent_goes_back_to_comes_into_the_box() {
    let mut app = open_rewindable();
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    let asked = app.asked.take();
    assert_eq!(
        asked,
        ["read /there/shot.svg", "rewind a to m with Conversation"],
    );
    assert!(!app.is_there(&chat::REWIND_MENU));
    assert_eq!(app.written(), "Before");
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send a: Before + shot.svg + a.csv"]);
}

#[test]
fn what_is_written_stays_when_the_agent_goes_back() {
    let mut app = open_rewindable();
    app.driver.type_text("Mine");
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    assert_eq!(app.written(), "Mine");
}

#[test]
fn the_message_stays_in_the_chat_when_only_files_go_back() {
    let mut app = open_rewindable();
    rewind(&mut app, &chat::REWIND_FILES);
    assert_eq!(app.asked.take(), ["rewind a to m with Files"]);
    assert_eq!(app.written(), "");
}

#[test]
fn it_says_why_the_agent_could_not_go_back() {
    let mut app = open_rewindable();
    app.asked.is_broken.set(true);
    rewind(&mut app, &chat::REWIND_CONVERSATION);
    assert_eq!(app.said(), "It took too long");
    assert_eq!(app.written(), "");
    assert!(!app.is_there(&chat::REWIND_MENU));
}

#[test]
fn a_command_is_offered_as_soon_as_the_chat_is_open() {
    let mut app = App::open(WIDE);
    *app.asked.commands.borrow_mut() = Ok(vec!["fast".into(), "fast".into()]);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    assert_eq!(app.asked.asked_commands.take(), ["a"]);
    app.driver.type_text("/fa");
    assert!(app.is_there(&composer::completion("/fast")));
    app.driver.press("enter");
    assert_eq!(app.written(), "/fast ");
    // News of the chat are no reason to ask again.
    app.load("a", Status::Ready, true);
    assert!(app.asked.asked_commands.take().is_empty());
}

#[test]
fn commands_that_do_not_come_are_asked_for_again() {
    let mut app = App::open(WIDE);
    *app.asked.commands.borrow_mut() = Err("It took too long".into());
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.load("a", Status::Ready, true);
    app.driver.type_text("/");
    app.driver.wait(Duration::from_millis(300));
    assert!(app.is_there(&composer::COMPLETION_LOADING));
    app.driver.wait(Duration::from_secs(7));
    assert_eq!(app.asked.asked_commands.take().len(), 4);
    assert!(app.is_there(&composer::COMPLETION_ERROR));
    *app.asked.commands.borrow_mut() = Ok(vec!["fast".into()]);
    app.driver.click(&composer::COMPLETION_RETRY);
    assert!(app.is_there(&composer::completion("/fast")));
    assert!(app.driver.has_focus(&composer::TEXT));
}

#[test]
fn a_file_of_the_workspace_can_be_named() {
    let mut app = App::open_chat(Turn::default());
    app.driver.type_text("See @be");
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.asked.take(), ["search / for ", "search / for be"]);
    app.driver.press("up enter");
    assert_eq!(app.written(), "See \"docs\"");
}

impl App {
    /// Opens a chat with an agent whose daemon has these profiles.
    fn with_profiles(profiles: Value) -> Self {
        let mut app = Self::open_chat(Turn::default());
        let provider = |id: &str, model: &str| {
            from(json!({
                "provider": id, "status": "ready", "label": id,
                "models": [{ "provider": id, "id": model, "label": model }],
                "modes": [{ "id": "plan", "label": "Plan" }],
            }))
        };
        let all: Catalog = vec![provider("mock", "small"), provider("other", "large")].into();
        let screens = app.screens.clone();
        app.driver.update(|window, cx| {
            screens.update(cx, |own, cx| {
                own.follow_providers("/", all.clone(), window, cx);
                own.follow_host_providers(all, window, cx);
                own.follow_profiles(Some(from(profiles)), window, cx);
            });
        });
        app
    }

    fn pick_profile(&mut self, id: &str) {
        self.driver.click(&composer::MODEL);
        self.driver.click(&composer::RAIL_PROFILES);
        self.driver.click(&composer::profile(id));
        self.driver.wait(Duration::from_millis(16));
    }

    /// Makes a profile from the model of the agent's own provider.
    fn create_profile(&mut self) {
        self.driver.click(&composer::MODEL);
        let row = composer::model("mock", "small");
        self.driver.hover(&row);
        let create = composer::model_profile("model-create-profile", "mock", "small");
        self.driver.click(&create);
        self.driver.wait(Duration::from_millis(16));
    }
}

fn two_profiles() -> Value {
    json!([
        { "id": "own", "name": "Own", "provider": "mock", "model": "small", "modeId": "plan" },
        { "id": "far", "name": "Far", "provider": "other", "model": "large" },
    ])
}

const REOPEN: &str = if cfg!(target_os = "macos") {
    "cmd-shift-t"
} else {
    "ctrl-shift-t"
};

/// Agents without their terminals, with the first one to see.
fn with_agents(all: Vec<Agent>) -> App {
    let mut app = App::open(WIDE);
    app.tell(all);
    app.driver.click(&row("one"));
    app.asked.take();
    app
}

fn close_agent(app: &mut App, id: &str) {
    app.driver.hover(&agent_tab(id));
    app.driver
        .click(&list::close_tab(&Subject::Agent(id.into())));
}

/// What was asked about archiving.
fn archived(app: &App) -> Vec<String> {
    let mut notes = app.asked.take();
    notes.retain(|note| note.starts_with("archive") || note.starts_with("bring"));
    notes
}

fn archive_message(app: &mut App) -> String {
    let heard = app.driver.heard(&names::AGENT_ARCHIVED);
    heard.and_then(|heard| heard.label).expect("a message")
}

fn gone(id: &str) -> Agent {
    agent(id, "one", &json!({ "archivedAt": TIME }))
}

fn there(id: &str) -> Agent {
    agent(id, "one", &json!({}))
}

/// The agents that have a tab, from left to right.
fn row_of_tabs(app: &mut App) -> String {
    let mut places: Vec<_> = ["a", "b", "c", "d"]
        .into_iter()
        .filter_map(|id| Some((app.driver.find(&agent_tab(id))?.left(), id)))
        .collect();
    places.sort_by(|(one, _), (other, _)| one.partial_cmp(other).unwrap());
    places.into_iter().map(|(_, id)| id).collect()
}

#[test]
fn an_agent_is_archived_with_its_tab_until_the_user_takes_it_back() {
    let all = || ["a", "b", "c"].map(there).to_vec();
    let mut app = with_agents(all());
    close_agent(&mut app, "b");
    assert!(!app.is_there(&YES), "nothing is lost");
    assert_eq!(archived(&app), ["archive b"]);
    assert_eq!(archive_message(&mut app), "Agent archived");
    assert_eq!(row_of_tabs(&mut app), "ac");
    // The daemon does not know it yet.
    app.tell(all());
    assert_eq!(row_of_tabs(&mut app), "ac");
    app.tell(vec![there("a"), gone("b"), there("c")]);

    app.driver.click(&names::UNDO_ARCHIVE);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert_eq!(archived(&app), ["bring back b"]);
    assert_eq!(row_of_tabs(&mut app), "abc", "where it was before");
    assert_eq!(app.asked.take(), Vec::<String>::new());
    app.tell(vec![there("a"), gone("b"), there("c")]);
    assert_eq!(row_of_tabs(&mut app), "abc");
    app.tell(all());
    assert_eq!(row_of_tabs(&mut app), "abc");
}

#[test]
fn a_running_agent_is_archived_after_a_question() {
    let running = agent("a", "one", &json!({ "status": "running" }));
    let mut app = with_agents(vec![running, there("b")]);
    close_agent(&mut app, "a");
    app.driver.click(&NO);
    assert!(archived(&app).is_empty());
    close_agent(&mut app, "a");
    app.driver.click(&YES);
    assert_eq!(archived(&app), ["archive a"]);
    assert_eq!(row_of_tabs(&mut app), "b");
}

#[test]
fn a_helper_stays_with_the_agent_that_started_it() {
    let helper = json!({ "labels": { "paseo.parent-agent-id": "a" } });
    let mut app = with_agents(vec![there("a"), there("b")]);
    app.tell(vec![there("a"), agent("b", "one", &helper)]);
    close_agent(&mut app, "b");
    assert!(archived(&app).is_empty());
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert_eq!(row_of_tabs(&mut app), "a");
    app.driver.press(REOPEN);
    assert!(archived(&app).is_empty());
    assert_eq!(row_of_tabs(&mut app), "ab");
}

#[test]
fn several_agents_are_archived_together() {
    let mut app = with_agents(["a", "b", "c", "d"].map(there).to_vec());
    app.list("one", &["t"]);
    let own = Subject::Agent("b".into());
    app.driver.right_click(&agent_tab("b"));
    app.driver.click(&list::tab_menu_item(&own, "close-others"));
    app.asked.take();
    app.driver.click(&YES);
    let notes = app.asked.take();
    assert!(notes.contains(&"archive all a c d".into()), "{notes:?}");
    assert!(notes.contains(&"close all t".into()), "{notes:?}");
    assert_eq!(archive_message(&mut app), "3 agents archived");
    assert_eq!(row_of_tabs(&mut app), "b");
    app.driver.click(&names::UNDO_ARCHIVE);
    let back = ["bring back a", "bring back c", "bring back d"];
    assert_eq!(archived(&app), back);
    assert_eq!(row_of_tabs(&mut app), "abcd");
    assert!(!app.is_there(&terminal("t")), "it has ended");
}

#[test]
fn an_agent_that_can_t_be_archived_comes_back() {
    let mut app = with_agents(vec![there("a"), there("b"), there("c")]);
    app.asked.keeps_agents.replace(Some("It is in use"));
    close_agent(&mut app, "a");
    app.driver.wait(Duration::ZERO);
    assert_eq!(app.said(), "It is in use");
    assert!(!app.is_there(&names::UNDO_ARCHIVE));
    assert_eq!(row_of_tabs(&mut app), "bca");
    app.asked.take();
    app.driver.press(REOPEN);
    assert!(archived(&app).is_empty(), "there is nothing to bring back");

    // Of several, only the last failure takes the message away, and nothing is said.
    app.driver.right_click(&agent_tab("b"));
    let own = Subject::Agent("b".into());
    app.driver.click(&list::tab_menu_item(&own, "close-right"));
    app.driver.click(&YES);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::AGENT_ARCHIVED));
    assert_eq!(row_of_tabs(&mut app), "bca");
}

#[test]
fn the_keys_bring_closed_tabs_back_one_by_one() {
    let mut app = with_agents(["a", "b", "c"].map(there).to_vec());
    close_agent(&mut app, "a");
    app.tell(vec![gone("a"), there("b"), there("c")]);
    close_agent(&mut app, "c");
    app.tell(vec![gone("a"), there("b"), gone("c")]);
    app.asked.take();
    app.driver.press(REOPEN);
    app.driver.wait(Duration::from_secs(1));
    assert_eq!(archived(&app), ["bring back c"]);
    assert!(
        !app.is_there(&names::AGENT_ARCHIVED),
        "its button would do the same"
    );
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::REOPEN_CLOSED);
    assert_eq!(archived(&app), ["bring back a"]);
    assert_eq!(row_of_tabs(&mut app), "abc");
    app.driver.press(REOPEN);
    assert!(archived(&app).is_empty());
}

#[test]
fn what_somebody_else_brought_back_is_left_out() {
    let mut app = with_agents(["a", "b", "c"].map(there).to_vec());
    for id in ["a", "b"] {
        close_agent(&mut app, id);
    }
    app.tell(vec![gone("a"), gone("b"), there("c")]);
    app.tell(vec![gone("a"), there("b"), there("c")]);
    app.asked.take();
    app.driver.press(REOPEN);
    assert_eq!(archived(&app), ["bring back a"]);
}

#[test]
fn an_agent_that_does_not_come_back_says_why() {
    let close = |app: &mut App| {
        for id in ["a", "b"] {
            close_agent(app, id);
        }
        app.tell(vec![gone("a"), gone("b"), there("c")]);
        app.asked.take();
    };
    let all = || ["a", "b", "c"].map(there).to_vec();

    let mut app = with_agents(all());
    close(&mut app);
    app.asked.keeps_agents.replace(Some("It is in use"));
    app.driver.press(REOPEN);
    app.driver.wait(Duration::ZERO);
    assert_eq!(app.said(), "It is in use");
    assert_eq!(row_of_tabs(&mut app), "bc");

    let mut app = with_agents(all());
    close(&mut app);
    app.asked.keeps_agents.replace(Some("Agent not found: b"));
    app.driver.press(REOPEN);
    app.driver.wait(Duration::ZERO);
    assert_eq!(archived(&app), ["bring back b", "bring back a"]);
    assert_eq!(row_of_tabs(&mut app), "c");

    let mut app = with_agents(all());
    close(&mut app);
    app.asked.has_diverged.set(true);
    app.driver.press(REOPEN);
    app.driver.wait(Duration::ZERO);
    assert!(app.said().starts_with("Reloaded agent, but"));
}

#[test]
fn a_profile_of_the_same_provider_counts_at_once() {
    let mut app = App::with_profiles(two_profiles());
    app.pick_profile("own");
    let chosen = r#"choose Several([Model("small"), Mode("plan")]) for a"#;
    assert_eq!(app.asked.take(), [chosen]);
    assert!(!app.is_there(&composer::SWITCH));
}

#[test]
fn a_profile_of_another_provider_goes_with_the_next_message() {
    let mut app = App::with_profiles(two_profiles());
    app.pick_profile("far");
    assert_eq!(app.asked.take(), ["options of other"]);
    assert!(app.is_there(&composer::SWITCH));
    assert_eq!(app.model(), "Select model (large)");
}

#[test]
fn a_new_profile_can_be_taken_back() {
    let mut app = App::with_profiles(json!([]));
    app.create_profile();
    let asked = app.asked.take();
    assert_eq!(asked.last().unwrap(), "add profile new");
    let made = app.asked.profile.take().unwrap();
    assert_eq!(
        (&*made.name, made.mode_id.as_deref()),
        ("small", Some("plan"))
    );
    let saved = app.driver.find(&names::PROFILE_SAVED).unwrap();
    assert!(saved.top() > px(72.), "it leaves the tabs free");
    app.driver.click(&names::PROFILE_UNDO);
    assert_eq!(app.asked.take(), ["remove profile new"]);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::PROFILE_SAVED));
}

#[test]
fn a_profile_that_is_not_kept_shows_why() {
    let mut app = App::with_profiles(json!([]));
    app.asked.is_broken.set(true);
    app.create_profile();
    assert!(!app.is_there(&names::PROFILE_SAVED));
    assert!(app.is_there(&paseo_ui::toast::TOAST));
}

#[test]
fn a_daemon_that_keeps_no_profiles_offers_none() {
    let mut app = App::with_profiles(two_profiles());
    app.follow(Told {
        host: Some("host".into()),
        is_connected: true,
        switches_providers: true,
        directory: directory(vec![agent("a", "one", &json!({}))]),
        ..Told::default()
    });
    app.driver.click(&composer::MODEL);
    assert!(app.is_there(&composer::provider("other")));
    assert!(!app.is_there(&composer::RAIL_PROFILES));
}

impl App {
    /// The daemon tells where the repository comes from.
    fn comes_from(&mut self, remote: &str) {
        let (remotes, remote) = (self.asked.remotes.clone(), remote.to_owned());
        self.driver
            .update(|_, cx| cx.defer(move |cx| tell(&remotes, "/", Some(remote), cx)));
    }
}

#[test]
fn a_link_to_an_issue_goes_with_the_message() {
    let mut app = App::open_chat(Turn::default());
    app.comes_from("https://github.com/a/b.git");
    assert!(
        app.asked.forges.borrow().is_empty(),
        "nothing depends on it"
    );
    app.driver.type_text("Do https://github.com/a/b/issues/7");
    app.driver.wait(Duration::from_millis(310));
    assert_eq!(app.asked.take(), [r#"references in / for "7""#]);
    let chip = paseo_attachments_view::names::remove("composer-a", "issue:7");
    assert!(app.is_there(&chip));
    assert!(app.asked.forges.borrow().contains_key("/"));
    app.driver.click(&chip);
    assert!(app.asked.forges.borrow().is_empty());
}

#[test]
fn messages_are_sent_as_the_user_set_it() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    let label = |app: &mut App| {
        app.driver
            .heard(&composer::SEND)
            .and_then(|send| send.label)
    };
    app.driver.type_text("Go");
    assert_eq!(label(&mut app).as_deref(), Some("Send and steer"));
    let sending = Sending {
        behavior: SendBehavior::Interrupt,
        key: SendKey::WithCommand,
    };
    app.driver.update(|_, cx| sending.set(cx));
    assert_eq!(label(&mut app).as_deref(), Some("Send and interrupt"));
    app.driver.press("enter");
    assert_eq!(app.written(), "Go\n");
    app.queue("a", &["one"]);
    app.driver.click(&composer::send_now("one"));
    assert_eq!(app.asked.take(), ["interrupt a one"]);
}

impl App {
    /// With an agent in the open workspace, and a provider for others.
    fn with_provider() -> Self {
        Self::with_provider_again(&Rc::new(Memory::default()))
    }

    fn with_provider_again(kept: &Rc<Memory>) -> Self {
        let mut app = Self::open_again(WIDE, kept);
        app.tell(vec![agent("a", "one", &json!({}))]);
        app.driver.click(&row("one"));
        app.provide();
        app.asked.take();
        app
    }

    fn provide(&mut self) {
        self.provide_in("/");
    }

    fn provide_in(&mut self, folder: &str) {
        let model = |id: &str| json!({ "provider": "mock", "id": id, "label": id });
        let modes = json!([{ "id": "ask", "label": "Ask" }, { "id": "do", "label": "Do" }]);
        let provider = from(json!({
            "provider": "mock", "status": "ready", "defaultModeId": "ask", "modes": modes,
            "models": [model("small"), model("large")],
        }));
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            let all = vec![provider].into();
            screens.update(cx, |own, cx| own.follow_providers(folder, all, window, cx));
        });
    }

    /// The only tab for an agent that is not there yet.
    fn draft(&mut self) -> Subject {
        let kept = self
            .driver
            .update(|_, cx| storage(cx).read(Layouts::NAME))
            .expect("the tabs are kept");
        let (_, id) = kept.split_once(r#""draftId":""#).expect("a draft");
        Subject::Draft(id.split('"').next().expect("its name").into())
    }

    fn finish(&mut self, result: Result<String, Failure>) {
        let before = self.asked.started.replace(Some(Started::Done(result)));
        let Some(Started::Waits(waker)) = before else {
            panic!("no agent is starting");
        };
        waker.wake();
        self.driver.wait(Duration::ZERO);
    }

    fn title(&mut self, tab: &Subject) -> String {
        let heard = self.driver.heard(&list::tab(tab)).expect("a tab");
        heard.label.unwrap_or_default()
    }
}

/// In the chat, before and after the agent is there.
fn first_prompt(draft: &Subject) -> Name {
    let Subject::Draft(id) = draft else {
        panic!("{draft:?} has no agent yet");
    };
    chat::prompt(&format!("{id}:initial-message"))
}

const NEW_AGENT: &str = if cfg!(target_os = "macos") {
    "cmd-shift-a"
} else {
    "ctrl-shift-a"
};

#[test]
fn the_first_message_starts_an_agent_in_the_same_tab() {
    let mut app = App::with_provider();
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::NEW_AGENT);
    let draft = app.draft();
    assert_eq!(app.title(&draft), "New Agent");
    assert!(app.driver.has_focus(&composer::TEXT));
    assert_eq!(app.asked.take(), ["view nothing"]);

    app.driver.type_text("Hello");
    app.driver.press("enter");
    assert_eq!(app.written(), "Hello", "no model is chosen");
    assert!(app.is_there(&composer::ERROR));
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "large"));
    app.driver.wait(Duration::from_millis(16));
    assert_eq!(app.asked.take(), ["options of mock"]);
    app.driver.click(&composer::TEXT);
    app.driver.press("shift-tab");
    app.driver.press("enter");
    let started = "start mock large do in one /: Hello";
    assert_eq!(app.asked.take(), ["options of mock", started]);

    // The chat shows the message already, and the box takes nothing more.
    assert_eq!(app.title(&draft), "Hello");
    assert!(app.is_there(&first_prompt(&draft)));
    assert!(!app.is_there(&composer::ERROR));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("More");
    assert_eq!(app.written(), "");

    // The daemon tells of the agent before it answers.
    let none = json!({});
    app.tell(vec![agent("a", "one", &none), agent("new", "one", &none)]);
    assert!(!app.is_there(&agent_tab("new")));
    app.finish(Ok("new".into()));
    assert!(app.is_there(&agent_tab("new")));
    assert!(!app.is_there(&list::tab(&draft)));
    assert!(app.is_there(&first_prompt(&draft)), "the chat goes on");
    assert_eq!(app.asked.take(), ["view new", "keep a new"]);
    app.load("new", Status::Ready, true);
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.type_text("More");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send new: More"]);
}

#[test]
fn a_message_comes_back_if_no_agent_started() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "small"));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");
    app.driver.press("enter");
    app.finish(Err(Failure::TimedOut("It took too long".into())));
    assert_eq!(app.written(), "Hello");
    assert_eq!(app.title(&draft), "New Agent");
    assert!(app.is_there(&composer::ERROR));
    assert!(!app.is_there(&first_prompt(&draft)));
    app.asked.take();
    app.driver.press("enter");
    let started = "start mock small ask in one /: Hello";
    assert_eq!(app.asked.take(), [started], "it has the caret again");
}

#[test]
fn an_unfinished_new_agent_is_there_again_after_a_restart() {
    let kept = Rc::new(Memory::default());
    let mut app = App::with_provider_again(&kept);
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "large"));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Unfinished");
    app.driver.wait(Duration::from_secs(1));

    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.provide();
    assert!(app.is_there(&list::tab(&draft)));
    assert_eq!(app.written(), "Unfinished");
    assert_eq!(app.model(), "Select model (large)");

    // The user would lose it.
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    app.driver.click(&NO);
    assert!(app.is_there(&list::tab(&draft)));
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    app.driver.click(&YES);
    assert!(!app.is_there(&list::tab(&draft)));
    app.driver.wait(Duration::from_secs(1));
    let drafts = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    assert!(!drafts.expect("they are kept").contains("Unfinished"));
}

#[test]
fn an_empty_new_agent_closes_at_once() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.right_click(&list::tab(&draft));
    app.driver.click(&list::tab_menu_item(&draft, "close"));
    assert!(!app.is_there(&YES));
    assert!(!app.is_there(&list::tab(&draft)));
    assert!(app.is_there(&agent_tab("a")));
}

#[test]
fn an_agent_whose_draft_closed_gets_a_tab_of_its_own() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "small"));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");
    app.driver.press("enter");
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    assert!(!app.is_there(&YES), "the message is on its way");
    app.finish(Ok("new".into()));
    assert!(!app.is_there(&agent_tab("new")));
    let none = json!({});
    app.tell(vec![agent("a", "one", &none), agent("new", "one", &none)]);
    assert!(app.is_there(&agent_tab("new")));
}

/// One that somebody can fork after its reply.
fn open_forkable(kept: &Rc<Memory>) -> App {
    let mut app = App::open_again(WIDE, kept);
    let said = json!({ "cwd": "/deep", "model": "large", "currentModeId": "do" });
    app.tell(vec![agent("a", "one", &said)]);
    app.driver.click(&row("one"));
    let reply = Reply {
        text: "Done".into(),
        message_id: Some("r".into()),
    };
    show_row(&mut app, Content::Reply(reply));
    app.asked.take();
    app
}

fn fork(app: &mut App) {
    app.driver.click(&chat::fork(ROW));
    app.driver.click(&chat::FORK_IN_TAB);
    app.driver.wait(Duration::from_millis(16));
}

#[test]
fn a_fork_goes_on_in_a_tab_with_what_was_said() {
    let kept = Rc::new(Memory::default());
    let mut app = open_forkable(&kept);
    fork(&mut app);
    let asked = app.asked.take();
    assert_eq!(asked, [r#"fork a at Message("r")"#, "view nothing"]);
    assert!(!app.is_there(&chat::FORK_MENU));
    let draft = app.draft();
    let Subject::Draft(id) = &draft else {
        panic!("{draft:?} is no draft");
    };
    let said = attached::chip(&format!("composer-{id}"), "chat_history");
    assert!(app.is_there(&said));
    assert_eq!(app.asked.folders.take().pop(), Some(Some("/deep".into())));

    // Its choices are those of the other agent.
    app.provide_in("/deep");
    assert_eq!(app.model(), "Select model (large)");
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.type_text("Go on");
    app.asked.take();
    app.driver.press("enter");
    let started = "start mock large do in one /deep: Go on";
    assert_eq!(app.asked.take(), [started, "with We talked"]);
    app.finish(Err(Failure::TimedOut("It took too long".into())));
    assert!(app.is_there(&said), "it comes back with the message");
}

#[test]
fn a_fork_keeps_its_choices_over_a_restart_but_not_what_was_said() {
    let kept = Rc::new(Memory::default());
    let mut app = open_forkable(&kept);
    fork(&mut app);
    let draft = app.draft();
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.provide_in("/deep");
    assert_eq!(app.model(), "Select model (large)");
    let Subject::Draft(id) = &draft else {
        panic!("{draft:?} is no draft");
    };
    assert!(!app.is_there(&attached::chip(&format!("composer-{id}"), "chat_history")));
}

#[test]
fn a_fork_without_a_message_closes_at_once() {
    let mut app = open_forkable(&Rc::default());
    fork(&mut app);
    let draft = app.draft();
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    assert!(!app.is_there(&YES));
    assert!(!app.is_there(&list::tab(&draft)));
}

#[test]
fn a_fork_that_fails_says_why() {
    let mut app = open_forkable(&Rc::default());
    app.asked.is_broken.set(true);
    fork(&mut app);
    assert_eq!(app.said(), "It took too long");
    assert!(!app.is_there(&chat::FORK_MENU));
    assert_eq!(app.asked.take(), [r#"fork a at Message("r")"#]);
}
