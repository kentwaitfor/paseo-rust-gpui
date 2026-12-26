//! What a narrow window shows over the tabs of a workspace: files, and what agents started. Which it
//! shows, `paseo-workspaces` decides.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, WeakEntity, Window, div};
use paseo_client::subagents;
use paseo_client::terminals;
use paseo_content::links::{full_path, relative_path};
use paseo_tab_sheets_view::{
    Mark, PaneEvent, PaneHeader, SheetPane, Shown, TabSheets, TabSheetsEvent,
};
use paseo_ui::file_actions::{OpenFileAction, OpenFileOffers};
use paseo_ui::icon::Icon;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::subagents::{Child, Parent};
use paseo_workspaces::{
    AgentKey, Closing, OpensIn, ParentKey, Subject, TabKey, TabSheet, Tabs, ToldOfTree, Wish,
    WorkspaceKey, is_started_here,
};
use paseo_workspaces_view::Track;

use crate::screens::Screens;
use crate::subagents::own_subject;
use crate::terminals::copy;

/// What is in a sheet. It draws after the screens have, so it can ask them for that.
struct Content {
    tab: TabKey,
    screens: WeakEntity<Screens>,
}

impl Render for Content {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Nothing is left to draw once they are gone.
        let content = self
            .screens
            .update(cx, |screens, cx| screens.draw_tab(&self.tab, window, cx));
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .children(content.ok())
    }
}

/// Those of all workspaces, because one stays until the user closes it.
#[derive(Default)]
struct All(BTreeMap<WorkspaceKey, Entity<TabSheets>>);

impl Render for All {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(self.0.values().cloned())
    }
}

/// A subagent in the place of the list that it was chosen from.
struct Page {
    tab: TabKey,
    sheet: TabSheet,
    pane: Entity<SheetPane>,
}

pub(crate) struct Sheets {
    all: Entity<All>,
    /// By whose list it is.
    pages: BTreeMap<ParentKey, Page>,
}

impl Sheets {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            all: cx.new(|_| All::default()),
            pages: BTreeMap::new(),
        }
    }

    /// It draws them over the whole window.
    pub(crate) fn view(&self) -> AnyView {
        self.all.clone().into()
    }

    pub(crate) fn pages(&self) -> impl Iterator<Item = &TabKey> {
        self.pages.values().map(|page| &page.tab)
    }

    /// Adds what is open in the lists of these, and in the lists of that.
    pub(crate) fn add_pages(&self, seen: &mut Vec<TabKey>) {
        let mut at = 0;
        while let Some(tab) = seen.get(at) {
            let page = tab.parent().and_then(|parent| self.pages.get(&parent));
            seen.extend(page.map(|page| page.tab.clone()));
            at += 1;
        }
    }

    pub(crate) fn close_page(&mut self, parent: &ParentKey) {
        self.pages.remove(parent);
    }

    /// Brings one back that the user closed.
    pub(crate) fn stay(&self, tab: &TabKey, window: &mut Window, cx: &mut App) {
        if let Some(own) = self.all.read(cx).0.get(&tab.workspace).cloned() {
            own.update(cx, |own, cx| own.stay(&tab.subject, window, cx));
        }
    }
}

impl Screens {
    /// What is over everything else in the open workspace: a sheet, or else the tab.
    pub(crate) fn front_key(&self) -> Option<TabKey> {
        let shown = self.shown_key()?;
        let sheet = self.shown_tabs()?.sheets().last();
        let front = sheet.map(|sheet| TabKey {
            workspace: shown.workspace.clone(),
            subject: sheet.subject().clone(),
        });
        let mut all = vec![front.unwrap_or(shown)];
        self.sheets.add_pages(&mut all);
        all.pop()
    }

    /// Then it is only for looking. An agent is never in a tab too.
    pub(crate) fn is_in_sheet(&self, agent: &AgentKey) -> bool {
        let is_own = |tab: &TabKey| tab.agent().as_ref() == Some(agent);
        let subject = Subject::Agent(agent.id().to_string());
        let mut tabs = self.tabs.iter();
        self.sheets.pages().any(is_own)
            || tabs.any(|(key, tabs)| key.host == *agent.host() && tabs.is_in_sheet(&subject))
    }

