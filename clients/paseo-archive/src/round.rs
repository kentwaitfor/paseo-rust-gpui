use std::collections::VecDeque;

use crate::wants::archived;
use crate::{
    AgentQuery, Before, Found, Known, Lists, Scope, Source, Ticket, Wants, WorkspaceQuery, agents,
    workspaces,
};

/// So many a host sends at most.
const MOST: usize = 200;
/// One page of what is older than what a host told.
const PAGE: usize = 50;

/// What one source does for what was typed.
#[derive(Debug)]
pub struct Run<H> {
    /// To ask when the round starts.
    pub wants: Vec<Wants<H>>,
    /// How many answers are still to come.
    pub waits_for: usize,
    /// What came before it was the turn of this source.
    pub held: Vec<Vec<Found<H>>>,
    /// Why the first host that failed did.
    pub failed: Option<String>,
    /// All that it was asked has come.
    pub has_ended: bool,
    pub older: Option<Older<H>>,
    pub older_failed: Option<u64>,
}

/// Goes on where the last page ended, also after a failure.
#[derive(Debug)]
pub struct Older<H> {
    at: At<H>,
    pub has_ended: bool,
}

#[derive(Debug)]
enum At<H> {
    Workspaces {
        with_background: bool,
        /// The hosts that have more, one after the other.
        hosts: VecDeque<(H, Before)>,
    },
    Agents(Pages<H>),
}

#[derive(Debug)]
struct Pages<H> {
    /// Asks for the first page.
    query: AgentQuery<H>,
    next: Next,
}

#[derive(Debug)]
enum Next {
    First,
    After(String),
    Nothing,
    /// The first page came with what was typed, and failed. The original never asks for it again.
    Broken(String),
}

impl<H> Run<H> {
    fn new(held: Vec<Vec<Found<H>>>, wants: Vec<Wants<H>>, older: Option<At<H>>) -> Self {
        Self {
            waits_for: wants.len(),
            has_ended: held.is_empty() && wants.is_empty(),
            held,
            wants,
            failed: None,
            older: older.map(|at| Older {
                at,
                has_ended: false,
            }),
            older_failed: None,
        }
    }

    const fn nothing() -> Self {
        Self {
            wants: vec![],
            waits_for: 0,
            held: vec![],
            failed: None,
            has_ended: true,
            older: None,
            older_failed: None,
        }
    }
}

/// What a source has at once, and what else it does.
pub struct Start<H> {
    pub now: Vec<Found<H>>,
    pub run: Run<H>,
}

/// What a page of older ones needs.
pub enum Page<H> {
    Asks(Wants<H>),
    Fails(String),
    Nothing,
}

impl<H: Clone + Ord> Start<H> {
    pub fn agents(
        round: u64,
        typed: &paseo_text_match::Search,
        words: &str,
        scope: &Scope<H>,
        known: &impl Known<H>,
    ) -> Self {
        let nothing = || Self {
            now: vec![],
            run: Run::nothing(),
        };
        let Some(place) = &scope.agents_of else {
            return nothing();
        };
        let mut hosts = known.hosts().into_iter();
        let Some(host) = hosts.find(|host| host.id == place.host) else {
            return nothing();
        };
        let latest = host.tells_latest.then(|| known.latest_agents(place));
        let latest = latest.flatten();
        if latest.is_none() && !host.lists_agents {
            return nothing();
        }
        let told = latest.as_ref().map_or(0, |latest| latest.rows.len());
        let has_latest = latest.is_some();
        let has_all = latest.as_ref().is_some_and(|latest| latest.is_all);
        let now = latest.map(|latest| archived(agents::rank(typed, &latest.rows), known));
        let pages = |limit| {
            At::Agents(Pages {
                query: AgentQuery {
                    place: place.clone(),
                    typed: (!words.is_empty()).then(|| words.to_owned()),
                    with_background: known.is_in_background(place),
                    after: None,
                    limit,
                },
                next: Next::First,
            })
        };
        if has_latest && typed.is_empty() {
            // Nothing is searched, so they come after what is before them in the list. The first
            // page has these again, which are not shown twice.
            let older = (!has_all).then(|| pages(told + PAGE));
            return Self {
                now: vec![],
                run: Run::new(vec![now.unwrap_or_default()], vec![], older),
            };
        }
        let now = now.unwrap_or_default();
        if has_all {
            let run = Run::nothing();
            return Self { now, run };
        }
        let At::Agents(pages) = pages(PAGE) else {
            return nothing();
        };
        let ticket = Ticket::new(round, Source::Agents, false);
        let wants = vec![Wants::Agents(pages.query.clone(), ticket)];
        let run = Run::new(vec![], wants, Some(At::Agents(pages)));
        Self { now, run }
    }

