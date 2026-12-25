//! The app with a made-up daemon.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Pixels, Size, Task, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chat::{Content, Row, Time, ToolCall, ToolStatus};
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::directory::{Agent, Agents, Placement, Progress, Shown, Turn, Workspaces};
use paseo_client::files::open::{self, News};
use paseo_client::files::{AboutFile, FileKind, FileRead, ReadFile};
use paseo_client::questions::Failure;
use paseo_client::terminals::{List, Place, Terminal};
use paseo_files_view::names as file;
use paseo_protocol::{
    SessionInboundMessage, SubscribeTerminalRequest, TerminalDefaultColors, TerminalInputMessage,
};
use paseo_screens::{Daemon, FromTerminal, Hear, OpenFile, Screens, Told, names};
use paseo_terminal::session::Abilities;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::question::{NO, YES};
use paseo_ui::shell::Shell;
use paseo_ui::storage::{Memory, Storage};
use paseo_ui::theme::Preference;
use paseo_ui::toast::TOAST;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{HostId, Subject, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const TIME: &str = "2026-01-01T00:00:00.000Z";

/// Writes down what is asked of it.
#[derive(Default)]
struct Asked {
    noted: Rc<RefCell<Vec<String>>>,
    lists: Heard<List>,
    terminals: Heard<FromTerminal>,
    /// By their paths.
    files: Heard<News>,
    /// What is in each file. The daemon can read no other.
    texts: Rc<RefCell<BTreeMap<String, String>>>,
    /// It makes no terminals and gives none a name, for this reason.
    refuses: RefCell<Option<String>>,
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
        self.noted.borrow_mut().push(what);
    }

    fn take(&self) -> Vec<String> {
        self.noted.take()
    }

    fn answer<T: 'static>(&self, answer: T, cx: &gpui::App) -> Task<Result<T, String>> {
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
        self.answer(Some(named("new")), cx)
    }

    fn rename_terminal(
        &self,
        id: &str,
        title: &str,
        cx: &mut gpui::App,
    ) -> Task<Result<(), String>> {
        self.note(format!("rename {id} {title}"));
        self.answer((), cx)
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

    fn open_file(&self, asked: ReadFile, hear: Hear<News>, cx: &mut gpui::App) -> Rc<dyn OpenFile> {
        self.note(format!("open {} in {}", asked.path, asked.workspace));
        Rc::new(Opened {
            texts: self.texts.clone(),
            noted: self.noted.clone(),
            _listening: listen(&self.files, asked.path.clone(), hear, cx),
            path: asked.path,
        })
    }

    fn read_file(&self, asked: ReadFile, cx: &mut gpui::App) -> Task<Result<Arc<[u8]>, String>> {
        self.note(format!("read {} in {}", asked.path, asked.workspace));
        self.answer(Arc::from(*b"<svg xmlns='http://www.w3.org/2000/svg'/>"), cx)
    }
}

struct Opened {
    path: String,
    texts: Rc<RefCell<BTreeMap<String, String>>>,
    noted: Rc<RefCell<Vec<String>>>,
    _listening: Task<()>,
}

impl OpenFile for Opened {
    fn look(&self, looks: bool) {
        let what = if looks { "look at" } else { "leave" };
        self.noted
            .borrow_mut()
            .push(format!("{what} {}", self.path));
    }

    fn retry(&self) {
        self.noted.borrow_mut().push(format!("retry {}", self.path));
    }

    fn read(&self, _: &mut gpui::App) -> Task<Result<FileRead, String>> {
        self.noted.borrow_mut().push(format!("read {}", self.path));
        let texts = self.texts.borrow();
        let text = texts
            .get(&self.path)
            .ok_or_else(|| "It can't be read".to_owned());
        Task::ready(text.map(|text| FileRead {
            about: about(&self.path, text),
            bytes: text.as_bytes().into(),
        }))
    }
}

