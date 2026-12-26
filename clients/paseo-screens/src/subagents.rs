//! What an agent started, above its message box.

use std::collections::{BTreeMap, BTreeSet};

use gpui::prelude::*;
use gpui::{Context, Entity, SharedString, Window};
use paseo_chat_view::ChatView;
use paseo_client::Failure;
use paseo_client::chat::Task;
use paseo_client::directory::{ArchiveWish, Wanted};
use paseo_client::subagents::{self, SubagentKey};
use paseo_composer::controls::facts;
use paseo_protocol::AgentMessageSender;
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::changed_lines;
use paseo_workspaces::subagents::{
    Child, Doubt, Parent, Row, before_archiving, before_detaching, name_of, rows, starter_of,
};
use paseo_workspaces::{
    AgentId, AgentKey, Elsewhere, HostId, OnHost, OpensIn, ParentKey, Retry, State, SubagentOnHost,
    Subject, TabKey, WorkspaceKey,
};
use paseo_workspaces_view::OtherHost;
use paseo_workspaces_view::{OpenChanges, PageClosed};
use paseo_workspaces_view::{Starter, Track, TrackEvent, TrackRow, TrackView};

use crate::daemon::Told;
use crate::screens::Screens;

#[derive(Default)]
pub(crate) struct Subagents {
    /// Of the agents and the subagents whose chats are to see.
    tracks: BTreeMap<ParentKey, Entity<TrackView>>,

    /// By who started those which could not be archived.
    retries: BTreeMap<ParentKey, Retry>,
    /// What providers' subagents said, for as long as they have a tab.
    pub(crate) chats: BTreeMap<SubagentOnHost, Entity<ChatView>>,
    /// What the daemon knows of this.
    pub(crate) viewed: BTreeSet<SubagentOnHost>,
}

impl Subagents {
    /// The user does not want this daemon any more.
    pub(crate) fn let_go(&mut self, host: &HostId) {
        self.tracks.retain(|key, _| key.host() != host);
        self.retries.retain(|key, _| key.host() != host);
        self.chats.retain(|key, _| key.host() != host);
    }
}

impl Screens {
    /// Takes over what the providers started for the agents that were to see.
    pub fn follow_subagents(
        &mut self,
        host: &HostId,
        shown: subagents::Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(own) = self.hosts.at_mut(host) {
            own.subagents = shown;
        }
        // A tab has the name of what it is about.
        if self.open_subagents().next().is_some() {
            self.show(window, cx);
        } else {
            self.show_tracks(window, cx);
        }
    }

    /// Whose chats are to see.
    fn seen_parents(&self) -> BTreeSet<ParentKey> {
        let tabs = self.seen_tabs().into_iter();
        // It is above the box of an agent, and gone with it.
        let has_place = |tab: &TabKey| tab.agent().is_none_or(|agent| self.has_box(&agent));
        tabs.filter(has_place)
            .filter_map(|tab| tab.parent())
            .filter(|parent| self.hosts.knows(parent.host()))
            .collect()
    }

    /// What is above the box of an agent, or below the chat of a subagent.
    pub(crate) fn track_of(&self, parent: &ParentKey) -> Option<Entity<TrackView>> {
        self.subagents.tracks.get(parent).cloned()
    }

