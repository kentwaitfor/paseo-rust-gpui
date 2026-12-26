//! The command center in the app: what it lists, and what becomes of what the user chooses in it.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Task, Window};
use paseo_archive::{ArchivedAgent, Latest, LatestWorkspace, Place};
use paseo_client::Failure;
use paseo_client::directory::{ArchiveWish, Wanted};
use paseo_command_center::{Archived, Entry, Row, RowId, SublistName, Tab, Task as Does, sort};
use paseo_command_center_contents::{
    Answer as Found, Around, Ask, Finder, Host, Hosts, Link, Look,
};
use paseo_command_center_entries::{
    Do, OpenTab, Panel, Paseo, Place as Opens, Root, TabDo, TabKind, Workspace,
};
use paseo_command_center_entries::{root, workspace};
use paseo_command_center_view::{CenterEvent, CenterView};
use paseo_content::links::{full_path, relative_path};
use paseo_settings::ThemeChoice;
use paseo_shortcuts::Action;
use paseo_ui::shell::Asked;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::shortcuts::{Answers, ShortcutStore, platform, run};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::importing::Goal;
use paseo_workspaces::{
    Action as OfWorkspace, Closing, ExplorerView, FileSpot, Folder, FolderKey, HostId, OpensIn,
    Subject, Wish, WorkspaceKey,
};

use crate::archiving::DIVERGED;
use crate::daemon::{Answer, Hear, History};
use crate::screens::{Clock, Screens};
use crate::terminals::{copy, copy_id};
use crate::themes::Themes;

pub type LatestWorkspaces = Rc<Latest<LatestWorkspace<HostId>>>;
pub type LatestAgents = Rc<Latest<Rc<ArchivedAgent<HostId>>>>;

/// What the command center needs of a daemon.
pub trait SearchesArchive {
    fn find(&self, ask: Ask) -> Pin<Box<dyn Future<Output = Found>>>;
    /// Tells what was archived last, and tells it again when that changes, as long as the task is
    /// kept. A daemon that does not know it says nothing.
    fn follow_archive(&self, hear: Hear<LatestWorkspaces>, cx: &mut App) -> Task<()>;
    /// The same for the agents of a workspace, or why it can't. That is for the user to read.
    fn follow_archived_agents(
        &self,
        place: Place<HostId>,
        hear: Hear<Result<LatestAgents, String>>,
        cx: &mut App,
    ) -> Task<()>;
    fn restore_workspace(&self, workspace: &str) -> Answer<()>;
    /// Tells whether a folder is surely without Git, and tells it again when that changes, as long as
    /// the task is kept.
    fn follow_plainness(&self, folder: &str, hear: Hear<bool>, cx: &mut App) -> Task<()>;
}

pub(crate) struct Finding {
    pub(crate) view: Entity<CenterView<Paseo>>,
    finder: Finder,
    latest_workspaces: Option<LatestWorkspaces>,
    /// By the workspaces.
    pub(crate) latest_agents: BTreeMap<String, LatestAgents>,
    /// Why there is nothing new of those of the open workspace.
    pub(crate) agents_failed: Option<String>,
    /// Those that are on their way back from the archive.
    restoring: Vec<RowId<Paseo>>,
    /// They keep up what was archived last, also while it is closed, so that it opens with it.
    follows_host: Option<(HostId, Task<()>)>,
    follows_workspace: Option<(WorkspaceKey, Task<()>)>,
    /// While it is open. They wait for answers, and for the user to stop typing.
    waits: Option<Vec<Task<()>>>,
    /// Also only while it is open.
    plainness: Option<Plainness>,
    _subscriptions: [Subscription; 2],
}

/// Whether the folder of the open workspace is without Git.
struct Plainness {
    folder: FolderKey,
    is_plain: bool,
    _follow: Task<()>,
}

impl Finding {
    /// It asks the daemons anew. One of them is another one now, or gone.
    pub(crate) fn let_go(&mut self) {
        self.follows_host = None;
        self.follows_workspace = None;
        self.plainness = None;
    }

