//! The list of workspaces with the open one beside it.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, AnyWindowHandle, App, Context, Entity, Subscription, Task, WeakEntity,
    Window, div,
};
use jiff::Zoned;
use paseo_chat_view::{ChatEvent, ChatView, Feed, Known};
use paseo_client::chats::{self, Activity, OpenChat, Status};
use paseo_client::directory::{Agent, Progress};
use paseo_client::terminals;
use paseo_content::links::{Mentioned, mentioned};
use paseo_protocol::{AgentSnapshotPayloadAttentionReason as Reason, CreationSnapshotWorkspace};
use paseo_terminal::session::Place;
use paseo_ui::control::Press;
use paseo_ui::layout::Viewport;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::storage::storage;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::{
    Activities, Arrangement, FileSpot, Heading, Host, HostId, Layouts, List, Subject, Tabs,
    WorkspaceKey, list,
};
use paseo_workspaces_view::{HeaderView, ListEvent, ListView, NewTab, TabsEvent, TabsView};

use crate::attention::Attention;
use crate::daemon::{Daemon, Told};
use crate::file::{FilePane, Open};
use crate::terminal::TerminalPane;
use crate::terminals::{Making, copy, copy_id};
use crate::{last, names, waiting};

type Clock = Rc<dyn Fn(&App) -> Zoned>;

/// It draws what is below the header of the open workspace.
pub struct Screens {
    pub(crate) daemon: Rc<dyn Daemon>,
    clock: Clock,
    pub(crate) shell: WeakEntity<Shell>,
    pub(crate) told: Told,
    loaded: chats::Shown,
    activities: Activities,
    arrangement: Arrangement,
    /// The open workspace.
    pub(crate) selected: Option<WorkspaceKey>,
    /// Of every workspace that was open since the app started.
    pub(crate) tabs: BTreeMap<WorkspaceKey, Tabs>,
    /// The tabs as they are kept for the next start.
    layouts: Layouts,
    /// By the agents. Each one stays where the user scrolled it, as long as it has a tab.
    chats: BTreeMap<String, Entity<ChatView>>,
    /// The terminals of each workspace that was open, as they were when it was last.
    pub(crate) lists: BTreeMap<WorkspaceKey, terminals::List>,
    /// Keeps the list of the open one up to date.
    listed: Option<(terminals::Place, Task<()>)>,
    /// By their ids, those that are to see or were not long ago.
    terminals: BTreeMap<String, Entity<TerminalPane>>,
    /// The same for files, by their workspaces and paths.
    files: BTreeMap<(WorkspaceKey, String), Entity<FilePane>>,
    /// Those that the user wants and that are not there yet.
    pub(crate) making: BTreeMap<WorkspaceKey, Making>,
    /// The tabs whose question is open.
    pub(crate) closing: BTreeSet<Subject>,
    attention: Attention,
    window: AnyWindowHandle,
    list: Entity<ListView>,
    header: Entity<HeaderView>,
    pub(crate) row: Entity<TabsView>,
    /// What the daemon knows of this.
    viewed: Option<String>,
    kept_open: BTreeSet<String>,
    _subscriptions: [Subscription; 3],
}

