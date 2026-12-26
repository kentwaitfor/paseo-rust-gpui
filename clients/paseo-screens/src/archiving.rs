//! Agents are archived when their tab closes, and come back with it.

use std::time::Duration;

use gpui::{Context, Window};
use jiff::Timestamp;
use paseo_client::Failure;
use paseo_client::directory::{Agent, ArchiveWish, Wanted};
use paseo_completion::Own;
use paseo_composer::new_draft;
use paseo_shortcuts::Action;
use paseo_ui::toast::{self, Button, Toast};
use paseo_workspaces::{AgentKey, ClosedTab, DraftSetup, Loss, Subject, WorkspaceKey};

use crate::daemon::{Answer, History};
use crate::names;
use crate::screens::Screens;

/// How long the user can take it back with the button.
const UNDO: Duration = Duration::from_secs(6);
pub(crate) const DIVERGED: &str =
    "Reloaded agent, but the provider's history doesn't match this chat, so it wasn't synced";

/// The tabs that closed together, while the message about it can be there.
pub(crate) struct Undo {
    message: toast::Id,
    workspace: WorkspaceKey,
    tabs: Vec<ClosedTab>,
    /// How many of their agents are archived, or are about to be.
    archived: usize,
}

impl Screens {
    /// The agents among the tabs that are about to close.
    pub(crate) fn closed_agents(
        &self,
        key: &WorkspaceKey,
        closed: &[(Subject, Loss)],
    ) -> Vec<ClosedTab> {
        let Some(tabs) = self.tabs.get(key) else {
            return vec![];
        };
        let agent = |(tab, loss): &(Subject, Loss)| match tab {
            Subject::Agent(id) => {
                let is_archived = matches!(loss, Loss::Agent { .. });
                Some(tabs.closed(id, self.agent(&key.agent(&**id)), is_archived))
            }
            _ => None,
        };
        closed.iter().filter_map(agent).collect()
    }

    /// Their tabs are gone already.
    pub(crate) fn archive_closed(
        &mut self,
        key: &WorkspaceKey,
        closed: Vec<ClosedTab>,
        is_one: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(&key.host).cloned() else {
            return;
        };
        self.closed.push(key, closed.iter().cloned());
        let archived: Vec<_> = closed.iter().filter(|tab| tab.is_archived).collect();
        if archived.is_empty() {
            return;
        }
        if let Some(tabs) = self.tabs.get_mut(key) {
            archived.iter().for_each(|tab| tabs.leave(&tab.agent));
        }
        let wishes = archived.iter().map(|tab| ArchiveWish {
            at_once: !is_one,
            was: tab.was.clone(),
            ..ArchiveWish::new(&tab.agent, Wanted::Archived)
        });
        let answers = match is_one {
            true => wishes.map(|wish| daemon.archive(wish)).collect(),
            false => daemon.archive_all(wishes.collect()),
        };
        for (tab, answer) in archived.iter().zip(answers) {
            self.follow_archiving(key, &tab.agent, answer, is_one, window, cx);
        }
        let count = archived.len();
        self.undo = Some(Undo {
            message: Self::tell_archived(count, window, cx),
            workspace: key.clone(),
            tabs: closed,
            archived: count,
        });
    }