    pub(crate) fn new(clock: Clock, window: &mut Window, cx: &mut Context<Screens>) -> Self {
        let shortcuts = ShortcutStore::of(cx).shortcuts().clone();
        let on = platform(cx);
        let view = cx.new(|cx| CenterView::new(shortcuts, on, move |cx| clock(cx), window, cx));
        Self {
            _subscriptions: [
                cx.subscribe_in(&view, window, Screens::hear_center),
                cx.observe(&view, |screens, view, cx| {
                    if !view.read(cx).is_open() {
                        screens.finding.waits = None;
                        screens.finding.plainness = None;
                        screens.finding.finder.look(None);
                    }
                }),
            ],
            view,
            finder: Finder::default(),
            latest_workspaces: None,
            latest_agents: BTreeMap::new(),
            agents_failed: None,
            restoring: vec![],
            follows_host: None,
            follows_workspace: None,
            waits: None,
            plainness: None,
        }
    }
}

impl Screens {
    pub(crate) fn toggle_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.finding.view.clone();
        if view.read(cx).is_open() {
            view.update(cx, |view, cx| view.close(window, cx));
        } else {
            self.fill_center(Look::on(Tab::All), window, cx);
            view.update(cx, |view, cx| view.show_tab(Tab::All, window, cx));
        }
    }

    pub(crate) fn show_archive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_center(Look::on(Tab::Archived), window, cx);
        let view = &self.finding.view;
        view.update(cx, |view, cx| view.show_tab(Tab::Archived, window, cx));
    }

    /// Those of the open workspace.
    pub(crate) fn look_for_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_center(Look::for_files(), window, cx);
        self.finding.view.update(cx, |view, cx| {
            view.show_sublist(SublistName::Files, window, cx);
        });
    }

    /// It has to open with all that is known, because it marks the first row that it lists.
    pub(crate) fn fill_center(&mut self, look: Look, window: &mut Window, cx: &mut Context<Self>) {
        self.tell_finder(cx);
        if self.finding.waits.is_none() {
            self.finding.waits = Some(vec![]);
            self.finding.finder.look(Some(look));
        }
        self.follow_plainness(window, cx);
        self.show_found(window, cx);
    }

    fn hear_center(
        &mut self,
        view: &Entity<CenterView<Paseo>>,
        event: &CenterEvent<Paseo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CenterEvent::Changed => {
                let look = Look::of(view.read(cx));
                self.finding.finder.look(look);
            }
            CenterEvent::WantsMore { with_agents } => {
                self.finding.finder.load_older(*with_agents);
            }
            CenterEvent::Unarchive(archived) => self.restore(archived, window, cx),
            CenterEvent::Takes(row) => {
                self.take(row, window, cx);
                return;
            }
        }
        self.show_found(window, cx);
    }

    /// Brings it up to date with everything else.
    pub(crate) fn follow_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_archive(window, cx);
        if self.finding.waits.is_some() {
            self.follow_plainness(window, cx);
            self.show_center(window, cx);
        }
    }

    /// Tells it all that the app knows.
    fn show_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tell_finder(cx);
        self.show_found(window, cx);
    }

    fn tell_finder(&mut self, cx: &App) {
        let around = Around {
            open: self.open_one(cx).cloned(),
            shows_background: self.arrangement.shows_background,
        };
        let hosts = self.hosts();
        self.finding.finder.set_around(around);
        self.finding.finder.set_hosts(hosts);
    }

    /// Asks what is to be asked, and shows what is found by now.
    fn show_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asks = self.finding.finder.take_asks().into_iter();
        let asks = asks.filter_map(|ask| {
            let answer = self.hosts.daemon(ask.host())?.find(ask);
            Some(cx.spawn_in(window, async move |screens, cx| {
                let answer = answer.await;
                // It may be gone by then, and here too.
                let _ = screens.update_in(cx, |screens, window, cx| {
                    screens.finding.finder.answer(answer);
                    screens.show_found(window, cx);
                });
            }))
        });
        let mut wait: Vec<_> = asks.collect();
        wait.extend(
            self.finding
                .finder
                .take_waits()
                .into_iter()
                .map(|(time, wait)| {
                    let timer = cx.background_executor().timer(time);
                    cx.spawn_in(window, async move |screens, cx| {
                        timer.await;
                        let _ = screens.update_in(cx, |screens, window, cx| {
                            screens.finding.finder.go_on(wait);
                            screens.show_found(window, cx);
                        });
                    })
                }),
        );
        if let Some(waits) = &mut self.finding.waits {
            waits.retain(|task| !task.is_ready());
            waits.extend(wait);
        }
        let mut contents = self.finding.finder.contents();
        contents.entries = self.entries(window, cx);
        contents.visits = self.switching.visited().cloned().collect();
        contents.unarchiving = self.finding.restoring.clone();
        self.finding
            .view
            .update(cx, |view, cx| view.show(contents, window, cx));
    }

    fn hosts(&self) -> Hosts {
        let host = self.host().map(|id| Host {
            name: self.told().name.clone().unwrap_or_else(|| id.0.clone()),
            link: match self.told().is_connected {
                true => Link::Connected,
                false => Link::Away,
            },
            can: self.told().archive,
            directory: self.told().directory.clone(),
            activities: self
                .hosts
                .at(&id)
                .map(|own| own.activities.clone())
                .unwrap_or_default(),
            latest_workspaces: self.finding.latest_workspaces.clone(),
            latest_agents: self.finding.latest_agents.clone(),
            id,
        });
        Hosts(host.into_iter().collect())
    }

    /// Hears what the host archived last, and what the open workspace did.
    fn follow_archive(&mut self, window: &Window, cx: &mut Context<Self>) {
        let host = self.host().filter(|_| self.told().archive.tells_latest());
        let own = host.and_then(|host| Some((self.hosts.daemon(&host)?.clone(), host)));
        let Some((daemon, host)) = own else { return };
        let finding = &mut self.finding;
        if finding.follows_host.as_ref().map(|(of, _)| of) != Some(&host) {
            finding.latest_workspaces = None;
            finding.latest_agents.clear();
            finding.follows_workspace = None;
            let hear = Self::hear_archive(window, cx, |finding, latest| {
                finding.latest_workspaces = Some(latest);
            });
            let task = daemon.follow_archive(hear, cx);
            self.finding.follows_host = Some((host, task));
        }
        let open = self.open_one(cx).cloned();
        let follows = self.finding.follows_workspace.as_ref();
        if follows.map(|(of, _)| of) == open.as_ref() {
            return;
        }
        self.finding.agents_failed = None;
        self.finding.follows_workspace = open.and_then(|key| {
            let daemon = self.hosts.daemon(&key.host)?;
            let place = Place {
                host: key.host.clone(),
                workspace: key.id.clone(),
            };
            let id = key.id.clone();
            let hear = Self::hear_archive(window, cx, move |finding, latest| match latest {
                Ok(latest) => {
                    finding.agents_failed = None;
                    finding.latest_agents.insert(id.clone(), latest);
                }
                Err(why) => finding.agents_failed = Some(why),
            });
            let task = daemon.follow_archived_agents(place, hear, cx);
            Some((key, task))
        });
    }

    /// Without Git, nothing else offers to archive the workspace.
    fn follow_plainness(&mut self, window: &Window, cx: &mut Context<Self>) {
        let open = self.open_one(cx);
        let own = open.and_then(|key| self.known_workspace(key));
        let folder = own.and_then(|own| Some(own.key.beside(Folder::new(own.folder?))));
        let known = self.finding.plainness.as_ref().map(|own| &own.folder);
        if known == folder.as_ref() {
            return;
        }
        self.finding.plainness = folder.and_then(|folder| {
            let (daemon, path) = self.hosts.daemon_of(&folder)?;
            let hear = Self::hear_archive(window, cx, |finding, is_plain| {
                if let Some(own) = &mut finding.plainness {
                    own.is_plain = is_plain;
                }
            });
            Some(Plainness {
                _follow: daemon.follow_plainness(path.as_str(), hear, cx),
                folder,
                is_plain: false,
            })
        });
    }

    fn hear_archive<T: 'static>(
        window: &Window,
        cx: &Context<Self>,
        keep: impl Fn(&mut Finding, T) + 'static,
    ) -> Hear<T> {
        let (screens, window) = (cx.weak_entity(), window.window_handle());
        Box::new(move |latest, cx| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    keep(&mut screens.finding, latest);
                    screens.follow_center(window, cx);
                    screens.show_archived_menus(window, cx);
                })
            });
        })
    }

    /// Without those that do nothing yet.
    fn entries(&self, window: &Window, cx: &App) -> Vec<Rc<Entry<Paseo>>> {
        let mut all = root(Root {
            theme: Themes::of(cx).map_or(ThemeChoice::Auto, Themes::chosen),
            grouping: self.arrangement.grouping(),
            has_keyboard: cfg!(not(target_os = "ios")) || Keyboard::of(cx) == Keyboard::Other,
        });
        if let Some(key) = self.open_one(cx) {
            let own = self.known_workspace(key);
            let tabs = self
                .tabs
                .get(key)
                .map_or(&[][..], paseo_workspaces::Tabs::row);
            let place = tabs.iter().position(|tab| Some(tab) == self.shown_tab());
            let open = place.map(|place| OpenTab {
                kind: match tabs[place] {
                    Subject::Agent(_) => TabKind::Agent,
                    Subject::Terminal(_) => TabKind::Terminal,
                    Subject::File(_) => TabKind::File,
                    Subject::Subagent(_)
                    | Subject::Draft(_)
                    | Subject::New(_)
                    | Subject::Changes(_)
                    | Subject::View(_)
                    | Subject::Setup(_)
                    | Subject::Browser(_)
                    | Subject::Commit(_) => TabKind::Other,
                },
                place,
            });
            all.extend(workspace(&Workspace {
                git: self.git(cx).map(|button| button.read(cx).actions()),
                branch: own.as_ref().and_then(|own| own.branch.as_deref()),
                is_pinned: own.as_ref().and_then(|own| own.is_pinned()),
                can_archive: self
                    .finding
                    .plainness
                    .as_ref()
                    .is_some_and(|own| own.is_plain)
                    && self.can_archive_plain(key),
                labels: own.as_ref().map_or(vec![], |own| self.label_choices(own)),
                has_setup: self.can_show_setup(),
                has_browser: self.browsing.is_possible(cx),
                tabs: tabs.len(),
                open,
                can_split: self.has_panes(),
            }));
        }
        all.retain(|entry| match &entry.task {
            Does::Run(what) => self.can_do(what, window, cx),
            Does::Open(list) => match list.name {
                SublistName::Files => true,
                SublistName::Themes => Themes::of(cx).is_some(),
                _ => false,
            },
        });
        sort(&mut all);
        all
    }

    fn can_do(&self, what: &Do, window: &Window, cx: &App) -> bool {
        match what {
            Do::Shortcut(action) => {
                let shell = self.shell.upgrade();
                Answers::can_run(self, *action, window, cx)
                    || shell.is_some_and(|shell| shell.read(cx).can_run(*action, window, cx))
            }
            Do::Nothing
            | Do::SwitchWorkspace
            | Do::ImportSession
            | Do::ShowHome
            | Do::ShowSettings
            | Do::Theme(_)
            | Do::GroupBy(_)
            | Do::ArchiveWorkspace
            | Do::RenameWorkspace
            | Do::Label(_)
            | Do::CopyPath
            | Do::CopyBranch
            | Do::ShowSetup
            | Do::Tab(TabDo::CopyId | TabDo::CloseLeft | TabDo::CloseRight | TabDo::CloseOthers) => {
                true
            }
            Do::Git(_) => self.git(cx).is_some(),
            Do::OpenPanel(_, Opens::Usual) => self.explorer().is_some(),
            Do::OpenPanel(..) => true,
            Do::Tab(TabDo::CopyPath | TabDo::RevealInFiles) => {
                matches!(self.shown_tab(), Some(Subject::File(_)))
            }
            Do::Tab(TabDo::Rename) => {
                let tab = self.shown_tab();
                matches!(tab, Some(Subject::Agent(_) | Subject::Terminal(_)))
            }
            Do::Tab(TabDo::Reload | TabDo::CopyResumeCommand) => {
                matches!(self.shown_tab(), Some(Subject::Agent(_)))
            }
            _ => false,
        }
    }

    fn take(&mut self, row: &Row<Paseo>, window: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::Workspace(hit) => {
                let agent = hit.through.as_ref().map(|agent| agent.id.clone());
                self.visit(hit.workspace.key.clone(), window, cx);
                if let Some(agent) = agent {
                    self.go_to_subject(Subject::Agent(agent), None);
                }
                self.show(window, cx);
            }
            Row::Entry(entry) => {
                if let Does::Run(what) = &entry.task {
                    self.do_entry(what, window, cx);
                }
            }
            Row::File(path) => {
                let open = self.open_one(cx).cloned();
                if let Some((key, file)) = open.zip(FileSpot::new(path, None, None)) {
                    self.open_file(key, file, (OpensIn::Main, None), cx);
                }
            }
            // It stays archived.
            Row::Archived(Archived::Agent(agent)) => {
                self.visit(agent.workspace.clone(), window, cx);
                self.go_to_subject(Subject::Agent(agent.id.clone()), None);
                self.show(window, cx);
            }
            Row::Archived(Archived::Workspace(hit)) => {
                let first = || hit.workspace.agents.first();
                let agent = hit.through.as_ref().or_else(first);
                let agent = agent.map(|agent| agent.id.clone());
                self.open_archived(hit.workspace.key.clone(), agent, window, cx);
            }
            // It leaves the command center open.
            Row::ShowAll(_) => {}
        }
    }

    fn do_entry(&mut self, what: &Do, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            Do::Shortcut(action) => Self::run_later(*action, window, cx),
            Do::SwitchWorkspace => self.switch_until_chosen(window, cx),
            Do::ShowSettings => {
                // Without the shell there is nothing left to show them in.
                let _ = self.shell.update(cx, |_, cx| cx.emit(Asked::OpenSettings));
            }
            Do::ImportSession => self.ask_for_session(Goal::Open, window, cx),
            Do::ShowHome => self.go_home(window, cx),
            Do::Theme(theme) => {
                // Paseo draws the sidebar anew for it, and the focus is lost.
                window.blur(cx);
                Themes::choose(*theme, window, cx);
            }
            Do::ArchiveWorkspace => {
                if let Some(key) = self.open_one(cx).cloned() {
                    self.archive(&key, window, cx);
                }
            }
            Do::Label(own) => {
                if let Some(key) = self.open_one(cx).cloned() {
                    self.label_quietly(&key, own, cx);
                }
            }
            Do::GroupBy(grouping) => {
                self.arrangement.group_by(*grouping);
                self.keep_arrangement(cx);
                self.show(window, cx);
            }
            Do::RenameWorkspace => self.act_on_open(OfWorkspace::Rename, window, cx),
            Do::CopyPath => self.act_on_open(OfWorkspace::CopyPath, window, cx),
            Do::CopyBranch => self.act_on_open(OfWorkspace::CopyBranch, window, cx),
            Do::ShowSetup => self.show_setup(cx),
            Do::Git(action) => {
                if let Some(button) = self.git(cx).cloned() {
                    button.update(cx, |button, cx| button.press(*action, cx));
                }
            }
            Do::OpenPanel(panel, Opens::Usual) => {
                self.open_view(view_of(*panel), window, cx);
            }
            Do::OpenPanel(panel, Opens::SidePane) => {
                let view = Wish::Other(Subject::View(view_of(*panel)));
                self.open_at_side(&view, None, cx);
            }
            Do::OpenPanel(panel, Opens::FocusedPane) => {
                if let Some(tabs) = self.open_tabs() {
                    let pane = tabs.paned().panes().focused().clone();
                    tabs.go_to_in(&pane, &Subject::View(view_of(*panel)));
                }
                self.show(window, cx);
            }
            Do::Tab(what) => self.do_with_tab(*what, window, cx),
            // They are not listed.
            _ => {}
        }
    }

    /// While it is open, it lists what Git can do.
    pub(crate) fn show_center_soon(&self, cx: &mut Context<Self>) {
        if self.finding.waits.is_none() {
            return;
        }
        let (window, screens) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| screens.follow_center(window, cx))
            });
        });
    }

    fn act_on_open(&mut self, what: OfWorkspace, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.open_one(cx).cloned() {
            self.act_on(&key, what, window, cx);
        }
    }

    fn do_with_tab(&mut self, what: TabDo, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.shown_tab().cloned() else {
            return;
        };
        let closing = match what {
            TabDo::CloseLeft => Closing::Left,
            TabDo::CloseRight => Closing::Right,
            TabDo::CloseOthers => Closing::Others,
            TabDo::CopyId => return copy_id(&tab, cx),
            TabDo::CopyPath => {
                if let Subject::File(path) = &tab {
                    let folder = self.folder().unwrap_or_default();
                    copy(&full_path(path, folder), "Path", cx);
                }
                return;
            }
            TabDo::RevealInFiles => {
                if let Subject::File(path) = &tab {
                    match relative_path(path, self.folder().unwrap_or_default()) {
                        Some(path) => self.show_in_files(path, window, cx),
                        None => {
                            toast::show(Toast::error("This file is outside the workspace"), cx);
                        }
                    }
                }
                return;
            }
            TabDo::Rename => {
                match &tab {
                    Subject::Agent(id) => self.rename_agent(id, window, cx),
                    Subject::Terminal(id) => self.rename_terminal(id, window, cx),
                    _ => {}
                }
                return;
            }
            TabDo::Reload | TabDo::CopyResumeCommand => {
                if let Subject::Agent(id) = &tab {
                    match what {
                        TabDo::Reload => self.reload_agent(id, cx),
                        _ => self.copy_resume_command(id, cx),
                    }
                }
                return;
            }
        };
        self.close_tabs(closing, &tab, window, cx);
    }

    /// Whoever does it can't be in use, and this one is.
    fn run_later(action: Action, window: &Window, cx: &mut Context<Self>) {
        window.defer(cx, move |window, cx| {
            run(action, window, cx);
        });
    }

    fn restore(&mut self, archived: &Archived<Paseo>, window: &mut Window, cx: &mut Context<Self>) {
        let own = Row::Archived(archived.clone()).id();
        if self.finding.restoring.contains(&own) {
            return;
        }
        let host = match archived {
            Archived::Workspace(hit) => &hit.workspace.key.host,
            Archived::Agent(agent) => &agent.workspace.host,
        };
        let Some(daemon) = self.hosts.daemon(host) else {
            return;
        };
        let restored = match archived {
            Archived::Workspace(hit) => {
                let restored = daemon.restore_workspace(&hit.workspace.key.id);
                Box::pin(async move { restored.await.map(|()| History::Same) })
            }
            Archived::Agent(agent) => daemon.archive(ArchiveWish {
                at_once: true,
                shows: false,
                ..ArchiveWish::new(&agent.id, Wanted::Active)
            }),
        };
        self.finding.restoring.push(own.clone());
        cx.spawn_in(window, async move |screens, cx| {
            let restored = restored.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.finding.restoring.retain(|other| *other != own);
                let toast = match restored {
                    Ok(History::Same) => None,
                    Ok(History::Diverged) => Some(Toast::warning(DIVERGED)),
                    Err(Failure::Refused { error, .. }) => Some(Toast::error(error)),
                    Err(why) => Some(Toast::error(why.to_string())),
                };
                if let Some(toast) = toast {
                    toast::show(toast, cx);
                }
                screens.follow_center(window, cx);
            });
        })
        .detach();
    }
}

/// Where it is in the explorer.
const fn view_of(panel: Panel) -> ExplorerView {
    match panel {
        Panel::Changes => ExplorerView::Changes,
        Panel::Files => ExplorerView::Files,
        Panel::ChangeRequest => ExplorerView::PullRequest,
    }
}
