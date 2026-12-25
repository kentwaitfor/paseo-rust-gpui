//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{ClipboardItem, Entity, Image, ImageFormat, Pixels, Size, Task, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::directory::{
    Agent, Agents, ArchiveWish, Choice, Notice, OpenTurn, Placement, Progress, Shown, Turn, Wanted,
    Workspaces,
};
use paseo_client::files::{AboutFile, FileKind, FileRead, Read, ReadFile};
use paseo_client::prompts::{Draft, When};
use paseo_client::questions::Failure;
use paseo_client::subagents::SubagentKey;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_client::terminals::{List, Place, Terminal};
use paseo_client::upload::{File, LARGEST_FILE};
use paseo_client::workspaces::{Archived, Removed};
use paseo_composer_view::names as composer;
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachment, AgentPermissionResponse, CreationSnapshotWorkspace,
    SessionInboundMessage, SubscribeTerminalRequest, TerminalDefaultColors, TerminalInputMessage,
    UploadedFileAttachment, WorkspaceArchiveWarning, WorkspaceLabelColor, WorkspaceLabelDefinition,
};
use paseo_screens::{
    Added, AddsProjects, Answer, ArchivesWorkspaces, Available, ChangesWorkspaces, Daemon,
    Delivery, FromTerminal, Hear, History, Imported, ImportsSessions, LabelsWorkspaces, Matches,
    Removal, RemovesProjects, Screens, Setup, Switched, Told, Waited, Withdrawn, names,
};
use paseo_terminal::session::Abilities;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::question;
use paseo_ui::question::{NO, YES};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::{Memory, storage};
use paseo_ui::theme::Preference;
use paseo_ui::toast;
use paseo_ui::toast::TOAST;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::adding::{self, Repository, Wish};
use paseo_workspaces::importing::{self, Found, Question, Session, SessionKey};
use paseo_workspaces::{
    Abilities as WorkspaceAbilities, Assignment, HostId, Label, LabelName, ProjectHome, Subject,
    WorkspaceKey,
};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

#[path = "screens/subagents.rs"]
mod subagents;

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const PICTURE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#;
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

    fn archive(&self, wish: ArchiveWish) -> Answer<History> {
        assert_eq!(wish.wanted, Wanted::Archived);
        self.note(format!("archive {}", wish.agent));
        self.answer(History::Same)
    }

    fn archive_all(&self, wishes: Vec<ArchiveWish>) -> Vec<Answer<History>> {
        assert!(wishes.iter().all(|wish| wish.at_once));
        let agents: Vec<_> = wishes.iter().map(|wish| &*wish.agent).collect();
        self.note(format!("archive all {}", agents.join(" ")));
        wishes.iter().map(|_| self.answer(History::Same)).collect()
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
            has_queue: true,
            detaches: true,
            shows_subagents: true,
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
            switches_providers: true,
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
        !app.is_there(&composer::ERROR),
        "the user thought better of it"
    );

    app.driver.click(&composer::ATTACH);
    app.driver.click(&composer::ADD_PICTURE);
    app.driver.choose_files(files.paths(&["a.csv"]));
    assert!(app.is_there(&composer::ERROR));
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

const COMMAND_Z: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-z",
    Keyboard::Other => "ctrl-z",
};
const ARCHIVE: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-shift-backspace",
    Keyboard::Other => "ctrl-shift-backspace",
};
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
    app.driver.press(COMMAND_Z);
    assert!(app.archived().is_empty());
}

#[test]
fn the_keys_archive_the_open_workspace_and_take_back_the_last_one() {
    let mut app = App::open_to_archive(&[]);
    app.driver.press(ARCHIVE);
    app.settle();
    assert_eq!(app.archived(), ["inspect one", "archive one"]);
    app.tell_all_of(without("one"));
    app.choose("two", "archive");
    assert_eq!(app.archived(), ["inspect two", "archive two"]);
    app.driver.press(COMMAND_Z);
    app.settle();
    assert_eq!(app.archived(), ["undo two"]);

    // The other one is not offered any more.
    app.driver.press(COMMAND_Z);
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
    app.driver.press(COMMAND_Z);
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
    app.driver.press(ARCHIVE);
    app.driver.press(ARCHIVE);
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
    app.driver.press(ARCHIVE);
    app.settle();
    assert!(app.archived().is_empty());
    assert_eq!(app.message().as_deref(), Some("Host is not connected"));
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
