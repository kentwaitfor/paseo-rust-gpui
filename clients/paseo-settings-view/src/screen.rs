//! The settings in a window.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyView, App, Context, Div, Entity, EventEmitter, FontWeight, KeystrokeEvent, MouseButton,
    ScrollHandle, Task, WeakEntity, Window, div, px,
};
use paseo_client::providers::Catalog;
use paseo_hosts::{Connection, Look, Route, ServerId, place};
use paseo_profiles_view::{ProfilesPage, Reach as ProfilesReach};
use paseo_settings::host::HostSettings;
use paseo_settings::providers::Provider;
use paseo_ui::button::header_button;
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::grab::moves_window;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::rename::{Rename, Save};
use paseo_ui::scrolled::scrolled;
use paseo_ui::shell::{Room, Shell};
use paseo_ui::shortcuts::has_keyboard;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::about::About;
use crate::appearance::Appearance;
use crate::chat::Chat;
use crate::choices::Choices;
use crate::confirm::{Act, Confirm};
use crate::daemon::DaemonPage;
use crate::general::{General, SetupAgain};
use crate::host::{Host, Reach};
use crate::hosts::{Hosts, Known, Local, Wish};
use crate::list::{back, groups};
use crate::local_daemon::{Enabled, LocalDaemon, LocalDaemonCard, LocalHost};
use crate::names;
use crate::notifications::Notifications;
use crate::page::{AppPage, HostPage, Page};
use crate::projects::{ProjectPages, ProjectStore, Projects};
use crate::provider_sheet::ProviderSheet;
use crate::providers::{ProvidersPage, Surface, Wanted};
use crate::shortcuts::ShortcutsPage;
use crate::sidebar::Sidebar;
use crate::terminals::TerminalsPage;
use crate::tools::{HostStore, ToolsPage};
use crate::workspaces::WorkspacesPage;
use paseo_ui::card::line;

/// A question before something goes.
struct Ask {
    sheet: Name,
    button: Name,
    title: &'static str,
    text: String,
}

const LIST_WIDTH: f32 = 320.;
const LEAST_BESIDE_LIST: f32 = 400.;
const LINE: f32 = 36.;
const COMPACT_LINE: f32 = 56.;
const MOST: f32 = 720.;

/// What a person changed about the daemons that this device knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostChange {
    /// Asks for the form that adds one, or another way to one.
    Add,
    /// The settings are to show the pages of this one.
    Show(ServerId),
    Rename(ServerId, String),
    Look(ServerId, Look),
    Remove(ServerId),
    RemoveWay(ServerId, Connection),
}

/// The person is done with the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    ToWorkspace,
    /// On a phone. The settings stay behind the list of workspaces.
    ToList,
}

/// Makes a page about the host with this ID.
type MakePage = dyn Fn(&str, &mut App) -> AnyView;

/// Fills the window, by [`Shell::show_in_front`].
pub struct SettingsScreen {
    shell: WeakEntity<Shell>,
    general: Entity<General>,
    appearance: Entity<Appearance>,
    sidebar: Entity<Sidebar>,
    chat: Entity<Chat>,
    shortcuts: Entity<ShortcutsPage>,
    notifications: Entity<Notifications>,
    about: Entity<About>,
    hosts: Entity<Hosts>,
    projects: Entity<ProjectPages>,
    tools: Entity<ToolsPage>,
    terminals: Entity<TerminalsPage>,
    providers: Entity<ProvidersPage>,
    /// The same for the sheet over a list of models.
    provider_in_sheet: Entity<ProvidersPage>,
    /// The list for the first setup.
    providers_in_setup: Entity<ProvidersPage>,
    profiles: Entity<ProfilesPage>,
    workspaces: Entity<WorkspacesPage>,
    daemon: Entity<DaemonPage>,
    make_usage: Option<Rc<MakePage>>,
    /// That of a host, while it is to see.
    usage: Option<(ServerId, AnyView)>,
    local: Entity<LocalDaemonCard>,
    local_host: LocalHost,
    host: Option<Host>,
    /// None for the list alone, which only a narrow window shows.
    page: Option<Page>,
    list_at: ScrollHandle,
    page_at: ScrollHandle,
}