impl Screens {
    /// Puts them into the shell, with the workspace that was open last. `clock` tells the time where
    /// the user is.
    pub fn open(
        shell: &mut Shell,
        daemon: Rc<dyn Daemon>,
        clock: impl Fn(&App) -> Zoned + 'static,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Entity<Self> {
        let clock: Clock = Rc::new(clock);
        let top = Shell::top_of_list(cx);
        let weak = cx.weak_entity();
        let selected = last::read(&*storage(cx));
        let layouts = Layouts::read(storage(cx).read(Layouts::NAME).as_deref());
        let screens = cx.new(|cx| {
            let nothing = nothing();
            let time = clock.clone();
            let list = cx.new(|_| ListView::new(top, nothing, move |cx| time(cx)));
            let time = clock.clone();
            let row = cx.new(|cx| TabsView::new(move |cx| time(cx), cx));
            Self::hear_keys(window, cx);
            let mut screens = Self {
                _subscriptions: [
                    cx.subscribe_in(&list, window, Self::hear_list),
                    cx.subscribe_in(&row, window, Self::hear_tabs),
                    cx.observe_window_activation(window, Self::show),
                ],
                daemon,
                clock,
                shell: weak,
                told: Told::default(),
                loaded: chats::Shown::default(),
                activities: Activities::default(),
                arrangement: Arrangement::default(),
                selected: None,
                tabs: BTreeMap::new(),
                layouts,
                chats: BTreeMap::new(),
                lists: BTreeMap::new(),
                listed: None,
                terminals: BTreeMap::new(),
                files: BTreeMap::new(),
                making: BTreeMap::new(),
                closing: BTreeSet::new(),
                window: window.window_handle(),
                attention: Attention::default(),
                list,
                header: cx.new(|_| HeaderView::default()),
                row,
                viewed: None,
                kept_open: BTreeSet::new(),
            };
            if let Some(key) = selected {
                screens.select(key);
            }
            screens.show(window, cx);
            screens
        });
        let own = screens.read(cx);
        let (list, header) = (own.list.clone(), own.header.clone());
        let own_is_open = own.selected.is_some();
        let header = own_is_open.then(|| header.into());
        shell.show_tabs(own_is_open, cx);
        shell.list_workspaces(list.into(), cx);
        let body = screens.clone().into();
        shell.show(Screen { header, body }, cx);
        screens
    }

    /// Takes over what a daemon tells now.
    pub fn follow(&mut self, told: Told, window: &mut Window, cx: &mut Context<Self>) {
        self.told = if told.host.is_some() {
            told
        } else {
            Told {
                is_connected: told.is_connected,
                directory: told.directory,
                ..std::mem::take(&mut self.told)
            }
        };
        if self.is_gone() {
            self.selected = None;
            self.show_in_shell(None, cx);
        }
        self.show(window, cx);
    }

    /// Takes over what is in the open chats.
    pub fn follow_chats(&mut self, chats: chats::Shown, window: &Window, cx: &mut Context<Self>) {
        self.loaded = chats;
        self.show_chats(cx);
        self.clear_attention(window);
        cx.notify();
    }

    /// The daemon does not have the open workspace.
    fn is_gone(&self) -> bool {
        let Some(key) = &self.selected else {
            return false;
        };
        let directory = &self.told.directory;
        let is_missing = directory.workspaces_progress == Progress::Ready
            && directory.workspaces.get(&key.id).is_none();
        self.told.host.is_some() && (!self.is_here() || is_missing)
    }

    fn host(&self) -> Option<HostId> {
        self.told.host.clone().map(HostId)
    }

    /// Whether the open workspace belongs to the daemon.
    fn is_here(&self) -> bool {
        let open = self.selected.as_ref().map(|key| &*key.host.0);
        open.is_some() && open == self.told.host.as_deref()
    }

    fn list(&mut self) -> List {
        let Some(id) = self.host() else {
            return nothing();
        };
        let directory = &self.told.directory;
        self.activities.follow(directory.agents.iter(), &id);
        let has_told = directory.workspaces_progress == Progress::Ready
            || directory.workspaces.iter().next().is_some();
        let host = Host {
            id: &id,
            told: has_told.then(|| (&directory.workspaces).into()),
            activities: &self.activities,
            is_connected: self.told.is_connected,
            has_times: self.told.has_times,
            adds_workspaces: self.told.adds_workspaces,
            adds_loose_workspaces: self.told.adds_loose_workspaces,
        };
        list(&[host], &mut self.arrangement, self.selected.as_ref())
    }

    pub(crate) fn agent(&self, id: &str) -> Option<&Agent> {
        self.told.directory.agents.get(id)
    }

    fn select(&mut self, key: WorkspaceKey) {
        let tabs = self.tabs.entry(key.clone());
        tabs.or_insert_with(|| self.layouts.tabs(&key));
        self.selected = Some(key);
    }

    fn open_tabs(&mut self) -> Option<&mut Tabs> {
        self.tabs.get_mut(self.selected.as_ref()?)
    }

