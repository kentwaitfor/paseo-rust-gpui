//! The list of workspaces with the open one beside it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, AnyWindowHandle, App, ClipboardItem, Context, Entity, Subscription, Task,
    WeakEntity, Window, div,
};
use jiff::Zoned;
use paseo_attachments_view::Album;
use paseo_changes_view::Reviews;
use paseo_chat::approval;
use paseo_chat_view::{ChatEvent, ChatView, Colleague, Feed, Forks, Known, Provider, rewinds};
use paseo_client::chats::{self, Activity, OpenChat, ShownChat, Status};
use paseo_client::directory::{Agent, Progress};
use paseo_client::providers::Catalog;
use paseo_client::subagents;
use paseo_client::terminals;
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_terminal::session::Place;
use paseo_ui::content::Bitmap;
use paseo_ui::control::Press;
use paseo_ui::lightbox::Lightbox;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::shortcuts;
use paseo_ui::storage::storage;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Notice, Toast};
use paseo_workspaces::Shown;
use paseo_workspaces::new_workspace::{Candidate, HostChoice};
use paseo_workspaces::subagents::Parent;
use paseo_workspaces::{
    AgentKey, Arrangement, ClosedTabs, Dock, FailedSetups, FileSpot, FolderKey, Heading, Host,
    HostId, List, OpensIn, PaneId, Subject, Tab, TabKey, Tabs, TerminalId, TerminalKey, Wish,
    WorkspaceKey, list,
};
use paseo_workspaces_view::{
    Display, Extent, HeaderEvent, HeaderOffers, HeaderView, HostChooser, ListEvent, ListView,
    PanesEvent, SwitcherView, TabsEvent, names as of_view, subtitle,
};

use crate::adding::Projects;
use crate::archived::Failures;
use crate::archiving::Undo;
use crate::attention::Attention;
use crate::away::Away;
use crate::boxes::{Boxes, is_compact};
use crate::browsing::Browsing;
use crate::center::Finding;
use crate::daemon::Told;
use crate::explorer::{ExplorerEvent, ExplorerPane};
use crate::file::FilePane;
use crate::hosts::{HostState, Hosts, album};
use crate::icons::Icons;
use crate::importing::Sessions;
use crate::kept_tabs::KeptTabs;
use crate::keys::Switching;
use crate::links::Links;
use crate::looking::Looking;
use crate::managing;
use crate::new_agent::NewAgents;
use crate::new_tabs::NewTabPages;
use crate::new_workspace::{Origin, Page};
use crate::paned::Paned;
use crate::parts::Attached;
use crate::profile_sheet::Editor;
use crate::programs::Elsewhere;
use crate::reading::Reading;
use crate::removing::Removals;
use crate::scripts::Runs;
use crate::selecting::Selecting;
use crate::sending::Sending;
use crate::setup_notice::SetupNotice;
use crate::setups::{SetupPane, setup_of};
use crate::sheets::Sheets;
use crate::sidebar_order;
use crate::sidebar_view;
use crate::subagents::Subagents;
use crate::terminal::TerminalPane;
use crate::terminals::{Making, copy, copy_id};
use crate::unsent::Unsent;
use crate::web::Web;
use crate::whereabouts::{TookKeyboard, Whereabouts};
use crate::workspace_archives::Archives;
use crate::{last, names, waiting};

pub(crate) type Clock = Rc<dyn Fn(&App) -> Zoned>;

/// What the list tells besides the workspaces of the daemon: what it works on, by the ids, and which
/// labels there are.
pub(crate) struct Going {
    archiving: BTreeSet<String>,
    removing: BTreeSet<String>,
    labels: paseo_workspaces::Catalog,
}

/// It draws what is below the header of the open workspace.
pub struct Screens {
    pub(crate) hosts: Hosts,
    pub(crate) web: Rc<dyn Web>,
    pub(crate) clock: Clock,
    pub(crate) shell: WeakEntity<Shell>,
    pub(crate) sending: Sending,
    pub(crate) reading: Reading,

    pub(crate) arrangement: Arrangement,
    /// What rows show.
    shown: Shown,
    /// The open workspace.
    pub(crate) selected: Option<WorkspaceKey>,
    /// The one that was open last, also after that.
    pub(crate) last: Option<WorkspaceKey>,
    /// For the page for a new workspace, while that is open.
    pub(crate) page_host: HostChoice,
    /// The project of the open one, for when the daemon does not have it any more.
    pub(crate) open_project: Option<Candidate>,
    /// The daemon made it a moment ago, and may not have told of it with all others yet.
    pub(crate) awaited: Option<WorkspaceKey>,
    /// To make a new one. Then none is open.
    pub(crate) page: Option<Page>,
    /// The new ones that the daemon makes now, and whose pages the user has not left for them.
    pub(crate) ordered: Vec<Origin>,
    /// Of every workspace that was open since the app started.
    pub(crate) tabs: BTreeMap<WorkspaceKey, Tabs>,
    /// The tabs as they are kept for the next start.
    layouts: KeptTabs,
    /// By the agents. Each one stays where the user scrolled it, as long as it has a tab.
    pub(crate) chats: BTreeMap<AgentKey, Entity<ChatView>>,
    /// The terminals of each workspace that was open, as they were when it was last.
    pub(crate) lists: BTreeMap<WorkspaceKey, terminals::List>,
    /// The workspaces of which the daemon has told everything once.
    pub(crate) was_told: BTreeSet<WorkspaceKey>,
    /// Keeps the list of the open one up to date.
    listed: Option<((WorkspaceKey, terminals::Place), Task<()>)>,
    /// Those that are to see or were not long ago.
    pub(crate) terminals: BTreeMap<TerminalKey, Entity<TerminalPane>>,
    /// The same for files, by their workspaces and paths.
    pub(crate) files: BTreeMap<(WorkspaceKey, String), Entity<FilePane>>,
    /// How worktrees were prepared, where a tab shows it.
    pub(crate) setups: BTreeMap<WorkspaceKey, Entity<SetupPane>>,
    pub(crate) browsing: Browsing,
    pub(crate) failed_setups: FailedSetups,
    pub(crate) setup_notice: SetupNotice,
    /// Those of the projects.
    pub(crate) icons: Entity<Icons>,
    /// What stands beside each workspace that was open since the app started.
    pub(crate) explorers: BTreeMap<WorkspaceKey, Entity<ExplorerPane>>,
    /// Whether it covers the main area, in a narrow window.
    pub(crate) explorer_covers: bool,
    /// Those that the user wants and that are not there yet.
    pub(crate) making: BTreeMap<WorkspaceKey, Making>,
    /// The tabs whose question is open.
    pub(crate) closing: BTreeSet<TabKey>,
    /// The agents that go back to an earlier message now.
    pub(crate) rewinding: BTreeSet<AgentKey>,
    /// The pictures where there is no daemon.
    pub(crate) web_album: Entity<Album>,
    /// One of them, over everything.
    lightbox: Entity<Lightbox>,
    /// The tab in whose chat the large picture is.
    enlarged_in: Option<TabKey>,
    /// The scripts that the user starts and stops.
    pub(crate) runs: Runs,
    pub(crate) links: Links,
    pub(crate) elsewhere: Elsewhere,
    pub(crate) boxes: Boxes,
    pub(crate) attached: Attached,
    /// What the user writes about changes.
    pub(crate) reviews: Entity<Reviews>,
    pub(crate) new_agents: NewAgents,
    /// By the folders. They stay for when the user comes back to one.
    pub(crate) providers: BTreeMap<FolderKey, Catalog>,
    pub(crate) subagents: Subagents,
    /// What they are called, by the same folders.
    pub(crate) labels: BTreeMap<FolderKey, Arc<HashMap<String, Provider>>>,
    /// The form for an agent profile, while it is open.
    pub(crate) profile_editor: Option<Editor>,
    pub(crate) closed: ClosedTabs,
    /// What the button of the last message about archived agents brings back.
    pub(crate) undo: Option<Undo>,
    pub(crate) failures: Failures,
    pub(crate) attention: Attention,
    /// The same for the chat in the explorer.
    pub(crate) attention_beside: Attention,
    pub(crate) projects: Projects,
    pub(crate) sessions: Sessions,
    /// The daemon was asked to pin these, or not to.
    pub(crate) pinning: BTreeSet<WorkspaceKey>,
    pub(crate) archives: Archives,
    /// The open workspace is not there.
    pub(crate) away: Option<Away>,
    pub(crate) looking: Option<Looking>,
    pub(crate) removals: Removals,