impl EventEmitter<Leave> for SettingsScreen {}
impl EventEmitter<HostChange> for SettingsScreen {}
impl EventEmitter<SetupAgain> for SettingsScreen {}

impl SettingsScreen {
    pub fn new(
        shell: &Entity<Shell>,
        choices: Entity<Choices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let general = cx.new(General::new);
        cx.subscribe(&general, |_, _, again: &SetupAgain, cx| cx.emit(*again))
            .detach();
        let appearance = cx.new(|cx| Appearance::new(choices.clone(), window, cx));
        let sidebar = cx.new(|cx| Sidebar::new(choices.clone(), cx));
        let chat = cx.new(|cx| Chat::new(choices.clone(), window, cx));
        let notifications = cx.new(|cx| Notifications::new(choices.clone(), cx));
        let local = cx.new(|cx| LocalDaemonCard::new(shell, choices, cx));
        cx.observe(&local, |screen, _, cx| screen.tell_hosts(cx))
            .detach();
        cx.subscribe(&local, |screen, _, Enabled(id), cx| {
            cx.emit(HostChange::Show(id.clone()));
            screen.open(Page::Host(HostPage::Daemon), cx);
        })
        .detach();
        let hosts = cx.new(|cx| Hosts::new(shell, cx));
        cx.subscribe_in(&hosts, window, Self::hear).detach();
        let projects = cx.new(|_| ProjectPages::new(shell));
        cx.observe(&projects, |_, _, cx| cx.notify()).detach();
        let providers = cx.new(|_| ProvidersPage::new(shell, Surface::Page));
        cx.observe(&providers, |_, _, cx| cx.notify()).detach();
        let providers_in_setup = cx.new(|_| ProvidersPage::new(shell, Surface::Setup));
        cx.subscribe_in(
            &providers_in_setup,
            window,
            |this, _, wanted: &Wanted, window, cx| {
                this.show_in_sheet::<true>(wanted.0.clone(), window, cx);
            },
        )
        .detach();
        let profiles = cx.new(|cx| ProfilesPage::new(shell, window, cx));
        cx.observe(&profiles, |_, _, cx| cx.notify()).detach();
        cx.observe(shell, |_, _, cx| cx.notify()).detach();
        cx.observe_keystrokes(Self::hear_key).detach();
        Self {
            shell: shell.downgrade(),
            general,
            appearance,
            sidebar,
            chat,
            shortcuts: cx.new(|cx| ShortcutsPage::new(window, cx)),
            notifications,
            about: cx.new(|_| About::new(shell.downgrade())),
            hosts,
            projects,
            tools: cx.new(|cx| ToolsPage::new(shell, cx)),
            terminals: cx.new(|_| TerminalsPage::new(shell)),
            providers,
            providers_in_setup,
            provider_in_sheet: cx.new(|_| ProvidersPage::new(shell, Surface::Sheet)),
            profiles,
            workspaces: cx.new(|cx| WorkspacesPage::new(shell, cx)),
            daemon: cx.new(|cx| DaemonPage::new(shell, local.clone(), cx)),
            local,
            local_host: LocalHost::Unknown,
            make_usage: None,
            usage: None,
            host: None,
            page: None,
            list_at: ScrollHandle::new(),
            page_at: ScrollHandle::new(),
        }
    }

    /// Whose pages the list offers. Without one it offers to add one.
    pub fn set_host(&mut self, host: Option<Host>, cx: &mut Context<Self>) {
        if self.host != host {
            let is_online = host
                .as_ref()
                .is_some_and(|host| host.reach == Reach::Online);
            self.projects
                .update(cx, |projects, cx| projects.set_online(is_online, cx));
            let has_skills = host.as_ref().is_some_and(|host| host.has_skills);
            self.tools
                .update(cx, |tools, cx| tools.set_online(is_online, has_skills, cx));
            self.terminals
                .update(cx, |page, cx| page.set_online(is_online, cx));
            self.tell_providers(cx, |page, cx| page.set_online(is_online, cx));
            let reach = match &host {
                Some(host) if is_online && host.keeps_profiles => ProfilesReach::Ready,
                Some(_) if is_online => ProfilesReach::Unsupported,
                _ => ProfilesReach::Offline,
            };
            self.profiles
                .update(cx, |page, cx| page.set_reach(reach, cx));
            self.workspaces
                .update(cx, |page, cx| page.set_online(is_online, cx));
            self.host = host;
            self.tell_daemon(cx);
            cx.notify();
        }
    }

