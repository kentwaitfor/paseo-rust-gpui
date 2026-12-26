//! Closing the tabs of a workspace, whatever they are about.

use std::collections::BTreeSet;

use gpui::{Context, Entity, Window};
use paseo_client::terminals::{List, Terminal};
use paseo_protocol::AgentStatus;
use paseo_ui::question::{self, Question};
use paseo_workspaces::{
    Closing, Loss, Subject, TabKey, Tabs, TerminalId, WorkspaceKey, archives_with_tab,
};

use crate::file::FilePane;
use crate::screens::Screens;

impl Screens {
    pub(crate) fn close_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheets = self.shown_tabs().map(Tabs::sheets).unwrap_or_default();
        if let Some(sheet) = sheets.last().map(|sheet| sheet.subject().clone()) {
            self.close_tabs(Closing::Itself, &sheet, window, cx);
        } else if let Some(shown) = self.shown_tab().cloned() {
            self.close_tabs(Closing::Itself, &shown, window, cx);
        }
    }

    /// With all its tabs. The only one stays.
    pub(crate) fn close_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.shown_tabs().map(Tabs::paned);
        let shown = tabs.filter(|tabs| tabs.panes().is_split());
        if let Some(shown) = shown.and_then(|tabs| tabs.selected()).cloned() {
            self.close_tabs(Closing::Pane, &shown, window, cx);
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
        let paned = self.tabs.get(&key).map(|tabs| tabs.paned());
        let pane = paned.and_then(|paned| paned.pane_of(subject)).cloned();
        let row = paned
            .zip(pane.as_ref())
            .map(|(paned, pane)| paned.row(pane));
        let row = match self.tabs.get(&key) {
            // A sheet has no others beside it.
            Some(tabs) if tabs.is_in_sheet(subject) => std::slice::from_ref(subject),
            _ => row.unwrap_or_default(),
        };
        let tabs = closing.of(row, subject);
        if tabs.is_empty() {
            return;
        }
        let losses: Vec<_> = tabs.iter().map(|tab| self.loss(&key, tab, cx)).collect();
        let tabs: Vec<_> = tabs.into_iter().cloned().zip(losses.clone()).collect();
        let is_one = closing == Closing::Itself;
        let pane = pane.filter(|_| closing == Closing::Pane);
        let Some(asked) = closing.question(&losses) else {
            self.close_now(&key, &tabs, is_one, window, cx);
            self.show(window, cx);
            return;
        };
        let own = TabKey {
            workspace: key.clone(),
            subject: subject.clone(),
        };
        // One question at a time for each of them.
        if is_one && !self.closing.insert(own.clone()) {
            return;
        }
        self.show_closing(cx);
        // Nothing is saved while the user thinks about giving it up.
        let held = self.hold_files(&key, &tabs, cx);
        let asked = Question::new(asked.title, asked.text, asked.yes);
        let answer = question::ask(asked, window, cx);
        cx.spawn_in(window, async move |screens, cx| {
            let is_yes = answer.await;
            let _ = screens.update_in(cx, |screens, window, cx| {
                if is_one {
                    screens.closing.remove(&own);
                    screens.show_closing(cx);
                }
                for file in &held {
                    file.update(cx, |file, cx| match is_yes {
                        true => file.discard(cx),
                        false => file.let_go(cx),
                    });
                }
                if !is_yes {
                    screens.sheets.stay(&own, window, cx);
                }
                if is_yes {
                    screens.close_now(&key, &tabs, is_one, window, cx);
                    if let Some((pane, tabs)) = pane.zip(screens.tabs.get_mut(&key)) {
                        tabs.close_pane(&pane);
                    }
                    screens.show(window, cx);
                }
            });
        })
        .detach();
    }

    fn loss(&self, key: &WorkspaceKey, subject: &Subject, cx: &Context<Self>) -> Loss {
        match subject {
            Subject::Draft(id) if self.has_written(id, cx) => Loss::Changes,
            Subject::File(path) if self.has_changed(path, cx) => Loss::Changes,
            Subject::Draft(_) | Subject::Subagent(_) | Subject::Browser(_) | Subject::New(_) => {
                Loss::Nothing
            }
            Subject::Terminal(_) => Loss::Terminal,
            Subject::File(_)
            | Subject::View(_)
            | Subject::Changes(_)
            | Subject::Commit(_)
            | Subject::Setup(_) => Loss::Nothing,
            Subject::Agent(id) => {
                let agent = self.agent(&key.agent(&**id));
                let of = |id: &str| self.agent(&key.agent(id));
                if !agent.is_none_or(|agent| archives_with_tab(agent, &key.host, of)) {
                    return Loss::Nothing;
                }
                Loss::Agent {
                    is_running: agent
                        .is_some_and(|agent| agent.said.status == AgentStatus::Running),
                }
            }
        }
    }

    fn hold_files(
        &self,
        key: &WorkspaceKey,
        tabs: &[(Subject, Loss)],
        cx: &mut Context<Self>,
    ) -> Vec<Entity<FilePane>> {
        let changed = tabs.iter().filter_map(|(tab, loss)| match (tab, loss) {
            (Subject::File(path), Loss::Changes) => {
                self.files.get(&(key.clone(), path.clone())).cloned()
            }
            _ => None,
        });
        let held: Vec<_> = changed.collect();
        for file in &held {
            file.update(cx, |file, cx| file.hold(cx));
        }
        held
    }

    pub(crate) fn show_closing(&self, cx: &mut Context<Self>) {
        let own = |tab: &&TabKey| self.selected.as_ref() == Some(&tab.workspace);
        let closing = self.closing.iter().filter(own);
        let closing: BTreeSet<_> = closing.map(|tab| tab.subject.clone()).collect();
        for (_, row) in self.paned.rows() {
            row.update(cx, |row, cx| row.close_soon(closing.clone(), cx));
        }
    }

    /// The tabs go at once, whatever the daemon says later.
    fn close_now(
        &mut self,
        key: &WorkspaceKey,
        closed: &[(Subject, Loss)],
        is_one: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        for (tab, _) in closed {
            if let Subject::Draft(id) = tab {
                self.forget_draft(key, id, cx);
            }
        }
        let agents = self.closed_agents(key, closed);
        if let Some(tabs) = self.tabs.get_mut(key) {
            let subjects: Vec<_> = closed.iter().map(|(tab, _)| tab.clone()).collect();
            tabs.close(&subjects);
            subjects.iter().for_each(|own| tabs.close_sheet(own));
        }
        for (tab, _) in closed {
            if let Subject::Browser(id) = tab {
                self.browsing.close(id, cx);
            }
        }
        self.archive_closed(key, agents, is_one, window, cx);
        let terminal = |(tab, _): &(Subject, Loss)| match tab {
            Subject::Terminal(id) => Some(id.clone()),
            _ => None,
        };
        let terminals: Vec<_> = closed.iter().filter_map(terminal).collect();
        self.close_terminals(key, terminals, is_one);
    }

    fn close_terminals(&mut self, key: &WorkspaceKey, terminals: Vec<String>, is_one: bool) {
        if let Some(List { terminals: all, .. }) = self.lists.get_mut(key) {
            let stays = |terminal: &&Terminal| !terminals.contains(&terminal.id);
            *all = all.iter().filter(stays).cloned().collect();
        }
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        match &*terminals {
            [] => {}
            [terminal] if is_one => daemon.close_terminal(&TerminalId::new(&**terminal)),
            _ => {
                let all = terminals.into_iter().map(TerminalId::new);
                daemon.close_terminals(all.collect());
            }
        }
    }
}
