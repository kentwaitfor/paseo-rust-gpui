//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{ClipboardItem, Entity, Image, ImageFormat, Pixels, Size, Task, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::directory::{
    Agent, Agents, OpenTurn, Placement, Progress, Shown, Turn, Workspaces,
};
use paseo_client::prompts::When;
use paseo_client::questions::Failure;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_client::terminals::{List, Place, Terminal};
use paseo_client::upload::{File, LARGEST_FILE};
use paseo_composer_view::names as composer;
use paseo_protocol::{
    ActiveTurnBehavior, AgentPermissionResponse, SessionInboundMessage, SubscribeTerminalRequest,
    TerminalDefaultColors, TerminalInputMessage,
};
use paseo_screens::{Answer, Daemon, FromTerminal, Hear, Screens, Told, Withdrawn, names};
use paseo_terminal::profiles::{Launch, Profile};
use paseo_terminal::session::Abilities;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::find_bar::Names;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::question::{NO, YES};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::{Memory, storage};
use paseo_ui::theme::Preference;
use paseo_ui::toast::TOAST;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{HostId, Subject, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const TIME: &str = "2026-01-01T00:00:00.000Z";

/// Writes down what is asked of it, and says yes to everything unless it is `broken`.
#[derive(Default)]
struct Asked {
    notes: RefCell<Vec<String>>,
    is_broken: Cell<bool>,
    lists: Heard<List>,
    terminals: Heard<FromTerminal>,
    /// It makes no terminals and gives none a name, for this reason.
    refuses: RefCell<Option<String>>,
}

/// What the original's daemon can do with terminals.
const ALL: Abilities = Abilities {
    restores: true,
    owns_sizes: true,
    owns_colors: true,
};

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
        Box::pin(async move { answer })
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
        launch: Option<Launch>,
        _: TerminalDefaultColors,
        cx: &mut gpui::App,
    ) -> Task<Result<Option<Terminal>, String>> {
        let what = launch.map(
            |Launch {
                 name,
                 command,
                 args,
             }| { format!(": {name}, {command} {}", args.join(" ")) },
        );
        self.note(format!(
            "create in {}{}",
            place.workspace,
            what.unwrap_or_default()
        ));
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

    fn start_script(&self, workspace: &str, script: &str) -> Answer<Option<String>> {
        self.note(format!("start {script} in {workspace}"));
        self.answer(Some("run".into()))
    }

    fn stop_script(&self, script: &str, terminal: &str) -> Answer<()> {
        self.note(format!("stop {script} in {terminal}"));
        self.answer(())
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

    fn send(&self, agent: &str, text: String, when: When) -> Answer<()> {
        let how = if when == When::Later { "queue" } else { "send" };
        self.note(format!("{how} {agent}: {text}"));
        self.answer(())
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

    fn withdraw(&self, agent: &str, message: &str, at_once: bool) -> Answer<Withdrawn> {
        let how = if at_once { "cancel" } else { "edit" };
        self.note(format!("{how} {agent} {message}"));
        self.answer(match message {
            "late" => Withdrawn::TooLate,
            _ => Withdrawn::Text("waited".into()),
        })
    }

    fn send_now(&self, agent: &str, message: &str, _: ActiveTurnBehavior) -> Answer<bool> {
        self.note(format!("now {agent} {message}"));
        self.answer(true)
    }

    fn retry_queue(&self, agent: &str) {
        self.note(format!("retry the queue of {agent}"));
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
            terminals: ALL,
            has_queue: true,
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
    directory_with(agents, &json!([]))
}

/// All workspaces have these scripts.
fn directory_with(agents: Vec<Agent>, scripts: &Value) -> Shown {
    let project = |id: &str| {
        from(json!({
            "projectId": id, "projectDisplayName": id, "projectRootPath": "/",
            "projectKind": "git", "projectCustomName": null,
        }))
    };
    let workspace = |id: &str| {
        from(json!({
            "id": id, "projectId": "repo", "projectDisplayName": "repo",
            "projectCustomName": null, "projectRootPath": "/", "workspaceDirectory": "/here", "branch": "feature",
            "projectKind": "git", "workspaceKind": "local_checkout", "name": id,
            "status": "done", "statusEnteredAt": null, "activityAt": null, "diffStat": null,
            "archivingAt": null, "scripts": scripts, "createdAt": TIME,
        }))
    };
    Shown {
        archiving: Arc::default(),
        agents: agents.into_iter().collect::<Agents>(),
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
        ["create", "rename", "close", "start", "stop"]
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
fn a_profile_starts_its_program() {
    let mut app = App::open(WIDE);
    let mine =
        json!({ "id": "p", "name": "Mine", "command": "top", "args": ["-d", "{{{prompt}}}"] });
    let mut told = Told {
        host: Some("host".into()),
        is_connected: true,
        profiles: Profile::all(None),
        directory: directory(vec![]),
        ..Told::default()
    };
    app.follow(told.clone());
    app.driver.click(&row("one"));
    app.list("one", &[]);
    app.driver.click(&list::NEW_TAB);
    for profile in ["claude", "codex", "opencode", "pi"] {
        assert!(app.is_there(&list::terminal_profile(profile)), "{profile}");
    }
    // The user changes them while the menu is open.
    told.profiles = Profile::all(Some(&[from(mine)]));
    app.follow(told.clone());
    assert!(!app.is_there(&list::terminal_profile("claude")));
    app.driver.click(&list::terminal_profile("p"));
    assert_eq!(wanted(&app), ["create in one: Mine, top -d"]);

    // One at a time.
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::terminal_profile("p"));
    app.driver.click(&list::NEW_TERMINAL);
    assert!(wanted(&app).is_empty());
    app.driver.wait(WHILE);
    app.driver.click(&list::terminal_profile("p"));
    assert_eq!(wanted(&app), ["create in one: Mine, top -d"]);

    // It waits for the daemon with what it is to start.
    app.driver.wait(WHILE);
    told.is_connected = false;
    app.follow(told.clone());
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::terminal_profile("p"));
    assert!(wanted(&app).is_empty());
    told.is_connected = true;
    app.follow(told);
    assert_eq!(wanted(&app), ["create in one: Mine, top -d"]);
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
    let picture = Image::from_bytes(ImageFormat::Jpeg, vec![0; bytes]);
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

const FIND: &str = if cfg!(target_os = "macos") {
    "cmd-f"
} else {
    "ctrl-f"
};

fn found(app: &mut App) -> String {
    let status = Names::found(&names::TERMINAL_FIND);
    app.driver
        .heard(&status)
        .and_then(|heard| heard.value)
        .unwrap_or_default()
}

#[test]
fn a_terminal_can_be_searched() {
    let mut app = with_terminal();
    let field = Names::field(&names::TERMINAL_FIND);
    let output = b"\x01\x07One\r\nnone\r\nstone\r\n";
    app.show("t", FromTerminal::Frame(output.as_slice().into()));
    // The keys work also while nothing has the focus.
    app.driver.update(|window, cx| window.blur(cx));
    app.driver.press(FIND);
    assert!(app.driver.has_focus(&field));
    app.driver.type_text("one");
    assert_eq!(found(&mut app), "3 of 3");
    app.driver.press("enter");
    assert_eq!(found(&mut app), "1 of 3");
    app.driver.press("shift-enter shift-enter");
    assert_eq!(found(&mut app), "2 of 3");
    app.driver.type_text("x");
    assert_eq!(found(&mut app), "No matches");
    assert_eq!(app.asked.take(), [""; 0]);

    app.driver.press("backspace escape");
    assert!(!app.is_there(&names::TERMINAL_FIND));
    app.driver.type_text("a");
    assert_eq!(app.asked.take(), ["type t a"]);

    // The text is still there, and is searched again.
    app.driver.press(FIND);
    assert_eq!(found(&mut app), "3 of 3");
    app.show(
        "t",
        FromTerminal::Frame(b"\x01\x07one more".as_slice().into()),
    );
    assert_eq!(found(&mut app), "3 of 3");
    app.driver.wait(Duration::from_millis(250));
    assert_eq!(found(&mut app), "3 of 4");
}

#[test]
fn a_terminal_is_not_searched_below_something_else() {
    let mut app = with_terminal();
    let own = Subject::Terminal("t".into());
    app.driver.right_click(&terminal("t"));
    app.driver.press(FIND);
    app.driver.click(&list::tab_menu_item(&own, "rename"));
    app.driver.wait(Duration::from_millis(50));
    app.driver.press(FIND);
    assert!(!app.is_there(&names::TERMINAL_FIND));

    app.driver.press("escape");
    app.driver.wait(Duration::from_secs(1));
    app.driver.press(FIND);
    assert!(app.is_there(&names::TERMINAL_FIND));
}

#[test]
fn the_bar_does_not_cover_what_it_found() {
    let mut app = with_terminal();
    let mut output = b"\x01\x07left\r\n".to_vec();
    output.resize(output.len() + 70, b' ');
    output.extend(b"\x1b[1;999H\x1b[4Dright");
    app.show("t", FromTerminal::Frame(output.into()));
    app.driver.press(FIND);
    app.driver.type_text("left");
    let top = app.driver.find(&names::TERMINAL_FIND).unwrap().top();
    app.driver.press("backspace backspace backspace backspace");
    app.driver.type_text("right");
    assert_eq!(found(&mut app), "1 of 1");
    let low = app.driver.find(&names::TERMINAL_FIND).unwrap().top();
    assert!(low > top + px(300.), "{top} {low}");
}

/// The same on a phone.
fn with_keys() -> App {
    let mut app = with_terminal();
    app.driver.resize(PHONE);
    app.driver.wait(Duration::from_secs(1));
    app.asked.take();
    app
}

fn typed(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| told.starts_with("type"));
    told
}

#[test]
fn a_phone_has_more_keys_below_a_terminal() {
    let mut app = with_keys();
    let key = names::terminal_key;
    // A web page can't read the clipboard by itself.
    assert!(!app.is_there(&names::TERMINAL_PASTE_KEY));
    app.driver.click(&key("esc"));
    app.driver.click(&key("up"));
    assert_eq!(typed(&app), ["type t \x1b", "type t \x1b[A"]);
    app.driver.click(&key("ctrl"));
    app.driver.click(&key("left"));
    // It went with the key.
    app.driver.click(&key("left"));
    assert_eq!(typed(&app), ["type t \x1b[1;5D", "type t \x1b[D"]);
    app.driver.click(&key("ctrl"));
    app.driver.type_text("cc");
    assert_eq!(typed(&app), ["type t \x03", "type t c"]);
    // A second press takes it back.
    app.driver.click(&key("alt"));
    app.driver.click(&key("alt"));
    app.driver.type_text("x");
    assert_eq!(typed(&app), ["type t x"]);
}

#[test]
fn a_button_gives_the_keyboard_to_the_terminal_and_takes_it() {
    let mut app = with_keys();
    let label = |app: &mut App| app.driver.heard(&names::TERMINAL_KEYBOARD).unwrap().label;
    assert_eq!(label(&mut app).as_deref(), Some("Show keyboard"));
    app.driver.click(&names::TERMINAL_KEYBOARD);
    assert_eq!(label(&mut app).as_deref(), Some("Hide keyboard"));
    app.driver.type_text("a");
    app.driver.click(&names::TERMINAL_KEYBOARD);
    assert_eq!(label(&mut app).as_deref(), Some("Show keyboard"));
    app.driver.type_text("b");
    assert_eq!(typed(&app), ["type t a"]);
}

#[test]
fn a_wide_window_needs_no_more_keys() {
    let mut app = with_terminal();
    assert!(!app.is_there(&names::TERMINAL_KEYS));
    app.driver.resize(PHONE);
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&names::TERMINAL_KEYS));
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
    app.driver.press("escape");
    assert_eq!(app.asked.take(), ["stop a"]);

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
    assert!(app.is_there(&composer::ERROR), "the agent gets it already");
    app.driver.click(&composer::edit("one"));
    assert_eq!(app.written(), "waited");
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

fn script(name: &str, lifecycle: &str) -> Value {
    json!({
        "scriptName": name, "type": "service", "hostname": "h", "port": 3000,
        "lifecycle": lifecycle, "health": null, "terminalId": "run",
    })
}

/// The menu with the scripts of the open workspace, which has no tabs.
fn with_scripts(scripts: &Value) -> App {
    let mut app = with_terminals(&[]);
    app.tell_scripts(scripts);
    app.driver.click(&list::SCRIPTS_BUTTON);
    app
}

impl App {
    fn tell_scripts(&mut self, scripts: &Value) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            terminals: ALL,
            machine: Some("127.0.0.1".into()),
            directory: directory_with(vec![], scripts),
            ..Told::default()
        });
    }

    fn press_script(&mut self, button: &str) {
        self.driver.click(&list::script_button(button, "web"));
        self.driver.wait(Duration::ZERO);
    }
}

