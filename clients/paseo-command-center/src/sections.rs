use std::rc::Rc;

use paseo_text_match::Search;

use crate::score::{Score, score};
use crate::workspaces::rank;
use crate::{
    App, Archived, Entry, Group, Hit, Look, Row, ShowAll, Shown, Sublist, SublistName, Tab,
    Workspace,
};

/// So many workspaces come first while nothing was typed.
const RECENT: usize = 3;
/// So many archived ones follow them in the tab "All", and the workspaces in their own tab.
const ARCHIVED_OF_ALL: usize = 2;
const ARCHIVED_OF_WORKSPACES: usize = 3;
/// So many archived agents of a workspace are listed before the user asks for all.
pub const ARCHIVED_AGENTS: usize = 5;

/// Which list is open.
#[derive(Debug, PartialEq, Eq)]
pub enum Page<'a, T: App> {
    Tab(Tab),
    Sublist(&'a Sublist<T>),
}

/// All that the list is made of.
#[derive(Debug)]
pub struct View<'a, T: App> {
    pub page: Page<'a, T>,
    pub typed: &'a str,
    pub workspaces: &'a [Rc<Workspace<T>>],
    /// The workspaces that this device showed, with the latest first.
    pub visits: &'a [T::Key],
    /// The open workspace. Nobody needs a way to it.
    pub open: Option<&'a T::Key>,
    /// Whether the sidebar shows what the user did not start.
    pub shows_background: bool,
    /// What the archive has for what was typed, in the order in which it came. Without anything
    /// typed, only the tab "Archived" has it.
    pub archived: &'a [Archived<T>],
    pub shows_all_archived_agents: bool,
    /// What was archived last, with the latest first.
    pub latest_archived: &'a [Rc<Workspace<T>>],
    /// See [`sort`](crate::sort).
    pub entries: &'a [Rc<Entry<T>>],
    /// What the host found, for the list of files.
    pub files: &'a [Rc<str>],
}

/// Rows under one title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<T: App> {
    pub id: SectionId,
    pub title: Option<Title>,
    /// Never empty in a [`List`](crate::List).
    pub rows: Vec<Row<T>>,
    /// Of its best row, for entries that somebody searches for.
    score: Option<Score>,
}

/// In the order of the list, apart from entries that fit better than others.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionId {
    Recent,
    RecentlyArchived,
    Entries(Group),
    Workspaces,
    LatestArchived,
    Files,
    /// What the archive has, in runs of one kind.
    Archived(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Title {
    RecentWorkspaces,
    Workspaces,
    RecentlyArchived,
    Archived,
    ArchivedWorkspaces,
    MoreArchivedWorkspaces,
    ArchivedAgents,
    MoreArchivedAgents,
    Files,
    Entries(String),
}

impl<T: App> Section<T> {
    fn new(id: SectionId, title: Option<Title>, rows: Vec<Row<T>>) -> Self {
        Self {
            id,
            title,
            rows,
            score: None,
        }
    }
}

impl<T: App> Page<'_, T> {
    pub fn is_files(&self) -> bool {
        matches!(self, Self::Sublist(list) if list.name == SublistName::Files)
    }
}

