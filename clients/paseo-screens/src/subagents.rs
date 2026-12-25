//! What an agent started, above its message box.

use std::collections::{BTreeMap, BTreeSet};

use gpui::prelude::*;
use gpui::{Context, Entity, Window};
use paseo_chat_view::ChatView;
use paseo_client::Failure;
use paseo_client::background_work;
use paseo_client::chat::Task;
use paseo_client::directory::{ArchiveWish, Wanted};
use paseo_client::subagents::{self, SubagentKey};
use paseo_composer::controls::facts;
use paseo_protocol::AgentMessageSender;
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::subagents::{
    Child, Doubt, Parent, Row, before_archiving, before_detaching, name_of, rows, starter_of,
};
use paseo_workspaces::{Elsewhere, Retry, State, Subject, WorkspaceKey};
use paseo_workspaces_view::{Starter, Track, TrackEvent, TrackRow, TrackView};

use crate::screens::{Clock, Screens};

pub(crate) struct Subagents {
    /// Of the agent or the subagent whose chat is to see.
    pub(crate) view: Entity<TrackView>,
    of: Option<Parent>,
    /// What the agent runs in the background whose chat is to see.
    pub(crate) background: background_work::Shown,
    /// Those that providers started.
    pub(crate) shown: subagents::Shown,
    /// By who started those which could not be archived.
    retries: BTreeMap<Parent, Retry>,
    /// What providers' subagents said, for as long as they have a tab.
    pub(crate) chats: BTreeMap<SubagentKey, Entity<ChatView>>,
    /// What the daemon knows of this.
    pub(crate) viewed: Option<SubagentKey>,
}

impl Subagents {
    pub(crate) fn new(clock: Clock, cx: &mut Context<Screens>) -> Self {
        Self {
            view: cx.new(|cx| TrackView::new(move |cx| clock(cx), cx)),
            background: background_work::Shown::default(),
            of: None,
            shown: subagents::Shown::default(),
            retries: BTreeMap::new(),
            chats: BTreeMap::new(),
            viewed: None,
        }
    }
}

impl Screens {
    /// Takes over what the providers started for the agents that were to see.
    pub fn follow_subagents(
        &mut self,
        shown: subagents::Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subagents.shown = shown;
        // A tab has the name of what it is about.
        if self.open_subagents().next().is_some() {
            self.show(window, cx);
        } else {
            self.show_track(window, cx);
        }
    }

    /// Whose chat is to see.
    fn shown_parent(&self) -> Option<Parent> {
        match self.shown_tab()?.clone() {
            // Above the box, and gone with it.
            Subject::Agent(id) => self.has_box(&id).then_some(Parent::Agent(id)),
            Subject::Subagent(SubagentKey { agent, id }) => Some(Parent::Subagent { agent, id }),
            Subject::Terminal(_) | Subject::Draft(_) | Subject::File(_) => None,
        }
    }

    pub(crate) fn show_track(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let parent = self.shown_parent().filter(|_| self.is_here());
        let track = parent.as_ref().map(|parent| self.track(parent));
        let is_another = self.subagents.of != parent;
        self.subagents.of = parent;
        self.subagents.view.update(cx, |view, cx| {
            if is_another {
                view.close(window, cx);
            }
            view.show(track.unwrap_or_default(), window, cx);
        });
    }

    pub(crate) fn rows_of(&self, parent: &Parent) -> Vec<Row> {
        let Some(host) = self.host() else {
            return vec![];
        };
        let agents = self.told.directory.agents.iter();
        rows(parent, &host, agents, &self.subagents.shown)
    }

    fn track(&mut self, parent: &Parent) -> Track {
        let rows = self.rows_of(parent);
        let retry = self.subagents.retries.get_mut(parent);
        if retry.is_some_and(|retry| !retry.follow(&rows)) {
            self.subagents.retries.remove(parent);
        }
        Track {
            background: match parent {
                Parent::Agent(agent) => self.background(agent),
                Parent::Subagent { .. } => None,
            },
            // A subagent has the way back in place of its message box.
            starter: match parent {
                Parent::Agent(agent) => self.starter(agent),
                Parent::Subagent { .. } => None,
            },
            tasks: match parent {
                Parent::Agent(agent) => self.tasks(agent),
                Parent::Subagent { .. } => vec![],
            },
            rows: rows.into_iter().map(|row| self.track_row(row)).collect(),
            detaches: self.told.detaches,
            failed: self.subagents.retries.get(parent).map(Retry::count),
        }
    }

    fn tasks(&self, agent: &str) -> Vec<Task> {
        let chat = self.loaded.get(agent);
        let open = chat.and_then(|chat| chat.open.as_ref());
        open.map(|open| open.tasks.clone()).unwrap_or_default()
    }

    fn track_row(&self, row: Row) -> TrackRow {
        let agent = match &row.child {
            Child::Agent(id) => self.agent(id),
            Child::OfProvider(_) => None,
        };
        let facts = agent.and_then(|agent| {
            let providers = self.providers.get(&agent.said.cwd);
            facts(&agent.said, providers.map_or(&[], |all| &**all))
        });
        let here = self.workspace();
        let is_elsewhere = here.is_some_and(|here| row.is_elsewhere(&here.id));
        let there = row.workspace.as_deref().filter(|_| is_elsewhere);
        let there = there.and_then(|id| self.told.directory.workspaces.get(id));
        TrackRow {
            facts: facts.or_else(|| row.subtitle.clone()),
            elsewhere: there.map(|there| Elsewhere::new(there, here)),
            row,
        }
    }