#[test]
fn a_script_that_starts_is_to_see() {
    let mut app = with_scripts(&json!([script("web", "stopped")]));
    app.press_script("start");
    assert_eq!(wanted(&app), ["start web in one"]);
    assert!(app.is_there(&terminal("run")));
    // The daemon may tell something else before the list with its terminal.
    app.tell_scripts(&json!([script("web", "running")]));
    assert!(app.is_there(&terminal("run")));
    assert!(!app.is_there(&list::script_button("view", "web")));
    app.list("one", &["run", "t"]);
    assert!(app.is_there(&terminal("run")));
    app.driver
        .click(&Name::new("workspace-scripts-menu-backdrop"));
    app.driver.click(&terminal("t"));
    app.show("t", granted("t"));
    assert!(!app.is_there(&names::TERMINAL_LOADING));
    app.driver.click(&list::SCRIPTS_BUTTON);
    app.press_script("view");
    // This one is to see again, and still waits for the daemon.
    assert!(app.is_there(&names::TERMINAL_LOADING));
    app.list("one", &["t"]);
    assert!(!app.is_there(&terminal("run")));
}

#[test]
fn a_script_restarts_once_it_has_stopped() {
    let running = json!([script("web", "running")]);
    let mut app = with_scripts(&running);
    app.press_script("restart");
    assert_eq!(wanted(&app), ["stop web in run"]);
    app.tell_scripts(&running);
    assert!(wanted(&app).is_empty());
    app.tell_scripts(&json!([script("web", "stopped")]));
    assert_eq!(wanted(&app), ["start web in one"]);
    app.tell_scripts(&json!([script("web", "stopped")]));
    assert!(wanted(&app).is_empty(), "only once");
}

