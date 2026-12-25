//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, Modifiers, Pixels, Size, Task, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::directory::{
    Agent, Agents, Choice, Notice, OpenTurn, Placement, Progress, Shown, Turn, Workspaces,
};
use paseo_client::prompts::When;
use paseo_client::questions::Failure;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_client::terminals::{List, Place, Terminal};
use paseo_client::workspaces::{Archived, Removed};
use paseo_composer_view::names as composer;
use paseo_protocol::{
    ActiveTurnBehavior, AgentPermissionResponse, CreationSnapshotWorkspace, SessionInboundMessage,
    SubscribeTerminalRequest, TerminalInputMessage, WorkspaceArchiveWarning, WorkspaceLabelColor,
    WorkspaceLabelDefinition,
};
use paseo_screens::{
    Added, AddsProjects, Answer, ArchivesWorkspaces, ChangesWorkspaces, Daemon, FromTerminal, Hear,
    Imported, ImportsSessions, LabelsWorkspaces, Matches, Removal, RemovesProjects, Screens, Told,
    Withdrawn, names,
};
use paseo_terminal::session::Abilities;
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::question;
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use paseo_ui::toast;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::adding::{self, Repository, Wish};
use paseo_workspaces::importing::{self, Found, Question, Session, SessionKey};
use paseo_workspaces::{
    Abilities as WorkspaceAbilities, Assignment, GroupKey, HostId, Label, LabelChange, LabelColor,
    LabelName, ProjectHome, State, Subject, WorkspaceKey,
};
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
    lists: Heard<List>,
    terminals: Heard<FromTerminal>,
    is_broken: Cell<bool>,
    /// What would be lost with a workspace, or nothing if the daemon does not say it.
    losses: RefCell<Option<Vec<WorkspaceArchiveWarning>>>,
    /// How the next archives end. All others are done.
    archives: RefCell<VecDeque<Archived>>,
    removals: RefCell<VecDeque<Removed>>,
    /// The workspaces that can't be archived.
    failures: RefCell<BTreeSet<String>>,
}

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

impl AddsProjects for Asked {
    fn find_folders(&self, text: &str) -> Answer<Matches<String>> {
        self.note(format!("find {text}"));
        self.answer(Matches {
            found: vec!["/src/alpha".into(), "/src/alphabet".into()],
            problem: None,
        })
    }

    fn find_repositories(&self, text: &str) -> Answer<Matches<Repository>> {
        self.note(format!("find repositories {text}"));
        let (name, address) = ("owner/alpha", "https://example.com/owner/alpha.git");
        let found = Repository::found("r1".into(), name.into(), address.into(), None);
        self.answer(Matches {
            found: vec![found],
            problem: None,
        })
    }

    fn add_project(&self, wish: &Wish) -> Added {
        self.note(match wish {
            Wish::Open { path } => format!("add {path}"),
            Wish::Clone {
                address, location, ..
            } => format!("clone {address} into {location}"),
            Wish::Create { name, location } => format!("create {name} in {location}"),
        });
        let is_broken = self.is_broken.get();
        Box::pin(async move { if is_broken { Err(None) } else { Ok(()) } })
    }
}

impl ChangesWorkspaces for Asked {
    fn rename_workspace(&self, workspace: &str, title: String) -> Answer<Option<String>> {
        self.note(format!("rename {workspace} to {title}"));
        self.answer(Some(title))
    }

    fn pin_workspace(&self, workspace: &str, is_pinned: bool) -> Answer<()> {
        let what = if is_pinned { "pin" } else { "unpin" };
        self.note(format!("{what} {workspace}"));
        self.answer(())
    }

    fn mark_workspace_read(&self, workspace: &str) -> Answer<()> {
        self.note(format!("read {workspace}"));
        self.answer(())
    }

    fn mark_workspace_unread(&self, workspace: &str) -> Answer<()> {
        self.note(format!("unread {workspace}"));
        self.answer(())
    }
}

impl ArchivesWorkspaces for Asked {
    fn inspect_archive(
        &self,
        workspaces: Vec<String>,
    ) -> Answer<BTreeMap<String, Vec<WorkspaceArchiveWarning>>> {
        self.note(format!("inspect {}", workspaces.join(" ")));
        let Some(losses) = self.losses.borrow().clone() else {
            return Box::pin(std::future::pending());
        };
        let all = workspaces.into_iter().map(|id| (id, losses.clone()));
        self.answer(all.collect())
    }

    fn archive_workspace(&self, workspace: &str, force: bool) -> Answer<Archived> {
        let how = if force { " with all in it" } else { "" };
        self.note(format!("archive {workspace}{how}"));
        if self.failures.borrow().contains(workspace) {
            let why = Failure::TimedOut("It took too long".into());
            return Box::pin(std::future::ready(Err(why)));
        }
        let done = self.archives.borrow_mut().pop_front();
        self.answer(done.unwrap_or(Archived::Done { left_behind: None }))
    }