fn about(path: &str, text: &str) -> AboutFile {
    AboutFile {
        path: path.into(),
        kind: FileKind::Text,
        mime: "text/plain".into(),
        size: text.len() as u64,
        modified_at: TIME.into(),
        revision: Some(text.into()),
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
            let screens = Screens::open(&mut shell, daemon, clock, window, cx);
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
        self.show_chat(agent, status, open);
    }

    fn load_rows(&mut self, agent: &str, rows: Vec<Row>) {
        let mut open = OpenChat::default();
        open.is_synced = true;
        open.chat.rows.settled = rows.into_iter().map(Arc::new).collect();
        self.show_chat(agent, Status::Ready, open);
    }

    fn show_chat(&mut self, agent: &str, status: Status, open: OpenChat) {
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

    /// What becomes of an open file.
    fn tell_file(&mut self, path: &str, news: News) {
        let files = self.asked.files.clone();
        self.driver.update(|_, cx| tell(&files, path, news, cx));
    }

    /// The daemon finds an open file with this in it.
    fn find_file(&mut self, path: &str, text: &str) {
        let texts = &self.asked.texts;
        texts.borrow_mut().insert(path.into(), text.into());
        self.tell_file(path, News::Shown(open::Shown::Ready(about(path, text))));
        self.driver.wait(Duration::from_millis(200));
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    fn attached(&self) -> Vec<String> {
        self.asked.terminals.borrow().keys().cloned().collect()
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
            "projectCustomName": null, "projectRootPath": "/", "workspaceDirectory": "/repo",
            "projectKind": "git", "workspaceKind": "local_checkout", "name": id,
            "status": "done", "statusEnteredAt": null, "activityAt": null, "diffStat": null,
            "archivingAt": null, "scripts": [], "createdAt": TIME,
        }))
    };
    Shown {
        agents: agents.into_iter().collect::<Agents>(),
        archiving: Default::default(),
        workspaces: Workspaces::new([project("repo")], ["one", "two"].map(workspace)),
        agents_progress: Progress::Ready,
        workspaces_progress: Progress::Ready,
    }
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
    assert!(app.is_there(&list::tab(&Subject::Agent("b".into()))));
    assert!(app.is_there(&names::CHAT_LOADING));

    app.load("a", Status::Ready, true);
    assert!(!app.is_there(&names::CHAT_LOADING));

    app.driver.click(&list::tab(&Subject::Agent("b".into())));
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
    app.driver.wait(std::time::Duration::from_secs(1));
    app.driver.click(&row("one"));
    app.driver.wait(std::time::Duration::from_secs(1));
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

fn file_tab(path: &str) -> Name {
    list::tab(&Subject::File(path.into()))
}

/// Workspace "one" with an agent, and with these files in tabs from the last time.
fn with_files(files: &[Value]) -> App {
    let tab = |file: &Value| {
        let mut target = file.clone();
        target["kind"] = "file".into();
        json!({ "tabId": file["path"], "target": target, "createdAt": 0 })
    };
    let main = json!({ "id": "main", "tabs": files.iter().map(tab).collect::<Vec<_>>() });
    let layout = json!({ "root": { "kind": "pane", "pane": main }, "focusedPaneId": "main" });
    let state = json!({ "layoutByWorkspace": { "host:one": layout } });
    let kept = Rc::new(Memory::default());
    let text = json!({ "state": state, "version": 2 }).to_string();
    kept.write("workspace-layout-state", &text);
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app
}

fn of_files(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| !told.starts_with("view") && !told.starts_with("keep"));
    told
}

#[test]
fn a_file_is_shown_in_its_tab() {
    let mut app = with_files(&[json!({ "path": "src/a.rs" }), json!({ "path": "/etc/b" })]);
    // The one that was opened last. It is outside of the workspace.
    assert_eq!(of_files(&app), ["open /etc/b in /", "look at /etc/b"]);
    assert!(app.is_there(&file::FILE_LOADING));
    app.find_file("/etc/b", "one\ntwo");
    assert_eq!(of_files(&app), ["read /etc/b"]);
    assert_eq!(app.label(&file::FILE_LINES).as_deref(), Some("2 lines"));

    // Somebody else writes it.
    let texts = app.asked.texts.clone();
    texts.borrow_mut().insert("/etc/b".into(), "one".into());
    app.tell_file("/etc/b", News::Changed);
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.label(&file::FILE_LINES).as_deref(), Some("1 lines"));
    // What there was to see of it stays.
    app.tell_file("/etc/b", News::Deleted);
    assert!(app.is_there(&file::EDITOR));
    app.asked.take();

    app.driver.click(&file_tab("src/a.rs"));
    let told = of_files(&app);
    assert_eq!(
        told,
        ["open src/a.rs in /repo", "leave /etc/b", "look at src/a.rs"]
    );
    app.tell_file("src/a.rs", News::Shown(open::Shown::Missing));
    assert_eq!(
        app.label(&file::FILE_MESSAGE).as_deref(),
        Some("File not found")
    );
    app.driver.click(&file::FILE_RETRY);
    assert_eq!(of_files(&app), ["retry src/a.rs"]);
    app.tell_while(vec![agent("a", "one", &json!({}))], false);
    assert_eq!(
        app.label(&file::FILE_MESSAGE).as_deref(),
        Some("Host disconnected")
    );
}