    /// Whether another agent of the same workspace started it.
    fn is_started_here(&self, workspace: &WorkspaceKey, subject: &Subject) -> bool {
        let Subject::Agent(id) = subject else {
            return false;
        };
        let get = |id: &str| self.agent(&workspace.agent(id));
        get(id).is_some_and(|agent| is_started_here(agent, &workspace.host, get))
    }

    /// Goes to it in the open workspace, in a sheet if it belongs there. The user came from another
    /// tab, if there is `from`.
    pub(crate) fn go_to_subject(&mut self, subject: Subject, from: Option<&Subject>) {
        self.go_to_subject_in(OpensIn::Main, subject, from);
    }

    /// The same, where a window with panes has it in this one.
    pub(crate) fn go_to_subject_in(
        &mut self,
        place: OpensIn,
        subject: Subject,
        from: Option<&Subject>,
    ) {
        let Some(key) = &self.selected else {
            return;
        };
        let is_started_here = self.is_started_here(key, &subject);
        let is_compact = self.is_compact;
        let Some(tabs) = self.open_tabs() else {
            return;
        };
        match is_compact {
            true => tabs.go_to_in_narrow(subject, from, is_started_here),
            false => tabs.open_in(place, &Wish::Other(subject), from),
        }
    }

    /// A window that gets wide has tabs for all that was in sheets.
    pub(crate) fn follow_width(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_compact {
            return;
        }
        self.tabs.values_mut().for_each(Tabs::widen);
        for (parent, _) in std::mem::take(&mut self.sheets.pages) {
            if let Some(track) = self.track_of(&parent) {
                track.update(cx, |track, cx| {
                    track.show_page(None, cx);
                    track.close(window, cx);
                });
            }
        }
    }