    fn undo_archive(&self, workspace: &str, before: Box<CreationSnapshotWorkspace>) -> Answer<()> {
        assert_eq!(before.id, workspace);
        self.note(format!("undo {workspace}"));
        self.answer(())
    }
}

impl RemovesProjects for Asked {
    fn remove_project(&self, project: &str, force: bool) -> Answer<Removed> {
        let how = if force { " with all in it" } else { "" };
        self.note(format!("remove {project}{how}"));
        let done = self.removals.borrow_mut().pop_front();
        self.answer(done.unwrap_or(Removed::Done))
    }
}

impl LabelsWorkspaces for Asked {
    fn label_workspace(&self, workspace: &str, own: &Assignment) -> Answer<()> {
        let what = if own.is_assigned { "label" } else { "unlabel" };
        let Label { name, color } = &own.label;
        let label = format!("{} {}", name.as_str(), color.label());
        self.note(format!("{what} {workspace}: {label}"));
        self.answer(())
    }

    fn update_label(&self, change: &LabelChange) -> Answer<()> {
        let name = change.new_name.as_ref().map(LabelName::as_str);
        let color = change.new_color.map(LabelColor::label);
        self.note(format!(
            "change {}: {name:?} {color:?}",
            change.label.as_str()
        ));
        self.answer(())
    }

    fn delete_label(&self, label: &LabelName) -> Answer<()> {
        self.note(format!("delete label {}", label.as_str()));
        self.answer(())
    }

    fn count_labelled(&self, label: &LabelName) -> Answer<u64> {
        self.note(format!("count {}", label.as_str()));
        self.answer(2)
    }
}

impl ImportsSessions for Asked {
    fn list_sessions(&self, question: &Question) -> Answer<Found> {
        self.note(format!("sessions of {}", question.provider));
        let session = Session {
            key: SessionKey {
                provider: question.provider.clone(),
                handle: "s".into(),
            },
            folder: "/".into(),
            title: Some("Sort".into()),
            first_prompt: None,
            last_prompt: None,
            last_activity: Default::default(),
        };
        self.answer(Found {
            sessions: vec![session],
            ..Found::default()
        })
    }

    fn import_session(&self, wish: &importing::Wish) -> Answer<Imported> {
        self.note(format!("import {}", wish.session.handle));
        self.answer(Imported {
            agent: "d".into(),
            folder: wish.folder.clone(),
            workspace: Some("two".into()),
        })
    }

    fn follow_session_providers(&self, folder: Option<Option<&str>>) {
        self.note(format!("providers {folder:?}"));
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

    fn choose(&self, agent: &str, choice: Choice) -> Answer<Option<Notice>> {
        self.note(format!("choose {choice:?} for {agent}"));
        self.answer(None)
    }

    fn follow_providers(&self, folder: Option<&str>) {
        self.folders.borrow_mut().push(folder.map(Into::into));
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
            sessions: importing::Abilities {
                lists: true,
                searches: true,
                fills_workspaces: true,
            },
            projects: adding::Abilities {
                adds: true,
                browses: false,
                clones: true,
                searches_repositories: true,
                creates_folders: true,
            },
            directory: directory(agents),
            ..Told::default()
        });
    }

    fn show_directory(&mut self, directory: Shown) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            sessions: importing::Abilities {
                lists: true,
                searches: true,
                fills_workspaces: true,
            },
            directory,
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
        let terminal = |id: &&str| Terminal {
            id: (*id).into(),
            name: (*id).into(),
            title: None,
            mark: None,
        };
        let list = List {
            progress: Progress::Ready,
            terminals: terminals.iter().map(terminal).collect(),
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

    /// Until sheets have come or gone and searches are over.
    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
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
    directory_with(agents, &["one", "two"])
}

fn directory_with(agents: Vec<Agent>, ids: &[&str]) -> Shown {
    directory_in("/", agents, ids)
}