#[test]
fn the_tab_of_a_file_closes_without_a_question() {
    let mut app = with_files(&[json!({ "path": "a.rs" }), json!({ "path": "b.rs" })]);
    let cross = list::close_tab(&Subject::File("b.rs".into()));
    app.driver.hover(&file_tab("b.rs"));
    app.driver.click(&cross);
    assert!(!app.is_there(&file_tab("b.rs")));
    let open: Vec<_> = app.asked.files.borrow().keys().cloned().collect();
    assert!(open.is_empty(), "{open:?}, but the chat is to the right");
}

#[test]
fn the_paths_of_a_file_can_be_copied() {
    let mut app = with_files(&[json!({ "path": "src/a.rs" }), json!({ "path": "~/b" })]);
    let mut copy = |path: &str, item: &str| {
        let own = Subject::File(path.into());
        let item = list::tab_menu_item(&own, item);
        app.driver.right_click(&list::tab(&own));
        if !app.is_there(&item) {
            app.driver.press("escape");
            return None;
        }
        app.driver.click(&item);
        app.driver.update(|_, cx| cx.read_from_clipboard()?.text())
    };
    let copied = copy("src/a.rs", "copy-path");
    assert_eq!(copied.as_deref(), Some("/repo/src/a.rs"));
    let copied = copy("src/a.rs", "copy-relative-path");
    assert_eq!(copied.as_deref(), Some("src/a.rs"));
    assert_eq!(copy("~/b", "copy-path").as_deref(), Some("~/b"));
    assert_eq!(copy("~/b", "copy-relative-path"), None);
}

#[test]
fn a_file_opens_at_its_line() {
    let kept = json!({ "path": "a.rs", "lineStart": 70 });
    let mut app = with_files(&[kept]);
    app.find_file("a.rs", &"x\n".repeat(99));
    let cursor = app.label(&file::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 70, column 1"));
}

#[test]
fn a_chat_and_a_text_lead_to_files() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    let detail = json!({ "type": "read", "filePath": "/repo/docs/a.md", "content": "x" });
    let call = ToolCall {
        provider: "mock".into(),
        call_id: "call".into(),
        name: "Read".into(),
        mcp: None,
        status: ToolStatus::Completed,
        detail: from(detail),
        metadata: None,
        agent_message: None,
    };
    let call = Row {
        id: "call".into(),
        position: None,
        turn: None,
        time: Time(0),
        metrics: vec![],
        content: Content::ToolCall(Box::new(call)),
    };
    app.load_rows("a", vec![call]);
    app.driver.wait(Duration::from_millis(200));
    let own = chat::call("call");
    app.driver.hover(&chat::toggle(&own));
    app.driver.wait(Duration::from_millis(200));
    app.asked.take();
    app.driver.click(&chat::open_file(&own));
    assert_eq!(
        of_files(&app),
        ["open docs/a.md in /repo", "look at docs/a.md"]
    );
    app.find_file("docs/a.md", "[there](b.rs#L2)\n\n![c](c.svg)");
    assert_eq!(
        of_files(&app),
        ["read docs/a.md", "read /repo/docs/c.svg in /repo"]
    );
    let page = app.driver.find(&file::MARKDOWN).expect("the page");
    app.driver.click_at(page.origin + point(px(12.), px(12.)));
    assert_eq!(
        of_files(&app),
        [
            "open docs/b.rs in /repo",
            "leave docs/a.md",
            "look at docs/b.rs"
        ]
    );
}
