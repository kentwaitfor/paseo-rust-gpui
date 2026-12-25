//! The list for switching between the same workspaces, over the window of the app.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_ui::shell::Shell;
use paseo_workspaces::switcher::{Candidate, Direction, candidates};
use paseo_workspaces::{HostId, Recent, WorkspaceKey};
use paseo_workspaces_view::{Held, SwitcherEvent, SwitcherView};
use serde::Deserialize;
use serde_json::json;

use super::{Handle, clock, look, measured, shell, with_host};

/// What `clients/compare/switcher-pictures.ts` shows in the original.
#[derive(Deserialize)]
pub struct Switched {
    /// By workspace.
    branches: BTreeMap<String, String>,
    pub looks: Vec<Look>,
}

#[derive(Deserialize)]
pub struct Look {
    pub name: String,
    recent: Vec<String>,
    stays: Stays,
    /// So many more times the keys were pressed.
    steps: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stays {
    WhileHeld,
    UntilChosen,
}

pub fn switched() -> Switched {
    serde_json::from_str(include_str!("../switched-looks.json")).expect("the looks")
}

pub fn workspace(id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("srv_parity".into()),
        id: id.into(),
    }
}

/// As on Linux in a browser.
pub fn held() -> Held {
    Held {
        modifier: "Alt".into(),
        cycle: Some("`".into()),
    }
}

/// Those that were open last, and then others.
pub fn offered(recent: &[&str]) -> Vec<Candidate> {
    let measured = measured();
    let branches = switched().branches;
    let with_branch = |mut own: CreationSnapshotWorkspace| {
        if let Some(branch) = branches.get(&own.id) {
            let git = json!({ "currentBranch": branch });
            own.git_runtime = serde_json::from_value(git).expect("what Git knows");
        }
        own
    };
    let workspaces: Vec<_> = measured.workspaces.into_iter().map(with_branch).collect();
    let mut visits = Recent::default();
    for id in recent.iter().rev() {
        visits.visit(&workspace(id));
    }
    with_host((&measured.projects, &workspaces), |host| {
        candidates(&[host], &visits, None)
    })
}

/// The app, and the list over it.
pub struct App {
    shell: Entity<Shell>,
    pub switcher: Entity<SwitcherView>,
    /// What the user opened.
    pub opened: Vec<WorkspaceKey>,
}

impl App {
    /// `since` is how long ago the workspaces were as they are.
    pub fn new(since: Duration, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let look = look("projects");
        let open = shell(&look, Handle::default());
        let clock = clock(measured().now + since.as_millis() as i64, cx);
        let switcher = cx.new(|cx| SwitcherView::new(clock, cx));
        cx.subscribe(&switcher, |app, _, event, _| {
            let SwitcherEvent::Open(key) = event;
            app.opened.push(key.clone());
        })
        .detach();
        Self {
            shell: cx.new(|cx| {
                let mut shell = open(window, cx);
                shell.switch_with(switcher.clone().into(), cx);
                shell
            }),
            switcher,
            opened: vec![],
        }
    }

    pub fn show(&mut self, look: &Look, window: &mut Window, cx: &mut Context<Self>) {
        let recent: Vec<_> = look.recent.iter().map(|id| &**id).collect();
        let held = match look.stays {
            Stays::WhileHeld => Some(held()),
            Stays::UntilChosen => None,
        };
        self.switcher.update(cx, |switcher, cx| {
            for _ in 0..=look.steps {
                let offered = || offered(&recent);
                switcher.cycle(Direction::Next, held.clone(), None, offered, window, cx);
            }
        });
    }
}

impl Render for App {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.shell.clone()
    }
}
