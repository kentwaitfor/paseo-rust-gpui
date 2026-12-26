//! What the user chose for the list.

use std::collections::{BTreeMap, BTreeSet};

use crate::filter::{Filter, Labelled};
use crate::key::{HostId, ProjectKey, WorkspaceKey};
use crate::list::GroupKey;
use crate::project::Project;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Grouping {
    #[default]
    Project,
    State,
    None,
}

impl Grouping {
    pub const ALL: [Self; 3] = [Self::Project, Self::State, Self::None];

    /// As the original writes it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::State => "status",
            Self::None => "none",
        }
    }
}

/// Not every grouping has every order. Without it, a grouping takes [`Sort::Created`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    /// As the user dragged them. Only inside projects.
    Manual,
    #[default]
    Created,
    LastPrompt,
    /// By how they are, and then by when that changed. Only without groups, as the next one.
    State,
    StateChange,
}

impl Sort {
    pub const ALL: [Self; 5] = [
        Self::Manual,
        Self::Created,
        Self::LastPrompt,
        Self::State,
        Self::StateChange,
    ];

    /// As the original writes it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Created => "created",
            Self::LastPrompt => "lastPrompt",
            Self::State => "status",
            Self::StateChange => "statusChange",
        }
    }

    /// What the user can choose from. States always have the same order inside.
    pub const fn offered(grouping: Grouping) -> &'static [Self] {
        match grouping {
            Grouping::Project => &[Self::Manual, Self::Created, Self::LastPrompt],
            Grouping::State => &[],
            Grouping::None => &[
                Self::Created,
                Self::LastPrompt,
                Self::State,
                Self::StateChange,
            ],
        }
    }

    /// Whether the daemons have to tell when a workspace was made and last used.
    pub const fn needs_times(self) -> bool {
        matches!(self, Self::Created | Self::LastPrompt)
    }
}

/// A part of the list that opens and closes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fold {
    Pinned,
    Workspaces,
    Group(GroupKey),
}

/// What the user put where.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Order {
    pub projects: Vec<ProjectKey>,
    pub pinned: Vec<WorkspaceKey>,
    pub workspaces: BTreeMap<ProjectKey, Vec<WorkspaceKey>>,
}

/// One thing that the user chooses for the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arrange {
    Group(Grouping),
    Sort(Sort),
    /// Shows what works in the background, or no longer.
    Background,
    /// Wants to see this daemon too, or no longer.
    Host(HostId),
    AllHosts,
    /// Wants to see this project too, or no longer.
    Project(ProjectKey),
    AllProjects,
    Label(Labelled),
    AnyLabel,
    /// Nothing is hidden any more because of its project or labels. The daemons stay as they are.
    Unfiltered,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arrangement {
    grouping: Grouping,
    pub sort: Sort,
    /// Whether workspaces that work in the background are in the list.
    pub shows_background: bool,
    pub filter: Filter,
    pub order: Order,
    pub folded: BTreeSet<Fold>,
    /// Where all rows are to see, and not only the first. Nobody stores this.
    whole: BTreeSet<Fold>,
}

impl Arrangement {
    pub fn grouping(&self) -> Grouping {
        self.grouping
    }

    pub fn group_by(&mut self, grouping: Grouping) {
        let has_projects = |grouping| grouping == Grouping::Project;
        if has_projects(self.grouping) != has_projects(grouping) {
            self.whole.clear();
        }
        self.grouping = grouping;
    }

    pub fn apply(&mut self, choice: &Arrange) {
        match choice {
            Arrange::Group(grouping) => self.group_by(*grouping),
            Arrange::Sort(sort) => self.sort = *sort,
            Arrange::Background => self.shows_background = !self.shows_background,
            Arrange::Host(host) => self.filter.toggle_host(host),
            Arrange::AllHosts => self.filter.hosts.clear(),
            Arrange::Project(project) => self.filter.toggle_project(project),
            Arrange::AllProjects => self.filter.projects.clear(),
            Arrange::Label(label) => self.filter.toggle_label(label),
            Arrange::AnyLabel => self.filter.labels.clear(),
            Arrange::Unfiltered => self.filter.clear(),
        }
    }

