//! The tab with the setup of a worktree, and what it needs of a daemon.

use std::collections::BTreeSet;
use std::pin::Pin;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Task, Window};
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_workspaces::worktree_setup::{Status, WorktreeSetup};
use paseo_workspaces::{Subject, WorkspaceKey, can_show_setup};
use paseo_workspaces_view::{Observed, SetupEvent, SetupPanel};

use crate::daemon::{Answer, Daemon, Hear};
use crate::screens::Screens;

/// What a daemon does for new worktrees.
pub trait PreparesWorktrees {
    /// Tells how the setup of a workspace goes, now and after each change, until the task is
    /// dropped. `None` if there was none. An error is for the user to read, here and below.
    fn observe_setup(&self, workspace: &str, hear: Hear<FromSetup>, cx: &mut App) -> Task<()>;
    /// Whether the `paseo.json` in the folder of a repository has a setup for new worktrees. `None`
    /// if it can't be read.
    fn has_setup(&self, folder: &str) -> Answer<Option<bool>>;
    /// Runs a setup that was blocked.
    fn run_setup(&self, workspace: &str) -> Started;
}

pub type FromSetup = Result<Option<WorktreeSetup>, String>;

pub type Started = Pin<Box<dyn Future<Output = Result<(), String>>>>;

/// What a daemon can do with setups.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SetupAbilities {
    pub observes: bool,
    /// Whether it runs one that was blocked.
    pub runs: bool,
}

pub(crate) struct SetupPane {
    daemon: Rc<dyn Daemon>,
    workspace: String,
    panel: Entity<SetupPanel>,
    can: SetupAbilities,
    /// It comes for as long as somebody sees it.
    observing: Option<Task<()>>,
    /// The last that was heard. It stays while nobody looks.
    said: Option<WorktreeSetup>,
    problem: Option<String>,
    _events: Subscription,
}

impl SetupPane {
    pub(crate) fn new(workspace: &str, daemon: Rc<dyn Daemon>, cx: &mut Context<Self>) -> Self {
        let panel = cx.new(SetupPanel::new);
        Self {
            _events: cx.subscribe(&panel, Self::hear_panel),
            daemon,
            workspace: workspace.into(),
            panel,
            can: SetupAbilities::default(),
            observing: None,
            said: None,
            problem: None,
        }
    }

    /// Takes over what the daemon can do, and whether somebody sees this.
    pub(crate) fn follow(&mut self, can: SetupAbilities, is_seen: bool, cx: &mut Context<Self>) {
        self.can = can;
        if !(is_seen && can.observes) {
            self.observing = None;
        } else if self.observing.is_none() {
            self.problem = None;
            let pane = cx.weak_entity();
            let hear = move |told, cx: &mut App| {
                // Its tab may be closed by now.
                let _ = pane.update(cx, |pane, cx| pane.hear(told, cx));
            };
            let observing = self
                .daemon
                .observe_setup(&self.workspace, Box::new(hear), cx);
            self.observing = Some(observing);
        }
        self.show(cx);
    }

    fn hear(&mut self, told: FromSetup, cx: &mut Context<Self>) {
        match told {
            Ok(said) => self.said = said,
            Err(why) => self.problem = Some(why),
        }
        self.show(cx);
    }

    fn show(&self, cx: &mut Context<Self>) {
        let observed = match &self.problem {
            _ if !self.can.observes => Observed::Unsupported,
            Some(why) => Observed::Failed(why.clone().into()),
            None => Observed::Said(self.said.clone()),
        };
        let can_run = self.can.runs;
        self.panel
            .update(cx, |panel, cx| panel.tell(observed, can_run, cx));
    }

    fn hear_panel(&mut self, _: Entity<SetupPanel>, event: &SetupEvent, cx: &mut Context<Self>) {
        match event {
            SetupEvent::Run => {
                let started = self.daemon.run_setup(&self.workspace);
                let panel = self.panel.downgrade();
                cx.spawn(async move |_, cx| {
                    let started = started.await.map_err(Into::into);
                    let _ = panel.update(cx, |panel, cx| panel.run_ended(started, cx));
                })
                .detach();
            }
        }
    }
}

/// The workspace that a tab in this one tells of.
pub(crate) fn setup_of(workspace: &WorkspaceKey, id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: workspace.host.clone(),
        id: id.into(),
    }
}

fn status_of(workspace: &CreationSnapshotWorkspace) -> Option<Status> {
    workspace.setup_status.flatten().map(Status::from)
}

impl Screens {
    /// How the setup of the open workspace goes.
    pub(crate) fn setup_status(&self) -> Option<Status> {
        self.workspace().and_then(status_of)
    }

    pub(crate) fn can_show_setup(&self) -> bool {
        self.workspace().is_some()
            && can_show_setup(self.setup_status(), self.told().setups.observes)
    }

    pub(crate) fn show_setup(&mut self, cx: &mut Context<Self>) {
        let own = self.selected.as_ref().map(|key| key.id.clone());
        if let (Some(id), Some(tabs)) = (own, self.open_tabs()) {
            tabs.go_to(Subject::Setup(id));
        }
        self.show_soon(cx);
    }

    /// A setup that failed gets a tab when the user is in its workspace.
    pub(crate) fn open_failed_setup(&mut self) {
        for (host, own) in self.hosts.known() {
            for workspace in own.told.directory.workspaces.iter() {
                let key = WorkspaceKey {
                    host: host.clone(),
                    id: workspace.id.clone(),
                };
                self.failed_setups.follow(&key, status_of(workspace));
            }
        }
        let status = self.setup_status();
        if let Some(key) = self.selected.clone()
            && self.failed_setups.opens(&key, status)
            && let Some(tabs) = self.tabs.get_mut(&key)
        {
            tabs.open_behind(Subject::Setup(key.id));
        }
    }

    /// Each one hears whether somebody sees it.
    pub(crate) fn show_setups(&mut self, window: &Window, cx: &mut Context<Self>) {
        let of = |key: &WorkspaceKey, tab: &Subject| match tab {
            Subject::Setup(id) => Some(setup_of(key, id)),
            _ => None,
        };
        let alive = self.tabs.iter();
        let alive = alive.flat_map(|(key, tabs)| tabs.alive().filter_map(|tab| of(key, tab)));
        let alive: BTreeSet<_> = alive.collect();
        self.setups.retain(|key, _| alive.contains(key));
        let seen = self.seen_tabs();
        let seen = seen
            .iter()
            .filter_map(|tab| of(&tab.workspace, &tab.subject));
        let seen: BTreeSet<_> = seen.collect();
        let is_active = window.is_window_active() && self.is_here();
        for key in alive {
            let can = self.hosts.told(&key.host).setups;
            let is_seen = is_active && seen.contains(&key);
            if !self.setups.contains_key(&key) {
                let Some(daemon) = self.hosts.daemon(&key.host).cloned() else {
                    continue;
                };
                let pane = cx.new(|cx| SetupPane::new(&key.id, daemon, cx));
                self.setups.insert(key.clone(), pane);
            }
            if let Some(pane) = self.setups.get(&key) {
                pane.update(cx, |pane, cx| pane.follow(can, is_seen, cx));
            }
        }
    }
}

impl Render for SetupPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.panel.clone()
    }
}
