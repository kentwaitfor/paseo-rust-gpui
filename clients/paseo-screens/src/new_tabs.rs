//! The pages of new tabs, each of which becomes what the user chooses there. Archived agents are also
//! in menus.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Window};
use jiff::Timestamp;
use paseo_command_center::Tab as Of;
use paseo_command_center_contents::Look;
use paseo_composer::new_draft;
use paseo_new_tab_view::{Chosen, NewTabView, Offer, Profile};
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_workspaces::{Dock, Launch, PaneId, Subject, Surroundings, TabKey, Tabs};
use paseo_workspaces_view::{Archived, ArchivedAgent, ArchivedEvent, MOST_ARCHIVED, NewTab};

use crate::explorer::ExplorerPane;
use crate::screens::Screens;
use crate::terminals::{Goal, icon_of};

/// One for each new tab that the user has seen.
#[derive(Default)]
pub(crate) struct NewTabPages {
    all: BTreeMap<TabKey, Entity<NewTabView>>,
    /// Those that the user is with. They got the keyboard when the user came.
    here: BTreeMap<Dock, TabKey>,
}

impl NewTabPages {
    pub(crate) fn of(&self, tab: &TabKey) -> Option<&Entity<NewTabView>> {
        self.all.get(tab)
    }
}

impl Screens {
    /// Opens one in the pane with the focus.
    pub(crate) fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.await_no_agent();
        if let Some(tabs) = self.open_tabs() {
            let pane = tabs.paned().panes().focused().clone();
            tabs.go_to_new_tab(&pane);
        }
        self.show(window, cx);
    }

    /// Those that are to see get what is new, and those without a tab go.
    pub(crate) fn show_new_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = &self.tabs;
        let is_there = |tab: &TabKey| {
            let tabs = tabs.get(&tab.workspace);
            tabs.is_some_and(|tabs| tabs.has(&tab.subject))
        };
        self.new_tabs.all.retain(|tab, _| is_there(tab));
        let is_new = |tab: &TabKey| matches!(tab.subject, Subject::New(_));
        let seen = self.seen_tabs().into_iter().filter(is_new);
        for tab in seen.filter(|_| !self.is_waiting()).collect::<Vec<_>>() {
            let paned = self.shown_tabs().map(Tabs::paned);
            let pane = paned.and_then(|paned| Some(paned.dock_of(paned.pane_of(&tab.subject)?)));
            let offer = self.offer_of_new_tab(pane.unwrap_or_default(), cx);
            let page = match self.new_tabs.of(&tab) {
                Some(page) => page.clone(),
                None => self.make_new_tab(tab, window, cx),
            };
            page.update(cx, |page, cx| page.offer(offer, cx));
        }
        let mut here = self.user_tabs();
        here.retain(|_, tab| is_new(tab) && self.new_tabs.of(tab).is_some());
        let before = std::mem::replace(&mut self.new_tabs.here, here.clone());
        for (dock, tab) in &here {
            let is_other = before.get(dock) != Some(tab);
            // As in the original, only a phone leaves the keyboard where it was.
            let page = self.new_tabs.of(tab).filter(|_| is_other);
            if let Some(page) = page.filter(|_| !cfg!(target_os = "ios")).cloned() {
                page.update(cx, |page, cx| page.focus(window, cx));
            }
        }
    }

    fn make_new_tab(
        &mut self,
        tab: TabKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Entity<NewTabView> {
        let clock = self.clock.clone();
        let page = cx.new(|cx| NewTabView::new(move |cx| clock(cx), cx));
        let own = tab.clone();
        cx.subscribe_in(&page, window, move |screens, _, chosen, window, cx| {
            screens.hear_new_tab(&own, chosen, window, cx);
        })
        .detach();
        self.new_tabs.all.insert(tab, page.clone());
        page
    }

    /// What there is in the open workspace that a new tab can show.
    pub(crate) fn surroundings(&self, cx: &App) -> Surroundings {
        let explorer = self.explorer().map(|pane| pane.read(cx));
        Surroundings {
            is_repository: self.git(cx).is_some(),
            has_pull_request: explorer.is_some_and(ExplorerPane::has_request),
            has_browser: self.browsing.is_possible(cx),
            is_compact: self.is_compact,
        }
    }

    /// Opens a new tab in this pane.
    pub(crate) fn open_new(
        &mut self,
        pane: &PaneId,
        new: &NewTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let goal = Goal::In(pane.clone());
        let launch = match new {
            NewTab::Profile(id) => {
                if let Some(launch) = self.launch_of(id) {
                    self.new_terminal_for(goal, Some(launch), window, cx);
                }
                return;
            }
            NewTab::Launch(launch) => *launch,
        };
        if launch == Launch::Terminal {
            return self.new_terminal_for(goal, None, window, cx);
        }
        if let (Some(subject), Some(tabs)) = (self.subject_of(launch, cx), self.open_tabs()) {
            tabs.go_to_in(pane, &subject);
        }
        self.show(window, cx);
    }

    /// What such a new tab shows. `None` for those that something else has to make first.
    fn subject_of(&self, launch: Launch, cx: &mut Context<Self>) -> Option<Subject> {
        match launch {
            Launch::Agent => {
                let now = Timestamp::now().as_duration().unsigned_abs();
                Some(Subject::Draft(new_draft(now)))
            }
            Launch::Diff => {
                let changes = self.shown_tabs().map(Tabs::new_changes);
                Some(changes.unwrap_or(Subject::CHANGES))
            }
            Launch::Changes => Some(Subject::CHANGES_TREE),
            Launch::Files => Some(Subject::FILES),
            Launch::PullRequest => Some(Subject::PULL_REQUEST),
            Launch::Browser => {
                let is_possible = self.browsing.is_possible(cx);
                is_possible.then(|| self.browsing.open(None, cx))
            }
            Launch::Terminal => None,
        }
    }

    fn offer_of_new_tab(&self, dock: Dock, cx: &Context<Self>) -> Offer {
        let profiles = self.told().profiles.iter().map(|profile| Profile {
            id: profile.id.clone(),
            name: profile.name.clone().into(),
            icon: icon_of(profile),
        });
        let making = self.selected.as_ref().and_then(|key| self.making.get(key));
        let archived = match self.archived_here() {
            Some(Archived::Agents(agents)) => agents,
            _ => vec![],
        };
        Offer {
            dock,
            around: self.surroundings(cx),
            profiles: profiles.collect(),
            is_making_terminal: making.is_some(),
            archived,
        }
    }

    /// The new tab that the user is with does this. False if the keys mean the workspace.
    pub(crate) fn answer_in_new_tab(&self, action: Action, cx: &mut Context<Self>) -> bool {
        let shown = self.shown_key().filter(|_| self.is_in_front(cx));
        let page = shown.and_then(|tab| self.new_tabs.of(&tab)).cloned();
        page.is_some_and(|page| page.update(cx, |page, cx| page.answer(action, cx)))
    }

    /// The tab becomes what the user has chosen.
    fn hear_new_tab(
        &mut self,
        tab: &TabKey,
        chosen: &Chosen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected.as_ref() != Some(&tab.workspace) {
            return;
        }
        let goal = Goal::For(tab.subject.clone());
        let after = match chosen {
            Chosen::Launch(Launch::Terminal) => {
                return self.new_terminal_for(goal, None, window, cx);
            }
            Chosen::Profile(id) => {
                if let Some(launch) = self.launch_of(id) {
                    self.new_terminal_for(goal, Some(launch), window, cx);
                }
                return;
            }
            Chosen::Launch(launch) => match self.subject_of(*launch, cx) {
                Some(subject) => subject,
                None => return,
            },
            Chosen::Archived(id) => Subject::Agent(id.clone()),
            Chosen::AllArchived => return self.show_archived_agents(window, cx),
            Chosen::ProfileSettings => return self.edit_profiles(cx),
        };
        if let Some(tabs) = self.open_tabs() {
            tabs.replace(&tab.subject, &after);
        }
        self.show(window, cx);
    }

    /// The agents of the open workspace that were archived last, or `None` if its daemon can't list
    /// them.
    pub(crate) fn archived_here(&self) -> Option<Archived> {
        let open = self.selected.as_ref()?;
        if !self.told().archive.tells_latest() {
            return None;
        }
        if let Some(why) = &self.finding.agents_failed {
            return Some(Archived::Failed(why.clone().into()));
        }
        let Some(latest) = self.finding.latest_agents.get(&open.id) else {
            return Some(Archived::Loading);
        };
        let agents = latest.rows.iter().filter_map(|agent| {
            Some(ArchivedAgent {
                id: agent.id.clone(),
                title: agent.title.clone().map(Into::into),
                icon: Icon::of_provider(&agent.provider),
                archived_at: Timestamp::from_millisecond(agent.archived_at).ok()?,
            })
        });
        Some(Archived::Agents(agents.take(MOST_ARCHIVED).collect()))
    }

    /// They are in the menus of the header and the rows, and on the pages of new tabs.
    pub(crate) fn show_archived_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (archived, clock) = (self.archived_here(), self.clock.clone());
        self.header.update(cx, |header, cx| {
            header.show_archived(archived, move |cx| clock(cx), cx);
        });
        self.offer_new_tabs(cx);
        self.show_new_tabs(window, cx);
    }

    /// All of them, in the command center.
    fn show_archived_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_center(Look::on(Of::Archived), window, cx);
        let view = self.finding.view.clone();
        view.update(cx, |view, cx| view.show_archived_agents(window, cx));
    }

    pub(crate) fn hear_archived(
        &mut self,
        event: &ArchivedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ArchivedEvent::Open(id) => {
                self.go_to_subject(Subject::Agent(id.clone()), None);
                self.show(window, cx);
            }
            ArchivedEvent::All => self.show_archived_agents(window, cx),
        }
    }
}