    pub(crate) fn show_tracks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = self.seen_parents();
        let left = self
            .subagents
            .tracks
            .extract_if(.., |parent, _| !seen.contains(parent));
        for (parent, view) in left {
            self.sheets.close_page(&parent);
            view.update(cx, |view, cx| view.close(window, cx));
        }
        let changed = self.workspace().and_then(changed_lines);
        for parent in seen {
            let track = self.track(&parent);
            let view = match self.track_of(&parent) {
                Some(view) => view,
                None => self.make_track(parent.clone(), window, cx),
            };
            // As in the original, only above the box of an agent.
            let lines = parent
                .id()
                .subagent()
                .is_none()
                .then_some(changed)
                .flatten();
            let in_place = self.children_in_place(&parent, &track);
            view.update(cx, |view, cx| {
                view.open_in_place(in_place, cx);
                view.show(track, window, cx);
                view.show_changes(lines, cx);
            });
        }
    }

    fn make_track(
        &mut self,
        parent: ParentKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Entity<TrackView> {
        let clock = self.clock.clone();
        let view = cx.new(|cx| TrackView::new(move |cx| clock(cx), cx));
        let own = parent.clone();
        cx.subscribe_in(&view, window, move |screens, _, event, window, cx| {
            screens.hear_track(&own, event, window, cx);
        })
        .detach();
        cx.subscribe(&view, |screens, _, _: &OpenChanges, cx| {
            screens.open_changed_lines(cx)
        })
        .detach();
        let own = parent.clone();
        cx.subscribe_in(
            &view,
            window,
            move |screens, _, PageClosed(_), window, cx| {
                screens.sheets.close_page(&own);
                screens.show(window, cx);
            },
        )
        .detach();
        self.subagents.tracks.insert(parent, view.clone());
        view
    }

    pub(crate) fn rows_of(&self, parent: &ParentKey) -> Vec<Row> {
        let Some(own) = self.hosts.at(parent.host()) else {
            return vec![];
        };
        rows(
            parent.id(),
            parent.host(),
            self.hosts.agents(),
            &own.subagents,
        )
    }

    fn track(&mut self, parent: &ParentKey) -> Track {
        let rows = self.rows_of(parent);
        let retry = self.subagents.retries.get_mut(parent);
        if retry.is_some_and(|retry| !retry.follow(&rows)) {
            self.subagents.retries.remove(parent);
        }
        let is_agent = parent.id().subagent().is_none();
        let own = is_agent.then(|| parent.agent());
        let own = own.as_ref();
        let rows = rows.into_iter().map(|row| self.track_row(parent, row));
        Track {
            background: own.and_then(|agent| self.background(agent)),
            // A subagent has the way back in place of its message box.
            starter: own.and_then(|agent| self.starter(agent)),
            tasks: own.map(|agent| self.tasks(agent)).unwrap_or_default(),
            rows: rows.collect(),
            detaches: self.hosts.told(parent.host()).detaches,
            failed: self.subagents.retries.get(parent).map(Retry::count),
        }
    }

    fn tasks(&self, agent: &AgentKey) -> Vec<Task> {
        let chat = self.chat_of(agent);
        let open = chat.and_then(|chat| chat.open.as_ref());
        open.map(|open| open.tasks.clone()).unwrap_or_default()
    }

    fn track_row(&self, parent: &ParentKey, row: Row) -> TrackRow {
        let facts = match &row.child {
            Child::Agent(key) => self.facts_of(key),
            Child::OfProvider(_) => None,
        };
        let other = row.other_host(parent.host());
        let open = self.selected.as_ref();
        let is_elsewhere = open.is_some_and(|open| row.is_elsewhere(open));
        let there = row.workspace.as_deref().filter(|_| is_elsewhere);
        let host = self.hosts.told(other.unwrap_or(parent.host()));
        let there = there.and_then(|id| host.directory.workspaces.get(id));
        // Projects of two daemons have nothing in common.
        let here = self.workspace().filter(|_| other.is_none());
        TrackRow {
            facts: facts.or_else(|| row.subtitle.clone()),
            elsewhere: there.map(|there| Elsewhere::new(there, here)),
            other_host: other.map(|id| badge_of(id, host)),
            row,
        }
    }

    pub(crate) fn facts_of(&self, agent: &AgentKey) -> Option<String> {
        let providers = self.providers_of(agent).unwrap_or_default();
        facts(&self.agent(agent)?.said, providers)
    }

    pub(crate) fn starter_of(&self, agent: &AgentKey) -> Option<AgentKey> {
        let id = starter_of(self.agent(agent)?, agent.host())?;
        Some(agent.beside(AgentId::new(id)))
    }

    fn starter(&self, agent: &AgentKey) -> Option<Starter> {
        let starter = self.agent(&self.starter_of(agent)?);
        Some(Starter {
            label: name_of(starter),
            state: starter.map(State::of),
        })
    }

    fn hear_track(
        &mut self,
        parent: &ParentKey,
        event: &TrackEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = parent.agent();
        if let TrackEvent::Open(child) = event
            && self.open_in_list(parent, child, window, cx)
        {
            return;
        }
        let Some(daemon) = self.hosts.daemon(agent.host()) else {
            return;
        };
        match event {
            TrackEvent::Background(wish) => {
                daemon.act_on_background_work(agent.id(), wish.clone());
            }
            TrackEvent::OpenStarter => {
                if let Some(starter) = self.starter_of(&agent) {
                    self.open_agent(&starter, window, cx);
                }
            }
            TrackEvent::Open(Child::Agent(key)) if key.host() != agent.host() => {
                self.follow_agent(key.clone(), window, cx);
            }
            TrackEvent::Open(Child::Agent(key)) => {
                let from = own_subject(parent);
                let place = self.opens_in(|beside| beside.subagents);
                self.open_agent_from(key, (place, Some(&from)), window, cx);
            }
            TrackEvent::Open(Child::OfProvider(id)) => {
                let (agent, id) = (agent.id().to_string(), id.clone());
                let subject = Subject::Subagent(SubagentKey { agent, id });
                let place = self.opens_in(|beside| beside.subagents);
                self.go_to_subject_in(place, subject, Some(&own_subject(parent)));
                self.show(window, cx);
            }
            // Its provider can't let go of it.
            TrackEvent::Detach(Child::OfProvider(_)) => {}
            TrackEvent::Detach(Child::Agent(key)) => self.ask_to_detach(key, window, cx),
            TrackEvent::Archive(Child::Agent(key)) => self.ask_to_archive(key, window, cx),
            TrackEvent::Archive(Child::OfProvider(id)) => {
                let answer = daemon.archive_subagents(agent.id(), vec![id.clone()], None);
                cx.spawn_in(window, async move |_, cx| {
                    if let Err(why) = answer.await {
                        // The app may be closing.
                        let _ = cx.update(|_, cx| complain(&why, cx));
                    }
                })
                .detach();
            }
            TrackEvent::ArchiveFinished => self.archive_finished(parent.clone(), window, cx),
            TrackEvent::OpenPage(page) => self.follow_link(page, window, cx),
        }
    }

    /// Goes to an agent, wherever it works.
    pub(crate) fn open_agent(
        &mut self,
        key: &AgentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_agent_from(key, (OpensIn::Main, None), window, cx);
    }

    /// The same from a tab of the open workspace.
    fn open_agent_from(
        &mut self,
        key: &AgentKey,
        (mut place, mut from): (OpensIn, Option<&Subject>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workspace = self.agent(key).and_then(|agent| {
            let id = agent.said.workspace_id.clone().filter(|id| !id.is_empty());
            Some(WorkspaceKey {
                host: key.host().clone(),
                id: id?,
            })
        });
        let elsewhere = workspace.filter(|own| self.selected.as_ref() != Some(own));
        if let Some(workspace) = elsewhere {
            self.visit(workspace, window, cx);
            (place, from) = (OpensIn::Main, None);
        }
        self.go_to_subject_in(place, Subject::Agent(key.id().to_string()), from);
        self.attention.focus();
        self.show(window, cx);
    }

    /// An agent of another host is out of reach.
    pub(crate) fn open_sender(
        &mut self,
        sender: &AgentMessageSender,
        here: &HostId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = sender
            .server_id
            .clone()
            .map_or_else(|| here.clone(), HostId);
        if self.hosts.knows(&host) {
            let agent = OnHost::new(host, AgentId::new(&*sender.id));
            self.open_agent(&agent, window, cx);
        }
    }

    fn ask_to_detach(&self, id: &AgentKey, window: &mut Window, cx: &mut Context<Self>) {
        let answer = doubt(before_detaching(self.agent(id)), "Detach", window, cx);
        let id = id.clone();
        cx.spawn_in(window, async move |screens, cx| {
            if !answer.await {
                return;
            }
            // The app may be closing.
            let detached = screens.update(cx, |screens, _| {
                let (daemon, id) = screens.hosts.daemon_of(&id)?;
                Some(daemon.detach(id))
            });
            let Ok(Some(detached)) = detached else {
                return;
            };
            let detached = detached.await;
            let _ = screens.update_in(cx, |screens, window, cx| match detached {
                Ok(()) => screens.open_agent(&id, window, cx),
                Err(why) => complain(&why, cx),
            });
        })
        .detach();
    }

    fn ask_to_archive(&self, id: &AgentKey, window: &mut Window, cx: &mut Context<Self>) {
        let answer = doubt(before_archiving(self.agent(id)), "Archive", window, cx);
        let wish = ArchiveWish::new(id.id().as_str(), Wanted::Archived);
        let host = id.host().clone();
        cx.spawn_in(window, async move |screens, cx| {
            if !answer.await {
                return;
            }
            // The app may be closing.
            let archived = screens.update(cx, |screens, _| {
                let daemon = screens.hosts.daemon(&host)?;
                Some(daemon.archive(wish))
            });
            let Ok(Some(archived)) = archived else {
                return;
            };
            if let Err(why) = archived.await {
                let _ = cx.update(|_, cx| complain(&why, cx));
            }
        })
        .detach();
    }

    /// Both kinds are gone at once.
    fn archive_finished(&self, parent: ParentKey, window: &Window, cx: &Context<Self>) {
        let Some(daemon) = self.hosts.daemon(parent.host()) else {
            return;
        };
        let (mut agents, mut subagents) = (vec![], vec![]);
        for row in self
            .rows_of(&parent)
            .into_iter()
            .filter(|row| row.is_finished)
        {
            match row.child {
                Child::Agent(key) => agents.push(key),
                Child::OfProvider(id) => subagents.push(id),
            }
        }
        let own = (parent.host().clone(), Vec::<AgentKey>::new());
        let mut by_host = BTreeMap::from([own]);
        for key in agents {
            by_host.entry(key.host().clone()).or_default().push(key);
        }
        let mut archived = vec![];
        for (host, keys) in by_host {
            let Some(daemon) = self.hosts.daemon(&host) else {
                continue;
            };
            let wishes = keys.iter().map(|key| ArchiveWish {
                at_once: true,
                ..ArchiveWish::new(key.id().as_str(), Wanted::Archived)
            });
            let answers = daemon.archive_all(wishes.collect());
            archived.extend(keys.into_iter().zip(answers));
        }
        let own = (!subagents.is_empty()).then(|| {
            let ids = subagents.clone();
            daemon.archive_subagents(parent.agent().id(), ids, parent.id().subagent())
        });
        cx.spawn_in(window, async move |screens, cx| {
            // This request goes out beside those for the agents, not after them.
            let own = cx.spawn(async move |_| match own {
                Some(own) => own.await,
                None => Ok(()),
            });
            let (mut stayed, mut first) = (BTreeSet::new(), None);
            for (key, archived) in archived {
                if let Err(why) = archived.await {
                    stayed.insert(Child::Agent(key));
                    first.get_or_insert(why);
                }
            }
            if let Err(why) = own.await {
                stayed.extend(subagents.into_iter().map(Child::OfProvider));
                first.get_or_insert(why);
            }
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                if let Some(why) = first {
                    complain(&why, cx);
                }
                screens.keep_retry(parent, stayed, window, cx);
            });
        })
        .detach();
    }

    fn keep_retry(
        &mut self,
        parent: ParentKey,
        mut stayed: BTreeSet<Child>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.rows_of(&parent);
        // Those that work again can't be archived with the others. Some may have yet to come back.
        stayed.retain(|child| {
            let mut own = rows.iter().filter(|row| row.child == *child);
            own.all(|row| row.is_finished)
        });
        match Retry::new(stayed, &rows) {
            Some(retry) => self.subagents.retries.insert(parent, retry),
            None => self.subagents.retries.remove(&parent),
        };
        self.show_tracks(window, cx);
    }
}