    pub(crate) managing: managing::Open,
    pub(crate) selecting: Option<Selecting>,
    pub(crate) window: AnyWindowHandle,
    pub(crate) list: Entity<ListView>,
    pub(crate) header: Entity<HeaderView>,
    pub(crate) paned: Paned,
    pub(crate) new_tabs: NewTabPages,
    /// What a narrow window shows over the tabs.
    pub(crate) sheets: Sheets,
    /// There is room for one pane only.
    pub(crate) is_compact: bool,
    /// The user wants only the open workspace to be to see, in a wide window.
    pub(crate) wants_focus_mode: bool,
    pub(crate) switcher: Entity<SwitcherView>,
    pub(crate) switching: Switching,
    pub(crate) host_chooser: Entity<HostChooser>,
    pub(crate) finding: Finding,
    /// What the daemons know of this.
    viewed: BTreeSet<AgentKey>,
    folders: BTreeSet<FolderKey>,
    kept_open: BTreeSet<AgentKey>,
    pub(crate) whereabouts: Whereabouts,
    /// What each chat waits for that is to see.
    pub(crate) notices: BTreeMap<AgentKey, Entity<Notice>>,
    _subscriptions: [Subscription; 16],
}

impl Screens {
    /// Puts them into the shell, with the workspace that was open last. There is no daemon yet, see
    /// [`Self::add_host`]. `clock` tells the time where the user is.
    pub fn open(
        shell: &mut Shell,
        web: Rc<dyn Web>,
        clock: impl Fn(&App) -> Zoned + 'static,
        window: &mut Window,
        cx: &mut Context<Shell>,
    ) -> Entity<Self> {
        let clock: Clock = Rc::new(clock);
        let top = Shell::top_of_list(cx);
        let (weak, own_shell) = (cx.weak_entity(), cx.entity());
        let selected = last::read(&*storage(cx));
        let (layouts, unsent) = (KeptTabs::of(cx), Unsent::of(cx));
        let mut arrangement = sidebar_view::read(&*storage(cx));
        arrangement.order = sidebar_order::read(&*storage(cx));
        let screens = cx.new(|cx| {
            let nothing = nothing();
            let time = clock.clone();
            let list = cx.new(|cx| ListView::new(top, nothing, move |cx| time(cx), window, cx));
            let (hear_tabs, hear_panes) = (Self::hear_tabs_of, Self::hear_panes);
            let paned = Paned::new(clock.clone(), hear_tabs, hear_panes, window, cx);
            let switcher = cx.new(SwitcherView::new);
            let header = cx.new(|cx| HeaderView::new(switcher.clone(), cx));
            let scripts = header.read(cx).scripts().clone();
            Self::hear_find(window, cx);
            let web_album = cx.new(|_| album(None, web.clone()));
            let mut screens = Self {
                _subscriptions: [
                    cx.subscribe_in(&list, window, Self::hear_list),
                    cx.observe(&list, Self::follow_display),
                    cx.subscribe_in(&switcher, window, |screens, _, event, window, cx| {
                        screens.hear_tabs(event, window, cx);
                    }),
                    cx.subscribe_in(&unsent, window, Self::follow_unsent),
                    cx.subscribe_in(&header, window, Self::hear_header),
                    cx.subscribe_in(&header, window, Self::hear_phone_menu),
                    cx.subscribe_in(&header, window, |screens, _, event, window, cx| {
                        screens.hear_archived(event, window, cx);
                    }),
                    cx.subscribe_in(&scripts, window, Self::hear_scripts),
                    cx.observe_window_activation(window, Self::show),
                    cx.subscribe_in(&own_shell, window, Self::hear_shell),
                    cx.observe(&own_shell, |screens, shell, cx| {
                        let shell = shell.read(cx);
                        let (is_covered, has_front) = (shell.is_covered(), shell.has_front());
                        screens.cover_box(is_covered, cx);
                        screens.whereabouts.is_behind = has_front;
                        screens.tell_focus();
                        screens.cover_page(has_front, cx);
                    }),
                    cx.observe_global_in::<Reading>(window, |screens, window, cx| {
                        screens.reading = Reading::of(cx);
                        screens.show_chats(window, cx);
                        screens.show_subagent_chats(window, cx);
                        screens.show_files(window, cx);
                        cx.notify();
                    }),
                    cx.observe_global_in::<Sending>(window, |screens, window, cx| {
                        screens.sending = Sending::of(cx);
                        for agent in screens.seen_agents() {
                            screens.refresh_box(&agent, window, cx);
                        }
                    }),
                    // Another width may show the explorer or hide it.
                    cx.observe_window_bounds(window, Self::show),
                    cx.subscribe_in(&own_shell, window, Self::hear_explorer),
                    cx.subscribe_in(&own_shell, window, Self::hear_focus_mode),
                ],
                notices: BTreeMap::new(),
                hosts: Hosts::default(),
                finding: Finding::new(clock.clone(), window, cx),
                switching: Switching::new(clock.clone(), window, cx),
                host_chooser: Self::new_host_chooser(window, cx),
                web,
                clock,
                shell: weak,
                sending: Sending::of(cx),
                reading: Reading::of(cx),

                arrangement,
                shown: Shown::default(),
                selected: None,
                last: None,
                page_host: HostChoice::default(),
                open_project: None,
                awaited: None,
                away: None,
                looking: None,
                page: None,
                ordered: vec![],
                tabs: BTreeMap::new(),
                layouts,
                chats: BTreeMap::new(),
                lists: BTreeMap::new(),
                was_told: BTreeSet::new(),
                listed: None,
                terminals: BTreeMap::new(),
                files: BTreeMap::new(),
                setups: BTreeMap::new(),
                browsing: Browsing::new(window, cx),
                failed_setups: FailedSetups::default(),
                setup_notice: SetupNotice::new(cx),
                icons: Icons::of(cx),
                explorers: BTreeMap::new(),
                explorer_covers: false,
                making: BTreeMap::new(),
                closing: BTreeSet::new(),
                rewinding: BTreeSet::new(),
                runs: Runs::default(),
                links: Links::default(),
                elsewhere: Elsewhere::new(cx),
                window: window.window_handle(),
                web_album,
                lightbox: cx.new(|cx| Lightbox::new(cx)),
                enlarged_in: None,
                boxes: Boxes::new(unsent),
                attached: Attached::default(),
                reviews: cx.new(|cx| Reviews::new(storage(cx))),
                new_agents: NewAgents::new(&*storage(cx)),
                providers: BTreeMap::new(),
                subagents: Subagents::default(),
                labels: BTreeMap::new(),
                profile_editor: None,
                closed: ClosedTabs::default(),
                undo: None,
                failures: Failures::new(),
                attention: Attention::default(),
                attention_beside: Attention::default(),
                projects: Projects::default(),
                sessions: Sessions::default(),
                pinning: BTreeSet::new(),
                archives: Archives::default(),
                removals: Removals::new(),

                managing: managing::Open::default(),
                selecting: None,
                list,
                header,
                paned,
                new_tabs: NewTabPages::default(),
                sheets: Sheets::new(cx),
                is_compact: false,
                wants_focus_mode: shell.wants_focus_mode(),
                switcher,
                viewed: BTreeSet::new(),
                folders: BTreeSet::new(),
                kept_open: BTreeSet::new(),
                whereabouts: Whereabouts::default(),
            };
            if let Some(key) = selected {
                screens.switching.visit(&key, &*storage(cx));
                screens.select(key, cx);
            }
            screens.show(window, cx);
            screens
        });
        shortcuts::answer(&screens, window, cx);
        shell.cover_with(screens.read(cx).sheets.view(), cx);
        shell.cover_with(screens.read(cx).finding.view.clone().into(), cx);
        shell.cover_with(screens.read(cx).host_chooser.clone().into(), cx);
        shell.cover_with(screens.read(cx).switching.view.clone().into(), cx);
        let own = screens.read(cx);
        let (list, header) = (own.list.clone(), own.header.clone());
        let callout = own.setup_notice.view.clone();
        let own_is_open = own.selected.is_some();
        let header = own_is_open.then(|| header.into());
        let (beside, actions) = screens.update(cx, |own, cx| (own.beside(), own.actions(cx)));
        shell.show_tabs(own_is_open, cx);
        shell.show_workspace(own_is_open, cx);
        shell.list_workspaces(list.into(), cx);
        shell.show_callout(callout.into(), cx);
        let body = screens.clone().into();
        let screen = Screen {
            header,
            actions,
            body,
        };
        shell.show(screen, cx);
        shell.show_explorer(beside, cx);
        screens
    }

