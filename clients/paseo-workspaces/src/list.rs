//! What there is to see, from top to bottom.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::arrangement::{Arrangement, Fold, Grouping, Sort, reorder};
use crate::collation::{by_name, by_text};
use crate::filter::Filter;
use crate::key::{HostId, ProjectHome, ProjectKey, WorkspaceKey};
use crate::project::{Everything, Host, Project, by_key, by_time};
use crate::state::State;
use crate::workspace::Workspace;

const PINNED_LIMIT: usize = 20;
const LIMIT: usize = 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// `None` if nothing is pinned.
    pub pinned: Option<Pinned>,
    pub workspaces: Section,
    pub choices: Choices,
    /// Nothing is there yet, and not even a header is to see. That is so only without a filter for
    /// daemons.
    pub is_starting: bool,
    /// What is to see is on several daemons.
    pub tells_hosts: bool,
}

/// What the user can choose for the list, beside what is in the arrangement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    /// All daemons with their names, also those that the user does not want to see.
    pub hosts: Vec<(HostId, String)>,
    /// All projects with their names, also those that the user does not want to see.
    pub projects: Vec<(ProjectKey, String)>,
    /// What of the filter fits something now.
    pub filter: Filter,
    /// Whether all daemons can tell the times that some orders need.
    pub has_times: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinned {
    pub is_folded: bool,
    pub rows: Rows,
}

/// Everything that is not pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub is_folded: bool,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// The section is closed. The selected row stays.
    Folded(Rows),
    Empty(Empty),
    Groups(Vec<Group>),
}

/// Why there is nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Empty {
    Loading,
    NoProjects,
    /// There are some, but the user does not want to see them.
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GroupKey {
    NoProject,
    Project(ProjectKey),
    State(State),
    /// The only one, without a header, so it does not close.
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub key: GroupKey,
    pub title: Option<String>,
    pub is_folded: bool,
    /// For a closed project, how its workspaces are.
    pub state: Option<State>,
    /// Whether it can get a new workspace.
    pub can_add: bool,
    /// For a project, where it is.
    pub homes: Vec<ProjectHome>,
    /// For a project, its folder if this machine can show it.
    pub near_folder: Option<String>,
    /// For a project, whether a daemon is about to remove it.
    pub is_removing: bool,
    /// Whether the user can move its rows.
    pub moves_rows: bool,
    pub rows: Rows,
}

impl Group {
    /// An open project without rows has a row to add one.
    pub fn offers_first(&self) -> bool {
        let is_project = matches!(self.key, GroupKey::Project(_));
        is_project && self.can_add && !self.is_folded && self.rows.shown.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rows {
    /// The selected one, if it would be hidden. It comes first.
    pub leading: Option<Row>,
    pub shown: Vec<Row>,
    pub more: Option<More>,
    /// All that keys can reach: none if it is closed, and otherwise also those that are hidden.
    pub(crate) reached: Vec<Arc<Workspace>>,
}

/// "Show more", or "Show less" if it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct More {
    pub is_open: bool,
    pub hidden: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub workspace: Arc<Workspace>,
    /// The name of its project, where the group does not tell.
    pub project: Option<String>,
}

/// Decides what there is to see. The arrangement takes in what is new.
pub fn list(
    hosts: &[Host<'_>],
    arrangement: &mut Arrangement,
    selected: Option<&WorkspaceKey>,
) -> List {
    let seen = arrangement.filter.hosts_of(hosts);
    let has_times = seen.iter().all(|host| host.has_times);
    let sort = arrangement.project_sort(has_times);
    let mut all = Everything::of(&seen, sort);
    arrangement.take_in(&all.projects, sort);
    put_in_order(&mut all, arrangement, sort);

    let had_some = !all.is_empty();
    let filter = arrangement.filter.active(&all, hosts);
    let projects = all.projects.iter();
    let projects = projects.map(|project| (project.key.clone(), project.name.clone()));
    let choices = Choices {
        hosts: hosts.iter().map(Host::choice).collect(),
        projects: projects.collect(),
        filter,
        has_times,
    };
    let names = all.names();
    all.narrow(&choices.filter, arrangement.shows_background);
    let empty = if had_some && all.is_empty() {
        Some(Empty::Hidden)
    } else if had_some {
        None
    } else if seen.iter().any(|host| host.told.is_none()) {
        Some(Empty::Loading)
    } else {
        Some(Empty::NoProjects)
    };

    let is_starting = empty == Some(Empty::Loading) && arrangement.filter.hosts.is_empty();
    let tells_hosts = all.hosts().len() > 1;
    let see = View {
        hosts,
        names,
        arrangement,
        selected,
        has_times,
    };
    let pinned = see.pinned(&all);
    all.drop_pinned();
    List {
        pinned,
        workspaces: see.workspaces(all, empty),
        choices,
        is_starting,
        tells_hosts,
    }
}

fn put_in_order(all: &mut Everything, arrangement: &Arrangement, sort: Option<Sort>) {
    let order = &arrangement.order;
    reorder(&mut all.projects, &order.projects, |project| &project.key);
    if sort != Some(Sort::Manual) {
        return;
    }
    for project in &mut all.projects {
        if let Some(order) = order.workspaces.get(&project.key) {
            reorder(&mut project.workspaces, order, |own| &own.key);
        }
    }
}

struct View<'a> {
    hosts: &'a [Host<'a>],
    names: BTreeMap<ProjectKey, String>,
    arrangement: &'a Arrangement,
    selected: Option<&'a WorkspaceKey>,
    has_times: bool,
}