    pub(crate) fn shown_tab(&self) -> Option<&Subject> {
        self.tabs.get(self.selected.as_ref()?)?.selected()
    }

    /// The agent whose chat is to see.
    fn shown_agent(&self) -> Option<String> {
        match self.shown_tab()? {
            Subject::Agent(id) => Some(id.clone()),
            Subject::Terminal(_) | Subject::File(_) => None,
        }
    }

    /// Brings everything up to date that is to see.
    pub(crate) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.make_terminal(window, cx);
        self.list_terminals(cx);
        self.follow_agents();
        self.follow_terminals();
        self.keep_tabs(cx);
        let list = self.list();
        let selected = self.selected.clone();
        self.list
            .update(cx, |view, cx| view.show(list, selected, cx));

        let heading = self.selected.as_ref().filter(|_| self.is_here());
        let heading = heading.and_then(|key| self.told.directory.workspaces.get(&key.id));
        let heading = heading.map(Heading::of);
        self.header.update(cx, |view, cx| view.show(heading, cx));

        let none = terminals::List::default();
        let tabs = self.selected.as_ref().and_then(|key| {
            let terminals = self.lists.get(key).unwrap_or(&none);
            Some(self.tabs.get(key)?.shown(|id| self.agent(id), terminals))
        });
        let folder = self.folder().map(Into::into);
        self.row.update(cx, |view, cx| {
            view.set_folder(folder);
            view.show(tabs.unwrap_or_default(), cx);
        });