    pub fn workspaces(
        round: u64,
        typed: &paseo_text_match::Search,
        words: &str,
        scope: &Scope<H>,
        known: &impl Known<H>,
    ) -> Self {
        let is_typed = !typed.is_empty();
        let with_background = scope.with_background;
        let mut told = vec![];
        let mut wants = vec![];
        let mut history = vec![];
        let mut older = VecDeque::new();
        for host in known.hosts() {
            let query = WorkspaceQuery {
                host: host.id.clone(),
                typed: is_typed.then(|| words.to_owned()),
                with_background: is_typed || with_background,
                before: None,
                limit: MOST,
            };
            let ticket = Ticket::new(round, Source::Workspaces, false);
            match host.workspaces {
                Lists::Workspaces => {}
                Lists::History if is_typed => {
                    history.push(Wants::History {
                        host: host.id,
                        typed: words.to_owned(),
                        ticket: Ticket::new(round, Source::Workspaces, false),
                    });
                    continue;
                }
                Lists::History | Lists::Nothing => continue,
            }
            let latest = host.tells_latest.then(|| known.latest_workspaces(&host.id));
            let Some(latest) = latest.flatten() else {
                wants.push(Wants::Workspaces(query, ticket));
                continue;
            };
            if !latest.is_all && is_typed {
                wants.push(Wants::Workspaces(query, ticket));
            } else if !latest.is_all
                && let Some(before) = workspaces::after(&latest, with_background)
            {
                older.push_back((host.id, before));
            }
            let rows = latest.rows.iter();
            let rows = rows.filter(|row| with_background || !row.background);
            told.extend(rows.map(|row| row.workspace.clone()));
        }
        wants.extend(history);
        let found = workspaces::rank(typed, told, !is_typed, known);
        let found: Vec<_> = found.into_iter().map(Found::from).collect();
        // As above.
        let (now, held) = match (is_typed, found.is_empty()) {
            (true, _) => (found, vec![]),
            (false, true) => (vec![], vec![]),
            (false, false) => (vec![], vec![found]),
        };
        let older = (!older.is_empty()).then_some(At::Workspaces {
            with_background,
            hosts: older,
        });
        Self {
            now,
            run: Run::new(held, wants, older),
        }
    }
}

impl<H: Clone> Older<H> {
    pub fn next(&self, round: u64) -> Page<H> {
        match &self.at {
            At::Workspaces {
                with_background,
                hosts,
            } => {
                let Some((host, before)) = hosts.front() else {
                    return Page::Nothing;
                };
                let query = WorkspaceQuery {
                    host: host.clone(),
                    typed: None,
                    with_background: *with_background,
                    before: Some(before.clone()),
                    limit: PAGE,
                };
                let ticket = Ticket::new(round, Source::Workspaces, true);
                Page::Asks(Wants::Workspaces(query, ticket))
            }
            At::Agents(pages) => {
                let ticket = Ticket::new(round, Source::Agents, true);
                let query = pages.query.clone();
                Page::Asks(match &pages.next {
                    Next::First => Wants::Agents(query, ticket),
                    Next::After(after) => {
                        let query = AgentQuery {
                            after: Some(after.clone()),
                            limit: PAGE,
                            ..query
                        };
                        Wants::Agents(query, ticket)
                    }
                    Next::Nothing => return Page::Nothing,
                    Next::Broken(reason) => return Page::Fails(reason.clone()),
                })
            }
        }
    }
}

impl<H> Older<H> {
    pub fn go_on_before(&mut self, before: Option<Before>) {
        if let At::Workspaces { hosts, .. } = &mut self.at
            && let Some((host, _)) = hosts.pop_front()
            && let Some(before) = before
        {
            hosts.push_front((host, before));
        }
    }

    pub fn go_on_after(&mut self, after: Option<String>) {
        if let At::Agents(pages) = &mut self.at {
            pages.next = after.map_or(Next::Nothing, Next::After);
        }
    }

    pub fn break_off(&mut self, reason: &str) {
        if let At::Agents(pages) = &mut self.at {
            pages.next = Next::Broken(reason.to_owned());
        }
    }
}