impl View<'_> {
    fn pinned(&self, all: &Everything) -> Option<Pinned> {
        let own = all.workspaces().filter(|own| own.pinned.is_some());
        let mut own: Vec<_> = own.cloned().collect();
        let time = |own: &Workspace| own.pinned.clone().unwrap_or_default();
        own.sort_by(|a, b| by_text(&time(b), &time(a)));
        reorder(&mut own, &self.arrangement.order.pinned, |own| &own.key);
        let is_folded = self.arrangement.is_folded(&Fold::Pinned);
        let row = |own| self.row_with_project(own);
        (!own.is_empty()).then(|| Pinned {
            is_folded,
            rows: self.rows(own.into_iter().map(row).collect(), &Fold::Pinned),
        })
    }

    fn workspaces(&self, all: Everything, empty: Option<Empty>) -> Section {
        let in_projects = self.arrangement.grouping() == Grouping::Project;
        let empty = match empty {
            // There can be only what is pinned.
            None if in_projects && all.is_empty() => Some(Empty::NoProjects),
            Some(Empty::NoProjects) if !in_projects => None,
            empty => empty,
        };
        let is_folded = self.arrangement.is_folded(&Fold::Workspaces);
        let body = if is_folded {
            let rows = all.workspaces().cloned();
            let rows = rows.map(|own| self.row_with_project(own)).collect();
            Body::Folded(self.rows(rows, &Fold::Workspaces))
        } else if let Some(empty) = empty {
            Body::Empty(empty)
        } else {
            Body::Groups(match self.arrangement.grouping() {
                Grouping::Project => self.by_project(all),
                Grouping::State => self.by_state(&all),
                Grouping::None => self.without_groups(&all),
            })
        };
        Section { is_folded, body }
    }

    fn by_project(&self, all: Everything) -> Vec<Group> {
        let loose = (!all.loose.is_empty()).then(|| Group {
            title: Some("No project".into()),
            can_add: self.can_add_loose(&all.loose),
            ..self.group(GroupKey::NoProject, all.loose)
        });
        let projects = all.projects.into_iter().map(|project| {
            let states = project.workspaces.iter().map(|own| own.state);
            let state = State::most_urgent(states);
            let group = self.group(GroupKey::Project(project.key), project.workspaces);
            Group {
                title: Some(project.name),
                state: group.is_folded.then_some(state),
                can_add: project.adds_workspaces,
                homes: project.homes,
                near_folder: project.near_folder,
                is_removing: project.is_removing,
                moves_rows: self.arrangement.moves_workspaces(),
                ..group
            }
        });
        loose.into_iter().chain(projects).collect()
    }

    fn by_state(&self, all: &Everything) -> Vec<Group> {
        let mut groups = BTreeMap::<State, Vec<_>>::new();
        for own in all.workspaces() {
            groups.entry(own.state).or_default().push(own.clone());
        }
        let groups = groups.into_iter().map(|(state, mut own)| {
            own.sort_by(|a, b| self.by_change(a, b));
            Group {
                title: Some(state.label().into()),
                ..self.group(GroupKey::State(state), own)
            }
        });
        groups.collect()
    }

    fn without_groups(&self, all: &Everything) -> Vec<Group> {
        let mut own: Vec<_> = all.workspaces().cloned().collect();
        own.sort_by(|a, b| match self.arrangement.flat_sort(self.has_times) {
            None => by_name(&a.name, &b.name).then_with(|| by_key(a, b)),
            Some(Sort::State) => a.state.cmp(&b.state).then_with(|| self.by_change(a, b)),
            Some(Sort::StateChange) => self.by_change(a, b),
            Some(sort) => by_time(a, b, sort),
        });
        let has_some = !own.is_empty();
        let group = has_some.then(|| self.group(GroupKey::All, own));
        group.into_iter().collect()
    }

    /// What changed last comes first.
    fn by_change(&self, a: &Workspace, b: &Workspace) -> std::cmp::Ordering {
        let project = |own: &Workspace| {
            let name = own.project.as_ref().and_then(|key| self.names.get(key));
            name.map_or("", String::as_str).to_owned()
        };
        Reverse(a.since)
            .cmp(&Reverse(b.since))
            .then_with(|| by_text(&project(a), &project(b)))
            .then_with(|| by_text(&a.name, &b.name))
            .then_with(|| by_key(a, b))
    }

    fn group(&self, key: GroupKey, own: Vec<Arc<Workspace>>) -> Group {
        let tells_project = matches!(key, GroupKey::NoProject | GroupKey::Project(_));
        let row = |workspace| match tells_project {
            true => Row {
                workspace,
                project: None,
            },
            false => self.row_with_project(workspace),
        };
        let has_header = key != GroupKey::All;
        let fold = Fold::Group(key.clone());
        Group {
            key,
            title: None,
            is_folded: has_header && self.arrangement.is_folded(&fold),
            state: None,
            can_add: false,
            homes: vec![],
            near_folder: None,
            is_removing: false,
            moves_rows: false,
            rows: self.rows(own.into_iter().map(row).collect(), &fold),
        }
    }

    /// Among projects, this is the name that the list has for it. Elsewhere it is the daemon's.
    fn row_with_project(&self, workspace: Arc<Workspace>) -> Row {
        let project = match self.arrangement.grouping() {
            Grouping::Project => {
                let key = workspace.project.as_ref();
                key.and_then(|key| self.names.get(key)).cloned()
            }
            Grouping::State | Grouping::None => workspace.project_name.clone(),
        };
        Row {
            workspace,
            project: project.filter(|name| !name.is_empty()),
        }
    }

    /// Which of them are to see. What is not done always is, and what is selected too.
    fn rows(&self, all: Vec<Row>, fold: &Fold) -> Rows {
        let is_selected = |row: &Row| Some(&row.workspace.key) == self.selected;
        let closes = *fold != Fold::Group(GroupKey::All);
        if closes && self.arrangement.is_folded(fold) {
            return Rows {
                leading: all.into_iter().find(is_selected),
                ..Rows::default()
            };
        }
        let reached = all.iter().map(|row| row.workspace.clone()).collect();
        let limit = match fold {
            Fold::Pinned => PINNED_LIMIT,
            _ => LIMIT,
        };
        let is_active = |row: &Row| *fold != Fold::Pinned && row.workspace.state != State::Done;
        let places = all.iter().enumerate();
        let hidden = places.filter(|(place, row)| *place >= limit && !is_active(row));
        let hidden: Vec<usize> = hidden.map(|(place, _)| place).collect();
        let leading = hidden.iter().find(|place| is_selected(&all[**place]));
        let left = hidden.len() - leading.iter().len();
        let is_open = self.arrangement.is_whole(fold);
        let more = (left > 0).then_some(More {
            is_open,
            hidden: left,
        });
        if is_open || more.is_none() {
            return Rows {
                leading: None,
                shown: all,
                more,
                reached,
            };
        }
        let leading = leading.map(|place| all[*place].clone());
        let places = all.into_iter().enumerate();
        let shown = places.filter(|(place, _)| hidden.binary_search(place).is_err());
        Rows {
            leading,
            shown: shown.map(|(_, row)| row).collect(),
            more,
            reached,
        }
    }

    /// Any daemon will do. One that is away counts if it already has some.
    fn can_add_loose(&self, loose: &[Arc<Workspace>]) -> bool {
        let has_some = |id: &HostId| loose.iter().any(|own| own.key.host == *id);
        let mut hosts = self.hosts.iter();
        hosts.any(|host| host.adds_loose_workspaces && (host.is_connected || has_some(host.id)))
    }
}

impl Everything {
    fn names(&self) -> BTreeMap<ProjectKey, String> {
        let name = |project: &Project| (project.key.clone(), project.name.clone());
        self.projects.iter().map(name).collect()
    }

    /// Those that its projects are on, and the workspaces without one.
    fn hosts(&self) -> BTreeSet<&HostId> {
        let projects = self.projects.iter().flat_map(|own| &own.homes);
        let loose = self.loose.iter().map(|own| &own.key.host);
        projects.map(|home| &home.host).chain(loose).collect()
    }

    fn narrow(&mut self, filter: &Filter, shows_background: bool) {
        self.projects.retain(|own| filter.has_project(&own.key));
        if !filter.projects.is_empty() {
            self.loose.clear();
        }
        let wanted =
            |own: &Workspace| (shows_background || !own.is_background) && filter.has_labels_of(own);
        self.keep(wanted, filter.labels.is_empty());
    }

    /// The projects stay, also those without anything else.
    fn drop_pinned(&mut self) {
        for project in &mut self.projects {
            project.workspaces.retain(|own| own.pinned.is_none());
        }
        self.loose.retain(|own| own.pinned.is_none());
    }
}
