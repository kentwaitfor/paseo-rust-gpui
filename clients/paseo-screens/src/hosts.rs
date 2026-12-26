//! What the screens know of each daemon.
//!
//! Two daemons can use the same ids, so nothing here is given out without saying which daemon is
//! meant. Who has a key asks with the host in it.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_attachments::There;
use paseo_attachments_view::{Album, Answered};
use paseo_client::chats::{self, ShownChat};
use paseo_client::directory::{Agent, Wanted};
use paseo_client::files::ReadFile;
use paseo_client::providers::Catalog;
use paseo_client::{background_work, subagents};
use paseo_protocol::{AgentProfile, CreationSnapshotWorkspace};
use paseo_ui::icon::Icon;
use paseo_workspaces::{Activities, AgentKey, ByHost, HostId, OnHost, WorkspaceKey};
use paseo_workspaces_view::{HostLook, Hosts as Looks};

use crate::daemon::{Daemon, Told};
use crate::labels::Labels;
use crate::page_host::link_of;
use crate::screens::Screens;
use crate::web::Web;

/// One daemon, and what it told.
pub(crate) struct HostState {
    pub(crate) daemon: Rc<dyn Daemon>,
    pub(crate) told: Told,
    /// What is loaded of the chats that are open.
    pub(crate) chats: chats::Shown,
    pub(crate) activities: Rc<Activities>,
    pub(crate) labels: Labels,
    pub(crate) profiles: Profiles,
    /// What providers started for the agents whose chats are to see.
    pub(crate) subagents: subagents::Shown,
    /// What those agents run in the background.
    pub(crate) background: background_work::Shown,
    /// The pictures on its machine, and those from the web that its chats show.
    album: Entity<Album>,
}

/// The agent profiles of a daemon.
#[derive(Default)]
pub(crate) struct Profiles {
    /// All that the daemon keeps. `None` until it told them.
    pub(crate) kept: Option<Vec<AgentProfile>>,
    /// The providers of the daemon itself, for no folder. Profiles count in all folders, so they are
    /// named after these and made with them.
    pub(crate) providers: Option<Catalog>,
}

impl Profiles {
    pub(crate) fn get(&self, id: &str) -> Option<&AgentProfile> {
        let mut kept = self.kept.iter().flatten();
        kept.find(|profile| profile.id == id)
    }
}

/// All daemons that are there. Of any other one, nothing is known.
#[derive(Default)]
pub(crate) struct Hosts {
    all: ByHost<HostState>,
    /// As the app keeps them, which is how they came.
    order: Vec<HostId>,
    nothing: Told,
}

impl Hosts {
    pub(crate) fn at(&self, host: &HostId) -> Option<&HostState> {
        self.all.at(host)
    }

    pub(crate) fn at_mut(&mut self, host: &HostId) -> Option<&mut HostState> {
        self.all.at_mut(host)
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = &HostId> {
        self.order.iter()
    }

    fn in_order(&self) -> impl Iterator<Item = (&HostId, &HostState)> {
        let all = self.order.iter();
        all.filter_map(|host| Some((host, self.at(host)?)))
    }

    /// Those of this machine come before all others.
    pub(crate) fn nearest_first(&self) -> Vec<(&HostId, &HostState)> {
        let mut all: Vec<_> = self.in_order().collect();
        all.sort_by_key(|(_, own)| !own.told.projects.browses);
        all
    }

    /// The agents of all of them.
    pub(crate) fn agents(&self) -> impl Iterator<Item = (&HostId, &Agent)> {
        let all = self.in_order();
        all.flat_map(|(host, own)| own.told.directory.agents.iter().map(move |own| (host, own)))
    }

    /// How they look in the lists of workspaces.
    pub(crate) fn looks(&self) -> Looks {
        let all = self.in_order().map(|(host, own)| {
            let (told, machine) = (&own.told, &own.told.machine);
            let look = HostLook {
                machine: machine.icon.unwrap_or(Icon::Server),
                reach: link_of(told),
                badge: machine.badge.clone(),
            };
            (host.clone(), look)
        });
        all.collect()
    }

    fn insert(&mut self, host: HostId, own: HostState) {
        if self.all.insert(host.clone(), own).is_none() {
            self.order.push(host);
        }
    }

    fn remove(&mut self, host: &HostId) {
        self.all.remove(host);
        self.order.retain(|own| own != host);
    }

    /// Whether the daemon is there and has said who it is.
    pub(crate) fn knows(&self, host: &HostId) -> bool {
        self.told(host).host.is_some()
    }

    /// Those that have said who they are.
    pub(crate) fn known(&self) -> impl Iterator<Item = (&HostId, &HostState)> {
        self.in_order().filter(|(_, own)| own.told.host.is_some())
    }

    pub(crate) fn told(&self, host: &HostId) -> &Told {
        self.at(host).map_or(&self.nothing, |own| &own.told)
    }

    pub(crate) fn daemon(&self, host: &HostId) -> Option<&Rc<dyn Daemon>> {
        self.at(host).map(|own| &own.daemon)
    }

    /// The daemon that something belongs to, and the id that it goes by there.
    pub(crate) fn daemon_of<'a, T>(
        &'a self,
        key: &'a OnHost<T>,
    ) -> Option<(&'a Rc<dyn Daemon>, &'a T)> {
        let (own, id) = self.all.of(key)?;
        Some((&own.daemon, id))
    }

