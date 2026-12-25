//! What notices need of the screens: what the person has before them, and a way to what a clicked one
//! is about.

use gpui::{Context, Window};
use paseo_workspaces::{HostId, Subject, WorkspaceKey};

use crate::screens::Screens;

impl Screens {
    /// The agent whose chat is to see, with its host.
    pub fn seen_agent(&self) -> Option<(HostId, String)> {
        Some((self.selected.as_ref()?.host.clone(), self.shown_agent()?))
    }

    /// Whether the daemon has told of the workspace of this agent. Before, nobody knows where to go.
    pub fn knows_agent(&self, id: &str) -> bool {
        self.agent(id).is_some()
    }

    /// Goes to an agent, wherever it works. It gets a tab, also if it is archived.
    pub fn open_notified_agent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Without the shell there is nothing in front.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.leave_front(window, cx));
        self.open_agent(id, window, cx);
    }

    pub fn open_notified_workspace(
        &mut self,
        workspace: WorkspaceKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visit(workspace, window, cx);
        self.show(window, cx);
    }

    pub fn open_notified_terminal(
        &mut self,
        workspace: WorkspaceKey,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visit(workspace, window, cx);
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to(Subject::Terminal(id.into()));
        }
        self.show(window, cx);
    }
}
