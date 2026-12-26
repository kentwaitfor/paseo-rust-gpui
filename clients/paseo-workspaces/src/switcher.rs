//! Switching between the workspaces that were open last, as with Ctrl+Tab.
//!
//! While the user holds the key, each further press goes on to the next workspace, and letting go
//! opens it. Who lets go soon never sees the list. It can also stay open without a key, until one is
//! chosen.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use paseo_client::chat::Time;

use crate::collation::by_text;
use crate::key::WorkspaceKey;
use crate::project::{Everything, Host};
use crate::recent::Recent;
use crate::workspace::Workspace;

const MOST: usize = 5;

/// How long the key is held before the list is shown.
pub const DELAY: Duration = Duration::from_millis(110);

/// A workspace that one can switch to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub workspace: Arc<Workspace>,
    pub title: String,
    /// Without the name that the user gave it. Paseo shows it so only here.
    pub project: Option<String>,
    /// When something happened in it.
    pub used: Option<Time>,
}

impl Candidate {
    fn new(workspace: Arc<Workspace>, project: Option<String>) -> Self {
        let own = workspace.title.as_ref().filter(|title| !title.is_empty());
        let title = own.unwrap_or(&workspace.name).clone();
        let used = workspace.entered.or(workspace.last_prompt);
        Self {
            title,
            project,
            used: used.or(workspace.created),
            workspace,
        }
    }
}

const fn is_offered(workspace: &Workspace) -> bool {
    !workspace.is_background && !workspace.is_archiving
}