    pub(crate) fn follow_activities(&mut self) {
        for (host, own) in self.all.iter_mut() {
            let agents = own.told.directory.agents.iter();
            Rc::make_mut(&mut own.activities).follow(agents, host);
        }
    }

    pub(crate) fn agent(&self, key: &AgentKey) -> Option<&Agent> {
        let own = self.at(key.host())?;
        own.told.directory.agents.get(key.id().as_str())
    }

    /// Whether the agent is about to be archived, or to be active again.
    pub(crate) fn archiving(&self, key: &AgentKey) -> Option<Wanted> {
        let own = self.at(key.host())?;
        own.told.directory.archiving.get(key.id().as_str()).copied()
    }

    pub(crate) fn chat(&self, key: &AgentKey) -> Option<&ShownChat> {
        self.at(key.host())?.chats.get(key.id().as_str())
    }

    /// Tells each daemon what is its own of these, if that has changed.
    pub(crate) fn tell_changed<T: Clone + Ord>(
        &self,
        before: &BTreeSet<OnHost<T>>,
        now: &BTreeSet<OnHost<T>>,
        tell: impl Fn(&dyn Daemon, &BTreeSet<T>),
    ) {
        for (host, own) in self.all.iter() {
            let ids = |all: &BTreeSet<OnHost<T>>| -> BTreeSet<T> {
                let ids = all.iter().filter(|key| key.host() == host);
                ids.map(|key| key.id().clone()).collect()
            };
            let now = ids(now);
            if ids(before) != now {
                tell(&*own.daemon, &now);
            }
        }
    }

    pub(crate) fn workspace(&self, key: &WorkspaceKey) -> Option<&CreationSnapshotWorkspace> {
        self.told(&key.host).directory.workspaces.get(&key.id)
    }
}

/// Where the pictures of a chat come from. Those of no daemon come from the web only.
pub(crate) fn album(daemon: Option<Rc<dyn Daemon>>, web: Rc<dyn Web>) -> Album {
    let ask = move |file: There, unless: Option<String>| -> Answered {
        let wanted = ReadFile::named(&file.path, file.folder.as_deref());
        let read = wanted.zip(daemon.as_ref());
        let read = read.map(|(wanted, daemon)| daemon.read_file(ReadFile { unless, ..wanted }));
        Box::pin(async move { read?.await.ok() })
    };
    let load = move |address: String| web.load(&address);
    Album::new(Rc::new(ask), Rc::new(load))
}

impl Screens {
    /// From now on, what this daemon tells is shown too. It takes the place of the one that was
    /// there with this id.
    pub fn add_host(&mut self, host: HostId, daemon: Rc<dyn Daemon>, cx: &mut Context<Self>) {
        self.let_go(&host);
        for (_, pane) in self.explorers.iter().filter(|(key, _)| key.host == host) {
            let daemon = daemon.clone();
            pane.update(cx, |pane, cx| pane.connect_anew(daemon, cx));
        }
        let web = self.web.clone();
        let album = album(Some(daemon.clone()), web);
        // The chats that are open go on with it.
        let album = match self.hosts.at(&host) {
            Some(before) => {
                before.album.update(cx, |own, cx| {
                    *own = album;
                    cx.notify();
                });
                before.album.clone()
            }
            None => cx.new(|_| album),
        };
        // It is the same daemon, so what it said about itself still counts.
        let told = self.hosts.at(&host).map(|before| Told {
            is_connected: false,
            reach: crate::Reach::default(),
            ..before.told.clone()
        });
        let own = HostState {
            daemon,
            told: told.unwrap_or_default(),
            chats: chats::Shown::default(),
            activities: Rc::default(),
            labels: Labels::default(),
            profiles: Profiles::default(),
            subagents: subagents::Shown::default(),
            background: background_work::Shown::default(),
            album,
        };
        let waits = self.selected.as_ref().is_some_and(|key| key.host == host);
        self.hosts.insert(host, own);
        // The workspace that was open last has been waiting for its daemon.
        if waits && self.away.is_none() {
            self.make_explorer(cx);
            self.show_in_shell(Some(self.header.clone().into()), cx);
        }
    }

