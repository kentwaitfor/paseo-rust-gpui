use std::cmp::Ordering;
use std::rc::Rc;

use paseo_text_match::{Closeness, Leniency, Text};

use crate::{Known, Latest, Place};

/// So many a host tells at most, and as many again of those in the background.
const LATEST: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace<H> {
    pub place: Place<H>,
    pub name: String,
    pub project: Option<String>,
    /// How the host calls the project.
    pub project_id: Option<String>,
    pub branch: Option<String>,
    /// In milliseconds since 1970.
    pub archived_at: i64,
    /// The one that was used last comes first.
    pub agents: Vec<Rc<Agent>>,
}

/// An agent that was in an archived workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub title: Option<String>,
    pub provider: String,
}

/// One of the workspaces that a host archived last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestWorkspace<H> {
    pub workspace: Rc<Workspace<H>>,
    /// Not started by the user.
    pub background: bool,
    pub before: Before,
}

/// Asks a host for what it archived before a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Before {
    /// As the host wrote it.
    pub archived_at: String,
    pub workspace: String,
}

/// The workspaces that were archived last, as of one moment. None joins them, so that a list of
/// them never grows under the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview<H>(Vec<Rc<Workspace<H>>>);

pub fn latest_first<H: Ord>(left: &Workspace<H>, right: &Workspace<H>) -> Ordering {
    let latest_first = right.archived_at.cmp(&left.archived_at);
    // The original compares the names of the places as a person sorts them. They are made of small
    // letters and digits.
    latest_first.then_with(|| left.place.cmp(&right.place))
}

/// How well a workspace fits, and the agent that it was found by.
struct Match {
    closeness: Closeness,
    through: Option<Rc<Agent>>,
}

fn find<H>(search: &paseo_text_match::Search, workspace: &Workspace<H>) -> Option<Match> {
    let or_nothing = |text: &Option<String>| Text::new(text.as_deref().unwrap_or_default());
    let mut texts = vec![
        Text::new(&workspace.name),
        or_nothing(&workspace.project),
        or_nothing(&workspace.branch),
    ];
    if let Some(closeness) = search.closeness(&texts, Leniency::ALL) {
        return Some(Match {
            closeness,
            through: None,
        });
    }
    let found = workspace.agents.iter().filter_map(|agent| {
        texts.push(or_nothing(&agent.title));
        let closeness = search.closeness(&texts, Leniency::ALL);
        texts.pop();
        Some((closeness?, agent))
    });
    let (closeness, agent) = found.min_by_key(|(closeness, _)| *closeness)?;
    Some(Match {
        closeness,
        through: Some(agent.clone()),
    })
}

pub fn fits<H>(search: &paseo_text_match::Search, workspace: &Workspace<H>) -> bool {
    find(search, workspace).is_some()
}

/// A workspace, and the agent that it was found by.
pub type Hit<H> = (Rc<Workspace<H>>, Option<Rc<Agent>>);

/// What fits best comes first, and then what was archived last. A host may know more about a
/// workspace than it tells, so what it found stays even if nothing here fits.
pub fn rank<H: Ord>(
    search: &paseo_text_match::Search,
    workspaces: impl IntoIterator<Item = Rc<Workspace<H>>>,
    from_host: bool,
    known: &impl Known<H>,
) -> Vec<Hit<H>> {
    let archived = workspaces
        .into_iter()
        .filter(|workspace| !known.has_workspace(&workspace.place));
    let mut ranked: Vec<_> = archived
        .filter_map(|workspace| {
            if search.is_empty() {
                return Some((None, workspace, None));
            }
            match find(search, &workspace) {
                Some(found) => Some((Some(found.closeness), workspace, found.through)),
                None => from_host.then_some((None, workspace, None)),
            }
        })
        .collect();
    ranked.sort_by(|(left, a, _), (right, b, _)| {
        let closest_first = match (left, right) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(left), Some(right)) => left.cmp(right),
        };
        closest_first.then_with(|| latest_first(a, b))
    });
    let hits = ranked.into_iter();
    hits.map(|(_, workspace, through)| (workspace, through))
        .collect()
}

/// Where the archive of a host goes on after what it told: after the last one of a kind of which it
/// told as many as it can, whichever comes first. `None` if it has no more.
pub fn after<H>(latest: &Latest<LatestWorkspace<H>>, with_background: bool) -> Option<Before> {
    let kinds: &[bool] = if with_background {
        &[false, true]
    } else {
        &[false]
    };
    let ends = kinds.iter().filter_map(|kind| {
        let rows = latest.rows.iter().enumerate();
        let of_kind = rows.filter(|(_, row)| row.background == *kind);
        let places: Vec<_> = of_kind.map(|(at, _)| at).collect();
        places.last().copied().filter(|_| places.len() >= LATEST)
    });
    Some(latest.rows[ends.min()?].before.clone())
}

impl<H: Ord> Preview<H> {
    pub fn new(known: &impl Known<H>, with_background: bool) -> Self {
        let hosts = known.hosts().into_iter();
        let hosts = hosts.filter(|host| host.tells_workspaces());
        let mut taken = vec![];
        for latest in hosts.filter_map(|host| known.latest_workspaces(&host.id)) {
            let rows = latest.rows.iter();
            let rows = rows.filter(|row| with_background || !row.background);
            taken.extend(rows.map(|row| row.workspace.clone()));
        }
        taken.sort_by(|a, b| latest_first(a, b));
        Self(taken)
    }

    /// Without those that came back since. The next older ones take their places.
    pub fn rows(&self, known: &impl Known<H>) -> impl Iterator<Item = &Rc<Workspace<H>>> {
        let rows = self.0.iter();
        rows.filter(|workspace| !known.has_workspace(&workspace.place))
    }
}
