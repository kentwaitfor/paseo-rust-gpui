//! What stands at the right of the open workspace: all its files, and what changed in them. The tabs
//! with changes belong here too, because both show the same.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, EventEmitter, Subscription, Window, div};
use paseo_attachments::Part;
use paseo_changes::Comparison;
use paseo_changes_view::{Feedback, GitButton, Layout, Place, Recipient, Reviews};
use paseo_client::files::ReadFile;
use paseo_files::Target;
use paseo_git_actions::Archiving;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{
    ChangesTab, Explorer, ExplorerView, FileSpot, Subject, WantedFile, WorkspaceKey,
};
use paseo_workspaces_view::{Chosen, ExplorerRow};

use crate::changes::{ChangesPane, MakeTree};
use crate::commit::CommitPane;
use crate::daemon::{Can, Daemon};
use crate::programs::Near;
use crate::repository::{Repository, ToArchive, Watcher};
use crate::request::RequestPane;
use crate::screens::Clock;
use crate::tree::FilesPane;
use crate::waiting;

/// What the user wants to see in the main area, or to keep.
#[derive(Debug, Clone)]
pub(crate) enum Wanted {
    File(FileSpot),
    /// Everything that changed, at this file if there is one.
    Changes(Option<String>),
    /// The same for a file in the pane at the side.
    ChangesBeside(String),
    FileBeside(FileSpot),
    Commit(String),
    /// In the explorer.
    Request,
    /// These go with the next message of any chat.
    Attach(Vec<Part>),
    /// The comments on the changes there go with it.
    Review(Option<Part>),
    /// The changes are not there any more.
    LeaveReview,
    Feedback(Feedback),
    /// Show a file or folder in the program of this device for that. All of its path.
    Reveal(String),
    /// Open a folder in an editor. All of its path.
    EditFolder(String),
    /// On the own device.
    Download(ReadFile),
}

/// Where somebody wants it from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum From {
    /// The tree of all files.
    Files,
    /// What changed.
    Explorer,
    /// With its number.
    Tab(usize),
}

pub(crate) enum ExplorerEvent {
    /// The user went to another tab of it.
    Moved,
    Open(From, Box<Wanted>),
    /// The workspace.
    Archive,
    /// Something is new about its repository.
    Repository,
}

/// Everything of it for one workspace. It keeps what the user did there while the app runs.
pub(crate) struct ExplorerPane {
    key: WorkspaceKey,
    daemon: Rc<dyn Daemon>,
    reviews: Entity<Reviews>,
    /// How the user left it.
    pub(crate) left: Explorer,
    row: Entity<ExplorerRow>,
    /// Where the workspace is, if the daemon knows.
    folder: Option<String>,
    parts: Parts,
    kept: Kept,
    /// Whether a pull request gets a tab as soon as there is one.
    finds_request: bool,
    _chosen: Subscription,
}

/// Each one comes when it is needed, and all go when the workspace gets another folder.
#[derive(Default)]
struct Parts {
    /// Only of the open workspace.
    repository: Option<Entity<Repository>>,
    /// Hears of a pull request.
    hearing: Option<Subscription>,
    files: Option<Entity<FilesPane>>,
    changes: Option<Entity<ChangesPane>>,
    request: Option<Entity<RequestPane>>,
    all_changes: BTreeMap<ChangesTab, InTab>,
    commits: BTreeMap<String, Entity<CommitPane>>,
}

/// All changes in a tab.
struct InTab {
    number: usize,
    pane: Entity<ChangesPane>,
    /// The file that it went to last.
    went_to: Option<WantedFile>,
}

/// What stays while another workspace is open.
#[derive(Default)]
struct Kept {
    comparison: Comparison,
    explorer: Layout,
    tabs: BTreeMap<ChangesTab, Layout>,
    /// Where the changes were to see before.
    seen: BTreeSet<Watcher>,
}

/// What the daemon says about a workspace.
pub(crate) struct Around<'a> {
    pub(crate) folder: Option<&'a str>,
    pub(crate) can: Can,
    pub(crate) is_connected: bool,
    pub(crate) clock: &'a Clock,
    pub(crate) archiving: Archiving,
    /// The tabs that stay as they are.
    pub(crate) tabs: Vec<&'a Subject>,
    /// Those that are to see.
    pub(crate) shown: Vec<&'a Subject>,
    /// Where to go in the tab of changes.
    pub(crate) changed: Option<&'a BTreeMap<ChangesTab, WantedFile>>,
    /// The agents that have a tab.
    pub(crate) agents: Vec<Recipient>,
    /// The programs that open files.
    pub(crate) near: Near,
}