    pub(crate) fn show_sheets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hold_changed(cx);
        self.sheets_of_open(window, cx);
        let all = self.sheets.all.read(cx).0.clone();
        for (key, view) in all {
            let subjects = self.tabs.get(&key).map(Tabs::sheets).unwrap_or_default();
            let sheets: Vec<_> = subjects.to_vec();
            let shown = sheets.iter().map(|sheet| {
                let tab = TabKey {
                    workspace: key.clone(),
                    subject: sheet.subject().clone(),
                };
                Shown {
                    header: self.header_of(&tab, sheet, cx),
                    content: content(&tab, cx),
                    subject: tab.subject,
                }
            });
            let shown = shown.collect();
            view.update(cx, |view, cx| view.show(shown, window, cx));
        }
        let pages = self.sheets.pages.values();
        let pages = pages.map(|page| (page.pane.clone(), page.tab.clone(), page.sheet.clone()));
        for (pane, tab, sheet) in pages.collect::<Vec<_>>() {
            let header = self.header_of(&tab, &sheet, cx);
            pane.update(cx, |pane, cx| pane.show(header, cx));
        }
    }

    /// A sheet with something that is not saved yet stays until the user closes it.
    fn hold_changed(&mut self, cx: &App) {
        let files = self.files.iter();
        for ((key, path), pane) in files {
            if let Some(tabs) = self.tabs.get_mut(key) {
                tabs.hold_sheet(&Subject::File(path.clone()), pane.read(cx).is_modified(cx));
            }
        }
    }

    /// Those of a workspace come once it is on screen.
    fn sheets_of_open(&mut self, window: &Window, cx: &mut Context<Self>) {
        let open = self.selected.clone().filter(|_| !self.lacks_workspace());
        let all = self.sheets.all.clone();
        let Some(key) = open.filter(|key| !all.read(cx).0.contains_key(key)) else {
            return;
        };
        if self
            .shown_tabs()
            .is_none_or(|tabs| tabs.sheets().is_empty())
        {
            return;
        }
        let view = cx.new(|_| TabSheets::new());
        let own = key.clone();
        cx.subscribe_in(&view, window, move |screens, _, event, window, cx| {
            screens.hear_sheets(&own, event, window, cx);
        })
        .detach();
        all.update(cx, |all, cx| {
            all.0.insert(key, view);
            cx.notify();
        });
    }

    fn header_of(&mut self, tab: &TabKey, sheet: &TabSheet, cx: &mut Context<Self>) -> PaneHeader {
        let (none, nobody) = (terminals::List::default(), subagents::Shown::default());
        let known = self.hosts.at(&tab.workspace.host);
        let known = known.map_or(&nobody, |own| &own.subagents);
        let agent = |id: &str| self.agent(&tab.workspace.agent(id));
        let tabs = self.tabs.get(&tab.workspace);
        let told = ToldOfTree::default();
        let own = tabs.map(|tabs| tabs.tab_of(&tab.subject, agent, &none, known, &told));
        let provider = own.as_ref().and_then(|own| own.provider.clone());
        let title = own.and_then(|own| own.title).unwrap_or_default();
        let file = match &tab.subject {
            Subject::File(path) => Some(path.clone()),
            _ => None,
        };
        PaneHeader {
            mark: match &file {
                Some(_) => Mark::File(title.clone().into()),
                None => Mark::Icon(Icon::of_provider(provider.as_deref().unwrap_or_default())),
            },
            title: title.into(),
            may_be_tab: sheet.may_be_tab(),
            file: file.map(|path| self.offers_of(&path, cx)),
        }
    }

    pub(crate) fn offers_of(&mut self, path: &str, cx: &mut Context<Self>) -> OpenFileOffers {
        let near = self.near_files(cx);
        let folder = self.folder();
        let is_inside = folder.is_some_and(|folder| relative_path(path, folder).is_some());
        OpenFileOffers {
            shows_in_tree: is_inside,
            file_manager: near.file_manager,
            opens_in_default_app: near.opens_by_default,
            downloads: true,
            has_relative_path: is_inside,
        }
    }

    fn hear_sheets(
        &mut self,
        key: &WorkspaceKey,
        event: &TabSheetsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TabSheetsEvent::Close(subject) => {
                // Those of another workspace can't be closed before the user is there.
                if self.selected.as_ref() == Some(key) {
                    self.close_tabs(Closing::Itself, subject, window, cx);
                } else if let Some(tabs) = self.tabs.get_mut(key) {
                    tabs.close_sheet(subject);
                    self.show(window, cx);
                }
            }
            TabSheetsEvent::OpenAsTab(subject) => {
                let tabs = self.tabs.get_mut(key);
                if let Some(tabs) = tabs {
                    let mut sheets = tabs.sheets().iter();
                    let own = sheets.find(|sheet| sheet.subject() == subject).cloned();
                    if let Some(own) = own {
                        tabs.take_out(&own);
                    }
                }
                self.show(window, cx);
            }
            TabSheetsEvent::File(Subject::File(path), action) => {
                self.do_with_file(path, *action, window, cx);
            }
            TabSheetsEvent::File(..) => {}
        }
    }

    pub(crate) fn do_with_file(
        &mut self,
        path: &str,
        action: OpenFileAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = self.folder().unwrap_or_default();
        let (whole, relative) = (full_path(path, folder), relative_path(path, folder));
        match (action, relative) {
            (OpenFileAction::ShowInTree, Some(path)) => self.show_in_files(path, window, cx),
            (OpenFileAction::Reveal, _) => self.reveal_elsewhere(whole, cx),
            (OpenFileAction::OpenInDefaultApp, _) => self.open_by_default(&whole, cx),
            (OpenFileAction::Download, _) => self.download_file(path, cx),
            (OpenFileAction::CopyPath, _) => copy(&whole, "Path", cx),
            (OpenFileAction::CopyRelativePath, Some(path)) => copy(&path, "Relative path", cx),
            // They are only offered for a file of the workspace.
            (OpenFileAction::ShowInTree | OpenFileAction::CopyRelativePath, None) => {}
        }
    }

    /// Those of a list that open in its place.
    pub(crate) fn children_in_place(&self, parent: &ParentKey, track: &Track) -> Vec<Child> {
        let children = track.rows.iter().map(|row| &row.row.child);
        let fits = |child: &&Child| self.sheet_of_child(parent, child).is_some();
        children.filter(fits).cloned().collect()
    }

    fn sheet_of_child(&self, parent: &ParentKey, child: &Child) -> Option<TabSheet> {
        let key = self.selected.as_ref().filter(|_| self.is_compact)?;
        let subject = match child {
            Child::Agent(key) => Subject::Agent(key.id().to_string()),
            Child::OfProvider(id) => own_subject(&parent.beside(Parent::Subagent {
                agent: parent.id().agent().to_owned(),
                id: id.clone(),
            })),
        };
        let is_started_here = self.is_started_here(key, &subject);
        let tabs = self.shown_tabs()?;
        tabs.sheet_of(&subject, Some(&own_subject(parent)), is_started_here)
    }

    /// Shows a subagent in the place of the list that it was chosen from. Tells whether it could.
    pub(crate) fn open_in_list(
        &mut self,
        parent: &ParentKey,
        child: &Child,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let sheet = self.sheet_of_child(parent, child);
        let own = sheet.zip(self.selected.clone()).zip(self.track_of(parent));
        let Some(((sheet, workspace), track)) = own else {
            return false;
        };
        let tab = TabKey {
            workspace,
            subject: sheet.subject().clone(),
        };
        let (header, content) = (self.header_of(&tab, &sheet, cx), content(&tab, cx));
        let pane = cx.new(|cx| SheetPane::new(header, content, cx).with_back());
        let own = parent.clone();
        cx.subscribe_in(&pane, window, move |screens, _, event, window, cx| {
            screens.hear_page(&own, *event, window, cx);
        })
        .detach();
        let view = pane.clone().into();
        let page = Page { tab, sheet, pane };
        self.sheets.pages.insert(parent.clone(), page);
        track.update(cx, |track, cx| {
            track.show_page(Some((child.clone(), view)), cx);
        });
        self.show(window, cx);
        true
    }

    fn hear_page(
        &mut self,
        parent: &ParentKey,
        event: PaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.track_of(parent) else {
            return;
        };
        match event {
            // What it was tells that it is gone.
            PaneEvent::Close => track.update(cx, |track, cx| track.close(window, cx)),
            PaneEvent::Back => {
                self.sheets.close_page(parent);
                track.update(cx, |track, cx| track.show_page(None, cx));
                self.show(window, cx);
            }
            PaneEvent::OpenAsTab => {
                let page = self.sheets.pages.remove(parent);
                track.update(cx, |track, cx| track.close(window, cx));
                if let Some((page, tabs)) = page.zip(self.open_tabs()) {
                    tabs.take_out(&page.sheet);
                }
                self.show(window, cx);
            }
            // No file is in such a list.
            PaneEvent::File(_) => {}
        }
    }

    /// Leaves the sheet with this, if it is in one, on the way to an agent. Tells whether the user is
    /// there then.
    pub(crate) fn leave_sheet(
        &mut self,
        subject: &Subject,
        goal: &AgentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut pages = self.sheets.pages.iter();
        let own = pages.find(|(_, page)| page.tab.subject == *subject);
        if let Some(parent) = own.map(|(parent, _)| parent.clone()) {
            if let Some(track) = self.track_of(&parent) {
                track.update(cx, |track, cx| track.close(window, cx));
            }
            return parent.id().subagent().is_none() && parent.agent() == *goal;
        }
        if let Some(tabs) = self.open_tabs() {
            tabs.close_sheet(subject);
        }
        false
    }

    /// The way back from an agent in a sheet, if another one started it.
    pub(crate) fn way_to_starter(
        &self,
        agent: &AgentKey,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let starter = self.starter_of(agent)?;
        let subject = Subject::Agent(agent.id().to_string());
        Some(self.way_to(starter, subject, window, cx))
    }
}

fn content(tab: &TabKey, cx: &mut Context<Screens>) -> AnyView {
    let screens = cx.weak_entity();
    let tab = tab.clone();
    cx.new(|_| Content { tab, screens }).into()
}