    /// Takes over what a daemon tells now.
    pub fn follow(
        &mut self,
        host: &HostId,
        told: Told,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_there = self.workspace().is_some();
        let Some(own) = self.hosts.at_mut(host) else {
            return;
        };
        own.follow(told);
        let is_connected = own.told.is_connected;
        let editor = self.profile_editor.as_ref();
        if let Some(editor) = editor.filter(|editor| editor.host == *host && !is_connected) {
            editor.form.update(cx, |form, _| form.disconnected());
        }
        let awaited = self.awaited.take();
        self.awaited = awaited.filter(|key| self.hosts.workspace(key).is_none());
        self.follow_import(window, cx);
        let is_gone = self.is_gone();
        if let Some(key) = self
            .selected
            .clone()
            .filter(|_| is_gone && self.is_lost(was_there))
        {
            self.lose(key, cx);
            self.show(window, cx);
        } else if is_gone || self.needs_page() {
            self.replace_workspace(window, cx);
        } else {
            self.show(window, cx);
        }
        self.follow_sheet(window, cx);
    }

    /// Takes over what is in the open chats.
    pub fn follow_chats(
        &mut self,
        host: &HostId,
        chats: chats::Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(own) = self.hosts.at_mut(host) {
            own.chats = chats;
        }
        self.hear_arrival(window, cx);
        self.show_chats(window, cx);
        self.show_tracks(window, cx);
        self.clear_attention(window, cx);
        self.show_syncing(cx);
        cx.notify();
    }

    /// The daemon does not have the open workspace.
    pub(crate) fn is_gone(&self) -> bool {
        let Some(key) = &self.selected else {
            return false;
        };
        if self.hosts.at(&key.host).is_none() {
            return self.hosts.ids().next().is_some();
        }
        let is_missing = self.hosts.told(&key.host).directory.workspaces_progress
            == Progress::Ready
            && self.hosts.workspace(key).is_none();
        is_missing && self.awaited.as_ref() != Some(key)
    }

    /// Whether the daemon of the open workspace is there.
    pub(crate) fn is_here(&self) -> bool {
        let open = self.selected.as_ref();
        open.is_some_and(|key| self.hosts.knows(&key.host))
    }

    fn list(&mut self) -> List {
        self.hosts.follow_activities();
        let mut arrangement = std::mem::take(&mut self.arrangement);
        let going = self.all_going();
        let hosts = self.told_hosts(&going);
        let list = list(&hosts, &mut arrangement, self.selected.as_ref());
        self.arrangement = arrangement;
        list
    }

    /// What goes on at each daemon.
    pub(crate) fn all_going(&self) -> Vec<(HostId, Going)> {
        let all = self.hosts.ids();
        all.map(|host| (host.clone(), self.going(host))).collect()
    }

    pub(crate) fn told_hosts<'a>(&'a self, going: &'a [(HostId, Going)]) -> Vec<Host<'a>> {
        let all = going.iter();
        all.filter_map(|(host, going)| self.told_host(host, going))
            .collect()
    }

    pub(crate) fn going(&self, host: &HostId) -> Going {
        let removing = self.removals.iter();
        let removing = removing.filter(|(home, is_working)| **is_working && home.host == *host);
        Going {
            archiving: self.archives.slow(host),
            removing: removing.map(|(home, _)| home.id.clone()).collect(),
            labels: self
                .hosts
                .at(host)
                .map_or_else(HostState::no_labels, HostState::catalog),
        }
    }