/// Those that the user can switch to: the current one, then those that were open last, and then
/// those where something happened last.
pub fn candidates(
    hosts: &[Host<'_>],
    recent: &Recent,
    current: Option<&WorkspaceKey>,
) -> Vec<Candidate> {
    let told = hosts
        .iter()
        .filter_map(|host| Some((host.id, host.told.as_ref()?)));
    let told =
        told.flat_map(|(host, told)| told.workspaces.iter().map(move |own| (host, &*own.id)));
    let places: BTreeMap<_, _> = told.enumerate().map(|(place, own)| (own, place)).collect();
    let place = |own: &Workspace| places.get(&(&own.key.host, &*own.key.id)).copied();
    let Everything {
        mut projects,
        mut loose,
    } = Everything::of(hosts, None);
    // Where nothing else decides, they stay in the order of the projects and then of the daemons.
    projects.sort_by(|a, b| {
        by_text(&a.first_name, &b.first_name).then_with(|| by_text(&a.key.0, &b.key.0))
    });
    for project in &mut projects {
        project.workspaces.sort_by(|a, b| {
            by_text(&a.key.host.0, &b.key.host.0).then_with(|| place(a).cmp(&place(b)))
        });
    }
    loose.sort_by_key(|own| place(own));
    let in_projects = projects.into_iter().flat_map(|project| {
        let own = project.workspaces.into_iter();
        own.map(move |workspace| (workspace, Some(project.first_name.clone())))
    });
    let all = in_projects.chain(loose.into_iter().map(|workspace| (workspace, None)));
    let all = all.filter(|(workspace, _)| is_offered(workspace));
    let mut others: Vec<_> = all
        .map(|(workspace, project)| Candidate::new(workspace, project))
        .collect();

    let mut own = vec![];
    for key in current.into_iter().chain(recent.iter()) {
        let place = others.iter().position(|other| other.workspace.key == *key);
        if let Some(place) = place {
            own.push(others.remove(place));
        }
    }
    others.sort_by(|a, b| {
        let by_time = Reverse(a.used).cmp(&Reverse(b.used));
        by_time.then_with(|| by_text(&a.title, &b.title))
    });
    own.extend(others);
    own.truncate(MOST);
    own
}

/// Whether the user can still switch to it. It can have gone while the list was open.
pub fn can_switch_to(hosts: &[Host<'_>], key: &WorkspaceKey) -> bool {
    let host = hosts.iter().find(|host| *host.id == key.host);
    let told = host.and_then(|host| host.told.as_ref());
    let mut all = told.into_iter().flat_map(|told| &told.workspaces);
    let own = all.find(|said| said.id.trim() == key.id.trim());
    own.is_some_and(|said| {
        said.background != Some(true) && said.archiving_at.clone().flatten().is_none()
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
}

/// What it stays open for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stays {
    /// The user holds a key and opens a workspace by letting go.
    WhileHeld,
    UntilChosen,
}

/// What the user switches between at the moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    /// They stay the same, also if there are others by now.
    pub candidates: Vec<Candidate>,
    pub selected: usize,
    pub stays: Stays,
    /// False at first while a key is held.
    pub is_shown: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Switcher(Option<Open>);

impl Switcher {
    pub const fn open(&self) -> Option<&Open> {
        self.0.as_ref()
    }

    /// Its keys were pressed: it opens, or goes on if it is open. False if there is nothing to
    /// switch to. One that stays while a key is held has to be shown after [`DELAY`].
    pub fn cycle(
        &mut self,
        direction: Direction,
        stays: Stays,
        current: Option<&WorkspaceKey>,
        candidates: impl FnOnce() -> Vec<Candidate>,
    ) -> bool {
        if self.0.is_some() {
            self.step(direction);
            return true;
        }
        let candidates = candidates();
        let is_current = |own: &Candidate| Some(&own.workspace.key) == current;
        match &*candidates {
            [] => return false,
            [only] if is_current(only) => return false,
            _ => {}
        }
        self.0 = Some(Open {
            selected: first_selected(&candidates, direction, current),
            candidates,
            stays,
            is_shown: stays == Stays::UntilChosen,
        });
        true
    }

    /// Shows the list until something is chosen, also an empty one.
    pub fn show_until_chosen(
        &mut self,
        current: Option<&WorkspaceKey>,
        candidates: Vec<Candidate>,
    ) {
        self.0 = Some(Open {
            selected: first_selected(&candidates, Direction::Next, current),
            candidates,
            stays: Stays::UntilChosen,
            is_shown: true,
        });
    }

    /// The key has been held long enough.
    pub const fn show(&mut self) {
        if let Some(open) = &mut self.0 {
            open.is_shown = true;
        }
    }

    pub fn step(&mut self, direction: Direction) {
        let Some(open) = &mut self.0 else { return };
        let count = open.candidates.len();
        if count == 0 {
            return;
        }
        let step = match direction {
            Direction::Next => 1,
            Direction::Previous => count - 1,
        };
        open.selected = (open.selected + step) % count;
        open.is_shown = true;
    }

    /// The key came up. Returns the workspace to open.
    pub fn let_go(&mut self) -> Option<WorkspaceKey> {
        match self.0.as_ref()?.stays {
            Stays::WhileHeld => self.choose_selected(),
            Stays::UntilChosen => None,
        }
    }

    /// Closes it. Returns the workspace to open.
    pub fn choose_selected(&mut self) -> Option<WorkspaceKey> {
        let open = self.0.take()?;
        let chosen = open.candidates.get(open.selected)?;
        Some(chosen.workspace.key.clone())
    }

    /// Like [`Self::choose_selected`]. It stays open if there is none at this place.
    pub fn choose(&mut self, place: usize) -> Option<WorkspaceKey> {
        let chosen = self.0.as_ref()?.candidates.get(place)?;
        let key = chosen.workspace.key.clone();
        self.0 = None;
        Some(key)
    }

    /// The user wants none of them, or went to another program.
    pub fn cancel(&mut self) {
        self.0 = None;
    }
}

/// Pressing the keys once goes to the workspace that was open before the current one.
fn first_selected(
    candidates: &[Candidate],
    direction: Direction,
    current: Option<&WorkspaceKey>,
) -> usize {
    match (candidates, direction) {
        ([] | [_], _) => 0,
        ([first, ..], Direction::Next) => (Some(&first.workspace.key) == current).into(),
        (all, Direction::Previous) => all.len() - 1,
    }
}
