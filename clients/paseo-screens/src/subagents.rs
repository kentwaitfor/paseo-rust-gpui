//! What an agent started, above its message box.

use std::collections::{BTreeMap, BTreeSet};

use gpui::prelude::*;
use gpui::{Context, Entity, Task, Window};
use paseo_client::directory::{ArchiveWish, Wanted};
use paseo_client::{Failure, subagents};
use paseo_composer::controls::facts;
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::subagents::{
    Child, Doubt, Parent, Row, before_archiving, before_detaching, name_of, rows, starter_of,
};
use paseo_workspaces::{Elsewhere, Retry, State, Subject, WorkspaceKey};
use paseo_workspaces_view::{Starter, Track, TrackEvent, TrackRow, TrackView};

use crate::screens::Screens;

pub(crate) struct Subagents {
    /// Of the agent whose chat is to see.
    pub(crate) view: Entity<TrackView>,
    of: Option<String>,
    /// Those that providers started.
    shown: subagents::Shown,
    /// By the agents that started those which could not be archived.
    retries: BTreeMap<String, Retry>,
}

impl Subagents {
    pub(crate) fn new(cx: &mut Context<Screens>) -> Self {
        Self {
            view: cx.new(TrackView::new),
            of: None,
            shown: subagents::Shown::default(),
            retries: BTreeMap::new(),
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
        self.show_track(window, cx);
    }

    pub(crate) fn show_track(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agent = self.shown_agent().filter(|_| self.is_here());
        let track = agent.as_deref().map(|agent| self.track(agent));
        let is_another = self.subagents.of != agent;
        self.subagents.of = agent;
        self.subagents.view.update(cx, |view, cx| {
            if is_another {
                view.close(window, cx);
            }
            view.show(track.unwrap_or_default(), window, cx);
        });
    }

    fn rows_of(&self, agent: &str) -> Vec<Row> {
        let Some(host) = self.host() else {
            return vec![];
        };
        let parent = Parent::Agent(agent.into());
        let agents = self.told.directory.agents.iter();
        rows(&parent, &host, agents, &self.subagents.shown)
    }

    fn track(&mut self, agent: &str) -> Track {
        let rows = self.rows_of(agent);
        let retry = self.subagents.retries.get_mut(agent);
        if retry.is_some_and(|retry| !retry.follow(&rows)) {
            self.subagents.retries.remove(agent);
        }
        Track {
            starter: self.starter(agent),
            rows: rows.into_iter().map(|row| self.track_row(row)).collect(),
            detaches: self.told.detaches,
            failed: self.subagents.retries.get(agent).map(Retry::count),
        }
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
        let Some(agent) = self.shown_agent() else {
            return;
        };
        match event {
            TrackEvent::OpenStarter => {
                if let Some(starter) = self.starter_id(&agent) {
                    self.open_agent(&starter, window, cx);
                }
            }
            TrackEvent::Open(Child::Agent(id)) => self.open_agent(id, window, cx),
            // It has no chat to see yet, and can't be detached.
            TrackEvent::Open(Child::OfProvider(_)) | TrackEvent::Detach(Child::OfProvider(_)) => {}
            TrackEvent::Detach(Child::Agent(id)) => self.ask_to_detach(id, window, cx),
            TrackEvent::Archive(Child::Agent(id)) => self.ask_to_archive(id, window, cx),
            TrackEvent::Archive(Child::OfProvider(id)) => {
                let answer = self.daemon.archive_subagents(&agent, vec![id.clone()]);
                cx.spawn_in(window, async move |_, cx| {
                    if let Err(why) = answer.await {
                        // The app may be closing.
                        let _ = cx.update(|_, cx| complain(&why, cx));
                    }
                })
                .detach();
            }
            TrackEvent::ArchiveFinished => self.archive_finished(&agent, window, cx),
            TrackEvent::OpenPage(page) => cx.open_url(page),
        }
    }

    /// Goes to an agent, wherever it works.
    fn open_agent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.agent(id).and_then(|agent| {
            let id = agent.said.workspace_id.clone().filter(|id| !id.is_empty());
            Some(WorkspaceKey {
                host: self.host()?,
                id: id?,
            })
        });
        if let Some(place) = place.filter(|place| self.selected.as_ref() != Some(place)) {
            self.go_to(place, window, cx);
        }
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to(Subject::Agent(id.into()));
        }
        self.show(window, cx);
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
    fn archive_finished(&self, agent: &str, window: &Window, cx: &Context<Self>) {
        let (mut agents, mut subagents) = (vec![], vec![]);
        for row in self
            .rows_of(agent)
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
        let own = (!subagents.is_empty())
            .then(|| self.daemon.archive_subagents(agent, subagents.clone()));
        let agent = agent.to_owned();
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
                screens.keep_retry(&agent, stayed, window, cx);
            });
        })
        .detach();
    }

    fn keep_retry(
        &mut self,
        agent: &str,
        mut stayed: BTreeSet<Child>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.rows_of(agent);
        // Those that work again can't be archived with the others. Some may have yet to come back.
        stayed.retain(|child| {
            let mut own = rows.iter().filter(|row| row.child == *child);
            own.all(|row| row.is_finished)
        });
        match Retry::new(stayed, &rows) {
            Some(retry) => self.subagents.retries.insert(agent.into(), retry),
            None => self.subagents.retries.remove(agent),
        };
        self.show_track(window, cx);
    }
}

fn doubt(
    doubt: Doubt,
    yes: &'static str,
    window: &mut Window,
    cx: &mut Context<Screens>,
) -> Task<bool> {
    question::ask(Question::new(doubt.title, doubt.message, yes), window, cx)
}

fn complain(why: &Failure, cx: &mut gpui::App) {
    toast::show(Toast::error(why.to_string()), cx);
}
