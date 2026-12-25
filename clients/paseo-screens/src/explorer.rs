//! What stands at the right of the open workspace: all its files, and what changed in them.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Subscription, Window, div};
use paseo_changes_view::GitButton;
use paseo_git_actions::Archiving;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{Explorer, ExplorerView, FileSpot, WorkspaceKey};
use paseo_workspaces_view::{Chosen, ExplorerRow};

use crate::changes::{ChangesPane, MakeTree};
use crate::daemon::{Can, Daemon};
use crate::repository::{Repository, ToArchive};
use crate::tree::FilesPane;
use crate::waiting;

/// The user wants to see this file in the main area.
pub(crate) struct OpenFile(pub(crate) FileSpot);

pub(crate) enum ExplorerEvent {
    /// The user went to another tab of it.
    Moved,
    Open(FileSpot),
    /// The workspace.
    Archive,
}

/// Everything of it for one workspace. It keeps what the user did there while the app runs.
pub(crate) struct ExplorerPane {
    key: WorkspaceKey,
    daemon: Rc<dyn Daemon>,
    /// How the user left it.
    pub(crate) left: Explorer,
    row: Entity<ExplorerRow>,
    /// Where the workspace is, if the daemon knows.
    folder: Option<String>,
    parts: Parts,
    _chosen: Subscription,
}

/// Each one comes when it is needed, and all go when the workspace gets another folder.
#[derive(Default)]
struct Parts {
    /// Only of the open workspace.
    repository: Option<Entity<Repository>>,
    files: Option<Entity<FilesPane>>,
    changes: Option<Entity<ChangesPane>>,
}

/// What the daemon says about a workspace.
pub(crate) struct Around<'a> {
    pub(crate) folder: Option<&'a str>,
    pub(crate) can: Can,
    pub(crate) is_connected: bool,
    pub(crate) archiving: Archiving,
}

impl EventEmitter<ExplorerEvent> for ExplorerPane {}

impl ExplorerPane {
    pub(crate) fn new(
        key: WorkspaceKey,
        left: Explorer,
        daemon: Rc<dyn Daemon>,
        cx: &mut Context<Self>,
    ) -> Self {
        let row = cx.new(|_| ExplorerRow::default());
        let mut pane = Self {
            key,
            daemon,
            left,
            _chosen: cx.subscribe(&row, |pane, _, Chosen(view), cx| {
                pane.go_to(*view, cx);
                cx.emit(ExplorerEvent::Moved);
            }),
            row,
            folder: None,
            parts: Parts::default(),
        };
        pane.show_row(cx);
        pane
    }

    pub(crate) fn row(&self) -> &Entity<ExplorerRow> {
        &self.row
    }

    /// For the header of the workspace.
    pub(crate) fn button<'a>(&self, cx: &'a gpui::App) -> Option<&'a Entity<GitButton>> {
        let repository = self.parts.repository.as_ref()?;
        Some(repository.read(cx).button())
    }

    fn go_to(&mut self, view: ExplorerView, cx: &mut Context<Self>) {
        self.left.select(view);
        self.show_row(cx);
        cx.notify();
    }

    fn show_row(&mut self, cx: &mut Context<Self>) {
        let (views, selected) = (self.left.views.clone(), self.left.selected);
        self.row.update(cx, |row, cx| row.show(views, selected, cx));
    }

    /// Nothing of a workspace is followed that is not open.
    pub(crate) fn rest(&mut self) {
        self.parts.repository = None;
        self.parts.changes = None;
    }

    pub(crate) fn follow(
        &mut self,
        around: &Around<'_>,
        is_seen: bool,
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
            let own = cx.new(|cx| Repository::new(id, &folder, daemon, cx));
            cx.subscribe(&own, |_, _, _: &ToArchive, cx| {
                cx.emit(ExplorerEvent::Archive);
            })
            .detach();
            own
        });
        let repository = repository.clone();
        repository.update(cx, |own, cx| {
            own.follow(can, is_connected, around.archiving, cx)
        });

        let shown = self.left.selected.filter(|_| is_seen);
        if shown == Some(ExplorerView::Files) {
            self.files(window, cx);
        }
        if let Some(files) = &self.parts.files {
            files.update(cx, |files, cx| files.follow(can, is_connected, window, cx));
        }
        let sees_changes = shown == Some(ExplorerView::Changes);
        if sees_changes && self.parts.changes.is_none() {
            let daemon = self.daemon.clone();
            let folders: MakeTree =
                Rc::new(move |root, cx| daemon.folders(root, Box::new(|_, _| {}), cx));
            let pane = cx.new(|cx| ChangesPane::new(repository, folders, window, cx));
            cx.subscribe(&pane, Self::open_changed).detach();
            self.parts.changes = Some(pane);
            cx.notify();
        }
        if let Some(changes) = &self.parts.changes {
            changes.update(cx, |changes, cx| changes.follow(sees_changes, window, cx));
        }
    }

    fn files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<FilesPane>> {
        if self.parts.files.is_none() {
            let (key, folder) = (self.key.clone(), self.folder.clone()?);
            let daemon = self.daemon.clone();
            let pane = cx.new(|cx| FilesPane::new(key, &folder, &*daemon, window, cx));
            cx.subscribe(&pane, |_, _, OpenFile(file), cx| {
                cx.emit(ExplorerEvent::Open(file.clone()));
            })
            .detach();
            self.parts.files = Some(pane);
            cx.notify();
        }
        self.parts.files.clone()
    }

    fn open_changed(
        &mut self,
        _: Entity<ChangesPane>,
        OpenFile(file): &OpenFile,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ExplorerEvent::Open(file.clone()));
    }

    /// Goes to a file or folder in the tree of all files.
    pub(crate) fn reveal(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(ExplorerView::Files, cx);
        if let Some(files) = self.files(window, cx) {
            files.update(cx, |files, cx| files.reveal(path, window, cx));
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
        }
    }
}