fn directory_in(folder: &str, agents: Vec<Agent>, ids: &[&str]) -> Shown {
    let project = |id: &str| {
        from(json!({
            "projectId": id, "projectDisplayName": id, "projectRootPath": "/",
            "projectKind": "git", "projectCustomName": null,
        }))
    };
    let workspace = |id: &str| {
        from(json!({
            "id": id, "projectId": "repo", "projectDisplayName": "repo",
            "projectCustomName": null, "projectRootPath": "/", "workspaceDirectory": folder,
            "projectKind": "git", "workspaceKind": "local_checkout", "name": id,
            "status": "done", "statusEnteredAt": null, "activityAt": null, "diffStat": null,
            "archivingAt": null, "scripts": [], "createdAt": TIME,
        }))
    };
    Shown {
        archiving: Arc::default(),
        agents: agents.into_iter().collect::<Agents>(),
        workspaces: Workspaces::new([project("repo")], ids.iter().map(|id| workspace(id))),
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
    // The mouse is still on the row, and Escape is for the card beside it first.
    app.driver.press("escape");
    assert!(app.asked.take().is_empty());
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

fn agent_tab(id: &str) -> Name {
    list::tab(&Subject::Agent(id.into()))
}

const COMMAND_O: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-o",
    Keyboard::Other => "ctrl-o",
};

#[test]
fn a_project_is_added() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.asked.take();
    app.driver.click(&shell::SIDEBAR_ADD_PROJECT);
    app.settle();
    assert!(app.is_there(&list::ADDING));
    app.driver.type_text("alpha");
    app.settle();
    app.driver.press("down enter");
    app.settle();
    // As the original, it searches for nothing until the user pauses.
    let wanted = ["find ", "find alpha", "add /src/alphabet"];
    assert_eq!(app.asked.take(), wanted);
    assert!(!app.is_there(&list::ADDING));

    // It stays as long as it did not work, and does what it is asked again.
    app.asked.is_broken.set(true);
    app.driver.press(COMMAND_O);
    app.settle();
    app.driver.click(&list::ADDING_NEW_FOLDER);
    app.driver.type_text("beta");
    app.driver.press("enter");
    app.settle();
    assert!(app.is_there(&list::ADDING_PROBLEM));
    app.asked.is_broken.set(false);
    app.driver.click(&list::ADDING_SUBMIT);
    app.settle();
    let asked = app.asked.take();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0], asked[1]);
    assert!(asked[0].starts_with("create beta in "), "{asked:?}");
    assert!(!app.is_there(&list::ADDING));
}

/// Opens the sheet over an empty list, with one session in it.
fn with_sessions() -> App {
    let mut app = App::open(WIDE);
    app.tell(vec![]);
    let without = Shown {
        workspaces: Workspaces::default(),
        ..directory(vec![])
    };
    app.show_directory(without);
    app.asked.take();
    app.driver.click(&list::IMPORT_SESSION);
    app.settle();
    assert_eq!(app.asked.take(), ["providers Some(None)"]);
    let screens = app.screens.clone();
    let entry = json!({ "provider": "mock", "status": "ready", "label": "Mock" });
    let catalog = vec![from(entry)].into();
    app.driver.update(|window, cx| {
        screens.update(cx, |screens, cx| {
            screens.follow_session_providers(None, &catalog, window, cx);
        });
    });
    app.settle();
    assert_eq!(app.asked.take(), ["sessions of mock"]);
    app
}

fn session() -> Name {
    list::importing_session(&SessionKey {
        provider: "mock".into(),
        handle: "s".into(),
    })
}

#[test]
fn an_imported_session_opens_once_its_workspace_is_there() {
    let mut app = with_sessions();
    app.driver.click(&session());
    app.settle();
    assert_eq!(app.asked.take(), ["import s", "providers None", "add /"]);
    assert!(!app.is_there(&list::IMPORTING));
    app.tell(vec![agent("c", "two", &json!({}))]);
    app.tell(vec![
        agent("c", "two", &json!({})),
        agent("d", "two", &json!({})),
    ]);
    assert!(app.asked.take().contains(&"view d".to_owned()));
}

/// The user went to another workspace meanwhile.
#[test]
fn an_imported_session_does_not_take_the_user_away() {
    let mut app = with_sessions();
    app.driver.click(&session());
    app.settle();
    let mut only_one = directory(vec![agent("a", "one", &json!({}))]);
    let one = only_one.workspaces.get("one").cloned();
    let project = only_one.workspaces.project("repo").cloned();
    only_one.workspaces = Workspaces::new(project, one);
    app.show_directory(only_one);
    app.driver.click(&row("one"));
    app.asked.take();
    app.tell(agents());
    let asked = app.asked.take();
    assert!(!asked.iter().any(|asked| asked == "view d"), "{asked:?}");
}

#[test]
fn a_session_that_is_not_imported_stays_in_the_sheet() {
    let mut app = with_sessions();
    app.asked.is_broken.set(true);
    app.driver.click(&session());
    app.settle();
    assert_eq!(app.asked.take(), ["import s"]);
    assert!(app.is_there(&session()));
}

fn key(workspace: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: workspace.into(),
    }
}

impl App {
    /// Chooses something from the menu of a row, after a right click.
    fn choose(&mut self, workspace: &str, what: &str) {
        self.driver.right_click(&row(workspace));
        self.settle();
        self.driver.click(&list::menu_item(what, &key(workspace)));
        self.settle();
    }

    fn copied(&mut self) -> Option<String> {
        self.driver
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }

    fn follow_labels(&mut self, all: &[WorkspaceLabelDefinition]) {
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_labels(all, false, window, cx);
            });
        });
        self.settle();
    }

    /// Tells what [`directory`] has, from a daemon that can do everything with a workspace.
    fn tell_able(&mut self, agents: Vec<Agent>) {
        self.tell_all_of(directory(agents));
    }

    fn tell_all_of(&mut self, directory: Shown) {
        self.follow(Told {
            host: Some("host".into()),
            is_connected: true,
            has_times: true,
            workspaces: WorkspaceAbilities {
                pins: true,
                marks_unread: true,
                archives: true,
                tells_losses: true,
                removes_projects: true,
                opens_folders: true,
            },
            has_labels: true,
            directory,
            ..Told::default()
        });
    }
}

#[test]
fn a_workspace_is_pinned_and_marked_from_its_menu() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.asked.take();
    app.choose("two", "pin");
    app.choose("two", "mark-as-unread");
    assert_eq!(app.asked.take(), ["pin two", "unread two"]);
    app.choose("two", "copy-path");
    assert_eq!(app.copied().as_deref(), Some("/"));

    // A daemon that can't do it is not asked.
    app.tell(agents());
    app.driver.right_click(&row("two"));
    app.settle();
    assert!(app.is_there(&list::menu_item("rename", &key("two"))));
    assert!(!app.is_there(&list::menu_item("pin", &key("two"))));
    assert!(!app.is_there(&list::menu_item("mark-as-unread", &key("two"))));
}

#[test]
fn a_folder_opens_in_the_file_manager() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.choose("two", "open-folder");
    assert_eq!(app.driver.opened().as_deref(), Some(Path::new("/")));
    assert_eq!(app.message(), None);
}

#[test]
fn only_a_folder_that_is_there_opens() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    for folder in ["/not/there", "src", file] {
        let mut app = App::open(WIDE);
        app.tell_all_of(directory_in(folder, agents(), &["one", "two"]));
        app.choose("two", "open-folder");
        assert_eq!(app.driver.opened(), None, "{folder}");
        assert_eq!(app.message().as_deref(), Some("Couldn't open folder"));
    }
}

#[test]
fn a_label_is_made_for_a_workspace_and_taken_away() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    let red = |name: &str| WorkspaceLabelDefinition {
        name: name.into(),
        color: WorkspaceLabelColor::Red,
    };
    app.follow_labels(&[red("Urgent")]);
    app.asked.take();
    let urgent = list::label_choice(&LabelName::new("Urgent").unwrap());
    app.choose("two", "labels");
    app.driver.click(&urgent);
    app.settle();
    assert_eq!(app.asked.take(), ["label two: Urgent Red"]);

    app.driver.click(&list::CREATE_LABEL);
    app.settle();
    app.driver.type_text("Later");
    app.asked.is_broken.set(true);
    app.driver.click(&list::SUBMIT_LABEL);
    app.settle();
    assert_eq!(app.asked.take(), ["label two: Later Violet"]);
    let problem = app.driver.heard(&list::LABEL_PROBLEM).unwrap();
    assert_eq!(problem.label.as_deref(), Some("It took too long"));

    app.asked.is_broken.set(false);
    app.driver.click(&list::SUBMIT_LABEL);
    app.settle();
    assert_eq!(app.asked.take(), ["label two: Later Violet"]);
    assert!(!app.is_there(&list::NEW_LABEL));
    assert!(app.is_there(&urgent));
}

/// Opens the sheet from the menu of the list's top, and in it the page of the label "Urgent".
fn edit_urgent(app: &mut App) {
    app.driver.click(&shell::SIDEBAR_DISPLAY);
    app.settle();
    app.driver.click(&list::DISPLAY_LABELS);
    app.settle();
    app.driver.click(&list::MANAGE_LABELS);
    app.settle();
    let edit = list::edit_label(&LabelName::new("Urgent").unwrap());
    app.driver.hover(&edit);
    app.settle();
    app.driver.click(&edit);
    app.settle();
}

#[test]
fn a_label_is_changed_and_deleted_for_all_workspaces() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    let red = |name: &str| WorkspaceLabelDefinition {
        name: name.into(),
        color: WorkspaceLabelColor::Red,
    };
    app.follow_labels(&[red("Urgent")]);
    edit_urgent(&mut app);
    app.asked.take();
    app.driver.click(&list::label_swatch(LabelColor::Teal));
    app.asked.is_broken.set(true);
    app.driver.click(&list::MANAGER_SAVE);
    app.settle();
    assert_eq!(app.asked.take(), [r#"change Urgent: None Some("Teal")"#]);
    let problem = app.driver.heard(&list::MANAGER_PROBLEM).unwrap();
    assert_eq!(problem.label.as_deref(), Some("It took too long"));

    app.driver.click(&list::MANAGER_DELETE);
    app.settle();
    assert_eq!(app.asked.take(), ["count Urgent"]);
    assert!(!app.is_there(&question::QUESTION), "nobody knows how many");

    app.asked.is_broken.set(false);
    app.driver.click(&list::MANAGER_DELETE);
    app.settle();
    let asked = app.driver.heard(&question::QUESTION).unwrap().label;
    assert_eq!(asked.as_deref(), Some("Delete Urgent?"));
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(app.asked.take(), ["count Urgent"]);
    assert!(app.is_there(&list::MANAGER_DELETE), "it is still open");

    app.driver.click(&list::MANAGER_DELETE);
    app.settle();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.asked.take(), ["count Urgent", "delete label Urgent"]);
    assert!(!app.is_there(&list::MANAGER_DELETE));
    assert!(app.is_there(&list::MANAGER));
}

