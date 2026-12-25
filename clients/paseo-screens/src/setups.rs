//! The tab with the setup of a worktree, and what it needs of a daemon.

use std::pin::Pin;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Task, Window};
use paseo_workspaces::worktree_setup::WorktreeSetup;
use paseo_workspaces_view::{Observed, SetupEvent, SetupPanel};

use crate::daemon::{Daemon, Hear};

/// What a daemon does for new worktrees.
pub trait PreparesWorktrees {
    /// Tells how the setup of a workspace goes, now and after each change, until the task is
    /// dropped. `None` if there was none. An error is for the user to read, here and below.
    fn observe_setup(&self, workspace: &str, hear: Hear<FromSetup>, cx: &mut App) -> Task<()>;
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

impl Render for SetupPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.panel.clone()
    }
}