    /// Runs a command of Paseo itself. As in Paseo, nothing tells of the agent that is archived, or
    /// that it could not be.
    pub(crate) fn run(
        &mut self,
        agent: &AgentKey,
        command: Own,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        let setup = self.agent(agent).and_then(DraftSetup::of);
        let Some((daemon, id)) = self.hosts.daemon_of(agent) else {
            return;
        };
        let id = id.as_str();
        let answer = daemon.archive(ArchiveWish::new(id, Wanted::Archived));
        if let Some(tabs) = self.tabs.get_mut(&key) {
            match command {
                Own::Exit => tabs.close(&[Subject::Agent(id.into())]),
                Own::Clear => {
                    let now = Timestamp::now().as_duration().unsigned_abs();
                    tabs.start_anew(id, &new_draft(now), setup);
                }
            }
            tabs.leave(id);
        }
        let id = id.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            if answer.await.is_err() {
                // The app may be closing.
                let _ = screens.update_in(cx, |screens, window, cx| {
                    if let Some(tabs) = screens.tabs.get_mut(&key) {
                        tabs.stays(&id);
                    }
                    screens.show(window, cx);
                });
            }
        })
        .detach();
        self.show(window, cx);
    }

    fn tell_archived(count: usize, window: &Window, cx: &mut Context<Self>) -> toast::Id {
        let (screens, window) = (cx.weak_entity(), window.window_handle());
        let undo = Button::new(names::UNDO_ARCHIVE, "Undo", move |id, _, cx| {
            let screens = screens.clone();
            // The window is busy with the press.
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    screens.update(cx, |screens, cx| screens.undo_archiving(id, window, cx))
                });
            });
        });
        let (text, undo) = match count {
            1 => ("Agent archived".into(), undo.shortcut(Action::ReopenTab)),
            _ => (format!("{count} agents archived"), undo),
        };
        let toast = Toast::new(text).named(names::AGENT_ARCHIVED);
        toast::show(toast.button(undo).stays(UNDO), cx)
    }

    fn follow_archiving(
        &self,
        key: &WorkspaceKey,
        agent: &str,
        answer: Answer<History>,
        is_one: bool,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let (key, agent) = (key.clone(), agent.to_owned());
        cx.spawn_in(window, async move |screens, cx| {
            if let Err(why) = answer.await {
                // The app may be closing.
                let _ = screens.update_in(cx, |screens, window, cx| {
                    screens.was_not_archived(&key, &agent, cx);
                    if is_one {
                        toast::show(Toast::error(why.to_string()), cx);
                    }
                    screens.show(window, cx);
                });
            }
        })
        .detach();
    }

    fn was_not_archived(&mut self, key: &WorkspaceKey, agent: &str, cx: &mut Context<Self>) {
        self.closed.forget(key, agent);
        if let Some(tabs) = self.tabs.get_mut(key) {
            tabs.stays(agent);
        }
        let Some(undo) = self.undo.as_mut().filter(|undo| undo.workspace == *key) else {
            return;
        };
        let count = undo.tabs.len();
        undo.tabs.retain(|tab| tab.agent != agent);
        if undo.tabs.len() == count {
            return;
        }
        undo.archived -= 1;
        // The message tells nothing true any more.
        if undo.archived == 0 {
            toast::dismiss(undo.message, cx);
            self.undo = None;
        }
    }

    fn undo_archiving(&mut self, message: toast::Id, window: &mut Window, cx: &mut Context<Self>) {
        toast::dismiss(message, cx);
        let Some(undo) = self.undo.take_if(|undo| undo.message == message) else {
            return;
        };
        for tab in &undo.tabs {
            self.closed.forget(&undo.workspace, &tab.agent);
        }
        for tab in undo.tabs {
            if !self.is_back(&undo.workspace, &tab) {
                self.bring_back(&undo.workspace, tab, false, window, cx);
            }
        }
        self.show(window, cx);
    }

    /// Brings the tab of the open workspace back that closed last.
    pub(crate) fn reopen_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.selected.clone() {
            self.reopen_last_of(&key, window, cx);
        }
    }

    fn reopen_last_of(&mut self, key: &WorkspaceKey, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(tab) = self.closed.pop(key) {
            let is_in = |undo: &mut Undo| {
                undo.workspace == *key && undo.tabs.iter().any(|own| own.agent == tab.agent)
            };
            if let Some(undo) = self.undo.take_if(is_in) {
                toast::dismiss(undo.message, cx);
            }
            if !self.is_back(key, &tab) {
                self.bring_back(key, tab, true, window, cx);
                break;
            }
        }
        self.show(window, cx);
    }

    /// Whether there is nothing to bring back any more, because somebody else did it.
    fn is_back(&self, key: &WorkspaceKey, tab: &ClosedTab) -> bool {
        let Some(tabs) = self.tabs.get(key) else {
            return true;
        };
        let is_open = tabs.has(&Subject::Agent(tab.agent.clone()));
        if !tab.is_archived {
            return is_open;
        }
        let own = key.agent(&*tab.agent);
        let agent = self.agent(&own);
        let is_active = |agent: &Agent| agent.said.archived_at.iter().flatten().next().is_none();
        let is_archiving = tabs.is_leaving(&tab.agent) || self.hosts.archiving(&own).is_some();
        !is_archiving && agent.is_some_and(is_active) || is_open && agent.is_none_or(is_active)
    }

    /// If the daemon does not have the agent any more, `or_next` takes the tab that closed before.
    fn bring_back(
        &mut self,
        key: &WorkspaceKey,
        tab: ClosedTab,
        or_next: bool,
        window: &Window,
        cx: &Context<Self>,
    ) {
        if let Some(tabs) = self.tabs.get_mut(key) {
            tabs.reopen(&tab);
        }
        if !tab.is_archived {
            return;
        }
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        let answer = daemon.archive(ArchiveWish {
            was: tab.was,
            ..ArchiveWish::new(&tab.agent, Wanted::Active)
        });
        let (key, agent) = (key.clone(), tab.agent);
        cx.spawn_in(window, async move |screens, cx| {
            let answer = answer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| match answer {
                Ok(History::Same) => {}
                Ok(History::Diverged) => {
                    toast::show(Toast::warning(DIVERGED), cx);
                }
                Err(why) if is_missing(&why) => {
                    if let Some(tabs) = screens.tabs.get_mut(&key) {
                        tabs.close(&[Subject::Agent(agent)]);
                    }
                    match or_next {
                        true => screens.reopen_last_of(&key, window, cx),
                        false => screens.show(window, cx),
                    }
                }
                Err(why) => {
                    toast::show(Toast::error(why.to_string()), cx);
                }
            });
        })
        .detach();
    }
}

/// Whether the daemon does not have the agent.
fn is_missing(why: &Failure) -> bool {
    let text = why.to_string().trim().to_lowercase();
    let rest = text.strip_prefix("agent not found");
    rest.is_some_and(|rest| {
        rest.is_empty() || rest.starts_with(|next: char| next == ':' || next.is_whitespace())
    })
}
