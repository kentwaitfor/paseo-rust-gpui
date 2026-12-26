//! What notices need of the screens: what the person has before them, and a way to what a clicked one
//! is about.

use gpui::{Context, Window};
use paseo_workspaces::{AgentKey, Subject, TerminalId, WorkspaceKey};

use crate::screens::Screens;

impl Screens {
    /// The agent whose chat is to see.
    pub fn seen_agent(&self) -> Option<AgentKey> {
        self.shown_agent()
    }

    /// Whether the daemon has told of the workspace of this agent. Before, nobody knows where to go.
    pub fn knows_agent(&self, agent: &AgentKey) -> bool {
        self.agent(agent).is_some()
    }

    /// Goes to an agent, wherever it works. It gets a tab, also if it is archived.
    pub fn open_notified_agent(
        &mut self,
        agent: &AgentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Without the shell there is nothing in front.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.leave_front(window, cx));
        self.open_agent(agent, window, cx);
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
        id: &TerminalId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visit(workspace, window, cx);
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to(Subject::Terminal(id.as_str().into()));
        }
        self.show(window, cx);
    }
}