    /// Opens what is closed, and closes what is open.
    pub fn toggle(&mut self, fold: Fold) {
        toggle(&mut self.folded, fold);
    }

    /// "Show more" and "Show less".
    pub fn toggle_whole(&mut self, fold: Fold) {
        toggle(&mut self.whole, fold);
    }

    pub(crate) fn is_folded(&self, fold: &Fold) -> bool {
        self.folded.contains(fold)
    }

    pub(crate) fn is_whole(&self, fold: &Fold) -> bool {
        self.whole.contains(fold)
    }

    /// The order that the user sees as chosen, if there is a choice.
    pub fn shown_sort(&self) -> Option<Sort> {
        let offered = Sort::offered(self.grouping);
        let own = offered.iter().find(|sort| **sort == self.sort).copied();
        (!offered.is_empty()).then(|| own.unwrap_or_default())
    }

    /// The order inside projects, as far as the daemons can tell the times for it.
    pub(crate) fn project_sort(&self, has_times: bool) -> Option<Sort> {
        let sort = match self.sort {
            Sort::Manual | Sort::LastPrompt => self.sort,
            Sort::Created | Sort::State | Sort::StateChange => Sort::Created,
        };
        let fits = self.grouping == Grouping::Project && (has_times || sort == Sort::Manual);
        fits.then_some(sort)
    }

    /// Whether the user can move the workspaces inside a project.
    pub(crate) fn moves_workspaces(&self) -> bool {
        self.grouping == Grouping::Project && self.sort == Sort::Manual
    }

    /// The order without groups, in the same way.
    pub(crate) fn flat_sort(&self, has_times: bool) -> Option<Sort> {
        match self.sort {
            Sort::State | Sort::StateChange => Some(self.sort),
            Sort::LastPrompt => has_times.then_some(Sort::LastPrompt),
            Sort::Manual | Sort::Created => has_times.then_some(Sort::Created),
        }
    }

    /// New projects go to the end, and stay there. New workspaces go to the start of a project.
    pub(crate) fn take_in(&mut self, projects: &[Project], sort: Option<Sort>) {
        let known: BTreeSet<_> = self.order.projects.iter().cloned().collect();
        let new = projects.iter().map(|project| &project.key);
        let new = new.filter(|key| !known.contains(key)).cloned();
        self.order.projects.extend(new);
        if sort != Some(Sort::Manual) {
            return;
        }
        for project in projects {
            let own = self.order.workspaces.get(&project.key);
            let known: BTreeSet<_> = own.into_iter().flatten().collect();
            let all = project.workspaces.iter().map(|workspace| &workspace.key);
            let new: Vec<_> = all.filter(|key| !known.contains(key)).cloned().collect();
            if !new.is_empty() {
                let own = self.order.workspaces.entry(project.key.clone());
                own.or_default().splice(..0, new);
            }
        }
    }
}

fn toggle(folds: &mut BTreeSet<Fold>, fold: Fold) {
    if !folds.remove(&fold) {
        folds.insert(fold);
    }
}

/// Puts the items into this order. Those that it does not name keep their places.
pub(crate) fn reorder<T: Clone, K: Ord>(items: &mut [T], order: &[K], key: impl Fn(&T) -> &K) {
    let ranks: BTreeMap<&K, usize> = {
        let places = order.iter().enumerate().rev();
        places.map(|(place, key)| (key, place)).collect()
    };
    let rank = |item: &T| ranks.get(key(item)).copied();
    let mut named: Vec<T> = items
        .iter()
        .filter(|item| rank(item).is_some())
        .cloned()
        .collect();
    named.sort_by_key(|item| rank(item));
    let places = items.iter_mut().filter(|item| rank(item).is_some());
    for (place, item) in places.zip(named) {
        *place = item;
    }
}