#[test]
fn what_the_list_shows_is_kept_for_the_next_start() {
    // For the button at the top of the sidebar.
    let shows_open = |app: &mut App| {
        let shell = |window: &mut gpui::Window, _: &mut gpui::App| window.root::<Shell>().flatten();
        let shell = app.driver.update(shell).expect("the window shows it");
        (app.driver).update(|_, cx| shell.read(cx).is_display_open())
    };
    for size in [WIDE, PHONE] {
        let mut app = App::open(size);
        app.tell_able(agents());
        if size == PHONE {
            app.driver.click(&shell::MENU_BUTTON);
            app.settle();
        }
        let group = list::group(&GroupKey::State(State::Done));
        assert!(!app.is_there(&group));
        app.driver.click(&shell::SIDEBAR_DISPLAY);
        app.settle();
        assert!(shows_open(&mut app));
        app.driver.click(&list::DISPLAY_GROUPING);
        app.settle();
        app.driver.click(&list::grouping("status"));
        app.settle();
        assert!(!app.is_there(&list::DISPLAY), "a choice closes it");
        assert!(!shows_open(&mut app));
        assert!(app.is_there(&group));
        let kept = app.driver.update(|_, cx| storage(cx).read("sidebar-view"));
        let kept: Value = serde_json::from_str(&kept.unwrap()).unwrap();
        assert_eq!(kept["state"]["groupMode"], "status");

        app.driver.click(&shell::SIDEBAR_DISPLAY);
        app.settle();
        assert!(!app.is_there(&list::DISPLAY_SORT), "states have one order");
    }
}

#[test]
fn a_title_is_written_in_the_list_or_in_a_sheet() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.asked.take();
    app.choose("two", "rename");
    app.driver.type_text("new");
    app.driver.press("enter");
    app.settle();
    assert_eq!(app.asked.take(), ["rename two to new"]);

    app.driver.resize(size(px(900.), px(800.)));
    app.settle();
    app.choose("one", "rename");
    let sheet = list::rename_sheet(&key("one"));
    assert!(app.is_there(&sheet));
    app.driver.type_text("newer");
    app.driver.press("enter");
    app.settle();
    assert_eq!(app.asked.take(), ["rename one to newer"]);
    assert!(!app.is_there(&sheet));
}

#[test]
fn what_is_marked_unread_is_not_seen_until_the_user_turns_to_it() {
    let mut app = App::open(WIDE);
    let news = json!({ "requiresAttention": true, "attentionReason": "finished" });
    app.tell_able(vec![agent("c", "two", &json!({}))]);
    app.driver.click(&row("two"));
    app.load("c", Status::Ready, true);
    app.asked.take();
    app.choose("two", "mark-as-unread");
    app.tell_able(vec![agent("c", "two", &news)]);
    app.settle();
    assert_eq!(app.asked.take(), ["unread two"]);
    app.driver.click(&chat::CHAT);
    assert_eq!(app.asked.take(), ["seen c"]);
}

fn loss(message: &str) -> WorkspaceArchiveWarning {
    from(json!({ "message": message }))
}

/// As the list is once a workspace is archived.
fn without(workspace: &str) -> Shown {
    let mut shown = directory(agents());
    let all = std::mem::take(&mut shown.workspaces);
    let left = all.iter().filter(|own| own.id != workspace).cloned();
    shown.workspaces = Workspaces::new(all.projects().cloned(), left);
    shown
}

impl App {
    fn open_to_archive(losses: &[WorkspaceArchiveWarning]) -> Self {
        let mut app = Self::open(WIDE);
        app.asked.losses.replace(Some(losses.to_vec()));
        app.tell_able(agents());
        app.driver.click(&row("one"));
        app.asked.take();
        app
    }

    /// The message in the sidebar.
    fn message(&mut self) -> Option<String> {
        let kinds = [toast::TOAST, names::ARCHIVED];
        kinds.iter().find_map(|name| self.driver.heard(name)?.label)
    }

    fn archived(&self) -> Vec<String> {
        let mut asked = self.asked.take();
        asked.retain(|one| {
            let starts = ["inspect", "archive", "undo"];
            starts.iter().any(|start| one.starts_with(start))
        });
        asked
    }
}

