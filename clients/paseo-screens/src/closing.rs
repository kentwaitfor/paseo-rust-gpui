//! Closing the tabs of a workspace, whatever they are about.

use gpui::{Context, Window};
use paseo_client::terminals::{List, Terminal};
use paseo_protocol::AgentStatus;
use paseo_ui::question::{self, Question};
use paseo_workspaces::{Closing, Loss, Subject, WorkspaceKey, can_close};

use crate::screens::Screens;

impl Screens {
    pub(crate) fn close_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = self.shown_tab().cloned() {
            self.close_tabs(Closing::Itself, &shown, window, cx);
        }
    }

    /// Asks the user first, where the original does.
    pub(crate) fn close_tabs(
        &mut self,
        closing: Closing,
        subject: &Subject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        let row = self.tabs.get(&key).map(|tabs| tabs.open());
        let tabs = closing.of(row.unwrap_or_default(), subject);
        if !can_close(&tabs) {
            return;
        }
        let losses: Vec<_> = tabs.iter().map(|tab| self.loss(tab, cx)).collect();
        let tabs: Vec<_> = tabs.into_iter().cloned().collect();
        let is_one = closing == Closing::Itself;
        let Some(asked) = closing.question(&losses) else {
            self.close_now(&key, &tabs, is_one, cx);
            self.show(window, cx);
            return;
        };
        // One question at a time for each of them.
        if is_one && !self.closing.insert(subject.clone()) {
            return;
        }
        self.show_closing(cx);
        let asked = Question::new(asked.title, asked.text, asked.yes);
        let answer = question::ask(asked, window, cx);
        let subject = subject.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let is_yes = answer.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                if is_one {
                    screens.closing.remove(&subject);
                    screens.show_closing(cx);
                }
                if is_yes {
                    screens.close_now(&key, &tabs, is_one, cx);
                    screens.show(window, cx);
                }
            });
        })
        .detach();
    }

    fn loss(&self, subject: &Subject, cx: &Context<Self>) -> Loss {
        match subject {
            Subject::Draft(id) if self.has_written(id, cx) => Loss::Changes,
            Subject::Draft(_) => Loss::Nothing,
            Subject::Terminal(_) => Loss::Terminal,
            Subject::Subagent(_) => Loss::Nothing,
            Subject::Agent(id) => {
                let status = self.agent(id).map(|agent| &agent.said.status);
                Loss::Agent {
                    is_running: status == Some(&AgentStatus::Running),
                }
            }
        }
    }

    fn show_closing(&self, cx: &mut Context<Self>) {
        let closing = self.closing.clone();
        self.row.update(cx, |row, cx| row.close_soon(closing, cx));
    }

    /// The tabs go at once, whatever the daemon says later.
    fn close_now(
        &mut self,
        key: &WorkspaceKey,
        closed: &[Subject],
        is_one: bool,
        cx: &mut Context<Self>,
    ) {
        for tab in closed {
            if let Subject::Draft(id) = tab {
                self.forget_draft(key, id, cx);
            }
        }
        if let Some(tabs) = self.tabs.get_mut(key) {
            tabs.close(closed);
        }
        let terminal = |tab: &Subject| match tab {
            Subject::Terminal(id) => Some(id.clone()),
            Subject::Agent(_) | Subject::Subagent(_) | Subject::Draft(_) => None,
        };
        let terminals: Vec<_> = closed.iter().filter_map(terminal).collect();
        self.close_terminals(key, terminals, is_one);
    }

    fn close_terminals(&mut self, key: &WorkspaceKey, terminals: Vec<String>, is_one: bool) {
        if let Some(List { terminals: all, .. }) = self.lists.get_mut(key) {
            let stays = |terminal: &&Terminal| !terminals.contains(&terminal.id);
            *all = all.iter().filter(stays).cloned().collect();
        }
        match &*terminals {
            [] => {}
            [terminal] if is_one => self.daemon.close_terminal(terminal),
            _ => self.daemon.close_terminals(terminals),
        }
    }
}