    /// The user does not want this daemon any more. How its workspaces were arranged and what is
    /// written there stays kept, as in Paseo, for when it comes back.
    pub fn remove_host(&mut self, host: &HostId, window: &mut Window, cx: &mut Context<Self>) {
        self.let_go(host);
        self.hosts.remove(host);
        self.forget_gone_hosts(cx);
        self.follow_import(window, cx);
        self.chats.retain(|key, _| key.host() != host);
        self.notices.retain(|key, _| key.host() != host);
        self.subagents.let_go(host);
        self.providers.retain(|key, _| key.host() != host);
        self.labels.retain(|key, _| key.host() != host);
        self.failed_setups.forget_host(host);
        self.was_told.retain(|key| key.host != *host);
        self.explorers.retain(|key, _| key.host != *host);
        self.icons
            .update(cx, |icons, cx| icons.forget_host(host, cx));
        let editor = self.profile_editor.as_ref();
        if let Some(editor) = editor.filter(|editor| editor.host == *host) {
            editor.form.update(cx, |form, _| form.disconnected());
        }
        if self.is_gone() {
            self.replace_workspace(window, cx);
        } else {
            self.show(window, cx);
        }
    }

    /// The filter of the list lets go of the daemons that the user does not have any more. All that
    /// they have need to be there already.
    pub fn forget_gone_hosts(&mut self, cx: &Context<Self>) {
        let left: Vec<_> = self.hosts.ids().cloned().collect();
        let before = self.arrangement.filter.hosts.len();
        self.arrangement.filter.retain_hosts(&left);
        if self.arrangement.filter.hosts.len() != before {
            self.keep_arrangement(cx);
        }
    }

    /// Ends all that asks this daemon by itself.
    fn let_go(&mut self, host: &HostId) {
        self.forget_told(host);
        self.files.retain(|(key, _), _| key.host != *host);
        self.setups.retain(|key, _| key.host != *host);
        self.terminals.retain(|key, _| key.host() != host);
        let repositories = &mut self.boxes.repositories;
        repositories.retain(|key, _| key.host() != host);
        self.forget_listed(host);
        self.finding.let_go();
    }

    /// The daemon that the user is at: that of the open workspace, the one that the page for a new
    /// one is for, or else the first one.
    pub(crate) fn host(&self) -> Option<HostId> {
        let own = match &self.selected {
            Some(open) => Some(&open.host).filter(|host| self.hosts.knows(host)),
            None => (self.page_host.chosen()).filter(|host| self.hosts.at(host).is_some()),
        };
        let first = || self.hosts.known().next().map(|(host, _)| host);
        own.or_else(first).cloned()
    }

    /// The daemon of the open workspace, also while nothing is known of it, or else the first one.
    pub fn open_host(&self) -> Option<HostId> {
        let open = self.selected.as_ref().map(|key| &key.host);
        let open = open.filter(|host| self.hosts.at(host).is_some());
        open.cloned().or_else(|| self.host())
    }

    /// The host of the workspace that is to see, also while nothing is known of it.
    pub fn host_to_see(&self) -> Option<&HostId> {
        let open = self.selected.as_ref().filter(|_| self.page.is_none());
        open.map(|key| &key.host)
    }

    /// What the daemon told that the user is at.
    pub(crate) fn told(&self) -> &Told {
        let host = self.host();
        host.map_or(&self.hosts.nothing, |host| self.hosts.told(&host))
    }

    /// The daemon of the open workspace, or without one that which the user is at.
    pub(crate) fn daemon_here(&self) -> Option<&Rc<dyn Daemon>> {
        match &self.selected {
            Some(key) => self.hosts.daemon(&key.host),
            None => self.hosts.daemon(&self.host()?),
        }
    }

    pub(crate) fn album(&self, host: Option<&HostId>) -> Entity<Album> {
        let own = host.and_then(|host| self.hosts.at(host));
        own.map_or(&self.web_album, |own| &own.album).clone()
    }
}

impl HostState {
    /// While the daemon is away, what it said about itself before still counts. What the user calls
    /// it can change all the same.
    pub(crate) fn follow(&mut self, told: Told) {
        self.told = match told.host {
            Some(_) => told,
            None => Told {
                is_connected: told.is_connected,
                reach: told.reach,
                directory: told.directory,
                machine: told.machine,
                name: told.name,
                ..std::mem::take(&mut self.told)
            },
        };
    }
}