#[test]
fn a_workspace_with_nothing_to_lose_is_archived_at_once_and_comes_back() {
    let mut app = App::open_to_archive(&[]);
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two", "archive two"]);
    assert!(!app.is_there(&question::QUESTION));
    app.tell_all_of(without("two"));
    app.settle();
    assert_eq!(app.message().as_deref(), Some("Workspace archived"));
    app.driver.click(&names::UNDO_ARCHIVE);
    assert_eq!(app.archived(), ["undo two"]);
    app.settle();
    assert!(!app.is_there(&names::ARCHIVED));

    // There is nothing more to take back.
    app.driver.press("ctrl-z");
    assert!(app.archived().is_empty());
}

#[test]
fn the_keys_archive_the_open_workspace_and_take_back_the_last_one() {
    let mut app = App::open_to_archive(&[]);
    app.driver.press("ctrl-shift-backspace");
    app.settle();
    assert_eq!(app.archived(), ["inspect one", "archive one"]);
    app.tell_all_of(without("one"));
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two", "archive two"]);
    app.driver.press("ctrl-z");
    app.settle();
    assert_eq!(app.archived(), ["undo two"]);

    // The other one is not offered any more.
    app.driver.press("ctrl-z");
    assert!(app.archived().is_empty());
}

#[test]
fn the_offer_to_take_it_back_ends() {
    let mut app = App::open_to_archive(&[]);
    app.choose("two", "archive");
    app.archived();
    app.driver.wait(Duration::from_secs(7));
    app.settle();
    assert!(!app.is_there(&names::ARCHIVED));
    app.driver.press("ctrl-z");
    assert!(app.archived().is_empty());
}

#[test]
fn what_would_be_lost_is_asked_about() {
    let mut app = App::open_to_archive(&[loss("Work is lost")]);
    app.choose("two", "archive");
    assert!(app.is_there(&question::QUESTION));
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(app.archived(), ["inspect two"]);

    // It changed since the daemon looked.
    let blocked = Archived::Blocked(vec![loss("More is lost")]);
    app.asked.archives.borrow_mut().push_back(blocked);
    app.choose("two", "archive");
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(
        app.archived(),
        ["inspect two", "archive two with all in it"]
    );
    assert!(app.is_there(&question::QUESTION));
    assert!(!app.is_there(&names::ARCHIVED));
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.archived(), ["archive two with all in it"]);
    assert_eq!(app.message().as_deref(), Some("Workspace archived"));
}

#[test]
fn a_daemon_that_looks_for_long_is_waited_for() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.asked.take();
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two"]);
    assert!(app.is_there(&list::ARCHIVING));
    app.driver.click(&row("one"));
    app.driver.press("ctrl-shift-backspace");
    app.driver.press("ctrl-shift-backspace");
    assert_eq!(app.archived(), ["inspect one"], "once is enough");
}

#[test]
fn an_archive_that_fails_or_leaves_a_folder_says_so() {
    let mut app = App::open_to_archive(&[]);
    app.asked.is_broken.set(true);
    app.choose("two", "archive");
    assert_eq!(app.message().as_deref(), Some("It took too long"));
    app.asked.is_broken.set(false);
    let left_behind = Some("/src/two".into());
    let done = Archived::Done { left_behind };
    app.asked.archives.borrow_mut().push_back(done);
    app.archived();
    app.choose("two", "archive");
    let text = "Workspace archived. Its folder is still on disk: /src/two";
    assert_eq!(app.message().as_deref(), Some(text));
    app.driver.click(&names::UNDO_ARCHIVE);
    assert_eq!(app.archived(), ["inspect two", "archive two", "undo two"]);
}

#[test]
fn nothing_is_archived_while_the_daemon_is_away() {
    let mut app = App::open_to_archive(&[]);
    app.follow(Told {
        host: Some("host".into()),
        workspaces: WorkspaceAbilities {
            archives: true,
            ..WorkspaceAbilities::default()
        },
        directory: directory(agents()),
        ..Told::default()
    });
    app.asked.take();
    app.driver.press("ctrl-shift-backspace");
    app.settle();
    assert!(app.archived().is_empty());
    assert_eq!(app.message().as_deref(), Some("Host is not connected"));
}

const ALL: [&str; 4] = ["four", "one", "three", "two"];

impl App {
    /// Four workspaces, from top to bottom as in [`ALL`], of which the user has opened the last one.
    fn open_to_select(losses: &[WorkspaceArchiveWarning]) -> Self {
        let mut app = Self::open(WIDE);
        app.asked.losses.replace(Some(losses.to_vec()));
        app.tell_able(agents());
        app.tell_all_of(directory_with(agents(), &ALL));
        app.driver.click(&row("two"));
        app.settle();
        app.asked.take();
        app
    }

    fn click_with(&mut self, workspace: &str, keys: Modifiers) {
        self.driver.click_with(&row(workspace), keys);
        self.settle();
    }

