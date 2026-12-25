use std::marker::PhantomData;
use std::rc::Rc;

use crate::round::Older;
use crate::{ArchivedAgent, Before, Found, Known, PastAgent, Place, Source, Workspace};
use crate::{history, workspaces};

/// What a [`Search`](crate::Search) wants to know from a host.
#[derive(Debug, PartialEq, Eq)]
pub enum Wants<H> {
    Workspaces(WorkspaceQuery<H>, Ticket<WorkspacePage<H>>),
    /// All agents that fit, with the one that was active last first.
    History {
        host: H,
        typed: String,
        ticket: Ticket<History<H>>,
    },
    /// Without the agents that others started.
    Agents(AgentQuery<H>, Ticket<AgentPage<H>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceQuery<H> {
    pub host: H,
    pub typed: Option<String>,
    pub with_background: bool,
    pub before: Option<Before>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentQuery<H> {
    pub place: Place<H>,
    pub typed: Option<String>,
    pub with_background: bool,
    /// Where the last page ended.
    pub after: Option<String>,
    pub limit: usize,
}

/// Brings an answer to where it is wanted. It is good for one answer. Without one, the search
/// would wait forever, so give it the reason if there is none. An answer that nobody wants any more
/// does nothing.
#[derive(Debug, PartialEq, Eq)]
pub struct Ticket<A> {
    pub(crate) round: u64,
    pub(crate) source: Source,
    pub(crate) is_older: bool,
    answer: PhantomData<fn() -> A>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspacePage<H> {
    pub workspaces: Vec<Rc<Workspace<H>>>,
    /// Where the next page begins, if there is one.
    pub before: Option<Before>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPage<H> {
    pub agents: Vec<Rc<ArchivedAgent<H>>>,
    /// Where the next page begins, if there is one.
    pub after: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<H> {
    pub host: H,
    pub agents: Vec<PastAgent>,
}

impl<A> Ticket<A> {
    pub(crate) const fn new(round: u64, source: Source, is_older: bool) -> Self {
        Self {
            round,
            source,
            is_older,
            answer: PhantomData,
        }
    }
}

/// The answer to something that a [`Search`](crate::Search) wanted.
pub trait Answer<H>: Sized + sealed::Sealed {
    #[doc(hidden)]
    fn read(self, asked: Asked<'_, H>, known: &impl Known<H>) -> Vec<Found<H>>;
}

/// What an answer belongs to.
#[doc(hidden)]
#[derive(Debug)]
pub struct Asked<'a, H> {
    pub(crate) search: &'a paseo_text_match::Search,
    pub(crate) older: Option<&'a mut Older<H>>,
    pub(crate) is_older: bool,
}

impl<H: Clone + Ord> Answer<H> for WorkspacePage<H> {
    fn read(self, asked: Asked<'_, H>, known: &impl Known<H>) -> Vec<Found<H>> {
        if asked.is_older
            && let Some(older) = asked.older
        {
            older.go_on_before(self.before);
        }
        let found = workspaces::rank(asked.search, self.workspaces, true, known);
        found.into_iter().map(Found::from).collect()
    }
}

impl<H: Clone + Ord> Answer<H> for History<H> {
    fn read(self, asked: Asked<'_, H>, known: &impl Known<H>) -> Vec<Found<H>> {
        let found = history::workspaces(&self.host, self.agents, known);
        let found = workspaces::rank(asked.search, found, true, known);
        found.into_iter().map(Found::from).collect()
    }
}

impl<H: Clone + Ord> Answer<H> for AgentPage<H> {
    fn read(self, asked: Asked<'_, H>, known: &impl Known<H>) -> Vec<Found<H>> {
        if let Some(older) = asked.older {
            older.go_on_after(self.after);
        }
        archived(self.agents, known)
    }
}

/// A page can still have an agent that came back since.
pub fn archived<H>(agents: Vec<Rc<ArchivedAgent<H>>>, known: &impl Known<H>) -> Vec<Found<H>> {
    let agents = agents.into_iter();
    let agents = agents.filter(|agent| !known.has_agent(&agent.place.host, &agent.id));
    agents.map(Found::Agent).collect()
}

mod sealed {
    use super::{AgentPage, History, WorkspacePage};

    pub trait Sealed {}
    impl<H> Sealed for WorkspacePage<H> {}
    impl<H> Sealed for History<H> {}
    impl<H> Sealed for AgentPage<H> {}
}
