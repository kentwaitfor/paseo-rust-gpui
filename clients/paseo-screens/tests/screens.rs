//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Pixels, Size, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::directory::{
    Agent, Agents, Choice, Notice, OpenTurn, Placement, Progress, Shown, Turn, Workspaces,
};
use paseo_client::prompts::{Switch, When};
use paseo_client::providers::Catalog;
use paseo_client::questions::Failure;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_composer_view::names as composer;
use paseo_protocol::{ActiveTurnBehavior, AgentPermissionResponse, AgentProfile};
use paseo_screens::{
    Answer, Available, Daemon, Delivery, Screens, Setup, Switched, Told, Withdrawn, names,
};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{HostId, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const TIME: &str = "2026-01-01T00:00:00.000Z";

/// Writes down what is asked of it, and says yes to everything unless it is `broken`.
#[derive(Default)]
struct Asked {
    notes: RefCell<Vec<String>>,
    folders: RefCell<Vec<Option<String>>>,
    is_broken: Cell<bool>,
    /// What the last new profile is made of.
    profile: RefCell<Option<AgentProfile>>,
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

    fn send(
        &self,
        agent: &str,
        text: String,
        switch: Option<Switch>,
        when: When,
    ) -> Pin<Box<dyn Future<Output = Delivery>>> {
        let how = if when == When::Later { "queue" } else { "send" };
        let with = switch.as_ref().map(|switch| {
            let model = switch.model.as_deref().unwrap_or_default();
            format!(" with {} {model}", switch.provider)
        });
        self.note(format!("{how} {agent}: {text}{}", with.unwrap_or_default()));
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
            _ => Withdrawn::Message {
                text: "waited".into(),
                switch: (message == "switches").then(|| from(json!({ "provider": "other" }))),
            },
        })
    }

    fn send_now(&self, agent: &str, message: &str, _: ActiveTurnBehavior) -> Answer<bool> {
        self.note(format!("now {agent} {message}"));
        self.answer(true)
    }

    fn choose(&self, agent: &str, choice: Choice) -> Answer<Option<Notice>> {
        self.note(format!("choose {choice:?} for {agent}"));
        self.answer(None)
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

struct App {
    driver: Driver,
    screens: Entity<Screens>,
    asked: Rc<Asked>,
}

impl App {
    fn open(size: Size<Pixels>) -> Self {
        let asked = Rc::new(Asked::default());
        let handle = Rc::new(RefCell::new(None));
        let (daemon, out) = (asked.clone(), handle.clone());
        let driver = Driver::open(size, Preference::Auto, move |window, cx| {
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
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            has_times: true,
            has_queue: true,
            switches_providers: true,
            keeps_profiles: true,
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
    assert!(app.is_there(&list::tab("b")));
    assert!(app.is_there(&names::CHAT_LOADING));

    app.load("a", Status::Ready, true);
    assert!(!app.is_there(&names::CHAT_LOADING));

    app.driver.click(&list::tab("b"));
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
    app.driver.click(&list::tab("b"));
    app.load("b", Status::Ready, true);
    assert_eq!(app.written(), "");
    app.driver.type_text("To b");
    app.load("a", Status::Ready, true);
    app.driver.click(&list::tab("a"));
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
    app.driver.press("shift-tab");
    assert_eq!(app.asked.take(), [r#"choose Mode("build") for a"#]);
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