/// It always says which one it is, also if the user hides that in other places.
fn badge_of(id: &HostId, told: &Told) -> OtherHost {
    let machine = &told.machine;
    let label = Some(&machine.label).filter(|label| !label.is_empty());
    let label = SharedString::from(label.unwrap_or(&id.0).clone());
    let badge = machine.badge.clone().unwrap_or_else(|| HostBadge {
        machine: Icon::Server,
        ink: None,
        name: Some(label.clone()),
    });
    OtherHost {
        id: id.clone(),
        label,
        badge,
    }
}

/// The tab that lists these subagents.
pub(crate) fn own_subject(parent: &ParentKey) -> Subject {
    match parent.id() {
        Parent::Agent(id) => Subject::Agent(id.clone()),
        Parent::Subagent { agent, id } => Subject::Subagent(SubagentKey {
            agent: agent.clone(),
            id: id.clone(),
        }),
    }
}

fn doubt(
    doubt: Doubt,
    yes: &'static str,
    window: &mut Window,
    cx: &mut Context<Screens>,
) -> gpui::Task<bool> {
    question::ask(Question::new(doubt.title, doubt.message, yes), window, cx)
}

fn complain(why: &Failure, cx: &mut gpui::App) {
    toast::show(Toast::error(why.to_string()), cx);
}