        self.show_chats(cx);
        self.show_terminals(window, cx);
        self.show_files(window, cx);
        self.tell_daemon();
        self.clear_attention(window);
        cx.notify();
    }

    fn follow_agents(&mut self) {
        let directory = &self.told.directory;
        let is_complete = directory.agents_progress == Progress::Ready;
        for (key, tabs) in &mut self.tabs {
            if Some(&*key.host.0) == self.told.host.as_deref() {
                tabs.follow(directory.agents.iter(), is_complete);
            }
        }
    }

    fn keep_tabs(&mut self, cx: &App) {
        let now = (self.clock)(cx).timestamp().as_millisecond();
        let mut has_news = false;
        for tabs in self.tabs.values() {
            has_news |= self.layouts.keep(tabs, now);
        }
        if has_news {
            storage(cx).write(Layouts::NAME, &self.layouts.text());
        }
    }

    /// What the daemon says of the open workspace.
    pub(crate) fn workspace(&self) -> Option<&CreationSnapshotWorkspace> {
        let key = self.selected.as_ref().filter(|_| self.is_here())?;
        self.told.directory.workspaces.get(&key.id)
    }

    /// Where the open workspace is.
    fn folder(&self) -> Option<&str> {
        self.workspace()?.workspace_directory.as_deref()
    }

    /// Follows the terminals of the open workspace, and of no other.
    fn list_terminals(&mut self, cx: &mut Context<Self>) {
        let place = self.place();
        if self.listed.as_ref().map(|(place, _)| place) == place.as_ref() {
            return;
        }
        self.listed = place.zip(self.selected.clone()).map(|(place, key)| {
            let (screens, window) = (cx.weak_entity(), self.window);
            let hear = move |list, cx: &mut App| {
                // There may be no window any more.
                let _ = window.update(cx, |_, window, cx| {
                    screens.update(cx, |screens, cx| {
                        screens.lists.insert(key.clone(), list);
                        screens.show(window, cx);
                    })
                });
            };
            let task = self
                .daemon
                .list_terminals(place.clone(), Box::new(hear), cx);
            (place, task)
        });
    }

    fn follow_terminals(&mut self) {
        let Some(scripts) = self.workspace().map(|said| said.scripts.clone()) else {
            return;
        };
        let Some(key) = self.selected.clone() else {
            return;
        };
        // Its tab comes when all is known of it, and then it is to see at once.
        if matches!(self.making.get(&key), Some(Making::Asked(_))) {
            return;
        }
        if let (Some(tabs), Some(list)) = (self.tabs.get_mut(&key), self.lists.get(&key)) {
            tabs.follow_terminals(list, scripts.as_deref().unwrap_or_default());
        }
    }

    /// Each terminal hears whether it is to see. Those without a tab go, and so do those that were
    /// not to see for some time.
    fn show_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut alive = BTreeMap::new();
        for (key, tabs) in &self.tabs {
            let is_open = self.selected.as_ref() == Some(key) && self.is_here();
            for tab in tabs.alive() {
                if let Subject::Terminal(id) = tab {
                    let is_shown = is_open && tabs.selected() == Some(tab);
                    alive.insert(id.clone(), (is_open, is_shown));
                }
            }
        }
        self.terminals.retain(|id, _| alive.contains_key(id));
        let daemon = self.told.is_connected.then_some(self.told.terminals);
        let size = window.viewport_size();
        // There, a keyboard would come up with it.
        let takes_focus = !Viewport::new(size.width.into(), size.height.into()).is_compact();
        for (id, (is_open, is_shown)) in alive {
            let pane = self.terminals.entry(id).or_insert_with_key(|id| {
                let daemon = self.daemon.clone();
                cx.new(|cx| TerminalPane::new(id, daemon, cx))
            });
            let place = Place {
                open: is_open,
                shown: is_shown && window.is_window_active(),
                focused: is_shown,
            };
            pane.update(cx, |pane, cx| {
                pane.follow(daemon, place, takes_focus, window, cx);
            });
        }
    }

    /// Each file hears whether somebody sees it. A tab without a file here gets one when the user
    /// comes to it.
    fn show_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_alive = |(key, path): &(WorkspaceKey, String)| {
            let alive = self.tabs.get(key).map(Tabs::alive).unwrap_or_default();
            let is_own = |tab: &Subject| matches!(tab, Subject::File(own) if own == path);
            alive.iter().any(is_own)
        };
        self.files.retain(|file, _| is_alive(file));
        let shown = self.shown_file();
        if let Some(file) = &shown
            && !self.files.contains_key(file)
            && let Some(folder) = self.folder()
        {
            let daemon = self.daemon.clone();
            let pane = cx.new(|cx| FilePane::new(&file.1, folder, daemon, cx));
            let key = file.0.clone();
            cx.subscribe(&pane, move |screens, _, Open(file), cx| {
                screens.open_file(key.clone(), file.clone(), cx);
            })
            .detach();
            let lines = self.tabs.get(&file.0).and_then(|tabs| tabs.lines(&file.1));
            if let Some(lines) = lines {
                pane.update(cx, |pane, cx| pane.show_line(lines.start, cx));
            }
            self.files.insert(file.clone(), pane);
        }
        let is_active = window.is_window_active();
        for (file, pane) in &self.files {
            let is_seen = is_active && self.is_here() && shown.as_ref() == Some(file);
            let is_connected = self.told.is_connected;
            pane.update(cx, |pane, cx| pane.follow(is_connected, is_seen, cx));
        }
    }

    fn shown_file(&self) -> Option<(WorkspaceKey, String)> {
        match self.shown_tab()? {
            Subject::File(path) => Some((self.selected.clone()?, path.clone())),
            Subject::Agent(_) | Subject::Terminal(_) => None,
        }
    }

    /// Goes to a file of a workspace, unless the user has gone elsewhere meanwhile.
    fn open_file(&mut self, key: WorkspaceKey, file: FileSpot, cx: &mut Context<Self>) {
        if self.selected.as_ref() != Some(&key) {
            return;
        }
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to_file(&file);
        }
        let own = (key, file.path().to_owned());
        if let (Some(pane), Some(lines)) = (self.files.get(&own), file.lines()) {
            pane.update(cx, |pane, cx| pane.show_line(lines.start, cx));
        }
        // The window is busy with the press that led here.
        let (window, screens) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| screens.show(window, cx))
            });
        });
    }

    fn feed(&self, id: &str, open: Arc<OpenChat>) -> Feed {
        let agent = self.agent(id);
        let agents = self.told.directory.agents.iter().filter_map(|agent| {
            let title = agent.said.title.clone()?;
            Some((agent.said.id.clone(), title))
        });
        Feed {
            activity: Activity::of(agent, Some(&open)).in_chat(Some(&open)),
            waits_for_permission: agent
                .is_some_and(|agent| !agent.said.pending_permissions.is_empty()),
            known: Arc::new(Known {
                folder: agent.map(|agent| agent.said.cwd.clone()),
                agents: agents.collect(),
                ..Known::default()
            }),
            open,
        }
    }

    /// The open chat gets what is new, and those without a tab go. The others wait until the user
    /// comes back to them.
    fn show_chats(&mut self, cx: &mut Context<Self>) {
        let open = self.open_agents();
        self.chats.retain(|agent, _| open.contains(agent));
        let Some(agent) = self.shown_agent() else {
            return;
        };
        let chat = self.loaded.get(&agent);
        let Some(chat) = chat
            .and_then(|chat| chat.open.clone())
            .filter(|chat| has_any(chat))
        else {
            return;
        };
        let feed = self.feed(&agent, chat);
        if let Some(view) = self.chats.get(&agent) {
            view.update(cx, |view, cx| view.show(feed, cx));
            return;
        }
        let clock = self.clock.clone();
        let view = cx.new(|cx| ChatView::new(feed, move |cx| clock(cx), cx));
        let own = agent.clone();
        cx.subscribe(&view, move |screens, _, event, cx| match event {
            ChatEvent::LoadOlder => screens.daemon.load_older(&own),
            ChatEvent::OpenFile(path) => screens.open_mentioned(path, cx),
        })
        .detach();
        self.chats.insert(agent, view);
    }

    /// Goes to a file that an agent wrote the path of. A folder has nowhere to be seen yet.
    fn open_mentioned(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(Mentioned::File(path)) = mentioned(path, self.folder())
            && let Some(file) = FileSpot::new(&path, None, None)
            && let Some(key) = self.selected.clone()
        {
            self.open_file(key, file, cx);
        }
    }

    fn open_agents(&self) -> BTreeSet<String> {
        let tabs = self.tabs.values().flat_map(Tabs::agents);
        tabs.cloned().collect()
    }

    fn tell_daemon(&mut self) {
        let viewed = self.shown_agent().filter(|_| self.is_here());
        if self.viewed != viewed {
            self.daemon.view(viewed.as_deref());
            self.viewed = viewed;
        }
        let open = self.open_agents();
        if self.kept_open != open {
            self.daemon.keep_open(open.iter().cloned().collect());
            self.kept_open = open;
        }
    }

    fn clear_attention(&mut self, window: &Window) {
        let seen = self.viewed.clone().filter(|_| window.is_window_active());
        let agent = seen.as_deref().and_then(|id| self.agent(id));
        let chat = seen.as_deref().and_then(|id| self.loaded.get(id));
        let is_ready = agent.is_some()
            && self.told.is_connected
            && chat.is_some_and(|chat| chat.status == Status::Ready);
        let is_wanted = agent.is_some_and(|agent| {
            let reason = agent.said.attention_reason.as_ref();
            let reason = reason.and_then(Option::as_ref);
            let is_question = reason.is_some_and(|reason| *reason == Reason::Permission);
            agent.said.requires_attention == Some(true) && !is_question
        });
        let clears = self.attention.follow(seen.as_deref(), is_ready, is_wanted);
        if let Some(agent) = seen.filter(|_| clears) {
            self.daemon.clear_attention(&agent);
        }
    }

    fn hear_list(
        &mut self,
        _: &Entity<ListView>,
        event: &ListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ListEvent::Open(key) => self.go_to(key.clone(), window, cx),
            ListEvent::Fold(fold) => self.arrangement.toggle(fold.clone()),
            ListEvent::ShowWhole(fold) => self.arrangement.toggle_whole(fold.clone()),
            ListEvent::OpenPage(page) => cx.open_url(page),
            // These have no screens yet.
            ListEvent::NewWorkspace(_)
            | ListEvent::AddProject
            | ListEvent::ImportSession
            | ListEvent::ClearFilters => return,
        }
        self.show(window, cx);
    }

    fn hear_tabs(
        &mut self,
        _: &Entity<TabsView>,
        event: &TabsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TabsEvent::Select(tab) => {
                if let Some(tabs) = self.open_tabs() {
                    tabs.select(tab);
                }
                self.show(window, cx);
            }
            TabsEvent::New(NewTab::Terminal) => self.new_terminal(window, cx),
            TabsEvent::Close(closing, tab) => self.close_tabs(*closing, tab, window, cx),
            TabsEvent::CopyId(tab) => copy_id(tab, cx),
            TabsEvent::CopyPath(path) => copy(path, "Path", cx),
            TabsEvent::CopyRelativePath(path) => copy(path, "Relative path", cx),
            TabsEvent::Rename(Subject::Terminal(id)) => self.rename_terminal(id, window, cx),
            // It is still to come.
            TabsEvent::Rename(Subject::Agent(_) | Subject::File(_)) => {}
        }
    }

    /// Opens a workspace, and on a phone goes from the list to it.
    fn go_to(&mut self, key: WorkspaceKey, window: &Window, cx: &mut Context<Self>) {
        last::write(&*storage(cx), &key);
        self.select(key);
        self.show_in_shell(Some(self.header.clone().into()), cx);
        let size = window.viewport_size();
        if Viewport::new(size.width.into(), size.height.into()).is_compact() {
            // Without the shell there is nothing left to show it in.
            let _ = self
                .shell
                .update(cx, |shell, cx| shell.toggle_sidebar(window, cx));
        }
    }

    fn show_in_shell(&self, header: Option<AnyView>, cx: &mut Context<Self>) {
        let body = cx.entity().into();
        let has_tabs = self.selected.is_some();
        let _ = self.shell.update(cx, |shell, cx| {
            shell.show_tabs(has_tabs, cx);
            shell.show(Screen { header, body }, cx);
        });
    }

    /// The daemon told them, or can't.
    fn knows_terminals(&self) -> bool {
        let list = self.selected.as_ref().and_then(|key| self.lists.get(key));
        list.is_some_and(|list| !matches!(list.progress, Progress::Loading | Progress::Waiting))
    }

    fn body(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        if self.selected.is_none() {
            return div().into_any_element();
        }
        if let Some(Subject::Terminal(id)) = self.shown_tab() {
            let pane = self.terminals.get(id).cloned();
            return pane.map_or_else(|| div().into_any_element(), IntoElement::into_any_element);
        }
        if let Some(file) = self.shown_file() {
            if let Some(pane) = self.files.get(&file) {
                return pane.clone().into_any_element();
            }
            if self.workspace().is_some() {
                return waiting::no_folder(window, cx).into_any_element();
            }
        }
        let Some(agent) = self.shown_agent() else {
            // A workspace without tabs has nothing to show yet.
            let is_known = self.is_here()
                && self.told.directory.agents_progress == Progress::Ready
                && self.knows_terminals();
            return match is_known {
                true => div().into_any_element(),
                false => waiting::loading(names::WORKSPACE_LOADING, "Loading workspace", cx)
                    .into_any_element(),
            };
        };
        if let Some(chat) = self.chats.get(&agent) {
            return chat.clone().into_any_element();
        }
        match self.loaded.get(&agent).map(|chat| &chat.status) {
            Some(Status::Failed(why)) => {
                let daemon = self.daemon.clone();
                let retry: Press = Box::new(move |_, _, _| daemon.retry(&agent));
                waiting::failed(why.to_string(), retry, window, cx).into_any_element()
            }
            _ => waiting::loading(names::CHAT_LOADING, "Loading agent history", cx)
                .into_any_element(),
        }
    }
}

/// It is loaded, or has something to show anyway.
fn has_any(chat: &OpenChat) -> bool {
    let rows = &chat.chat.rows;
    chat.is_synced || !rows.settled.is_empty() || !rows.live.is_empty()
}

fn nothing() -> List {
    list(&[], &mut Arrangement::default(), None)
}

impl Render for Screens {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().colors.surface0)
            .child(self.row.clone())
            .child(div().flex_1().min_h_0().child(self.body(window, cx)))
    }
}
