//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Pixels, Point, Size, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chat::{Content, Image, Position, Prompt, Reply, Row, Time};
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::directory::{
    Agent, Agents, Choice, Notice, OpenTurn, Placement, Progress, Shown, Tone, Turn, Workspaces,
};
use paseo_client::files::{AboutFile, FileKind, FileRead, Read, ReadFile};
use paseo_client::prompts::{Draft, When};
use paseo_client::questions::Failure;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_client::upload::File;
use paseo_composer_view::names as composer;
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachment, AgentPermissionResponse, AgentRewindMode,
    UploadedFileAttachment,
};
use paseo_screens::{
    Answer, Available, Daemon, Delivery, Fetched, Screens, Setup, Switched, Told, Waited, Web,
    Withdrawn, names,
};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use paseo_ui::toast;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{HostId, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const PICTURE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#;
const TIME: &str = "2026-01-01T00:00:00.000Z";

/// Writes down what is asked of it, and says yes to everything unless it is `broken`.
#[derive(Default)]
struct Asked {
    notes: RefCell<Vec<String>>,
    folders: RefCell<Vec<Option<String>>>,
    is_broken: Cell<bool>,
    /// What a provider says about the next choice.
    notice: Cell<Option<Notice>>,
    /// Its answers do not come.
    is_slow: Cell<bool>,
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

    fn rewind(&self, agent: &str, message: &str, mode: AgentRewindMode) -> Answer<()> {
        self.note(format!("rewind {agent} to {message} with {mode:?}"));
        self.answer(())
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

    fn send_now(&self, agent: &str, message: &str, _: ActiveTurnBehavior) -> Answer<bool> {
        self.note(format!("now {agent} {message}"));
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
        let asked = Rc::new(Asked::default());
        let handle = Rc::new(RefCell::new(None));
        let (daemon, out) = (asked.clone(), handle.clone());
        let driver = Driver::open(size, Preference::Auto, move |window, cx| {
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
        let told = Told {
            host: Some("host".into()),
            is_connected: true,
            has_times: true,
            has_queue: true,
            switches_providers: true,
            directory: Shown {
                agents: agents.into_iter().collect::<Agents>(),
                workspaces: Workspaces::new([project("repo")], ["one", "two"].map(workspace)),
                agents_progress: Progress::Ready,
                workspaces_progress: Progress::Ready,
                ..Shown::default()
            },
            ..Told::default()
        };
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

fn from<T: serde::de::DeserializeOwned>(said: Value) -> T {
    serde_json::from_value(said).expect("what a daemon says")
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
fn a_workspace_that_is_gone_closes() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    app.asked.take();
    let screens = app.screens.clone();
    let told = Told {
        host: Some("host".into()),
        directory: Shown {
            workspaces_progress: Progress::Ready,
            agents_progress: Progress::Ready,
            ..Shown::default()
        },
        ..Told::default()
    };
    app.driver.update(|window, cx| {
        screens.update(cx, |screens, cx| screens.follow(told, window, cx));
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

/// Fills the chat with `a` with this alone.
fn show_row(app: &mut App, content: Content) {
    let said = Row {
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
    };
    let mut open = OpenChat::default();
    open.is_synced = true;
    open.chat.rows.settled = [Arc::new(said)].into_iter().collect();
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