    fn starter_id(&self, agent: &str) -> Option<String> {
        starter_of(self.agent(agent)?, &self.host()?).map(Into::into)
    }

    fn starter(&self, agent: &str) -> Option<Starter> {
        let starter = self.agent(&self.starter_id(agent)?);
        Some(Starter {
            label: name_of(starter),
            state: starter.map(State::of),
        })
    }

    pub(crate) fn hear_track(
        &mut self,
        _: &Entity<TrackView>,
        event: &TrackEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = self.shown_parent() else {
            return;
        };
        let agent = parent.agent();
        match event {
            TrackEvent::Background(wish) => self.daemon.act_on_background_work(wish.clone()),
            TrackEvent::OpenStarter => {
                if let Some(starter) = self.starter_id(agent) {
                    self.open_agent(&starter, window, cx);
                }
            }
            TrackEvent::Open(Child::Agent(id)) => self.open_agent(id, window, cx),
            TrackEvent::Open(Child::OfProvider(id)) => {
                let (agent, id) = (agent.to_owned(), id.clone());
                if let Some(tabs) = self.open_tabs() {
                    tabs.go_to(Subject::Subagent(SubagentKey { agent, id }));
                }
                self.show(window, cx);
            }
            // Its provider can't let go of it.
            TrackEvent::Detach(Child::OfProvider(_)) => {}
            TrackEvent::Detach(Child::Agent(id)) => self.ask_to_detach(id, window, cx),
            TrackEvent::Archive(Child::Agent(id)) => self.ask_to_archive(id, window, cx),
            TrackEvent::Archive(Child::OfProvider(id)) => {
                let answer = self.daemon.archive_subagents(agent, vec![id.clone()], None);
                cx.spawn_in(window, async move |_, cx| {
                    if let Err(why) = answer.await {
                        // The app may be closing.
                        let _ = cx.update(|_, cx| complain(&why, cx));
                    }
                })
                .detach();
            }
            TrackEvent::ArchiveFinished => self.archive_finished(parent, window, cx),
            TrackEvent::OpenPage(page) => cx.open_url(page),
        }
    }

    /// Goes to an agent, wherever it works.
    pub(crate) fn open_agent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.agent(id).and_then(|agent| {
            let id = agent.said.workspace_id.clone().filter(|id| !id.is_empty());
            Some(WorkspaceKey {
                host: self.host()?,
                id: id?,
            })
        });
        if let Some(place) = place.filter(|place| self.selected.as_ref() != Some(place)) {
            self.visit(place, window, cx);
        }
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to(Subject::Agent(id.into()));
        }
        self.attention.focus();
        self.show(window, cx);
    }

    /// An agent of another host is out of reach.
    pub(crate) fn open_sender(
        &mut self,
        sender: &AgentMessageSender,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = sender.server_id.as_ref();
        if host.is_none_or(|host| self.told.host.as_ref() == Some(host)) {
            self.open_agent(&sender.id, window, cx);
        }
    }

    fn ask_to_detach(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let answer = doubt(before_detaching(self.agent(id)), "Detach", window, cx);
        let id = id.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            if !answer.await {
                return;
            }
            // The app may be closing.
            let Ok(detached) = screens.update(cx, |screens, _| screens.daemon.detach(&id)) else {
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

    fn ask_to_archive(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let answer = doubt(before_archiving(self.agent(id)), "Archive", window, cx);
        let wish = ArchiveWish::new(id, Wanted::Archived);
        cx.spawn_in(window, async move |screens, cx| {
            if !answer.await {
                return;
            }
            // The app may be closing.
            let Ok(archived) = screens.update(cx, |screens, _| screens.daemon.archive(wish)) else {
                return;
            };
            if let Err(why) = archived.await {
                let _ = cx.update(|_, cx| complain(&why, cx));
            }
        })
        .detach();
    }

    /// Both kinds are gone at once.
    fn archive_finished(&self, parent: Parent, window: &Window, cx: &Context<Self>) {
        let (mut agents, mut subagents) = (vec![], vec![]);
        for row in self
            .rows_of(&parent)
            .into_iter()
            .filter(|row| row.is_finished)
        {
            match row.child {
                Child::Agent(id) => agents.push(id),
                Child::OfProvider(id) => subagents.push(id),
            }
        }
        let wishes = agents.iter().map(|id| ArchiveWish {
            at_once: true,
            ..ArchiveWish::new(id, Wanted::Archived)
        });
        let archived = self.daemon.archive_all(wishes.collect());
        let own = (!subagents.is_empty()).then(|| {
            let ids = subagents.clone();
            self.daemon
                .archive_subagents(parent.agent(), ids, parent.subagent())
        });
        cx.spawn_in(window, async move |screens, cx| {
            // This request goes out beside those for the agents, not after them.
            let own = cx.spawn(async move |_| match own {
                Some(own) => own.await,
                None => Ok(()),
            });
            let (mut stayed, mut first) = (BTreeSet::new(), None);
            for (id, archived) in agents.into_iter().zip(archived) {
                if let Err(why) = archived.await {
                    stayed.insert(Child::Agent(id));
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
        parent: Parent,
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
        self.show_track(window, cx);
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