    /// Every daemon that this device knows, with the one on this machine first.
    pub fn set_known(&mut self, known: Vec<Known>, cx: &mut Context<Self>) {
        self.hosts
            .update(cx, |hosts, cx| hosts.set_known(known, cx));
        self.tell_daemon(cx);
        self.tell_hosts(cx);
    }

    /// The daemon that the desktop app starts by itself, and which host it is.
    pub fn set_local_daemon(
        &mut self,
        daemon: Option<Rc<dyn LocalDaemon>>,
        host: LocalHost,
        cx: &mut Context<Self>,
    ) {
        self.local_host = if daemon.is_some() {
            host.clone()
        } else {
            LocalHost::Unknown
        };
        self.local
            .update(cx, |local, cx| local.set_daemon(daemon, host, cx));
        self.look_at_local(cx);
    }

    fn look_at_local(&self, cx: &mut Context<Self>) {
        self.local.update(cx, LocalDaemonCard::look);
    }

    fn can_enable_daemon(&self, cx: &App) -> bool {
        let known = self.hosts.read(cx).known().iter();
        let known = known.map(|host| host.id.clone());
        self.local.read(cx).can_enable(known)
    }

    fn tell_hosts(&self, cx: &mut Context<Self>) {
        let id = match &self.local_host {
            LocalHost::Is(id) => Some(id.clone()),
            LocalHost::None | LocalHost::Unknown => None,
        };
        let local = Local {
            id,
            is_own: self.local.read(cx).is_own(),
            can_enable: self.can_enable_daemon(cx),
        };
        self.hosts
            .update(cx, |hosts, cx| hosts.set_local(local, cx));
        cx.notify();
    }

    fn tell_daemon(&self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let known = host.as_ref().and_then(|host| self.known(&host.id, cx));
        self.daemon
            .update(cx, |page, cx| page.set_host(host, known, cx));
    }