#[test]
fn a_script_that_can_t_be_stopped_does_not_restart() {
    let mut app = with_scripts(&json!([script("web", "running")]));
    app.asked.is_broken.set(true);
    app.press_script("restart");
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&TOAST));
    app.asked.is_broken.set(false);
    app.asked.take();
    app.tell_scripts(&json!([script("web", "stopped")]));
    assert!(wanted(&app).is_empty());
}

#[test]
fn the_address_of_a_service_can_be_copied() {
    let mut app = with_scripts(&json!([script("web", "running")]));
    app.press_script("copy");
    let copied = app.driver.update(|_, cx| cx.read_from_clipboard());
    let copied = copied.and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("http://localhost:3000"));
    assert!(app.is_there(&TOAST));
    assert!(!app.is_there(&list::SCRIPTS_MENU));
}

#[test]
fn the_folder_and_the_branch_of_a_workspace_can_be_copied() {
    let mut app = with_terminals(&[]);
    let mut copied = |item: &Name| {
        app.driver.click(&list::HEADER_MENU_BUTTON);
        app.driver.click(item);
        app.driver.wait(Duration::ZERO);
        assert!(app.is_there(&TOAST));
        let copied = app.driver.update(|_, cx| cx.read_from_clipboard());
        copied.and_then(|item| item.text())
    };
    assert_eq!(copied(&list::COPY_FOLDER).as_deref(), Some("/here"));
    assert_eq!(copied(&list::COPY_BRANCH).as_deref(), Some("feature"));
}