    /// Those with a mark, or `None` if nothing can be picked.
    fn picked(&mut self) -> Option<Vec<&'static str>> {
        self.is_there(&names::SELECTION).then(|| {
            let is_picked = |id: &&str| {
                let heard = self.driver.heard(&row(id)).unwrap();
                assert_eq!(heard.role, "CheckBox");
                heard.toggled.as_deref() == Some("True")
            };
            ALL.into_iter().filter(is_picked).collect()
        })
    }
}

/// Cmd on a Mac, and Ctrl elsewhere.
fn command() -> Modifiers {
    match Keyboard::NATIVE {
        Keyboard::Mac => Modifiers::command(),
        Keyboard::Other => Modifiers::control(),
    }
}

fn archive_keys() -> &'static str {
    match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-shift-backspace",
        Keyboard::Other => "ctrl-shift-backspace",
    }
}

#[test]
fn presses_pick_workspaces_out_one_by_one_or_many_at_once() {
    let mut app = App::open_to_select(&[]);
    app.click_with("one", command());
    app.click_with(
        "three",
        Modifiers {
            shift: true,
            ..command()
        },
    );
    assert_eq!(app.picked(), None);
    app.asked.take();

    let shift = Modifiers::shift();
    app.click_with("one", shift);
    assert_eq!(app.picked().unwrap(), ["one"]);
    app.click_with("two", shift);
    assert_eq!(app.picked().unwrap(), ["one", "three", "two"]);
    app.click_with("three", shift);
    assert_eq!(app.picked().unwrap(), ["one", "three"]);
    app.click_with("four", shift);
    assert_eq!(app.picked().unwrap(), ["four", "one"]);
    app.click_with("two", command());
    app.click_with("one", Modifiers::default());
    assert_eq!(app.picked().unwrap(), ["four", "two"]);
    assert!(app.asked.take().is_empty(), "nothing is opened");

    // Neither the menus of the rows nor their cards are there meanwhile.
    app.driver.hover(&row("one"));
    app.settle();
    assert!(!app.is_there(&list::kebab(&key("one"))));
    assert!(!app.is_there(&list::CARD));
    app.driver.click(&names::SELECTION_EXIT);
    app.settle();
    assert_eq!(app.picked(), None);
}

#[test]
fn escape_and_a_closed_sidebar_end_the_picking() {
    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    assert_eq!(app.picked().unwrap(), ["one"]);
    app.driver.press("escape");
    app.settle();
    assert_eq!(app.picked(), None);
    assert!(app.asked.take().is_empty(), "no agent is stopped");

    app.choose("one", "select");
    let toggle = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    };
    app.driver.press(toggle);
    app.settle();
    app.driver.press(toggle);
    app.settle();
    assert_eq!(app.picked(), None);
}

#[test]
fn what_is_gone_is_not_picked_any_more() {
    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.tell_all_of(directory_with(agents(), &["one", "two"]));
    app.settle();
    let count = app.driver.heard(&names::SELECTION).unwrap().label;
    assert_eq!(count.as_deref(), Some("1 selected"));

    // The keys are for what is picked, also if that is nothing.
    app.click_with("one", Modifiers::default());
    app.driver.press(archive_keys());
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    assert!(app.archived().is_empty());
    assert!(app.is_there(&names::SELECTION));
}

#[test]
fn all_that_is_picked_is_archived_and_comes_back_together() {
    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.driver.press(archive_keys());
    app.settle();
    let asked = ["inspect one three", "archive one", "archive three"];
    assert_eq!(app.archived(), asked);
    assert_eq!(app.picked(), None);
    let text = "2 workspaces archived";
    assert_eq!(app.message().as_deref(), Some(text));
    app.driver.click(&names::UNDO_ARCHIVE);
    app.settle();
    assert_eq!(app.archived(), ["undo one", "undo three"]);
    assert_eq!(app.message(), None);
}

#[test]
fn the_user_is_asked_once_about_all_of_them() {
    let mut app = App::open_to_select(&[loss("Work is lost")]);
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    let asked = app.driver.heard(&question::QUESTION).unwrap().label;
    assert_eq!(asked.as_deref(), Some("Archive 2 workspaces?"));
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(app.archived(), ["inspect one three"]);
    assert_eq!(app.picked().unwrap(), ["one", "three"], "it goes on");

    // One of them changed since the daemon looked.
    let blocked = Archived::Blocked(vec![loss("More is lost")]);
    app.asked.archives.borrow_mut().push_back(blocked);
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    app.driver.click(&question::YES);
    app.settle();
    let asked = app.driver.heard(&question::QUESTION).unwrap().label;
    assert_eq!(asked.as_deref(), Some("Archive \"one\"?"));
    app.archived();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.archived(), ["archive one with all in it"]);
    let text = "2 workspaces archived";
    assert_eq!(app.message().as_deref(), Some(text));
    app.driver.click(&names::UNDO_ARCHIVE);
    assert_eq!(app.archived(), ["undo three", "undo one"]);
}