    /// What the list and the page for a new workspace need of a daemon.
    pub(crate) fn told_host<'a>(&'a self, id: &'a HostId, going: &'a Going) -> Option<Host<'a>> {
        let own = self.hosts.at(id)?;
        let told = &own.told;
        let directory = &told.directory;
        let has_told = directory.workspaces_progress == Progress::Ready
            || directory.workspaces.iter().next().is_some()
            || directory.workspaces.projects().next().is_some();
        Some(Host {
            id,
            name: told.name.as_deref().unwrap_or(&id.0),
            archiving: &going.archiving,
            removing: &going.removing,
            told: has_told.then(|| (&directory.workspaces).into()),
            activities: &own.activities,
            is_connected: told.is_connected,
            // One that has not said anything yet does not keep the others from being sorted.
            has_times: told.has_times || told.host.is_none(),
            adds_workspaces: told.adds_workspaces,
            adds_loose_workspaces: told.adds_loose_workspaces,
            can: told.workspaces,
            labels: &going.labels,
        })
    }

    pub(crate) fn agent(&self, key: &AgentKey) -> Option<&Agent> {
        self.hosts.agent(key)
    }

    /// What is loaded of the chat with an agent.
    pub(crate) fn chat_of(&self, key: &AgentKey) -> Option<&ShownChat> {
        self.hosts.chat(key)
    }

    fn select(&mut self, key: WorkspaceKey, cx: &mut Context<Self>) {
        let tabs = self.tabs.entry(key.clone());
        tabs.or_insert_with(|| self.layouts.tabs(&key));
        self.last = Some(key.clone());
        self.selected = Some(key);
        self.page = None;
        self.looking = None;
        self.attention.focus();
        self.make_explorer(cx);
    }

    /// What stands beside the open workspace. The one that was open last is so before its daemon is
    /// there.
    pub(crate) fn make_explorer(&mut self, cx: &mut Context<Self>) {
        let open = self.selected.as_ref();
        let Some(key) = open.filter(|key| !self.explorers.contains_key(key)) else {
            return;
        };
        let Some(daemon) = self.hosts.daemon(&key.host).cloned() else {
            return;
        };
        let key = key.clone();
        let reviews = self.reviews.clone();
        let pane = cx.new(|_| ExplorerPane::new(key.clone(), daemon, reviews));
        let own = key.clone();
        cx.subscribe(&pane, move |screens, _, event, cx| match event {
            ExplorerEvent::Changed => screens.show_soon(cx),
            ExplorerEvent::Open(from, wanted) => screens.open_wanted(&own, *from, wanted, cx),
            ExplorerEvent::Archive => screens.archive_soon(own.clone(), cx),
            ExplorerEvent::Repository => {
                screens.show_open_button(cx);
                screens.show_center_soon(cx);
            }
        })
        .detach();
        self.explorers.insert(key, pane);
    }

    pub(crate) fn open_tabs(&mut self) -> Option<&mut Tabs> {
        self.tabs.get_mut(self.selected.as_ref()?)
    }

    pub(crate) fn shown_tab(&self) -> Option<&Subject> {
        let open = self.selected.as_ref().filter(|_| !self.lacks_workspace())?;
        self.tabs.get(open)?.selected()
    }

    /// The same with its workspace.
    pub(crate) fn shown_key(&self) -> Option<TabKey> {
        Some(TabKey {
            subject: self.shown_tab()?.clone(),
            workspace: self.selected.clone()?,
        })
    }

    /// The tab that is to see in the explorer. As in the original, the user is also with that one.
    pub(crate) fn explorer_key(&self) -> Option<TabKey> {
        let open = self.selected.as_ref().filter(|_| !self.lacks_workspace())?;
        let paned = self
            .tabs
            .get(open)
            .filter(|_| self.sees_explorer())?
            .paned();
        Some(TabKey {
            subject: paned.selected_in(paned.panes().docked()?)?.clone(),
            workspace: open.clone(),
        })
    }

    /// Both tabs that the user is with, by where they are.
    pub(crate) fn user_tabs(&self) -> BTreeMap<Dock, TabKey> {
        let main = self.shown_key().map(|tab| (Dock::Main, tab));
        let explorer = self.explorer_key().map(|tab| (Dock::Explorer, tab));
        main.into_iter().chain(explorer).collect()
    }

    /// The agent whose chat the user is with.
    pub(crate) fn shown_agent(&self) -> Option<AgentKey> {
        self.shown_key()?.agent()
    }

    /// The tabs whose content is to see now. The user is with one of them, see [`Self::shown_key`].
    pub(crate) fn seen_tabs(&self) -> Vec<TabKey> {
        let open = self.selected.as_ref().filter(|_| !self.lacks_workspace());
        let Some((key, tabs)) = open.and_then(|key| self.tabs.get_key_value(key)) else {
            return Vec::new();
        };
        let (paned, panes) = (tabs.paned(), tabs.paned().panes());
        let seen = match self.extent() {
            Extent::Focused | Extent::Narrow => vec![panes.focused()],
            Extent::All => panes.open(),
        };
        let seen = seen.into_iter().filter_map(|pane| paned.selected_in(pane));
        let of = |subject: &Subject| TabKey {
            workspace: key.clone(),
            subject: subject.clone(),
        };
        let mut seen: Vec<_> = seen.map(of).chain(self.explorer_key()).collect();
        // What is below them stays as it is.
        seen.extend(tabs.sheets().iter().map(|sheet| of(sheet.subject())));
        self.sheets.add_pages(&mut seen);
        seen
    }

    /// The agents whose chats are to see.
    pub(crate) fn seen_agents(&self) -> BTreeSet<AgentKey> {
        self.seen_tabs().iter().filter_map(TabKey::agent).collect()
    }

    /// The new agents whose pages are to see. That of a new workspace covers all tabs.
    pub(crate) fn seen_drafts(&self) -> BTreeSet<String> {
        if let Some(page) = &self.page {
            return BTreeSet::from([page.origin.draft.clone()]);
        }
        let tabs = self.seen_tabs().into_iter();
        tabs.filter_map(|tab| match tab.subject {
            Subject::Draft(id) => Some(id),
            _ => None,
        })
        .collect()
    }

    /// Brings everything up to date that is to see.
    pub(crate) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_compact = is_compact(window);
        self.follow_width(window, cx);
        self.follow_away(window, cx);
        self.follow_looking(window, cx);
        self.follow_arrival(cx);
        self.remember_project();
        self.show_page(window, cx);
        self.show_launcher(window, cx);
        self.make_terminal(window, cx);
        self.restart_scripts(window, cx);
        self.list_terminals(cx);
        self.follow_agents();
        self.follow_terminals();
        self.keep_told();
        self.open_failed_setup();
        self.follow_way_to_explorer(window, cx);
        self.keep_tabs(cx);
        let order = self.arrangement.order.clone();
        let list = self.list();
        if self.arrangement.order != order {
            sidebar_order::write(&*storage(cx), &self.arrangement.order);
        }
        let (selected, labels) = (self.selected.clone(), self.catalog());
        self.follow_selection(cx);
        self.follow_managing(cx);
        let display = Display::new(&self.arrangement, &self.shown);
        let hosts = self.hosts.looks();
        let selection = self.selecting.as_ref().map(Selecting::selection);
        self.list.update(cx, |view, cx| {
            view.show_selection(selection, cx);
            view.show_labels(&labels, cx);
            view.show_hosts(&hosts, cx);
            view.show_display(display, cx);
            view.show(list, selected, cx);
        });

        let heading = self.workspace().map(Heading::of);
        let offers = HeaderOffers {
            imports: self.told().is_connected && self.folder().is_some(),
            setup: self.can_show_setup(),
        };
        let open = self.selected.as_ref().map(|key| &key.host);
        let badge = open.and_then(|host| Some((host.clone(), hosts.get(host)?.badge.clone()?)));
        let refusal = open.and_then(|host| match &self.hosts.told(host).reach {
            crate::Reach::Refused(refusal) => Some(refusal.in_short),
            _ => None,
        });
        self.header.update(cx, |view, cx| {
            view.show(heading, offers, cx);
            view.show_host(badge, cx);
            view.show_refusal(refusal, cx);
        });
        let recent = self.switching.view.clone();
        recent.update(cx, |view, cx| view.show_hosts(&hosts, cx));
        self.show_scripts(cx);

        self.show_panes(window, cx);
        self.show_tabs(cx);
        self.show_chats(window, cx);
        self.show_terminals(window, cx);
        self.show_files(window, cx);
        self.show_setups(window, cx);
        self.show_browsers(window, cx);
        self.follow_setup_notice(cx);
        self.follow_icons(cx);
        self.follow_explorers(window, cx);
        self.show_open_button(cx);
        self.show_tracks(window, cx);
        self.show_subagent_chats(window, cx);
        self.tell_daemons();
        self.tell_focus();
        self.clear_attention(window, cx);
        self.show_syncing(cx);
        self.follow_center(window, cx);
        self.show_archived_menus(window, cx);
        self.show_sheets(window, cx);
        cx.notify();
    }

    fn show_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.selected.as_ref();
        if let Some((key, tabs)) = open.and_then(|key| self.tabs.get_key_value(key)) {
            let panes = tabs.paned().panes();
            let extent = self.extent();
            self.paned.show(key, panes, extent, window, cx);
        }
    }

    /// Those of a pane of the open workspace.
    pub(crate) fn tabs_of(&self, pane: &PaneId, cx: &App) -> Vec<Tab> {
        let (none, nobody) = (terminals::List::default(), subagents::Shown::default());
        let open = self.selected.as_ref().filter(|_| !self.is_waiting());
        let tabs = open.and_then(|key| {
            let terminals = self.lists.get(key).unwrap_or(&none);
            let tabs = self.tabs.get(key)?;
            Some(
                tabs.shown(
                    pane,
                    |id| self.agent(&key.agent(id)),
                    terminals,
                    self.hosts
                        .at(&key.host)
                        .map_or(&nobody, |own| &own.subagents),
                    &self.told_of_tree(cx),
                ),
            )
        });
        tabs.unwrap_or_default()
    }

    pub(crate) fn show_tabs(&mut self, cx: &mut Context<Self>) {
        let near = self.near_files(cx);
        let can_reopen = (self.selected.as_ref()).is_some_and(|key| self.closed.has_any(key));
        let tabs = self.selected.as_ref().and_then(|key| self.tabs.get(key));
        let focused = tabs.map(|tabs| tabs.paned().panes().focused());
        for (pane, row) in self.paned.rows() {
            let mut tabs = self.tabs_of(pane, cx);
            for tab in &mut tabs {
                tab.is_unsaved = match &tab.subject {
                    Subject::Draft(id) => self.has_written(id, cx),
                    Subject::File(path) => self.has_changed(path, cx),
                    _ => false,
                };
                self.browsing.look_at(tab, cx);
            }
            // In a narrow window, one pane is to see.
            if focused.is_none_or(|focused| focused == pane) {
                let folder = self.folder().map(Into::into);
                self.switcher.update(cx, |view, cx| {
                    view.set_files(folder, near.clone());
                    view.show(&tabs, cx);
                });
            }
            let folder = self.folder().map(Into::into);
            row.update(cx, |view, cx| {
                view.set_folder(folder);
                view.set_near_files(near.clone());
                view.show(tabs, cx);
                view.can_reopen(can_reopen, cx);
            });
        }
        self.show_closing(cx);
    }

    fn follow_agents(&mut self) {
        for (key, tabs) in &mut self.tabs {
            if !self.hosts.knows(&key.host) {
                continue;
            }
            let directory = &self.hosts.told(&key.host).directory;
            let is_complete = directory.agents_progress == Progress::Ready;
            // The tabs of one that the user archives stay as they are, for when it comes back.
            let is_listed = directory.workspaces.get(&key.id).is_some();
            let is_kept = self.archives.keeps(key, is_listed);
            if !is_kept {
                tabs.follow(directory.agents.iter(), is_complete);
            }
        }
    }

    fn keep_tabs(&mut self, cx: &App) {
        let now = (self.clock)(cx).timestamp().as_millisecond();
        self.layouts.keep(self.tabs.values(), now, cx);
    }

    /// What the daemon says of the open workspace.
    pub(crate) fn workspace(&self) -> Option<&CreationSnapshotWorkspace> {
        self.hosts.workspace(self.selected.as_ref()?)
    }

    /// Where the open workspace is.
    pub(crate) fn folder(&self) -> Option<&str> {
        self.workspace()?.workspace_directory.as_deref()
    }

    /// Follows the terminals of the open workspace, and of no other.
    fn list_terminals(&mut self, cx: &mut Context<Self>) {
        let open = self.selected.clone().zip(self.place());
        if self.listed.as_ref().map(|(open, _)| open) == open.as_ref() {
            return;
        }
        self.listed = open.and_then(|open| {
            let (key, place) = open.clone();
            let daemon = self.hosts.daemon(&key.host)?.clone();
            let (screens, window) = (cx.weak_entity(), self.window);
            let hear = move |list, cx: &mut App| {
                // There may be no window any more.
                let _ = window.update(cx, |_, window, cx| {
                    screens.update(cx, |screens, cx| {
                        screens.lists.insert(key.clone(), list);
                        if let Some(tabs) = screens.tabs.get_mut(&key) {
                            tabs.forget_started();
                        }
                        screens.show(window, cx);
                    })
                });
            };
            Some((open, daemon.list_terminals(place, Box::new(hear), cx)))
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
        let seen = self.seen_tabs();
        let seen: BTreeSet<_> = seen.iter().filter_map(TabKey::terminal).collect();
        let beside = self.explorer_key().and_then(|tab| tab.terminal());
        for (key, tabs) in &self.tabs {
            let is_open = self.selected.as_ref() == Some(key) && self.is_here();
            for tab in tabs.alive() {
                if let Subject::Terminal(id) = tab {
                    let id = key.beside(TerminalId::new(&**id));
                    let dock = match beside.as_ref() == Some(&id) {
                        true => Some(Dock::Explorer),
                        false => (is_open && tabs.selected() == Some(tab)).then_some(Dock::Main),
                    };
                    let is_shown = dock.is_some() || is_open && seen.contains(&id);
                    alive.insert(id, (is_open, is_shown, dock));
                }
            }
        }
        self.terminals.retain(|id, _| alive.contains_key(id));
        let folder = self.folder().map(String::from);
        // There, a keyboard would come up with it.
        let takes_focus = !self.is_compact;
        // If two come at once, the one in the explorer keeps the keyboard.
        let mut alive: Vec<_> = alive.into_iter().collect();
        alive.sort_by_key(|(_, (.., dock))| *dock);
        for (id, (is_open, is_shown, dock)) in alive {
            let Some(host) = self.hosts.at(id.host()) else {
                continue;
            };
            let told = &host.told;
            let abilities = told.is_connected.then_some(told.terminals);
            let pane = self.terminals.entry(id).or_insert_with_key(|key| {
                let daemon = host.daemon.clone();
                let pane = cx.new(|cx| TerminalPane::new(key.id().as_str(), daemon, cx));
                cx.subscribe(&pane, Self::hear_terminal).detach();
                let key = key.clone();
                cx.subscribe(&pane, move |screens, _, _: &TookKeyboard, _| {
                    screens.hear_keyboard(key.clone());
                })
                .detach();
                pane
            });
            let place = Place {
                open: is_open,
                shown: is_shown && window.is_window_active(),
                focused: dock.is_some(),
            };
            let takes_focus = dock.filter(|_| takes_focus);
            pane.update(cx, |pane, cx| {
                // The paths in it start there.
                if is_open && folder.is_some() {
                    pane.folder.clone_from(&folder);
                }
                pane.is_near = told.workspaces.opens_folders;
                pane.follow(abilities, place, takes_focus, window, cx);
            });
        }
    }

    /// Each file hears whether somebody sees it. A tab without a file here gets one when the user
    /// comes to it.
    fn show_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_alive = |(key, path): &(WorkspaceKey, String)| {
            let mut alive = self.tabs.get(key).into_iter().flat_map(Tabs::alive);
            alive.any(|tab| matches!(tab, Subject::File(own) if own == path))
        };
        // What the user changed in a file stays with its tab.
        let is_changed = |(key, path): &(WorkspaceKey, String), pane: &Entity<FilePane>| {
            let tabs = self.tabs.get(key);
            tabs.is_some_and(|tabs| tabs.has(&Subject::File(path.clone())))
                && pane.read(cx).is_modified(cx)
        };
        self.files
            .retain(|file, pane| is_alive(file) || is_changed(file, pane));
        let shown = self.seen_files();
        for file in &shown {
            let folder = self.folder().filter(|_| !self.files.contains_key(file));
            let Some((folder, daemon)) = folder.zip(self.hosts.daemon(&file.0.host)) else {
                continue;
            };
            let (daemon, web) = (daemon.clone(), self.web.clone());
            let pane = cx.new(|cx| FilePane::new(&file.1, folder, (daemon, web), cx));
            cx.subscribe_in(&pane, window, Self::hear_file).detach();
            let lines = self.tabs.get(&file.0).and_then(|tabs| tabs.lines(&file.1));
            if let Some(lines) = lines {
                pane.update(cx, |pane, cx| pane.show_line(lines.start, cx));
            }
            self.files.insert(file.clone(), pane);
        }
        let is_active = window.is_window_active();
        for (file, pane) in &self.files {
            let is_seen = is_active && self.is_here() && shown.contains(file);
            let is_connected = self.hosts.told(&file.0.host).is_connected;
            let has_vim_keys = self.reading.has_vim_keys;
            pane.update(cx, |pane, cx| {
                pane.set_vim_keys(has_vim_keys, cx);
                pane.follow(is_connected, is_seen, cx);
            });
        }
    }

    /// Whether a file of the open workspace has changes that are not saved yet.
    pub(crate) fn has_changed(&self, path: &str, cx: &App) -> bool {
        let key = self.selected.clone().zip(Some(path.to_owned()));
        let pane = key.and_then(|key| self.files.get(&key));
        pane.is_some_and(|pane| pane.read(cx).is_modified(cx))
    }

    pub(crate) fn shown_file(&self) -> Option<(WorkspaceKey, String)> {
        match self.shown_tab()? {
            Subject::File(path) => Some((self.selected.clone()?, path.clone())),
            _ => None,
        }
    }

    fn seen_files(&self) -> Vec<(WorkspaceKey, String)> {
        let seen = self.seen_tabs().into_iter();
        seen.filter_map(|tab| match tab.subject {
            Subject::File(path) => Some((tab.workspace, path)),
            _ => None,
        })
        .collect()
    }

    /// Goes to a file of a workspace, unless the user has gone elsewhere meanwhile.
    /// It was opened from another tab, if there is `from`.
    pub(crate) fn open_file(
        &mut self,
        key: WorkspaceKey,
        file: FileSpot,
        (place, from): (OpensIn, Option<&Subject>),
        cx: &mut Context<Self>,
    ) {
        if self.selected.as_ref() != Some(&key) {
            return;
        }
        let is_compact = self.is_compact;
        if let Some(tabs) = self.open_tabs() {
            match is_compact {
                true => tabs.go_to_file_in_narrow(&file, from),
                false => tabs.open_in(place, &Wish::File(file.clone()), from),
            }
        }
        let own = (key, file.path().to_owned());
        if let (Some(pane), Some(lines)) = (self.files.get(&own), file.lines()) {
            pane.update(cx, |pane, cx| pane.show_line(lines.start, cx));
        }
        self.show_soon(cx);
    }

    /// The window is busy with what led here.
    pub(crate) fn show_soon(&self, cx: &mut Context<Self>) {
        let (window, screens) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| screens.show(window, cx))
            });
        });
    }

    fn feed(&self, id: &AgentKey, open: Arc<OpenChat>) -> Feed {
        let agent = self.agent(id);
        let asked = agent.map_or(&[][..], |agent| &agent.said.pending_permissions);
        Feed {
            activity: Activity::of(agent, Some(&open)).in_chat(Some(&open)),
            waits_for_permission: !asked.is_empty(),
            approvals: asked.iter().filter_map(approval).collect(),
            known: self.known(id.host(), self.folder_of(id), self.names_of_commands(id)),
            has_outline: self.has_outline(id.host()),
            forks: if self.hosts.told(id.host()).forks_by_row {
                Forks::AfterRows
            } else {
                Forks::AfterReplies
            },
            shows: self.reading.shows,
            rewinds: agent.map_or_else(Rc::default, |agent| rewinds(&agent.said.capabilities)),
            open,
        }
    }

    pub(crate) fn known(
        &self,
        host: &HostId,
        folder: Option<FolderKey>,
        commands: Vec<String>,
    ) -> Arc<Known> {
        let agents = self.hosts.told(host).directory.agents.iter().map(|agent| {
            let own = Colleague {
                title: agent.said.title.clone(),
                provider: agent.said.provider.clone(),
            };
            (agent.said.id.clone(), own)
        });
        let labels = folder.as_ref().and_then(|folder| self.labels.get(folder));
        Arc::new(Known {
            providers: labels.cloned().unwrap_or_default(),
            folder: folder.map(|folder| folder.id().to_string()),
            commands,
            agents: agents.collect(),
        })
    }

    /// Paseo's phone app has none.
    pub(crate) fn has_outline(&self, host: &HostId) -> bool {
        let is_told = self.hosts.told(host).lists_prompts;
        self.reading.has_outline && is_told && !cfg!(target_os = "ios")
    }

    /// Shows a picture of the chat that the user is with as large as the window allows.
    pub(crate) fn enlarge(
        &mut self,
        picture: Arc<Bitmap>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lightbox
            .update(cx, |lightbox, cx| lightbox.open(picture, window, cx));
        self.enlarged_in = self.front_key();
    }

    /// A large picture goes with its chat.
    fn close_picture_of_others(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.enlarged_in.as_ref();
        if own.is_some_and(|own| !self.seen_tabs().contains(own)) {
            self.enlarged_in = None;
            self.lightbox
                .update(cx, |lightbox, cx| lightbox.close(window, cx));
        }
    }

    /// They forget what belongs to a chat that somebody sees.
    fn hide_others(&self, cx: &mut Context<Self>) {
        let seen = self.seen_agents();
        let agents = self.chats.iter();
        let agents = agents.filter(|(agent, _)| !seen.contains(agent));
        let seen = self.seen_subagents();
        let subagents = self.subagents.chats.iter();
        let subagents = subagents.filter(|(key, _)| !seen.contains(key));
        let subagents = subagents.map(|(_, chat)| chat);
        for chat in agents.map(|(_, chat)| chat).chain(subagents) {
            chat.update(cx, ChatView::hide);
        }
    }

    /// The chats that are to see get what is new, and those without a tab go. The others wait until
    /// the user comes back to them.
    pub(crate) fn show_chats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_picture_of_others(window, cx);
        self.hide_others(cx);
        let open: BTreeSet<_> = self.open_agents().collect();
        self.chats.retain(|agent, _| open.contains(agent));
        self.boxes.keep(&open);
        let drafts = self.tabs.values().flat_map(Tabs::drafts);
        let own = self.page.as_ref().map(|page| &page.origin.draft);
        self.new_agents.keep(&drafts.chain(own).cloned().collect());
        let (agents, drafts) = (self.seen_agents(), self.seen_drafts());
        if !(agents.is_empty() && drafts.is_empty()) {
            self.boxes.left_for(&agents);
        }
        for draft in drafts {
            self.show_new_agent(&draft, window, cx);
        }
        for agent in agents {
            self.show_chat(agent, window, cx);
        }
    }

    fn show_chat(&mut self, agent: AgentKey, window: &mut Window, cx: &mut Context<Self>) {
        let chat = self.chat_of(&agent);
        let Some(chat) = chat
            .and_then(|chat| chat.open.clone())
            .filter(|chat| has_any(chat))
        else {
            return;
        };
        self.show_box(&agent, &chat, window, cx);
        if let Some(view) = self.chats.get(&agent).cloned() {
            let feed = self.feed(&agent, chat);
            let has_bar = !self.is_in_sheet(&agent);
            view.update(cx, |view, cx| {
                view.show(feed, cx);
                view.set_bar(has_bar, cx);
            });
            return;
        }
        let (view, events) = self.make_chat(&agent, chat, window, cx);
        events.detach();
        if self.is_in_sheet(&agent) {
            view.update(cx, |view, cx| view.set_bar(false, cx));
        }
        self.chats.insert(agent, view);
    }

    pub(crate) fn make_chat(
        &self,
        agent: &AgentKey,
        chat: Arc<OpenChat>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Entity<ChatView>, Subscription) {
        let feed = self.feed(agent, chat);
        let clock = self.clock.clone();
        let album = self.album(Some(agent.host()));
        let view = cx.new(|cx| ChatView::new(feed, album, move |cx| clock(cx), cx).below_a_bar());
        let events = self.hear_from(&view, agent, window, cx);
        (view, events)
    }

    /// Does what the user wants in this chat, for this agent.
    pub(crate) fn hear_from(
        &self,
        view: &Entity<ChatView>,
        agent: &AgentKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let own = agent.clone();
        cx.subscribe_in(view, window, move |screens, view, event, window, cx| {
            screens.hear_chat(&own, view, event, window, cx);
        })
    }

    fn hear_chat(
        &mut self,
        agent: &AgentKey,
        view: &Entity<ChatView>,
        event: &ChatEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((daemon, id)) = self.hosts.daemon_of(agent) else {
            return;
        };
        match event {
            ChatEvent::LoadOlder => daemon.load_older(id),
            ChatEvent::OpenFile(_) | ChatEvent::OpenFound(_) | ChatEvent::LookUp(_) => {
                self.hear_links(view, event, cx);
            }
            ChatEvent::Enlarge(picture) => {
                let picture = picture.clone();
                self.enlarge(picture, window, cx);
            }
            ChatEvent::OpenPage(url) => self.follow_link(url, window, cx),
            ChatEvent::WriteCommand(command) => {
                if let Some(own) = self.boxes.of(agent).cloned() {
                    own.update(cx, |own, cx| own.write_command(command, window, cx));
                }
            }
            ChatEvent::OpenAgent(sender) => self.open_sender(sender, agent.host(), window, cx),
            ChatEvent::Rewind {
                message,
                mode,
                prompt,
            } => self.rewind(agent, message, *mode, prompt, window, cx),
            ChatEvent::Search { run, query, cursor } => {
                let answer = daemon.search(id, query, *cursor);
                let (view, run) = (view.downgrade(), *run);
                cx.spawn(async move |_, cx| {
                    let page = answer.await.ok();
                    // The chat may be closed by then.
                    let _ = view.update(cx, |view, cx| view.found(run, page, cx));
                })
                .detach();
            }
            ChatEvent::ListPrompts(question) => {
                let answer = daemon.list_prompts(id);
                let (view, question) = (view.downgrade(), *question);
                cx.spawn(async move |_, cx| {
                    let prompts = answer.await.ok();
                    // The chat may be closed by then.
                    let _ = view.update(cx, |view, cx| view.listed(question, prompts, cx));
                })
                .detach();
            }
            ChatEvent::LoadEnd => daemon.return_to_end(id),
            ChatEvent::Jump(place) => daemon.jump(id, place.clone()),
            ChatEvent::Fork(wish) => self.fork(agent, view, wish.clone(), window, cx),
            ChatEvent::Answer { request, response } => {
                let answer = daemon.answer(id, request, response.clone());
                let (view, request) = (view.downgrade(), request.clone());
                cx.spawn_in(window, async move |_, cx| {
                    let is_ok = answer.await.is_ok();
                    // The chat may be closed by then.
                    let _ = view.update(cx, |view, cx| view.answered(&request, is_ok, cx));
                })
                .detach();
            }
        }
    }

    /// All that have a tab or are in a sheet, on all hosts.
    pub(crate) fn open_agents(&self) -> impl Iterator<Item = AgentKey> {
        let tabs = self.tabs.iter();
        tabs.flat_map(|(key, tabs)| tabs.agents().map(|id| key.agent(&**id)))
            .chain(self.sheets.pages().filter_map(TabKey::agent))
    }

    /// What this daemon was told, a new one in its place does not know.
    /// Its terminals are listed anew when somebody looks.
    pub(crate) fn forget_listed(&mut self, host: &HostId) {
        let listed = self.listed.take();
        self.listed = listed.filter(|((key, _), _)| key.host != *host);
    }

    pub(crate) fn forget_told(&mut self, host: &HostId) {
        self.viewed.retain(|key| key.host() != host);
        self.folders.retain(|key| key.host() != host);
        self.kept_open.retain(|key| key.host() != host);
        self.whereabouts.forget(host);
        self.subagents.viewed.retain(|key| key.host() != host);
    }

    fn tell_daemons(&mut self) {
        let mut viewed = self.seen_agents();
        // Also before the daemon answers, for what it told before.
        viewed.retain(|agent| self.hosts.at(agent.host()).is_some());
        if self.viewed != viewed {
            self.boxes.keep_queues(&viewed);
            let before = std::mem::replace(&mut self.viewed, viewed);
            self.hosts
                .tell_changed(&before, &self.viewed, |daemon, own| daemon.view(own));
        }
        let drafts = self.seen_drafts();
        let drafts = drafts.iter().filter_map(|draft| self.folder_of_new(draft));
        // Without a project there is none, and the providers of the daemon count.
        let drafts = drafts.filter(|folder| !folder.id().as_str().is_empty());
        let agents = self.viewed.iter().filter_map(|key| self.folder_of(key));
        let folders: BTreeSet<_> = agents.chain(drafts).collect();
        if self.folders != folders {
            self.hosts
                .tell_changed(&self.folders, &folders, |daemon, own| {
                    daemon.follow_providers(own);
                });
            self.folders = folders;
        }
        let open = self.open_agents();
        let open: BTreeSet<_> = open.filter(|key| self.hosts.knows(key.host())).collect();
        if self.kept_open != open {
            self.hosts
                .tell_changed(&self.kept_open, &open, |daemon, own| {
                    daemon.keep_open(own.iter().cloned().collect());
                });
            self.kept_open = open;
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
            ListEvent::Open(key) => {
                self.await_no_agent();
                self.visit(key.clone(), window, cx);
            }
            ListEvent::Fold(fold) => self.arrangement.toggle(fold.clone()),
            ListEvent::ShowWhole(fold) => self.arrangement.toggle_whole(fold.clone()),
            ListEvent::OpenPage(page) => self.follow_link(page, window, cx),
            ListEvent::OpenProjectSettings(project) => self.open_project_settings(project, cx),
            ListEvent::OpenWindow(folder) => self.open_window(folder, cx),
            ListEvent::OpenFolder(folder) => Self::open_folder(folder, cx),
            ListEvent::AddProject => self.ask_for_project(window, cx),
            ListEvent::Pick(key) => self.pick(key, None),
            ListEvent::PickUpTo(key, visible) => self.pick(key, Some(visible)),
            ListEvent::Act(key, action) => self.act_on(key, *action, window, cx),
            ListEvent::RemoveProject(project, name) => {
                self.remove_project(project, name, |_, _, _| {}, window, cx);
            }
            ListEvent::Label(key, own) => self.label(key, own, window, cx),
            ListEvent::Rename(key, title) => self.rename(key, title.clone(), cx),
            ListEvent::NewWorkspace(project) => {
                self.await_no_agent();
                self.new_workspace_in(project.as_ref(), window, cx);
                return;
            }
            ListEvent::ImportSession => self.ask_for_session_of_any(window, cx),
            ListEvent::Arrange(choice) => {
                self.arrangement.apply(choice);
                self.keep_arrangement(cx);
            }
            ListEvent::Reorder(new) => {
                self.arrangement.reorder(new.clone());
                sidebar_order::write(&*storage(cx), &self.arrangement.order);
            }
            ListEvent::Show(choice) => self.shown.apply(*choice),
            ListEvent::ManageLabels => self.manage_labels(window, cx),
        }
        self.show(window, cx);
    }

    fn hear_header(
        &mut self,
        _: &Entity<HeaderView>,
        event: &HeaderEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (text, what) = match event {
            HeaderEvent::CopyFolder(folder) => (folder, "Workspace path"),
            HeaderEvent::CopyBranch(branch) => (branch, "Branch name"),
            HeaderEvent::ShowSetup => return self.show_setup(cx),
            HeaderEvent::ImportSession => return self.import_here(window, cx),
            HeaderEvent::ToggleMaximized => return self.toggle_maximized(cx),
            HeaderEvent::ShowRefusal => {
                if let Some(key) = &self.selected {
                    self.want_refusal(&key.host, cx);
                }
                return;
            }
            HeaderEvent::Archive => {
                if let Some(key) = self.selected.clone() {
                    self.archive_soon(key, cx);
                }
                return;
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        toast::show(Toast::copied(Some(what)), cx);
    }

    pub(crate) fn keep_arrangement(&self, cx: &Context<Self>) {
        sidebar_view::write(&*storage(cx), &self.arrangement);
    }

    /// Of the row of a pane.
    fn hear_tabs_of(
        &mut self,
        pane: &PaneId,
        event: &TabsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What opens, opens there.
        if let TabsEvent::New(new) = event {
            return self.open_new(pane, new, window, cx);
        }
        let opens = matches!(event, TabsEvent::Reopen | TabsEvent::Split(_));
        if let Some(tabs) = self.open_tabs().filter(|_| opens) {
            tabs.focus_pane(pane);
        }
        self.hear_tabs(event, window, cx);
    }

    fn hear_panes(&mut self, event: &PanesEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tabs) = self.open_tabs() {
            match event {
                PanesEvent::Focused(pane) => tabs.focus_pane(pane),
                PanesEvent::Resized { group, shares } => tabs.resize(group, shares),
                PanesEvent::Dropped { tab, drop } => tabs.drop_tab(tab, drop),
            }
        }
        self.show(window, cx);
    }

    /// Of the row and of the list in the header.
    pub(crate) fn hear_tabs(
        &mut self,
        event: &TabsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TabsEvent::Select(tab) => self.go_to_tab(tab, window, cx),
            TabsEvent::New(new) => {
                let tabs = self.shown_tabs();
                let pane = tabs.map(|tabs| tabs.paned().panes().focused().clone());
                if let Some(pane) = pane {
                    self.open_new(&pane, new, window, cx);
                }
            }
            TabsEvent::Split(side) => self.split(*side, window, cx),
            TabsEvent::ExitFocusMode => self.toggle_focus_mode(cx),
            TabsEvent::EditProfiles => self.edit_profiles(cx),
            TabsEvent::Archived(event) => self.hear_archived(event, window, cx),
            TabsEvent::Reopen => self.reopen_last(window, cx),
            TabsEvent::Close(closing, tab) => self.close_tabs(*closing, tab, window, cx),
            TabsEvent::CopyId(tab) => copy_id(tab, cx),
            TabsEvent::ShowInFiles(path) => self.show_in_files(path.clone(), window, cx),
            TabsEvent::Reveal(path) => self.reveal_elsewhere(path.clone(), cx),
            TabsEvent::OpenByDefault(path) => self.open_by_default(path, cx),
            TabsEvent::Download(path) => self.download_file(path, cx),
            TabsEvent::CopyPath(path) => copy(path, "Path", cx),
            TabsEvent::CopyRelativePath(path) => copy(path, "Relative path", cx),
            TabsEvent::Rename(Subject::Terminal(id)) => self.rename_terminal(id, window, cx),
            TabsEvent::Rename(Subject::Agent(id)) => self.rename_agent(id, window, cx),
            // The others have no name to change.
            TabsEvent::Rename(_) => {}
            TabsEvent::CopyResumeCommand(id) => self.copy_resume_command(id, cx),
            TabsEvent::Reload(id) => self.reload_agent(id, cx),
        }
    }

    /// As [`Self::go_to`], and out of the settings if they are in front.
    pub(crate) fn visit(&mut self, key: WorkspaceKey, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(key, cx);
        // Without the shell there is nothing in front.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.go_to_main(window, cx));
    }

    /// Opens a workspace, and on a phone goes from the list to it.
    pub(crate) fn go_to(&mut self, key: WorkspaceKey, cx: &mut Context<Self>) {
        // In another window something else may have been opened since then.
        if self.last.as_ref() != Some(&key) {
            last::write(&*storage(cx), &key);
        }
        self.open_workspace(key, cx);
        // Without the shell there is nothing left to show it in.
        let _ = self.shell.update(cx, |shell, cx| shell.uncover(cx));
    }

    pub(crate) fn open_workspace(&mut self, key: WorkspaceKey, cx: &mut Context<Self>) {
        self.switching.visit(&key, &*storage(cx));
        self.away = self.away.take().filter(|away| away.is_of(&key));
        self.select(key, cx);
        self.show_in_shell(Some(self.header.clone().into()), cx);
    }

    pub(crate) fn show_in_shell(&self, header: Option<AnyView>, cx: &mut Context<Self>) {
        let body = cx.entity().into();
        let is_open = self.selected.is_some();
        let has_tabs = is_open && self.away.is_none();
        let (beside, actions) = (self.beside(), self.actions(cx));
        // Only the page for a new workspace has no header.
        let on_phones = header.is_none().then(|| Self::import_on_phones(cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.show_tabs(has_tabs, cx);
            shell.show_workspace(is_open, cx);
            shell.show_on_phones(on_phones, cx);
            let screen = Screen {
                header,
                actions,
                body,
            };
            shell.show(screen, cx);
            shell.show_explorer(beside, cx);
        });
    }

    fn is_told(&self) -> bool {
        self.is_here()
            && self.told().directory.agents_progress == Progress::Ready
            && self.knows_terminals()
    }

    /// It stays told when the daemon goes away.
    fn keep_told(&mut self) {
        if let Some(key) = self.selected.clone().filter(|_| self.is_told()) {
            self.was_told.insert(key);
        }
    }

    /// The daemon has not yet told whether the open workspace has anything to show.
    pub(crate) fn is_waiting(&self) -> bool {
        let is_known = match &self.selected {
            Some(key) => self.was_told.contains(key) || self.is_told(),
            None => false,
        };
        let is_new = |tab: &Subject| matches!(tab, Subject::New(_));
        !is_known
            && self
                .shown_tabs()
                .is_none_or(|tabs| tabs.open().iter().all(is_new))
    }

    /// The daemon told them, or can't.
    fn knows_terminals(&self) -> bool {
        let list = self.selected.as_ref().and_then(|key| self.lists.get(key));
        list.is_some_and(|list| !matches!(list.progress, Progress::Loading | Progress::Waiting))
    }

    fn body(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        if let Some(page) = &self.page {
            return self.draw_page(page, window, cx);
        }
        if let Some(looking) = &self.looking {
            return self.draw_looking(looking, window, cx);
        }
        if self.selected.is_none() {
            return div().into_any_element();
        }
        let away = self.draw_away(window, cx);
        away.unwrap_or_else(|| self.paned.view().into_any_element())
    }

    /// What is below the tabs of the explorer.
    pub(crate) fn draw_docked(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let paned = self.shown_tabs().map(Tabs::paned);
        let docked = paned.and_then(|paned| paned.selected_in(paned.panes().docked()?));
        let tab = self.selected.clone().zip(docked.cloned());
        let Some((workspace, subject)) = tab else {
            return div().into_any_element();
        };
        let is_view = matches!(subject, Subject::View(_));
        let content = match is_view || !self.is_waiting() {
            true => self.draw_tab(
                &TabKey {
                    workspace,
                    subject: subject.clone(),
                },
                window,
                cx,
            ),
            false => waiting::loading(names::WORKSPACE_LOADING, "Loading workspace", cx)
                .into_any_element(),
        };
        // The others have the color of the explorer.
        let is_chat = matches!(
            subject,
            Subject::Agent(_) | Subject::Subagent(_) | Subject::Draft(_) | Subject::Setup(_)
        );
        div()
            .size_full()
            .when(is_chat, |place| place.bg(cx.theme().colors.surface0))
            .child(content)
            .into_any_element()
    }

    /// What is below the tabs of a pane.
    pub(crate) fn draw_pane(
        &self,
        pane: &PaneId,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let open = self.selected.as_ref().filter(|_| !self.lacks_workspace());
        let open = open.and_then(|key| self.tabs.get_key_value(key));
        let tab = open.and_then(|(key, tabs)| {
            Some(TabKey {
                workspace: key.clone(),
                subject: tabs.paned().selected_in(pane)?.clone(),
            })
        });
        let Some(tab) = tab.filter(|_| !self.is_waiting()) else {
            return waiting::loading(names::WORKSPACE_LOADING, "Loading workspace", cx)
                .into_any_element();
        };
        self.draw_tab(&tab, window, cx)
    }

    pub(crate) fn draw_tab(&self, tab: &TabKey, window: &Window, cx: &Context<Self>) -> AnyElement {
        let not_there = || match self.workspace() {
            Some(_) => waiting::no_folder(window, cx).into_any_element(),
            None => waiting::loading(names::WORKSPACE_LOADING, "Loading workspace", cx)
                .into_any_element(),
        };
        match &tab.subject {
            Subject::Terminal(id) => {
                let pane = self
                    .terminals
                    .get(&tab.workspace.beside(TerminalId::new(&**id)));
                let pane = pane.cloned();
                pane.map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            }
            Subject::Subagent(key) => {
                self.draw_subagent(&tab.workspace.beside(key.clone()), window, cx)
            }
            Subject::Draft(draft) => self.draw_new_agent(draft, window, cx),
            Subject::New(_) => self
                .new_tabs
                .of(tab)
                .map_or_else(not_there, |page| page.clone().into_any_element()),
            Subject::File(path) => {
                let pane = self.files.get(&(tab.workspace.clone(), path.clone()));
                pane.map_or_else(not_there, |pane| pane.clone().into_any_element())
            }
            Subject::View(_) => match self.explorer().map(|pane| pane.read(cx)) {
                Some(pane) if pane.has_folder() => div()
                    .size_full()
                    .children(pane.tab(&tab.subject))
                    .into_any_element(),
                _ => waiting::no_folder(window, cx).into_any_element(),
            },
            Subject::Changes(_) | Subject::Commit(_) => {
                let pane = self.explorer();
                let pane = pane.and_then(|pane| pane.read(cx).tab(&tab.subject));
                pane.map_or_else(not_there, IntoElement::into_any_element)
            }
            Subject::Setup(id) => {
                let pane = self.setups.get(&setup_of(&tab.workspace, id));
                pane.map_or_else(not_there, |pane| pane.clone().into_any_element())
            }
            Subject::Browser(id) => {
                let pane = self.browsing.pane(id);
                pane.map_or_else(not_there, |pane| pane.clone().into_any_element())
            }
            Subject::Agent(id) => self.draw_chat(tab.workspace.agent(&**id), window, cx),
        }
    }

    fn draw_chat(&self, agent: AgentKey, window: &Window, cx: &Context<Self>) -> AnyElement {
        if let Some(chat) = self.chats.get(&agent) {
            let parent = agent.beside(Parent::Agent(agent.id().to_string()));
            let in_sheet = self.is_in_sheet(&agent);
            let facts = in_sheet.then(|| self.facts_of(&agent)).flatten();
            let whole = div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .children(facts.map(|facts| subtitle(of_view::AGENT_SUBTITLE, facts, window, cx)))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .capture_any_mouse_down(Self::hear_press(agent.clone(), cx))
                        .child(chat.clone())
                        .children(self.track_of(&parent))
                        .children(self.notices.get(&agent).cloned()),
                )
                .children(self.draw_not_updated(&agent, window, cx))
                .map(|whole| match in_sheet {
                    true => whole.children(self.way_to_starter(&agent, window, cx)),
                    false => whole.children(self.draw_box(&agent, window, cx)),
                })
                .children(self.draw_archiving(&agent, window, cx));
            let own = self
                .boxes
                .of(&agent)
                .filter(|_| self.has_box(&agent))
                .cloned();
            return self
                .with_drops(
                    agent.id().as_str(),
                    Some(agent.host().clone()),
                    own,
                    whole,
                    cx,
                )
                .into_any_element();
        }
        // Everywhere else the connection stays, and Paseo waits for the chat.
        if let crate::unreachable::Reach::Refused(refusal) = &self.hosts.told(agent.host()).reach
            && self.agent(&agent).is_none()
        {
            return Self::draw_refused_agent(agent.host(), refusal, window, cx);
        }
        match self.chat_of(&agent).map(|chat| &chat.status) {
            Some(Status::Failed(why)) => {
                let daemon = self.hosts.daemon(agent.host()).cloned();
                let retry: Press = Box::new(move |_, _, _| {
                    if let Some(daemon) = &daemon {
                        daemon.retry(agent.id());
                    }
                });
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
        // The window may have another width now.
        self.make_room(window, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().colors.surface0)
            .child(div().flex_1().min_h_0().child(self.body(window, cx)))
            .child(self.lightbox.clone())
    }
}