    /// Whose own settings the pages of a host show.
    pub fn set_host_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.tools
            .update(cx, |tools, cx| tools.set_store(store.clone(), cx));
        self.terminals
            .update(cx, |page, cx| page.set_store(store.clone(), cx));
        self.tell_providers(cx, |page, cx| page.set_store(store.clone(), cx));
        self.workspaces
            .update(cx, |page, cx| page.set_store(store.clone(), cx));
        self.daemon.update(cx, |page, cx| page.set_store(store, cx));
    }

    pub fn set_host_settings(&mut self, settings: HostSettings, cx: &mut Context<Self>) {
        self.terminals
            .update(cx, |page, cx| page.set_settings(&settings, cx));
        self.daemon
            .update(cx, |page, cx| page.set_settings(&settings, cx));
        self.tell_providers(cx, |page, cx| page.set_settings(&settings, cx));
        self.workspaces
            .update(cx, |page, cx| page.set_settings(&settings, cx));
        self.tools
            .update(cx, |tools, cx| tools.set_settings(settings, cx));
    }

    /// All that the host tells about its providers. Whoever chooses a model does so from these.
    pub fn set_catalog(&mut self, catalog: &Catalog, cx: &mut Context<Self>) {
        self.profiles
            .update(cx, |page, cx| page.set_providers(Some(catalog.clone()), cx));
        self.workspaces
            .update(cx, |page, cx| page.set_providers(catalog.clone(), cx));
    }

    /// How the providers of the host are, or why nobody can tell.
    pub fn set_providers(&mut self, told: Result<Vec<Provider>, String>, cx: &mut Context<Self>) {
        self.tell_providers(cx, |page, cx| page.set_providers(told.clone(), cx));
    }

    fn tell_providers(
        &self,
        cx: &mut Context<Self>,
        tell: impl Fn(&mut ProvidersPage, &mut Context<ProvidersPage>),
    ) {
        let all = [
            &self.providers,
            &self.provider_in_sheet,
            &self.providers_in_setup,
        ];
        for page in all {
            page.update(cx, &tell);
        }
    }

    /// Opens the page of a provider in a sheet, over the list of models that the user chooses from.
    pub fn show_provider(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.show_in_sheet::<false>(id, window, cx);
    }

    /// The list of the providers for the first setup.
    pub fn providers_for_setup(&self) -> AnyView {
        self.providers_in_setup.clone().into()
    }

    fn show_in_sheet<const IN_SETUP: bool>(
        &self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let page = self.provider_in_sheet.clone();
        page.update(cx, |page, cx| page.open(Some(id.clone()), cx));
        let sheet = cx.new(|cx| ProviderSheet::<IN_SETUP>::new(shell.clone(), id, page, cx));
        shell.update(cx, |shell, cx| {
            shell.open_sheet(names::PROVIDER_SHEET, sheet, window, cx);
        });
    }

    /// The page with the agent profiles, which is told by itself what the host keeps.
    pub fn profiles(&self) -> Entity<ProfilesPage> {
        self.profiles.clone()
    }

    /// Whose projects the settings show.
    /// Says how to make the page with the usage. It is made each time that it is opened, because it
    /// asks the host then.
    pub fn draw_usage(
        &mut self,
        make: impl Fn(&str, &mut App) -> AnyView + 'static,
        cx: &mut Context<Self>,
    ) {
        self.make_usage = Some(Rc::new(make));
        cx.notify();
    }

    fn fit_usage(&mut self, cx: &mut Context<Self>) {
        let is_open = self.page == Some(Page::Host(HostPage::Usage));
        let host = self.host.as_ref().filter(|_| is_open);
        let host = host.map(|host| host.id.clone());
        if self.usage.as_ref().map(|(host, _)| host) != host.as_ref() {
            let make = self.make_usage.clone();
            self.usage = host
                .zip(make)
                .map(|(host, make)| (host.clone(), make(host.as_str(), cx)));
        }
    }

    pub fn set_project_store(
        &mut self,
        store: Option<Rc<dyn ProjectStore>>,
        cx: &mut Context<Self>,
    ) {
        self.projects
            .update(cx, |projects, cx| projects.set_store(store, cx));
    }

    /// Shows the settings of one project of the host.
    pub fn open_project(&mut self, id: impl Into<gpui::SharedString>, cx: &mut Context<Self>) {
        self.open(Page::Host(HostPage::Projects), cx);
        self.projects
            .update(cx, |projects, cx| projects.open(Some(id.into()), cx));
    }

    pub fn set_projects(&mut self, projects: Projects, cx: &mut Context<Self>) {
        self.projects
            .update(cx, |pages, cx| pages.set_projects(projects, cx));
    }

    /// Does what the pages of the hosts ask for.
    fn hear(
        &mut self,
        _: &Entity<Hosts>,
        wish: &Wish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match wish.clone() {
            Wish::Open(id) => self.open_host(id, cx),
            Wish::Add => cx.emit(HostChange::Add),
            Wish::EnableDaemon => self.local.update(cx, |local, cx| local.enable(true, cx)),
            Wish::Look(id, look) => cx.emit(HostChange::Look(id, look)),
            Wish::Rename(id) => self.rename(id, window, cx),
            Wish::Remove(id) => {
                let Some(host) = self.known(&id, cx) else {
                    return;
                };
                let name = &host.label;
                let is_local = self.local.read(cx).is_host(&id);
                let (title, text) = if is_local && self.local.read(cx).is_own() {
                    let text = "This will remove the localhost connection, turn off built-in \
                        daemon management, and stop the managed daemon. Remote hosts remain \
                        connected.";
                    (
                        "Remove localhost connection and stop daemon?",
                        text.to_owned(),
                    )
                } else {
                    let text = format!("Remove {name}? This will delete its saved connections.");
                    ("Remove host", text)
                };
                let ask = Ask {
                    sheet: names::REMOVE_HOST_SHEET,
                    button: names::REMOVE_HOST_CONFIRM,
                    title,
                    text,
                };
                self.ask(ask, HostChange::Remove(id), window, cx);
            }
            Wish::RemoveWay(id, connection) => {
                let title = Route::of(&connection, false).title();
                let way = format!("{title} ({})", place(&connection));
                let ask = Ask {
                    sheet: names::REMOVE_ROUTE_SHEET,
                    button: names::REMOVE_ROUTE_CONFIRM,
                    title: "Remove connection",
                    text: format!("Remove {way}? This cannot be undone."),
                };
                self.ask(ask, HostChange::RemoveWay(id, connection), window, cx);
            }
        }
    }

    fn known(&self, id: &ServerId, cx: &Context<Self>) -> Option<Known> {
        let hosts = self.hosts.read(cx).known();
        hosts.iter().find(|host| host.id == *id).cloned()
    }

    /// Shows the page of a host that was just added.
    pub fn show_host(&mut self, id: ServerId, cx: &mut Context<Self>) {
        self.open(Page::App(AppPage::Hosts), cx);
        self.open_host(Some(id), cx);
    }

    fn open_host(&mut self, id: Option<ServerId>, cx: &mut Context<Self>) {
        self.hosts.update(cx, |hosts, cx| hosts.open(id, cx));
        self.look_at_local(cx);
        self.page_at = ScrollHandle::new();
        cx.notify();
    }

    /// Asks before the change is made. The page of a host that goes leads back to the list.
    fn ask(&self, ask: Ask, change: HostChange, window: &mut Window, cx: &mut Context<Self>) {
        let screen = cx.weak_entity();
        let local = self.local.clone();
        let act: Act = Box::new(move |cx| {
            let may = match &change {
                HostChange::Remove(id) if local.read(cx).is_host(id) => {
                    local.update(cx, |local, cx| local.let_go(cx))
                }
                _ => Task::ready(true),
            };
            let (screen, change) = (screen.clone(), change.clone());
            cx.spawn(async move |cx| {
                let may = may.await;
                if may {
                    let _ = screen.update(cx, |screen, cx| {
                        if matches!(change, HostChange::Remove(_)) {
                            screen.open_host(None, cx);
                        }
                        cx.emit(change);
                    });
                }
                may
            })
        });
        let confirm = cx.new(|_| Confirm {
            title: ask.title.into(),
            text: ask.text.into(),
            name: ask.button,
            act,
            is_busy: false,
        });
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(ask.sheet, confirm, window, cx);
        });
    }

    fn rename(&self, id: ServerId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = self.known(&id, cx) else {
            return;
        };
        let (screen, now) = (cx.weak_entity(), host.label.to_string());
        let before = now.trim().to_owned();
        let save: Save = Box::new(move |name, cx| {
            let name = name.trim().to_owned();
            if name != before {
                let change = HostChange::Rename(id.clone(), name);
                let _ = screen.update(cx, |_, cx| cx.emit(change));
            }
            Task::ready(Ok(()))
        });
        let sheet = names::RENAME_HOST_SHEET;
        let rename = cx.new(|cx| {
            Rename::new(
                sheet.clone(),
                "Rename host",
                now,
                usize::MAX,
                save,
                window,
                cx,
            )
        });
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(sheet, rename, window, cx);
        });
    }

    fn shows_host(&self, cx: &App) -> bool {
        self.page == Some(Page::App(AppPage::Hosts)) && self.hosts.read(cx).opened().is_some()
    }

    fn shows_project(&self, cx: &App) -> bool {
        self.page == Some(Page::Host(HostPage::Projects)) && self.projects.read(cx).is_open()
    }

    fn shows_provider(&self, cx: &App) -> bool {
        self.page == Some(Page::Host(HostPage::Providers)) && self.providers.read(cx).is_open()
    }

    fn shows_profiles(&self) -> bool {
        self.page == Some(Page::Host(HostPage::AgentProfiles))
    }

    /// Goes on with `then`, but asks first if a profile would lose what was written.
    fn leaving(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if !self.shows_profiles() || !self.profiles.read(cx).is_changed(cx) {
            then(self, window, cx);
            return;
        }
        let may_leave = self
            .profiles
            .update(cx, |page, cx| page.may_leave(window, cx));
        cx.spawn_in(window, async move |screen, cx| {
            if may_leave.await {
                // There may be no window any more.
                let _ = screen.update_in(cx, |screen, window, cx| then(screen, window, cx));
            }
        })
        .detach();
    }

    /// The host whose page is open, among all or that of the daemon.
    pub fn host_to_see<'a>(&self, cx: &'a App) -> Option<&'a ServerId> {
        match self.page? {
            Page::App(AppPage::Hosts) => self.hosts.read(cx).opened(),
            Page::Host(HostPage::Daemon) => self.daemon.read(cx).about(),
            _ => None,
        }
    }

    pub fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        self.hosts.update(cx, |hosts, cx| hosts.open(None, cx));
        self.projects
            .update(cx, |projects, cx| projects.open(None, cx));
        self.providers.update(cx, |page, cx| page.open(None, cx));
        if self.page != Some(page) {
            self.profiles.update(cx, ProfilesPage::start_over);
            self.show_tools(page == Page::Host(HostPage::Tools), cx);
            self.look_at_local(cx);
            self.shortcuts.update(cx, |page, cx| page.stop(cx));
            self.page = Some(page);
            self.page_at = ScrollHandle::new();
            cx.notify();
        }
    }

    fn show_tools(&self, is_shown: bool, cx: &mut Context<Self>) {
        self.tools
            .update(cx, |tools, cx| tools.set_shown(is_shown, cx));
        self.daemon.update(cx, |page, cx| page.start_over(cx));
    }

    /// As the settings open: with the list, or in a wide window with the first page.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        self.show_tools(false, cx);
        self.look_at_local(cx);
        self.profiles.update(cx, ProfilesPage::start_over);
        self.shortcuts.update(cx, |page, cx| page.stop(cx));
        self.page = None;
        self.list_at = ScrollHandle::new();
        self.page_at = ScrollHandle::new();
        cx.notify();
    }

    /// Back from a page to the list, or from the list to the workspace.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving(window, cx, |screen, window, cx| {
            screen.step_back(window, cx)
        });
    }

    fn step_back(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_compact = self
            .shell
            .upgrade()
            .is_some_and(|shell| shell.read(cx).room(window).is_compact);
        if is_compact && self.shows_host(cx) {
            self.open_host(None, cx);
        } else if is_compact && self.shows_project(cx) {
            self.projects
                .update(cx, |projects, cx| projects.open(None, cx));
        } else if is_compact && self.shows_provider(cx) {
            self.providers.update(cx, |page, cx| page.open(None, cx));
        } else if is_compact && self.page.take().is_some() {
            self.profiles.update(cx, ProfilesPage::start_over);
            self.show_tools(false, cx);
            self.shortcuts.update(cx, |page, cx| page.stop(cx));
            cx.notify();
        } else {
            self.shortcuts.update(cx, |page, cx| page.stop(cx));
            cx.emit(Leave::ToWorkspace);
        }
    }

    /// Escape goes back to the workspace, unless something over the settings needs it. In a narrow
    /// window the original leaves it alone.
    fn hear_key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        let covers = self.shell.upgrade().is_some_and(|shell| {
            let shell = shell.read(cx);
            shell.has_front() && !shell.room(window).is_compact
        });
        if is_escape && event.action.is_none() && covers {
            self.go_back(window, cx);
        }
    }

    /// Whether a phone shows the list of all pages.
    pub const fn is_at_list(&self) -> bool {
        self.page.is_none()
    }

    /// The button of a phone. The key for the settings goes to the workspace from the list, too.
    fn press_compact_back(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|this, _, window, cx| {
            if this.is_at_list() {
                cx.emit(Leave::ToList);
            } else {
                this.go_back(window, cx);
            }
        }))
    }

    fn press_back(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|this, _, window, cx| this.go_back(window, cx)))
    }

    fn list(&self, page: Option<Page>, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let open = |page| -> Press {
            Box::new(cx.listener(move |this, _, window, cx| {
                this.leaving(window, cx, move |this, _, cx| this.open(page, cx));
            }))
        };
        let host = self.host.as_ref();
        let enable = self.can_enable_daemon(cx).then(|| -> Press {
            Box::new(cx.listener(|this, _, _, cx| {
                this.local.update(cx, |local, cx| local.enable(true, cx));
            }))
        });
        let host = host.ok_or(enable);
        let groups = groups(page, host, open, has_keyboard(cx), room, cx.theme(), window);
        div().children(groups)
    }

    fn compact(&self, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let (title, content) = match self.page {
            None => {
                let list = self.list(None, room, window, cx);
                let list = div().named(names::LIST).p_2().child(list);
                ("Settings", list.into_any_element())
            }
            Some(page) => (
                page.label(),
                column(self.content(page), None).into_any_element(),
            ),
        };
        let at = match self.page {
            None => &self.list_at,
            Some(_) => &self.page_at,
        };
        let theme = cx.theme();
        let (size, muted) = (theme.font_sizes.lg, theme.colors.foreground_muted);
        let back = header_button((names::BACK, "Back"), Sizing::Touch, theme)
            .rounded(radius::FULL)
            .child(
                Icon::ArrowLeft
                    .draw(icon::MD, Sizing::Touch)
                    .text_color(muted),
            );
        let back = Control::new(names::BACK, back, Ring::Inside(radius::FULL))
            .on_click(Self::press_compact_back(cx))
            .tooltip(Tooltip::new("Back", Side::Right));
        let add = self.shows_profiles().then(|| {
            let page = &self.profiles;
            ProfilesPage::add_button(page, room.sizing, window, cx)
        });
        let (left, right) = room.buttons_beside;
        let insets = room.insets;
        let header = moves_window(div())
            .flex_none()
            .pt(px(insets.top + 8.))
            .pl(px(insets.left + left + 12.))
            .pr(px(insets.right + right + 12.))
            .child(
                div()
                    .h(px(COMPACT_LINE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(back)
                    .child(
                        div().flex_1().min_w_0().child(
                            div()
                                .named(names::text("title"))
                                .truncate()
                                .text_size(size)
                                .line_height(line(size, window))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        ),
                    )
                    .children(add.flatten().map(|add| {
                        // The header moves the window.
                        let stop = |_: &_, _: &mut _, cx: &mut App| cx.stop_propagation();
                        div().on_mouse_down(MouseButton::Left, stop).child(add)
                    })),
            );
        let body = div()
            .id("settings-compact-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(at)
            .child(scrolled(at, div().pb(px(insets.bottom)).child(content)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
    }

    fn wide(&self, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.page.unwrap_or(Page::App(AppPage::General));
        let theme = cx.theme();
        let list = div()
            .named(names::LIST)
            .w(px(LIST_WIDTH))
            .flex_shrink(1.)
            .h_full()
            .pt(px(room.insets.top))
            .flex()
            .flex_col()
            .bg(theme.colors.surface_sidebar)
            .border_r_1()
            .border_color(theme.colors.border)
            .child(
                moves_window(div())
                    .flex_none()
                    .pt(px(room.buttons_below))
                    .child(back(Self::press_back(cx), theme, window)),
            )
            .child(
                div()
                    .named(names::LIST_BODY)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.list_at)
                    .child(self.list(Some(page), room, window, cx)),
            );
        if self.shows_profiles() {
            // It has a title and a drawer of its own.
            let detail = div()
                .named(names::DETAIL)
                .flex_1()
                .min_w(px(LEAST_BESIDE_LIST))
                .h_full()
                .child(self.profiles.clone());
            return div().size_full().flex().child(list).child(detail);
        }
        let size = theme.font_sizes.xl4;
        // The pages of one host, one project and one provider have titles of their own.
        let has_own = self.shows_host(cx) || self.shows_project(cx) || self.shows_provider(cx);
        let title = (!has_own).then(|| {
            div().flex().mb_6().ml_1().child(
                div()
                    .named(names::DETAIL_TITLE)
                    .truncate()
                    .text_size(size)
                    .line_height(line(size, window))
                    .font_weight(FontWeight::MEDIUM)
                    .child(page.label()),
            )
        });
        let detail = div()
            .named(names::DETAIL)
            .flex_1()
            .min_w(px(LEAST_BESIDE_LIST))
            .h_full()
            .pt(px(room.insets.top))
            .flex()
            .flex_col()
            .child(moves_window(div()).flex_none().h(px(LINE)))
            .child(
                div()
                    .named(names::DETAIL_BODY)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.page_at)
                    .child(scrolled(
                        &self.page_at,
                        column(self.content(page), title).pb(px(16. + room.insets.bottom)),
                    )),
            );
        div().size_full().flex().child(list).child(detail)
    }

    /// Most pages are still missing.
    fn content(&self, page: Page) -> Option<Div> {
        match page {
            Page::App(AppPage::General) => Some(div().child(self.general.clone())),
            Page::App(AppPage::Appearance) => Some(div().child(self.appearance.clone())),
            Page::App(AppPage::Sidebar) => Some(div().child(self.sidebar.clone())),
            Page::App(AppPage::Chat) => Some(div().child(self.chat.clone())),
            Page::App(AppPage::Shortcuts) => Some(div().child(self.shortcuts.clone())),
            Page::App(AppPage::Notifications) => Some(div().child(self.notifications.clone())),
            Page::App(AppPage::About) => Some(div().child(self.about.clone())),
            Page::App(AppPage::Hosts) => Some(div().child(self.hosts.clone())),
            Page::Host(HostPage::Projects) => Some(div().child(self.projects.clone())),
            Page::Host(HostPage::Tools) => Some(div().child(self.tools.clone())),
            Page::Host(HostPage::Providers) => Some(div().child(self.providers.clone())),
            Page::Host(HostPage::AgentProfiles) => Some(div().child(self.profiles.clone())),
            Page::Host(HostPage::Workspaces) => Some(div().child(self.workspaces.clone())),
            Page::Host(HostPage::Terminals) => Some(div().child(self.terminals.clone())),
            Page::Host(HostPage::Daemon) => Some(div().child(self.daemon.clone())),
            Page::Host(HostPage::Usage) => {
                let page = self.usage.as_ref().map(|(_, page)| page.clone());
                Some(div().children(page))
            }
            Page::Host(_) => None,
        }
    }
}

fn column(content: Option<Div>, title: Option<Div>) -> Div {
    div()
        .w_full()
        .max_w(px(MOST))
        .mx_auto()
        .p_4()
        .pt_6()
        .children(title)
        .children(content)
}

impl Render for SettingsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let room = shell.read(cx).room(window);
        let has_hosts = !self.hosts.read(cx).known().is_empty();
        self.general
            .update(cx, |page, _| page.fit(has_hosts, room.sizing));
        self.appearance.update(cx, |appearance, _| {
            appearance.fit(room.is_compact, room.sizing);
        });
        self.sidebar.update(cx, |sidebar, _| {
            sidebar.fit(room.is_compact, room.sizing);
        });
        self.about.update(cx, |about, _| about.fit(room.sizing));
        self.chat.update(cx, |chat, _| chat.fit(room.sizing));
        self.shortcuts.update(cx, |page, _| page.fit(room.sizing));
        self.notifications
            .update(cx, |page, _| page.fit(room.sizing));
        self.hosts
            .update(cx, |hosts, _| hosts.fit(room.is_compact, room.sizing));
        self.projects
            .update(cx, |pages, _| pages.fit(room.is_compact, room.sizing));
        self.tools
            .update(cx, |tools, cx| tools.fit(room.sizing, cx));
        self.terminals.update(cx, |page, _| page.fit(room.sizing));
        self.providers
            .update(cx, |page, _| page.fit(room.is_compact, room.sizing));
        self.profiles.update(cx, |page, _| page.fit(room));
        self.workspaces.update(cx, |page, _| page.fit(room.sizing));
        self.daemon.update(cx, |page, _| page.fit(room.sizing));
        self.fit_usage(cx);
        let content = if room.is_compact {
            self.compact(&room, window, cx)
        } else {
            self.wide(&room, window, cx)
        };
        div()
            .named(names::SETTINGS)
            .size_full()
            .bg(cx.theme().colors.surface0)
            .child(content)
            .into_any_element()
    }
}
