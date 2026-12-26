//! The app with a made-up daemon.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::poll_fn;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Poll, Waker};
use std::time::Duration;

use gpui::{ClipboardItem, Entity, Image, ImageFormat, Pixels, Point, Size, Task, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_chat_view::names as chat;
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_client::creation::{Boundary, NewAgent};
use paseo_client::directory::{
    Agent, Agents, ArchiveWish, Choice, Notice, OpenTurn, Placement, Progress, Shown, Turn, Wanted,
    Workspaces,
};
use paseo_client::files::folders::Found;
use paseo_client::files::{AboutFile, FileKind, FileRead, Folder, Read, ReadFile};
use paseo_client::presence::Focus;
use paseo_client::prompts::{Draft, When};
use paseo_client::questions::Failure;
use paseo_client::references::Found as Reference;
use paseo_client::resume::{self, NoCommand};
use paseo_client::subagents::SubagentKey;
use paseo_client::synced::{self, AgentQueue, Collection};
use paseo_client::terminals::{List, Place, Terminal};
use paseo_client::upload::{File, LARGEST_FILE};
use paseo_composer::profiles::roster::Change;
use paseo_composer_view::names as composer;
use paseo_protocol::{
    ActiveTurnBehavior, AgentAttachment, AgentAttachmentText, AgentPermissionResponse,
    AgentProfile, AgentSnapshotPayload, ListCommandsResponsePayloadCommandsItem,
    SessionInboundMessage, SubscribeTerminalRequest, TerminalDefaultColors, TerminalInputMessage,
    UploadedFileAttachment,
};
use paseo_screens::{
    Answer, Available, Daemon, Delivery, FromTerminal, Hear, History, Screens, SendBehavior,
    SendKey, Sending, Setup, Switched, Told, Waited, Withdrawn, names,
};
use paseo_terminal::profiles::{Launch, Profile};
use paseo_terminal::session::Abilities;
use paseo_ui::device::{Device, PhoneApp};
use paseo_ui::download;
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
use paseo_workspaces::{
    AgentId, Folder as FolderId, FolderKey, HostId, Layouts, OnHost, State, Subject, TerminalId,
    WorkspaceKey,
};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

#[path = "screens/adding.rs"]
mod adding;
#[path = "screens/app_links.rs"]
mod app_links;
#[path = "screens/archived.rs"]
mod archived;
#[path = "screens/archiving.rs"]
mod archiving;
#[path = "screens/arranging.rs"]
mod arranging;
#[path = "screens/attention.rs"]
mod attention;
#[path = "screens/away.rs"]
mod away;
#[path = "screens/background_work.rs"]
mod background_work;
#[path = "screens/browsing.rs"]
mod browsing;
#[path = "screens/center.rs"]
mod center;
#[path = "screens/center_entries.rs"]
mod center_entries;
#[path = "screens/changing.rs"]
mod changing;
#[path = "screens/choosing_host.rs"]
mod choosing_host;
#[path = "screens/commands.rs"]
mod commands;
#[path = "screens/comments.rs"]
mod comments;
#[path = "screens/content_width.rs"]
mod content_width;
#[path = "screens/context.rs"]
mod context;
#[path = "screens/explorer.rs"]
mod explorer;
#[path = "screens/explorer_tabs.rs"]
mod explorer_tabs;
#[path = "screens/files.rs"]
mod files;
#[path = "screens/filtering_hosts.rs"]
mod filtering_hosts;
#[path = "screens/find.rs"]
mod find;
#[path = "screens/focus_mode.rs"]
mod focus_mode;
#[path = "screens/forks.rs"]
mod forks;
#[path = "screens/header_menu.rs"]
mod header_menu;
#[path = "screens/host_subagents.rs"]
mod host_subagents;
#[path = "screens/hosts.rs"]
mod hosts;
#[path = "screens/icons.rs"]
mod icons;
#[path = "screens/importing.rs"]
mod importing;
#[path = "screens/issues.rs"]
mod issues;
#[path = "screens/kept_pictures.rs"]
mod kept_pictures;
#[path = "screens/keys.rs"]
mod keys;
#[path = "screens/labels.rs"]
mod labels;
#[path = "screens/large_box.rs"]
mod large_box;
#[path = "screens/launching.rs"]
mod launching;
#[path = "screens/links.rs"]
mod links;
#[path = "screens/making_panes.rs"]
mod making_panes;
#[path = "screens/marks.rs"]
mod marks;
#[path = "screens/new_agent_box.rs"]
mod new_agent_box;
#[path = "screens/new_agents.rs"]
mod new_agents;
#[path = "screens/new_workspace.rs"]
mod new_workspace;
#[path = "screens/new_workspace_scenarios.rs"]
mod new_workspace_scenarios;
#[path = "screens/outline.rs"]
mod outline;
#[path = "screens/own_commands.rs"]
mod own_commands;
#[path = "screens/pane_commands.rs"]
mod pane_commands;
#[path = "screens/panels.rs"]
mod panels;
#[path = "screens/panes.rs"]
mod panes;
#[path = "screens/phone_menu.rs"]
mod phone_menu;
#[path = "screens/pictures.rs"]
mod pictures;
#[path = "screens/profiles.rs"]
mod profiles;
#[path = "screens/reading.rs"]
mod reading;
#[path = "screens/removing.rs"]
mod removing;
#[path = "screens/rewind.rs"]
mod rewind;
#[path = "screens/scripts.rs"]
mod scripts;
#[path = "screens/selecting.rs"]
mod selecting;
#[path = "screens/senders.rs"]
mod senders;
#[path = "screens/sending.rs"]
mod sending;
#[path = "screens/settings.rs"]
mod settings;
#[path = "screens/setup_notice.rs"]
mod setup_notice;
#[path = "screens/setups.rs"]
mod setups;
#[path = "screens/subagents.rs"]
mod subagents;
#[path = "screens/syncing.rs"]
mod syncing;
#[path = "screens/tasks.rs"]
mod tasks;
#[path = "screens/two_windows.rs"]
mod two_windows;
#[path = "screens/unreachable.rs"]
mod unreachable;
#[path = "screens/web.rs"]
mod web;
#[path = "screens/whereabouts.rs"]
mod whereabouts;
#[path = "screens/workspace_archives.rs"]
mod workspace_archives;
#[path = "screens/writing.rs"]
mod writing;

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const PICTURE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>"#;
const TIME: &str = "2026-01-01T00:00:00.000Z";

/// Writes down what is asked of it, and says yes to everything unless it is `broken`.
struct Asked {
    page: new_workspace::AskedByPage,
    background_work: background_work::Wishes,
    notes: Rc<RefCell<Vec<String>>>,
    /// What it heard of where the user is, apart from the notes.
    focuses: RefCell<Vec<Focus>>,
    explorer: explorer::Folders,
    files: files::Files,
    archive: RefCell<away::Archive>,
    folders: RefCell<Vec<Option<String>>>,
    lists: Heard<List>,
    terminals: Heard<FromTerminal>,
    /// By the folders, who wants to know about their repositories.
    remotes: Heard<Option<String>>,
    forges: Heard<Option<String>>,
    setups: Heard<paseo_screens::FromSetup>,
    /// Whether the file of every project has a setup.
    setup: Cell<Option<bool>>,
    /// How often it was read.
    setups_read: Cell<usize>,
    icons: icons::Given,
    is_broken: Cell<bool>,
    /// What a provider says about the next choice.
    notice: Cell<Option<Notice>>,
    /// Messages are on their way for as long as this is there.
    holds: Rc<RefCell<Option<Waker>>>,
    /// What the last new profile is made of.
    profile: RefCell<Option<AgentProfile>>,
    /// The commands of all agents, or why there are none.
    commands: RefCell<Result<Vec<String>, String>>,
    /// Who asked for them.
    asked_commands: RefCell<Vec<String>>,
    /// What would be lost with a workspace, or nothing if the daemon does not say it.
    losses: RefCell<Option<Vec<paseo_protocol::WorkspaceArchiveWarning>>>,
    /// How the next archives end. All others are done.
    archives: RefCell<VecDeque<paseo_client::workspaces::Archived>>,
    removals: RefCell<VecDeque<paseo_client::workspaces::Removed>>,
    /// The workspaces that can't be archived.
    failures: RefCell<BTreeSet<String>>,
    /// Its answers do not come.
    is_slow: Cell<bool>,
    /// It refuses to archive agents or to make them active again, for this reason.
    keeps_agents: RefCell<Option<&'static str>>,
    has_diverged: Cell<bool>,
    /// The agent takes its time to go back, until this is taken away.
    rewinds_later: Rc<RefCell<Option<Waker>>>,
    /// The daemon takes its time to say what an archive of "one" would lose, until this is taken away.
    inspects_later: Rc<RefCell<Option<Waker>>>,
    /// What is in every file now.
    revision: RefCell<Option<String>>,
    started: Rc<RefCell<Option<Started>>>,
    /// It makes no terminals and gives none a name, for this reason.
    refuses: RefCell<Option<String>>,
    /// The workspace of an agent that is in no list.
    works_in: RefCell<Option<String>>,
}

impl Default for Asked {
    fn default() -> Self {
        Self {
            page: Default::default(),
            background_work: Default::default(),
            icons: Default::default(),
            archive: Default::default(),
            notes: Rc::default(),
            focuses: RefCell::default(),
            explorer: Default::default(),
            files: Default::default(),
            folders: RefCell::default(),
            lists: Heard::default(),
            terminals: Heard::default(),
            remotes: Heard::default(),
            forges: Heard::default(),
            setups: Rc::default(),
            setup: Cell::default(),
            setups_read: Cell::default(),
            is_broken: Cell::default(),
            notice: Cell::default(),
            holds: Rc::default(),
            profile: RefCell::default(),
            commands: RefCell::new(Ok(vec![])),
            asked_commands: RefCell::default(),
            losses: RefCell::default(),
            archives: RefCell::default(),
            removals: RefCell::default(),
            failures: RefCell::default(),
            is_slow: Cell::default(),
            refuses: RefCell::default(),
            started: Rc::default(),
            keeps_agents: RefCell::default(),
            has_diverged: Cell::default(),
            rewinds_later: Rc::default(),
            inspects_later: Rc::default(),
            revision: RefCell::default(),
            works_in: RefCell::default(),
        }
    }
}

/// Waits as long as there is something to wake.
async fn until_taken(waits: Rc<RefCell<Option<Waker>>>) {
    poll_fn(|cx| match &mut *waits.borrow_mut() {
        Some(waker) => {
            waker.clone_from(cx.waker());
            Poll::Pending
        }
        None => Poll::Ready(()),
    })
    .await;
}

/// What becomes of a new agent.
enum Started {
    Waits(Waker),
    Done(Result<String, Failure>),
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
/// Who listens, each with a mark of its own.
type Heard<T> = Rc<RefCell<BTreeMap<String, (Rc<()>, Hear<T>)>>>;

/// Listens until the task is dropped, or until another listens to the same.
fn listen<T: 'static>(all: &Heard<T>, id: String, hear: Hear<T>, cx: &mut gpui::App) -> Task<()> {
    struct Listening<T>(Heard<T>, String, Rc<()>);
    impl<T> Drop for Listening<T> {
        fn drop(&mut self) {
            let mut all = self.0.borrow_mut();
            if all
                .get(&self.1)
                .is_some_and(|own| Rc::ptr_eq(&own.0, &self.2))
            {
                all.remove(&self.1);
            }
        }
    }
    let mark = Rc::new(());
    all.borrow_mut().insert(id.clone(), (mark.clone(), hear));
    let listening = Listening(all.clone(), id, mark);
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

/// These, or that there are none.
fn all<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let ids: Vec<_> = ids.collect();
    if ids.is_empty() {
        "nothing".into()
    } else {
        ids.join(" ")
    }
}

impl Daemon for Asked {
    fn reach_again(&self) {
        self.note("reach again".into());
    }

    fn view(&self, agents: &BTreeSet<AgentId>) {
        self.note(format!("view {}", all(agents.iter().map(AgentId::as_str))));
    }

    fn set_focus(&self, focus: Focus) {
        self.focuses.borrow_mut().push(focus);
    }

    fn keep_open(&self, agents: Vec<AgentId>) {
        let agents: Vec<_> = agents.iter().map(AgentId::as_str).collect();
        self.note(format!("keep {}", agents.join(" ")));
    }

    fn load_older(&self, agent: &AgentId) {
        self.note(format!("older {agent}"));
    }

    fn view_subagents(&self, subagents: &BTreeSet<SubagentKey>) {
        let ids = subagents.iter().map(|subagent| &*subagent.id);
        self.note(format!("view inside {}", all(ids)));
    }

    fn load_older_of_subagent(&self, subagent: &SubagentKey) {
        self.note(format!("older inside {}", subagent.id));
    }

    fn retry(&self, agent: &AgentId) {
        self.note(format!("retry {agent}"));
    }

    fn clear_attention(&self, agent: &AgentId) -> Answer<()> {
        self.note(format!("seen {agent}"));
        self.answer(())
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
        id: &TerminalId,
        title: &str,
        cx: &mut gpui::App,
    ) -> Task<Result<(), String>> {
        self.note(format!("rename {id} {title}"));
        self.answer_later((), cx)
    }

    fn close_terminal(&self, id: &TerminalId) {
        self.note(format!("close {id}"));
    }

    fn close_terminals(&self, ids: Vec<TerminalId>) {
        let ids: Vec<_> = ids.iter().map(TerminalId::as_str).collect();
        self.note(format!("close all {}", ids.join(" ")));
    }

    fn start_script(&self, workspace: &str, script: &str) -> Answer<Option<String>> {
        self.note(format!("start {script} in {workspace}"));
        self.answer(Some("run".into()))
    }

    fn stop_script(&self, script: &str, terminal: &TerminalId) -> Answer<()> {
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
        agent: &AgentId,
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
        let holds = self.holds.clone();
        Box::pin(async move {
            poll_fn(|cx| match &mut *holds.borrow_mut() {
                Some(waker) => {
                    *waker = cx.waker().clone();
                    Poll::Pending
                }
                None => Poll::Ready(()),
            })
            .await;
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

    fn list_commands(
        &self,
        agent: &AgentId,
        setup: Option<&Setup>,
    ) -> Answer<Vec<ListCommandsResponsePayloadCommandsItem>> {
        // The name of a new agent is another one each time.
        let whose = setup.map_or(agent.to_string(), |setup| json!(setup).to_string());
        self.asked_commands.borrow_mut().push(whose);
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

    fn find_file(&self, folder: &str, ending: &str) -> Answer<Option<String>> {
        self.note(format!("find {ending} in {folder}"));
        self.answer(self.files.find(ending))
    }

    fn find_agent(&self, agent: &AgentId) -> Answer<Option<String>> {
        self.note(format!("find agent {agent}"));
        self.answer(self.works_in.borrow().clone())
    }

    fn list_folder(&self, workspace: &str, path: &str) -> Answer<Folder> {
        self.note(format!("list {path} in {workspace}"));
        self.files.list(path)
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

    fn open_file(
        &self,
        file: ReadFile,
        hear: Hear<paseo_client::files::open::News>,
        cx: &mut gpui::App,
    ) -> Rc<dyn paseo_screens::OpenFile> {
        self.note(format!("open {} in {}", file.path, file.workspace));
        self.files.open(file, self.notes.clone(), hear, cx)
    }

    fn read_file(&self, file: ReadFile) -> Answer<Read> {
        let (path, folder) = (file.path, file.workspace);
        self.note(match &file.unless {
            Some(known) => format!("read {path} in {folder} unless {known}"),
            None => format!("read {path} in {folder}"),
        });
        let revision = self.revision.borrow().clone();
        let about = AboutFile {
            path,
            kind: FileKind::Image,
            mime: "image/svg+xml".into(),
            size: PICTURE.len() as u64,
            modified_at: String::new(),
            revision,
        };
        if file.unless.is_some() && file.unless == about.revision {
            return self.answer(Read::Same(about));
        }
        let bytes = Arc::from(PICTURE);
        self.answer(Read::File(FileRead { about, bytes }))
    }

    fn keep_files(&self, files: Vec<File>) -> Answer<Vec<UploadedFileAttachment>> {
        let names: Vec<_> = files.iter().map(|file| &*file.name).collect();
        self.note(format!("keep {}", names.join(" ")));
        self.answer(names.into_iter().map(kept).collect())
    }

    fn stop(&self, agent: &AgentId) -> Answer<()> {
        self.note(format!("stop {agent}"));
        self.answer(())
    }

    fn answer(
        &self,
        agent: &AgentId,
        request: &str,
        response: AgentPermissionResponse,
    ) -> Answer<()> {
        let what = match response {
            AgentPermissionResponse::Allow(_) => "allow",
            AgentPermissionResponse::Deny(_) => "deny",
        };
        self.note(format!("{what} {agent} {request}"));
        self.answer(())
    }

    fn archive_subagents(
        &self,
        agent: &AgentId,
        ids: Vec<String>,
        starter: Option<&str>,
    ) -> Answer<()> {
        let starter = starter.map(|starter| format!(" in {starter}"));
        let starter = starter.unwrap_or_default();
        self.note(format!("archive of {agent}{starter}: {}", ids.join(" ")));
        self.answer(())
    }

    fn detach(&self, agent: &AgentId) -> Answer<()> {
        self.note(format!("detach {agent}"));
        self.answer(())
    }

    fn search(
        &self,
        agent: &AgentId,
        query: &str,
        cursor: Option<i64>,
    ) -> Answer<paseo_screens::Page> {
        self.note(format!("search {agent} from {cursor:?}: {query}"));
        let hit = |seq| paseo_chat::find::Hit {
            seq,
            role: paseo_chat::find::Role::Assistant,
            count: 1,
        };
        self.answer(paseo_screens::Page {
            epoch: "epoch".into(),
            hits: vec![hit(1), hit(9)],
            next: None,
        })
    }

    fn list_prompts(&self, agent: &AgentId) -> Answer<paseo_screens::Prompts> {
        self.note(format!("prompts of {agent}"));
        let prompt = |seq| paseo_chat::outline::Prompt {
            seq,
            preview: format!("Prompt {seq}").into(),
        };
        self.answer(paseo_screens::Prompts {
            epoch: "epoch".into(),
            prompts: [prompt(1), prompt(9)].into(),
        })
    }

    fn return_to_end(&self, agent: &AgentId) {
        self.note(format!("end of {agent}"));
    }

    fn jump(&self, agent: &AgentId, to: paseo_client::chat::Place) {
        self.note(format!("jump {agent} to {}", to.seq));
    }

    fn rewind(
        &self,
        agent: &AgentId,
        message: &str,
        mode: paseo_protocol::AgentRewindMode,
    ) -> Answer<()> {
        self.note(format!("rewind {agent} to {message} with {mode:?}"));
        let answer = self.answer(());
        let waits = self.rewinds_later.clone();
        Box::pin(async move {
            until_taken(waits).await;
            answer.await
        })
    }

    fn fork_context(&self, agent: &AgentId, boundary: Boundary) -> Answer<AgentAttachmentText> {
        self.note(format!("fork {agent} at {boundary:?}"));
        self.answer(from(json!({
            "type": "text", "mimeType": "text/plain", "text": "We talked", "title": "Our talk",
            "contextKind": "chat_history",
        })))
    }

    fn reload(&self, agent: &AgentId) -> Answer<History> {
        self.note(format!("reload {agent}"));
        match self.is_slow.get() {
            true => Box::pin(std::future::pending()),
            false => self.archived(),
        }
    }

    fn rename_agent(&self, agent: &AgentId, name: &str) -> Answer<()> {
        self.note(format!("rename {agent} {name}"));
        self.answer(())
    }

    fn resume_command(&self, agent: &AgentSnapshotPayload) -> Result<String, NoCommand> {
        resume::of_agent(agent, &resume::Settings::default())
    }

    fn archive(&self, wish: ArchiveWish) -> Answer<History> {
        // Only what the directory has can come without it.
        let was = if wish.was.is_some() { "" } else { " known" };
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

    fn withdraw(&self, agent: &AgentId, message: &str, at_once: bool) -> Answer<Withdrawn> {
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

    fn send_now(
        &self,
        agent: &AgentId,
        message: &str,
        behavior: ActiveTurnBehavior,
    ) -> Answer<bool> {
        let how = match behavior {
            ActiveTurnBehavior::Interrupt => "interrupt",
            ActiveTurnBehavior::Steer => "now",
        };
        self.note(format!("{how} {agent} {message}"));
        self.answer(true)
    }

    fn choose(&self, agent: &AgentId, choice: Choice) -> Answer<Option<Notice>> {
        self.note(format!("choose {choice:?} for {agent}"));
        self.answer(self.notice.take())
    }

    fn follow_providers(&self, folders: &BTreeSet<FolderId>) {
        let folder = (!folders.is_empty()).then(|| all(folders.iter().map(FolderId::as_str)));
        self.folders.borrow_mut().push(folder);
    }

    fn retry_provider(&self, folder: &FolderId, provider: &str) -> Answer<()> {
        self.note(format!("retry {provider} in {folder}"));
        self.answer(())
    }

    fn retry_queue(&self, agent: &AgentId) {
        self.note(format!("retry the queue of {agent}"));
    }

    fn new_profile_id(&self) -> String {
        "new".into()
    }

    fn change_profiles(&self, change: Change) -> Answer<bool> {
        match change {
            Change::Add(profile) => {
                self.note(format!("add profile {}", profile.id));
                self.profile.replace(Some(profile));
            }
            Change::Replace(profile) => {
                self.note(format!("replace profile {}", profile.id));
                self.profile.replace(Some(profile));
            }
            Change::Remove(id) => self.note(format!("remove profile {id}")),
            other => self.note(format!("{other:?}")),
        }
        self.answer(true)
    }

    fn download(
        &self,
        file: ReadFile,
        mut hear: Hear<download::Progress>,
        cx: &mut gpui::App,
    ) -> Task<Result<(), String>> {
        self.note(format!("download {} in {}", file.path, file.workspace));
        let half = download::Progress::new(5, 10, Duration::from_secs(1));
        hear(half.expect("something to come"), cx);
        self.answer_later((), cx)
    }

    fn folders(
        &self,
        workspace: &str,
        hear: Hear<paseo_client::files::folders::Folders>,
        _: &mut gpui::App,
    ) -> Rc<dyn paseo_screens::Tree> {
        self.explorer.folders(workspace, self.notes.clone(), hear)
    }

    fn checkout(
        &self,
        folder: &str,
        hear: Hear<paseo_screens::FromCheckout>,
        cx: &mut gpui::App,
    ) -> Rc<dyn paseo_screens::Checkout> {
        let refuses = self.refuses.borrow().clone();
        self.explorer
            .checkout(folder, self.notes.clone(), refuses, hear, cx)
    }
}

type View = Box<dyn FnOnce(&mut gpui::Window, &mut gpui::Context<Shell>) -> Shell>;

struct App {
    driver: Driver,
    screens: Entity<Screens>,
    asked: Rc<Asked>,
    /// The daemon that tells the next.
    host: HostId,
}

impl App {
    fn open(size: Size<Pixels>) -> Self {
        Self::open_again(size, &Rc::new(Memory::default()))
    }

    /// The mouse leaves the list, and the card beside a row goes.
    fn look_away(&mut self) {
        self.driver.move_mouse(point(px(900.), px(5.)));
        self.driver.wait(paseo_ui::side_card::GRACE);
        self.driver.wait(paseo_ui::side_card::FADE);
    }

    /// With what the app kept when it ran before.
    fn open_again(size: Size<Pixels>, kept: &Rc<Memory>) -> Self {
        let device = Device {
            storage: kept.clone(),
            ..Device::forgetful()
        };
        Self::open_on(device, size)
    }

    fn open_on(device: Device, size: Size<Pixels>) -> Self {
        Self::open_with(|view| {
            Driver::open_on(device, size, Preference::Auto, move |window, cx| {
                paseo_screens::init(cx);
                view(window, cx)
            })
        })
    }

    /// `open` makes a window with this view.
    fn open_with(open: impl FnOnce(View) -> Driver) -> Self {
        let asked = Rc::new(Asked::default());
        let handle = Rc::new(RefCell::new(None));
        let (daemon, out) = (asked.clone(), handle.clone());
        let driver = open(Box::new(move |window, cx| {
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            let clock = |_: &gpui::App| Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC);
            let screens = Screens::open(&mut shell, daemon, clock, window, cx);
            out.replace(Some(screens));
            shell.start(cx);
            shell
        }));
        let screens = handle.take().expect("it was opened");
        let mut app = Self {
            driver,
            screens,
            asked,
            host: host(),
        };
        app.add_host(&host());
        app
    }

    /// All of them answer in the same way.
    fn add_host(&mut self, host: &HostId) {
        let (screens, daemon) = (self.screens.clone(), self.asked.clone());
        self.driver.update(|_, cx| {
            screens.update(cx, |screens, cx| {
                screens.add_host(host.clone(), daemon, cx);
            });
        });
    }

    fn tell(&mut self, agents: Vec<Agent>) {
        self.tell_while(agents, true);
    }

    fn tell_while(&mut self, agents: Vec<Agent>, is_connected: bool) {
        self.follow(Self::told(agents, is_connected));
    }

    fn told(agents: Vec<Agent>, is_connected: bool) -> Told {
        Told {
            host: Some("host".into()),
            is_connected,
            has_times: true,
            terminals: ALL,
            has_queue: true,
            detaches: true,
            shows_subagents: true,
            sessions: paseo_workspaces::importing::Abilities {
                lists: true,
                searches: true,
                fills_workspaces: true,
            },
            projects: paseo_workspaces::adding::Abilities {
                adds: true,
                browses: false,
                clones: true,
                searches_repositories: true,
                creates_folders: true,
            },
            switches_providers: true,
            keeps_profiles: true,
            directory: directory(agents),
            can: paseo_screens::Can {
                change_files: true,
                duplicate_files: true,
                list_commits: true,
                refresh: true,
                discard: true,
                set_base: true,
                set_auto_merge: true,
                use_other_forges: true,
                tell_checks: paseo_client::checkouts::checks::Telling::All,
            },
            ..Told::default()
        }
    }

    fn follow(&mut self, told: Told) {
        let screens = self.screens.clone();
        let host = self.host.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| screens.follow(&host, told, window, cx));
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
        let host = self.host.clone();
        let chats: chats::Shown = [(agent.to_owned(), chat)].into_iter().collect();
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_chats(&host, chats, window, cx)
            });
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
        let agent = OnHost::new(self.host.clone(), AgentId::new(agent));
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_queue(&agent, queue, window, cx)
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

    /// The short message over the app.
    fn said(&mut self) -> String {
        let heard = self.driver.heard(&TOAST);
        heard.and_then(|heard| heard.label).expect("a message")
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }
}

fn host() -> HostId {
    HostId("host".into())
}

fn folder(path: &str) -> FolderKey {
    OnHost::new(host(), FolderId::new(path))
}

fn tell<T>(all: &Heard<T>, id: &str, what: T, cx: &mut gpui::App) {
    // Who hears it may stop or begin to listen.
    let (mark, mut hear) = all.borrow_mut().remove(id).expect("somebody listens");
    let nobody: Hear<T> = Box::new(|_, _| {});
    all.borrow_mut().insert(id.into(), (mark.clone(), nobody));
    hear(what, cx);
    if let Some(own) = all.borrow_mut().get_mut(id)
        && Rc::ptr_eq(&own.0, &mark)
    {
        own.1 = hear;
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

/// The sidebar takes 320 points of the window, and the row of tabs needs 500.
#[test]
fn a_narrow_place_beside_the_sidebar_has_the_header_of_a_phone() {
    let mut app = App::open(size(px(819.), px(800.)));
    app.tell(agents());
    app.driver.click(&row("one"));
    app.driver.wait(Duration::from_secs(1));
    assert!(app.is_there(&shell::SIDEBAR));
    assert!(app.is_there(&list::SWITCHER_BUTTON));
    assert!(!app.is_there(&list::TABS));

    app.driver.resize(size(px(820.), px(800.)));
    assert!(!app.is_there(&list::SWITCHER_BUTTON));
    assert!(app.is_there(&list::TABS));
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

/// The daemon also says it of the workspace, but that can come much later.
#[test]
fn a_workspace_shows_what_its_agents_do_before_the_daemon_says_it_of_the_workspace() {
    let mut app = App::open(WIDE);
    let running = || Agent {
        turn: Turn::Open(OpenTurn::default()),
        ..agent("b", "one", &json!({ "status": "running" }))
    };
    let request = json!({
        "id": "plan", "provider": "mock", "name": "Plan", "kind": "plan", "title": "Plan",
    });
    let asking = json!({ "pendingPermissions": [request] });
    let shows = |app: &mut App, state| app.is_there(&list::status(state));

    app.tell(vec![agent("a", "one", &asking)]);
    assert!(shows(&mut app, State::NeedsInput));
    app.tell(vec![agent("a", "one", &asking), running()]);
    assert!(shows(&mut app, State::NeedsInput));
    assert!(!shows(&mut app, State::Running));
    app.tell(vec![agent("a", "one", &json!({})), running()]);
    assert!(shows(&mut app, State::Running));
    assert!(!shows(&mut app, State::NeedsInput));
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

/// As Paseo's own test does it with an agent: another name first, then new tabs from the same list.
#[test]
fn on_a_phone_the_list_of_tabs_renames_and_makes_tabs() {
    let mut app = with_terminals(&["t"]);
    app.driver.resize(PHONE);
    app.settle();
    app.driver.click(&list::SWITCHER_BUTTON);
    app.settle();
    app.asked.take();

    let own = Subject::Terminal("t".into());
    app.driver.click(&list::listed_tab_menu_button(&own));
    app.settle();
    let menu = list::listed_tab_menu(&own);
    app.driver.click(&Name::of(menu.as_str(), "rename"));
    app.settle();
    let dialog = names::rename_terminal("t");
    assert!(app.is_there(&dialog));
    app.driver.type_text("Plan");
    app.driver.press("enter");
    app.driver.wait(WHILE);
    app.settle();
    assert_eq!(wanted(&app), ["rename t Plan"]);
    assert!(!app.is_there(&dialog));
    assert!(app.is_there(&list::SWITCHER_NEW_TERMINAL), "it stays");

    app.driver.click(&list::SWITCHER_NEW_AGENT);
    app.settle();
    assert!(!app.is_there(&list::SWITCHER_NEW_AGENT));
    assert!(app.is_there(&composer::TEXT));
    app.driver.click(&list::SWITCHER_BUTTON);
    app.settle();
    assert!(app.is_there(&list::SWITCHER_NEW_AGENT));
    app.driver.press("escape");
    app.settle();
    assert!(!app.is_there(&list::SWITCHER_NEW_AGENT));
}

#[test]
fn a_tab_has_the_keyboard_after_its_menu() {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    app.asked.take();
    app.driver.right_click(&terminal("t"));
    app.driver.press("escape");
    app.driver.type_text("x");
    assert!(app.asked.take().is_empty(), "the terminal hears nothing");
    assert!(app.driver.has_focus(&terminal("t")));
}

const SURFACE: Name = Name::new("terminal-surface");

/// One that takes what is typed.
fn with_terminal() -> App {
    let mut app = with_terminals(&["t"]);
    app.show("t", granted("t"));
    // The card beside the workspace would take Escape.
    app.look_away();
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
fn the_phone_app_copies_what_is_selected() {
    let mut app = with_keys();
    assert!(!app.is_there(&names::TERMINAL_PASTE_KEY));
    app.driver.update(|_, cx| cx.set_global(PhoneApp(true)));
    app.show("t", FromTerminal::Frame(b"\x01\x07word".as_slice().into()));
    assert!(app.is_there(&names::TERMINAL_PASTE_KEY));
    assert!(!app.is_there(&names::TERMINAL_COPY_KEY));
    app.driver.right_click(&SURFACE);
    app.driver.click(&names::TERMINAL_SELECT_ALL);
    // The press must not reach the terminal, which would drop the selection.
    app.driver.click(&names::TERMINAL_COPY_KEY);
    let copied = app
        .driver
        .update(|_, cx| cx.read_from_clipboard())
        .and_then(|item| item.text());
    assert_eq!(copied.as_deref().map(str::trim_end), Some("word"));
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
    let kept: Value = serde_json::from_str(&kept.expect("it is kept")).expect("JSON");
    // As in Paseo, other windows learn that it is gone.
    let draft = &kept["state"]["drafts"]["agent:host:a"];
    assert_eq!(draft["input"], json!({ "text": "", "attachments": [] }));
    assert_eq!(draft["lifecycle"], "abandoned");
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
    assert!(!app.is_there(&TOAST), "the user thought better of it");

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
        screens.update(cx, |own, cx| {
            own.follow_providers(folder("/"), nothing, window, cx)
        });
    });
    assert_eq!(model(&mut app), "Select model (Select model)");

    app.asked.take();
    app.driver.click(&composer::TEXT);
    app.asked.notice.set(Some(Notice {
        tone: paseo_client::directory::Tone::Warning,
        text: "From the next turn on".into(),
    }));
    app.driver.press("shift-tab");
    assert_eq!(app.asked.take(), [r#"choose Mode("build") for a"#]);
    app.driver.wait(Duration::from_secs(4));
    assert_eq!(app.said(), "From the next turn on");
    app.driver.click(&composer::MODE);
    assert!(app.is_there(&paseo_ui::picker::PICKER));
}

/// From the original's `composer/index.tsx`.
#[test]
fn what_a_new_provider_does_not_take_can_be_tried_again() {
    let mut app = App::switching(Turn::default());
    app.asked.take();
    app.asked.holds.replace(Some(Waker::noop().clone()));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Go");
    app.driver.press("enter");
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("other", "newest"));
    app.driver.wait(Duration::from_millis(16));
    app.asked.take();
    app.asked.is_broken.set(true);
    let waker = app.asked.holds.take().expect("a message on its way");
    waker.wake();
    app.driver.wait(Duration::from_millis(16));
    let again = [r#"choose Several([Model("newest")]) for a"#];
    assert_eq!(app.asked.take(), again);
    assert!(app.is_there(&composer::ERROR));

    app.driver.click(&composer::CHOOSE_AGAIN);
    assert_eq!(app.asked.take(), again);
    assert!(app.is_there(&composer::ERROR));
    app.asked.is_broken.set(false);
    app.driver.click(&composer::CHOOSE_AGAIN);
    assert!(!app.is_there(&composer::ERROR));
}

impl App {
    /// Opens a chat whose agent can go on with another provider, and chooses a model of that.
    fn switching(turn: Turn) -> Self {
        let mut app = Self::open_chat(turn);
        let model = |provider: &str, id: &str| {
            let of = |id: &str| json!({ "provider": provider, "id": id, "label": id });
            let models = json!([of(id), of("newest")]);
            from(json!({ "provider": provider, "status": "ready", "models": models }))
        };
        let screens = app.screens.clone();
        app.driver.update(|window, cx| {
            let all = vec![model("mock", "small"), model("other", "large")].into();
            screens.update(cx, |own, cx| {
                own.follow_providers(folder("/"), all, window, cx)
            });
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

#[path = "screens/agent_tab.rs"]
mod agent_tab;
#[path = "screens/files_to_chat.rs"]
mod files_to_chat;
#[path = "screens/programs.rs"]
mod programs;
#[path = "screens/request.rs"]
mod request;
#[path = "screens/sheets.rs"]
mod sheets;
#[path = "screens/side.rs"]
mod side;
#[path = "screens/sidebar.rs"]
mod sidebar;
#[path = "screens/sidebar_order.rs"]
mod sidebar_order;