impl<T: App> View<'_, T> {
    fn is_typed(&self) -> bool {
        !Search::new(self.typed).is_empty()
    }

    /// With the first one first. None is empty.
    pub fn sections(&self) -> Vec<Section<T>> {
        let mut sections = match (&self.page, self.is_typed()) {
            (Page::Sublist(list), _) if list.name == SublistName::Files => {
                let files = self.files.iter().cloned().map(Row::File);
                vec![Section::new(SectionId::Files, None, files.collect())]
            }
            (Page::Sublist(list), _) => {
                let mut sections = entries(&list.entries, self.typed, true);
                for section in &mut sections {
                    section.title = None;
                }
                sections
            }
            (Page::Tab(Tab::All), true) => {
                let mut sections = entries(self.entries, self.typed, false);
                sections.push(self.workspaces());
                sections.extend(self.archived());
                sections
            }
            (Page::Tab(Tab::All), false) => {
                let mut sections = entries(self.entries, self.typed, false);
                sections.push(self.recent());
                let (id, title) = (SectionId::RecentlyArchived, Title::RecentlyArchived);
                sections.extend(self.latest_archived(id, title, ARCHIVED_OF_ALL));
                sections
            }
            (Page::Tab(Tab::Workspaces), true) => {
                let mut sections = vec![self.workspaces()];
                sections.extend(self.archived());
                sections
            }
            (Page::Tab(Tab::Workspaces), false) => {
                let (id, title) = (SectionId::LatestArchived, Title::ArchivedWorkspaces);
                let archived = self.latest_archived(id, title, ARCHIVED_OF_WORKSPACES);
                std::iter::once(self.workspaces()).chain(archived).collect()
            }
            (Page::Tab(Tab::Archived), _) => self.archived(),
            (Page::Tab(Tab::Actions), _) => entries(self.entries, self.typed, true),
        };
        sections.retain(|section| !section.rows.is_empty());
        sections.sort_by(|a, b| {
            let score = match (a.score, b.score) {
                (Some(a), Some(b)) => a.cmp(&b),
                _ => std::cmp::Ordering::Equal,
            };
            score.then_with(|| a.id.cmp(&b.id))
        });
        sections
    }

    fn recent(&self) -> Section<T> {
        let hits = rank(self.workspaces.iter().cloned(), "", self.visits);
        let hits = hits.into_iter().filter(|Hit { workspace, .. }| {
            Some(&workspace.key) != self.open && !workspace.background
        });
        let rows = hits.take(RECENT).map(Row::Workspace).collect();
        Section::new(SectionId::Recent, Some(Title::RecentWorkspaces), rows)
    }

    fn workspaces(&self) -> Section<T> {
        let shows_all = self.shows_background || self.is_typed();
        let shown = self.workspaces.iter();
        let shown = shown.filter(|workspace| shows_all || !workspace.background);
        let hits = rank(shown.cloned(), self.typed, self.visits);
        let rows = hits.into_iter().map(Row::Workspace).collect();
        Section::new(SectionId::Workspaces, Some(Title::Workspaces), rows)
    }

    fn latest_archived(&self, id: SectionId, title: Title, most: usize) -> Option<Section<T>> {
        let latest = self.latest_archived.iter().take(most);
        let latest = latest.map(|one| Row::Archived(Archived::Workspace(one.itself())));
        let mut rows: Vec<_> = latest.collect();
        if rows.is_empty() {
            return None;
        }
        rows.push(Row::ShowAll(ShowAll::Workspaces));
        Some(Section::new(id, Some(title), rows))
    }

    /// Whether the archived agents of the open workspace are all listed, so that the end of the
    /// list asks for more of them.
    pub fn lists_all_archived_agents(&self) -> bool {
        self.shows_all_archived_agents || self.is_typed()
    }

    fn archived(&self) -> Vec<Section<T>> {
        let in_own_tab = self.page == Page::Tab(Tab::Archived);
        let is_agent = |one: &Archived<T>| matches!(one, Archived::Agent(_));
        let runs = self.archived.chunk_by(|a, b| is_agent(a) == is_agent(b));
        let sections = runs.enumerate().map(|(index, run)| {
            let mut rows: Vec<_> = run.iter().cloned().map(Row::Archived).collect();
            // The kinds take turns.
            let is_first = index < 2;
            let title = match (is_agent(&run[0]), is_first) {
                (true, true) => {
                    let cuts = in_own_tab && !self.lists_all_archived_agents();
                    if cuts && rows.len() > ARCHIVED_AGENTS {
                        rows.truncate(ARCHIVED_AGENTS);
                        rows.push(Row::ShowAll(ShowAll::Agents));
                    }
                    Some(Title::ArchivedAgents)
                }
                (true, false) => Some(Title::MoreArchivedAgents),
                (false, false) => Some(Title::MoreArchivedWorkspaces),
                (false, true) if !in_own_tab => Some(Title::Archived),
                // Agents that come later put no title above rows that are already there.
                (false, true) => (index > 0).then_some(Title::ArchivedWorkspaces),
            };
            Section::new(SectionId::Archived(index), title, rows)
        });
        sections.collect()
    }
}

/// An entry, and how well it fits if something was typed.
type Scored<'a, T> = (Option<Score>, &'a Rc<Entry<T>>);

/// The entries by their groups, and what fits best first in each.
fn entries<T: App>(entries: &[Rc<Entry<T>>], typed: &str, with_all: bool) -> Vec<Section<T>> {
    let search = Search::new(typed);
    let found = entries.iter().filter_map(|entry| {
        if search.is_empty() {
            return (with_all || entry.shown == Shown::Always).then_some((None, entry));
        }
        let keywords = entry.keywords.iter().map(String::as_str);
        Some((Some(score(&search, entry.read(), keywords)?), entry))
    });
    let mut groups: Vec<(&Group, Vec<Scored<T>>)> = vec![];
    for one in found {
        let group = &one.1.group;
        match groups
            .iter_mut()
            .find(|(other, _)| other.name == group.name)
        {
            Some((_, found)) => found.push(one),
            None => groups.push((group, vec![one])),
        }
    }
    let sections = groups.into_iter().map(|(group, mut found)| {
        // Before they are sorted, as in the original.
        let title = match &found[0].1.look {
            Look::Action { section, .. } => section.clone().map(Title::Entries),
            Look::Choice { .. } => None,
        };
        found.sort_by_key(|(score, _)| *score);
        let rows = found.iter().map(|(_, entry)| Row::Entry((*entry).clone()));
        Section {
            id: SectionId::Entries(group.clone()),
            title,
            rows: rows.collect(),
            score: found[0].0,
        }
    });
    sections.collect()
}