/// What can be seen now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen {
    pub(crate) explorer: bool,
    pub(crate) tab: bool,
    /// There is room for the explorer beside the tabs.
    pub(crate) is_wide: bool,
}

impl EventEmitter<ExplorerEvent> for ExplorerPane {}

impl ExplorerPane {
    pub(crate) fn new(
        key: WorkspaceKey,
        left: Explorer,
        daemon: Rc<dyn Daemon>,
        reviews: Entity<Reviews>,
        cx: &mut Context<Self>,
    ) -> Self {
        let row = cx.new(|_| ExplorerRow::default());
        let mut pane = Self {
            key,
            daemon,
            reviews,
            left,
            _chosen: cx.subscribe(&row, |pane, _, Chosen(view), cx| {
                pane.go_to(*view, cx);
                cx.emit(ExplorerEvent::Moved);
            }),
            row,
            folder: None,
            parts: Parts::default(),
            kept: Kept::default(),
            finds_request: false,
        };
        pane.show_row(cx);
        pane
    }

    pub(crate) fn row(&self) -> &Entity<ExplorerRow> {
        &self.row
    }

    pub(crate) fn repository(&self) -> Option<&Entity<Repository>> {
        self.parts.repository.as_ref()
    }

    /// For the header of the workspace.
    pub(crate) fn button<'a>(&self, cx: &'a gpui::App) -> Option<&'a Entity<GitButton>> {
        let repository = self.parts.repository.as_ref()?;
        Some(repository.read(cx).button())
    }

    /// What Git can do in it. `None` without Git.
    pub(crate) fn git<'a>(&self, cx: &'a App) -> Option<&'a Entity<GitButton>> {
        let repository = self.parts.repository.as_ref()?.read(cx);
        repository.is_git().then(|| self.button(cx))?
    }

    pub(crate) fn go_to(&mut self, view: ExplorerView, cx: &mut Context<Self>) {
        self.left.select(view);
        self.show_row(cx);
        cx.notify();
    }

    fn show_row(&mut self, cx: &mut Context<Self>) {
        let (views, selected) = (self.left.views.clone(), self.left.selected);
        let repository = self.parts.repository.as_ref();
        let title = repository.map(|own| own.read(cx).request_title());
        let title = title.unwrap_or_default();
        self.row
            .update(cx, |row, cx| row.show(views, selected, title, cx));
    }

    fn look_for_request(&mut self, cx: &mut Context<Self>) {
        let repository = self.parts.repository.as_ref();
        let has_request = repository.is_some_and(|own| own.read(cx).has_request());
        if self.finds_request && has_request && self.left.found_request() {
            cx.emit(ExplorerEvent::Moved);
        }
        self.show_row(cx);
    }

    /// Nothing of a workspace is followed that is not open.
    pub(crate) fn rest(&mut self, cx: &App) {
        self.keep(cx);
        let files = self.parts.files.take();
        self.parts = Parts {
            files,
            ..Parts::default()
        };
    }

    fn keep(&mut self, cx: &App) {
        if let Some(repository) = &self.parts.repository {
            self.kept.comparison = repository.read(cx).comparison();
        }
        if let Some(changes) = &self.parts.changes {
            self.kept.explorer = changes.read(cx).layout().clone();
        }
        for (tab, own) in &self.parts.all_changes {
            let layout = own.pane.read(cx).layout().clone();
            self.kept.tabs.insert(tab.clone(), layout);
        }
    }

    pub(crate) fn follow(
        &mut self,
        around: &Around<'_>,
        seen: Seen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if around.folder.is_some() && self.folder.as_deref() != around.folder {
            self.folder = around.folder.map(String::from);
            self.parts = Parts::default();
            cx.notify();
        }
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let (can, is_connected) = (around.can, around.is_connected);
        let repository = self.parts.repository.get_or_insert_with(|| {
            let (id, daemon) = (&self.key.id, &*self.daemon);
            let comparison = self.kept.comparison;
            let own = cx.new(|cx| Repository::new(id, &folder, comparison, daemon, cx));
            cx.subscribe(&own, |_, _, _: &ToArchive, cx| {
                cx.emit(ExplorerEvent::Archive);
            })
            .detach();
            cx.observe(&own, |_, _, cx| cx.emit(ExplorerEvent::Repository))
                .detach();
            own
        });
        let repository = repository.clone();
        if self.parts.hearing.is_none() {
            let hearing = cx.observe(&repository, |pane, _, cx| pane.look_for_request(cx));
            self.parts.hearing = Some(hearing);
        }
        self.finds_request = seen.explorer || seen.is_wide;
        self.look_for_request(cx);
        repository.update(cx, |own, cx| {
            own.follow(can, is_connected, around.archiving, cx)
        });

        let shown = self.left.selected.filter(|_| seen.explorer);
        if shown == Some(ExplorerView::Files) {
            self.files(window, cx);
        }
        if let Some(files) = &self.parts.files {
            files.update(cx, |files, cx| {
                files.follow((can, &around.near), is_connected, window, cx)
            });
        }
        let sees_changes = shown == Some(ExplorerView::Changes);
        if sees_changes && self.parts.changes.is_none() {
            let repository = repository.clone();
            let pane = self.changes(Watcher::Explorer, None, repository, window, cx);
            self.parts.changes = Some(pane);
            cx.notify();
        }
        if let Some(changes) = &self.parts.changes {
            changes.update(cx, |changes, cx| {
                changes.set_agents(&around.agents, cx);
                changes.set_near(&around.near, cx);
                changes.follow(sees_changes, window, cx);
            });
        }
        let sees_request = shown == Some(ExplorerView::PullRequest);
        if sees_request && self.parts.request.is_none() {
            let (own, clock) = (repository.clone(), around.clock.clone());
            let pane = cx.new(|cx| RequestPane::new(own, clock, window, cx));
            cx.subscribe(&pane, |_, _, wanted: &Wanted, cx| {
                cx.emit(ExplorerEvent::Open(
                    From::Explorer,
                    Box::new(wanted.clone()),
                ));
            })
            .detach();
            self.parts.request = Some(pane);
            cx.notify();
        }
        if let Some(request) = &self.parts.request {
            request.update(cx, |request, cx| request.follow(sees_request, cx));
        }
        self.follow_tabs(around, seen.tab, repository, window, cx);
    }

    /// Those of which the tab is gone, or was not to see for long, go too.
    fn follow_tabs(
        &mut self,
        around: &Around<'_>,
        is_seen: bool,
        repository: Entity<Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs = &around.tabs;
        let shown = match is_seen {
            true => &around.shown[..],
            false => &[],
        };
        let seen = shown.iter().filter_map(|tab| match tab {
            Subject::Changes(tab) => Some(tab),
            _ => None,
        });
        let seen: Vec<_> = seen.collect();
        for tab in &seen {
            self.changes_in(tab, &repository, window, cx);
        }
        for (tab, own) in &mut self.parts.all_changes {
            let is_seen = seen.contains(&tab);
            own.pane.update(cx, |changes, cx| {
                changes.set_agents(&around.agents, cx);
                changes.set_near(&around.near, cx);
                changes.follow(is_seen, window, cx);
            });
            let file = around.changed.and_then(|changed| changed.get(tab));
            if let Some(file) = file.filter(|file| is_seen && own.went_to.as_ref() != Some(*file)) {
                own.pane
                    .update(cx, |changes, cx| changes.show_file(&file.path, cx));
                own.went_to = Some(file.clone());
            }
        }
        self.keep(cx);
        let is_gone = |tab: &ChangesTab| !tabs.contains(&&Subject::Changes(tab.clone()));
        let gone = self.parts.all_changes.extract_if(.., |tab, _| is_gone(tab));
        for (tab, own) in gone.collect::<Vec<_>>() {
            // Another one may get its name.
            if !tab.is_first() {
                self.kept.tabs.remove(&tab);
            }
            self.kept.seen.remove(&Watcher::Tab(own.number));
            cx.emit(ExplorerEvent::Open(
                From::Tab(own.number),
                Box::new(Wanted::LeaveReview),
            ));
        }

        let is_alive = |sha: &String| tabs.contains(&&Subject::Commit(sha.clone()));
        self.parts.commits.retain(|sha, _| is_alive(sha));
        let seen = shown.iter().filter_map(|tab| match tab {
            Subject::Commit(sha) => Some(sha),
            _ => None,
        });
        let seen: Vec<_> = seen.collect();
        for sha in &seen {
            let own = repository.clone();
            let commits = self.parts.commits.entry((*sha).clone());
            commits.or_insert_with(|| cx.new(|cx| CommitPane::new(sha, own, window, cx)));
        }
        repository.update(cx, |repository, cx| {
            repository.watch(Watcher::Commit, !seen.is_empty(), cx);
        });
        for (sha, pane) in &self.parts.commits {
            let is_seen = seen.contains(&sha);
            pane.update(cx, |pane, cx| pane.follow(is_seen, cx));
        }
    }

    fn changes_in(
        &mut self,
        tab: &ChangesTab,
        repository: &Entity<Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.parts.all_changes.contains_key(tab) {
            return;
        }
        let numbers = self.parts.all_changes.values().map(|own| own.number);
        let number = numbers.max().map_or(0, |last| last + 1);
        let layout = self.kept.tabs.get(tab).cloned();
        let pane = self.changes(Watcher::Tab(number), layout, repository.clone(), window, cx);
        let own = InTab {
            number,
            pane,
            went_to: None,
        };
        self.parts.all_changes.insert(tab.clone(), own);
    }

    fn changes(
        &mut self,
        place: Watcher,
        layout: Option<Layout>,
        repository: Entity<Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<ChangesPane> {
        let (from, layout) = match (place, layout) {
            (Watcher::Tab(number), layout) => (From::Tab(number), layout.unwrap_or_default()),
            _ => (From::Explorer, self.kept.explorer.clone()),
        };
        let daemon = self.daemon.clone();
        let folders: MakeTree =
            Rc::new(move |root, cx| daemon.folders(root, Box::new(|_, _| {}), cx));
        // As in Paseo, it starts with its own comments and nothing else.
        if self.kept.seen.insert(place) {
            cx.emit(ExplorerEvent::Open(from, Box::new(Wanted::Review(None))));
        }
        let of = Place {
            host: self.key.host.0.clone(),
            workspace: Some(self.key.id.clone()),
            folder: self.folder.clone().unwrap_or_default(),
        };
        let reviews = (self.reviews.clone(), of);
        let pane =
            cx.new(|cx| ChangesPane::new(place, layout, repository, folders, reviews, window, cx));
        cx.subscribe(&pane, move |_, _, wanted: &Wanted, cx| {
            cx.emit(ExplorerEvent::Open(from, Box::new(wanted.clone())));
        })
        .detach();
        pane
    }

    /// What the tab of changes or of a commit shows, once the folder is known.
    pub(crate) fn tab(&self, subject: &Subject) -> Option<AnyView> {
        match subject {
            Subject::Changes(tab) => {
                let own = self.parts.all_changes.get(tab)?;
                Some(own.pane.clone().into())
            }
            Subject::Commit(sha) => self.parts.commits.get(sha).cloned().map(Into::into),
            _ => None,
        }
    }

    fn files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<FilesPane>> {
        if self.parts.files.is_none() {
            let (key, folder) = (self.key.clone(), self.folder.clone()?);
            let daemon = self.daemon.clone();
            let pane = cx.new(|cx| FilesPane::new(key, &folder, &*daemon, window, cx));
            cx.subscribe(&pane, |_, _, wanted: &Wanted, cx| {
                cx.emit(ExplorerEvent::Open(From::Files, Box::new(wanted.clone())));
            })
            .detach();
            self.parts.files = Some(pane);
            cx.notify();
        }
        self.parts.files.clone()
    }

    /// Goes to a file or folder in the tree of all files.
    pub(crate) fn reveal(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(ExplorerView::Files, cx);
        if let Some(files) = self.files(window, cx) {
            files.update(cx, |files, cx| files.reveal(target, window, cx));
        }
    }
}

impl Render for ExplorerPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().size_full().bg(cx.theme().colors.surface_sidebar);
        match (self.left.selected, &self.folder) {
            (None, _) => place,
            (Some(_), None) => place.child(waiting::no_folder(window, cx)),
            (Some(ExplorerView::Files), _) => place.children(self.parts.files.clone()),
            (Some(ExplorerView::Changes), _) => place.children(self.parts.changes.clone()),
            (Some(ExplorerView::PullRequest), _) => place.children(self.parts.request.clone()),
        }
    }
}