#[test]
fn the_picking_stays_while_the_daemon_looks_or_if_it_fails() {
    let mut app = App::open_to_select(&[]);
    app.asked.losses.take();
    app.choose("one", "select");
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    app.click_with("three", Modifiers::default());
    app.driver.press("escape");
    app.driver.press(archive_keys());
    app.settle();
    assert_eq!(app.archived(), ["inspect one"]);
    assert_eq!(app.picked().unwrap(), ["one"]);

    let mut app = App::open_to_select(&[]);
    app.choose("one", "select");
    app.asked.is_broken.set(true);
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    assert_eq!(app.message().as_deref(), Some("It took too long"));
    assert_eq!(app.picked().unwrap(), ["one"]);
    app.click_with("three", Modifiers::default());
    assert_eq!(app.picked().unwrap(), ["one", "three"]);
}

#[test]
fn a_part_that_fails_is_told_beside_the_way_back() {
    let mut app = App::open_to_select(&[]);
    app.asked
        .failures
        .borrow_mut()
        .extend(["one", "three"].map(String::from));
    app.choose("one", "select");
    app.click_with("three", Modifiers::default());
    app.click_with("four", Modifiers::default());
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    let text = "Failed to archive 2 workspaces";
    assert_eq!(app.message().as_deref(), Some(text));
    app.archived();
    app.driver.click(&names::UNDO_ARCHIVE);
    assert_eq!(app.archived(), ["undo four"]);

    // Without anything to take back, it is a message like others.
    app.choose("one", "select");
    app.driver.click(&names::SELECTION_ARCHIVE);
    app.settle();
    assert!(!app.is_there(&names::ARCHIVED));
    assert_eq!(app.message().as_deref(), Some("It took too long"));
}

fn project() -> ProjectHome {
    ProjectHome {
        host: HostId("host".into()),
        id: "repo".into(),
    }
}

impl App {
    /// As a page that offers it does. What came of it is in the list then.
    fn remove(&mut self) -> Rc<RefCell<Vec<Removal>>> {
        let ended = Rc::new(RefCell::new(vec![]));
        let (screens, out) = (self.screens.clone(), ended.clone());
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                let then = move |removal, _: &mut _, _: &mut _| out.borrow_mut().push(removal);
                screens.remove_project(&project(), "repo", then, window, cx);
            });
        });
        self.settle();
        ended
    }

    fn removed(&self) -> Vec<String> {
        let mut asked = self.asked.take();
        asked.retain(|one| one.starts_with("inspect") || one.starts_with("remove"));
        asked
    }
}

#[test]
fn a_project_is_removed_once_the_user_agrees() {
    let mut app = App::open_to_archive(&[]);
    let ended = app.remove();
    assert!(app.is_there(&question::QUESTION));
    let again = app.remove();
    assert_eq!(*again.borrow(), [Removal::Busy]);
    app.driver.click(&question::NO);
    app.settle();
    assert_eq!(*ended.borrow(), [Removal::Canceled]);
    assert_eq!(app.removed(), ["inspect one two"]);

    let ended = app.remove();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(*ended.borrow(), [Removal::Removed]);
    assert_eq!(app.removed(), ["inspect one two", "remove repo"]);
}

#[test]
fn a_project_that_is_blocked_is_asked_about_again() {
    let mut app = App::open_to_archive(&[loss("Work is lost")]);
    let blocked = || Removed::Blocked(vec![("two".into(), vec![loss("More is lost")])]);
    app.asked
        .removals
        .borrow_mut()
        .extend([blocked(), blocked()]);
    let ended = app.remove();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(
        app.removed(),
        ["inspect one two", "remove repo with all in it"]
    );
    assert!(app.is_there(&question::QUESTION));
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(app.removed(), ["remove repo with all in it"]);
    assert_eq!(*ended.borrow(), [Removal::Failed]);
    let text = "Failed to remove some workspaces";
    assert_eq!(app.message().as_deref(), Some(text));
}

#[test]
fn the_user_reads_why_a_project_stays() {
    let mut app = App::open_to_archive(&[]);
    app.asked.is_broken.set(true);
    assert_eq!(*app.remove().borrow(), [Removal::Failed]);
    assert_eq!(app.message().as_deref(), Some("It took too long"));

    // An older daemon can't do it. As in Paseo, the user is asked before.
    app.asked.is_broken.set(false);
    app.tell(agents());
    app.asked.take();
    let ended = app.remove();
    app.driver.click(&question::YES);
    app.settle();
    assert_eq!(*ended.borrow(), [Removal::Failed]);
    let text = "Update the host to remove projects.";
    assert_eq!(app.message().as_deref(), Some(text));
    assert!(app.removed().is_empty());
}

#[path = "screens/sidebar.rs"]
mod sidebar;
#[path = "screens/sidebar_order.rs"]
mod sidebar_order;
