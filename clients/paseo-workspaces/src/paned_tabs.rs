//! Which tabs are in which pane, and what each pane shows.
//!
//! A pane without tabs shows the page for a new one, which the next tab replaces.

use std::collections::BTreeMap;

use crate::panes::{GroupId, PaneId, Panes, Side};
use crate::tabs::{Subject, Tabs};

/// The tabs of one pane, from left to right.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Row {
    open: Vec<Subject>,
    /// `None` only without tabs.
    selected: Option<Subject>,
    /// What was to see last comes first. Without those that the user never saw.
    recent: Vec<Subject>,
    /// How many of the recent ones stay as they are while another one is to see, with that one.
    alive: usize,
}

/// Which tab is to see after the one that was.
#[derive(Clone, Copy)]
enum Next {
    /// The one to the right, or to the left if it was the last.
    Neighbor,
    /// The one that was to see before.
    Before,
}

impl Row {
    const ALIVE: usize = 3;

    fn show(&mut self, subject: Subject) {
        let was_at = self.recent.iter().position(|recent| *recent == subject);
        if let Some(at) = was_at {
            self.recent.remove(at);
        }
        if was_at.is_none_or(|at| at >= self.alive) {
            self.alive = Self::ALIVE.min(self.alive + 1);
        }
        self.recent.insert(0, subject.clone());
        self.selected = Some(subject);
    }

    fn remove(&mut self, subject: &Subject, next: Next) {
        let Some(at) = self.open.iter().position(|open| open == subject) else {
            return;
        };
        self.open.remove(at);
        if let Some(at) = self.recent.iter().position(|recent| recent == subject) {
            self.recent.remove(at);
            self.alive -= usize::from(at < self.alive);
        }
        if self.selected.as_ref() == Some(subject) {
            let before = match next {
                Next::Neighbor => None,
                Next::Before => self.recent.first(),
            };
            let next = before.or(self.open.get(at)).or(self.open.last()).cloned();
            self.selected = None;
            if let Some(next) = next {
                self.show(next);
            }
        }
    }
}

/// Where a tab is, so that it can come back there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabPlace {
    pane: PaneId,
    /// The one to its left.
    after: Option<Subject>,
    /// How many are to its left. This counts only without that one.
    at: usize,
}

/// The panes of a workspace with their tabs. No tab is there twice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanedTabs {
    panes: Panes,
    /// Only of panes that are there. Those without tabs may be missing.
    rows: BTreeMap<PaneId, Row>,
}

impl PanedTabs {
    /// As they were kept, with what each pane has and shows. Of a tab that is there twice, the first
    /// one counts. A pane that shows none of its tabs shows the last one.
    pub(crate) fn kept(
        panes: Panes,
        mut kept: impl FnMut(&PaneId) -> (Vec<Subject>, Option<Subject>),
    ) -> Self {
        let mut tabs = Self {
            panes,
            rows: BTreeMap::new(),
        };
        let ids: Vec<_> = tabs.panes.open().into_iter().cloned().collect();
        for id in ids {
            let (open, selected) = kept(&id);
            let mut row = Row::default();
            for subject in open {
                if !row.open.contains(&subject) && tabs.pane_of(&subject).is_none() {
                    row.open.push(subject);
                }
            }
            let selected = selected.filter(|selected| row.open.contains(selected));
            if let Some(selected) = selected.or_else(|| row.open.last().cloned()) {
                row.show(selected);
            }
            tabs.rows.insert(id, row);
        }
        tabs
    }

    /// Whether there is no difference that lasts until the next start.
    pub(crate) fn is_kept_as(&self, other: &Self) -> bool {
        let is_same = |pane: &PaneId| {
            self.row(pane) == other.row(pane) && self.selected_in(pane) == other.selected_in(pane)
        };
        self.panes == other.panes && self.panes.open().into_iter().all(is_same)
    }

    pub const fn panes(&self) -> &Panes {
        &self.panes
    }

    /// The tabs of a pane, from left to right.
    pub fn row(&self, pane: &PaneId) -> &[Subject] {
        self.rows.get(pane).map_or(&[], |row| &row.open)
    }

    /// `None` while the pane shows the page for a new tab.
    pub fn selected_in(&self, pane: &PaneId) -> Option<&Subject> {
        self.rows.get(pane)?.selected.as_ref()
    }

    /// What the pane with the focus shows.
    pub fn selected(&self) -> Option<&Subject> {
        self.selected_in(self.panes.focused())
    }

    pub fn pane_of(&self, subject: &Subject) -> Option<&PaneId> {
        let mut rows = self.rows.iter();
        rows.find(|(_, row)| row.open.contains(subject))
            .map(|(pane, _)| pane)
    }

    /// Those of all panes, in the order in which they are read.
    pub fn all(&self) -> impl Iterator<Item = &Subject> {
        let panes = self.panes.open().into_iter();
        panes.flat_map(|pane| self.row(pane))
    }

    /// The tabs that stay as they are: of each pane, what it shows and some that it showed before.
    pub fn alive(&self) -> impl Iterator<Item = &Subject> {
        let rows = self.rows.values();
        rows.flat_map(|row| &row.recent[..row.alive])
    }

    pub(crate) fn focus(&mut self, pane: &PaneId) {
        self.panes.focus(pane);
    }

    /// Shows it where it is, and gives that pane the focus.
    pub(crate) fn select(&mut self, subject: &Subject) {
        if let Some(pane) = self.pane_of(subject).cloned() {
            self.panes.focus(&pane);
            self.row_mut(&pane).show(subject.clone());
        }
    }

    /// Opens it in the pane with the focus, behind what that shows. Nothing changes if it is open
    /// somewhere.
    pub(crate) fn add(&mut self, subject: Subject) {
        let pane = self.panes.focused().clone();
        self.add_in(&pane, subject);
    }

    /// The same in this pane, or in the one with the focus if it is not there.
    pub(crate) fn add_in(&mut self, pane: &PaneId, subject: Subject) {
        if self.pane_of(&subject).is_none() {
            let is_there = self.panes.open().contains(&pane);
            let pane = if is_there { pane } else { self.panes.focused() };
            let row = self.row_mut(&pane.clone());
            row.open.push(subject.clone());
            if row.selected.is_none() {
                row.show(subject);
            }
        }
    }

    pub(crate) fn place_of(&self, subject: &Subject) -> Option<TabPlace> {
        let pane = self.pane_of(subject)?;
        let row = self.row(pane);
        let at = row.iter().position(|open| open == subject)?;
        Some(TabPlace {
            pane: pane.clone(),
            after: at.checked_sub(1).map(|before| row[before].clone()),
            at,
        })
    }

    /// Opens it where it was, and shows it. Without that pane, it comes last in the one with the
    /// focus. If it is open in another pane, it moves to the end of that one.
    pub(crate) fn put_back(&mut self, subject: &Subject, place: &TabPlace) {
        let pane = &place.pane;
        let is_there = self.panes.open().contains(&pane);
        match self.pane_of(subject) {
            Some(own) if is_there && own != pane => self.move_to(subject, pane),
            Some(_) => {}
            None if is_there => {
                let open = &mut self.row_mut(pane).open;
                let after = open
                    .iter()
                    .position(|open| Some(open) == place.after.as_ref());
                let at = after.map_or(place.at, |after| after + 1);
                open.insert(at.min(open.len()), subject.clone());
            }
            None => self.add(subject.clone()),
        }
        self.select(subject);
    }

    /// Another subject takes over a tab, which stays where it is. If that one is open already, the
    /// tab closes and the user goes to the other one.
    pub(crate) fn replace(&mut self, before: &Subject, after: &Subject) {
        if before == after {
            return;
        }
        let Some(pane) = self.pane_of(before).cloned() else {
            return;
        };
        if self.pane_of(after).is_some() {
            self.remove(before);
            self.select(after);
            return;
        }
        let row = self.row_mut(&pane);
        let all = row.open.iter_mut().chain(&mut row.recent);
        for subject in all.chain(&mut row.selected) {
            if subject == before {
                *subject = after.clone();
            }
        }
    }

    /// Closes it. A pane goes with its last tab, except the one that the workspace started with and
    /// the only one.
    pub(crate) fn remove(&mut self, subject: &Subject) {
        let Some(pane) = self.pane_of(subject).cloned() else {
            return;
        };
        let row = self.row_mut(&pane);
        row.remove(subject, Next::Neighbor);
        if row.open.is_empty() && pane.0 != Panes::MAIN {
            self.close_pane(&pane);
        }
    }

    /// Closes a pane with all its tabs. Nothing changes if it is the only one.
    pub(crate) fn close_pane(&mut self, pane: &PaneId) {
        if self.panes.close(pane) {
            self.rows.remove(pane);
        }
    }

    /// Puts a tab at the end of a pane and shows it there. A pane goes with its last tab, whichever
    /// it is.
    pub(crate) fn move_to(&mut self, subject: &Subject, pane: &PaneId) {
        if self.panes.open().contains(&pane) && self.take(subject, pane) {
            self.panes.focus(pane);
            let row = self.row_mut(pane);
            row.open.push(subject.clone());
            row.show(subject.clone());
        }
    }

    /// Puts a new pane beside another one, with this tab or without any, and gives it the focus.
    /// `None` if that is not possible. See [`Panes::split`].
    pub(crate) fn split(
        &mut self,
        pane: &PaneId,
        side: Side,
        subject: Option<&Subject>,
    ) -> Option<PaneId> {
        let mut next = self.clone();
        if subject.is_some_and(|subject| !next.take(subject, pane)) {
            return None;
        }
        let new = next.panes.split(pane, side)?;
        if let Some(subject) = subject {
            let row = next.row_mut(&new);
            row.open.push(subject.clone());
            row.show(subject.clone());
        }
        *self = next;
        Some(new)
    }

    /// Orders the tabs of a pane. Those that `order` does not name come last, as they were.
    pub(crate) fn order(&mut self, pane: &PaneId, order: &[Subject]) {
        if let Some(row) = self.rows.get_mut(pane) {
            let place = |own: &Subject| order.iter().position(|subject| subject == own);
            row.open
                .sort_by_key(|own| place(own).unwrap_or(order.len()));
        }
    }

    pub(crate) fn resize(&mut self, group: &GroupId, shares: &[f64]) {
        self.panes.resize(group, shares);
    }

    /// Takes a tab out of its pane, which goes if it has no other one and is not `stays`. False if
    /// there is no such tab.
    fn take(&mut self, subject: &Subject, stays: &PaneId) -> bool {
        let Some(pane) = self.pane_of(subject).cloned() else {
            return false;
        };
        let row = self.row_mut(&pane);
        row.remove(subject, Next::Before);
        if row.open.is_empty() && pane != *stays {
            self.close_pane(&pane);
        }
        true
    }

    fn row_mut(&mut self, pane: &PaneId) -> &mut Row {
        self.rows.entry(pane.clone()).or_default()
    }
}

/// What the user does with panes.
impl Tabs {
    pub fn paned(&self) -> &PanedTabs {
        &self.paned
    }

    pub fn focus_pane(&mut self, pane: &PaneId) {
        self.paned.focus(pane);
    }

    /// Goes to it in this pane. If it is open in another one, it moves here.
    pub fn go_to_in(&mut self, pane: &PaneId, subject: &Subject) {
        if self.paned.pane_of(subject) != Some(pane) {
            self.paned.focus(pane);
            self.paned.add(subject.clone());
            if self.paned.pane_of(subject) != Some(pane) {
                self.paned.move_to(subject, pane);
            }
        }
        self.go_to(subject.clone());
    }

    /// Where it is now. `None` without a tab.
    pub fn place_of(&self, subject: &Subject) -> Option<TabPlace> {
        self.paned.place_of(subject)
    }

    /// Goes to a tab that was closed, where it was before.
    pub fn put_back(&mut self, subject: &Subject, place: &TabPlace) {
        self.paned.put_back(subject, place);
        self.go_to(subject.clone());
    }

    /// Another subject takes over a tab, as an agent does when it starts from a draft.
    pub fn replace(&mut self, before: &Subject, after: &Subject) {
        self.paned.replace(before, after);
    }

    /// Puts an empty pane beside another one. `None` if there is no place for it.
    pub fn split(&mut self, pane: &PaneId, side: Side) -> Option<PaneId> {
        self.paned.split(pane, side, None)
    }

    /// Puts a tab into a pane of its own beside another one. `None` if there is no place for it.
    pub fn split_with(&mut self, subject: &Subject, pane: &PaneId, side: Side) -> Option<PaneId> {
        self.paned.split(pane, side, Some(subject))
    }

    /// Puts a tab at the end of a pane.
    pub fn move_to(&mut self, subject: &Subject, pane: &PaneId) {
        self.paned.move_to(subject, pane);
    }

    /// Orders the tabs of a pane from left to right.
    pub fn order(&mut self, pane: &PaneId, order: &[Subject]) {
        self.paned.order(pane, order);
    }

    /// Closes a pane with all its tabs, unless it is the only one.
    pub fn close_pane(&mut self, pane: &PaneId) {
        if self.paned.panes().is_split() {
            let tabs = self.paned.row(pane).to_vec();
            self.close(&tabs);
            self.paned.close_pane(pane);
        }
    }

    /// The user moved a divider of this group. See [`moved`](crate::moved).
    pub fn resize(&mut self, group: &GroupId, shares: &[f64]) {
        self.paned.resize(group, shares);
    }
}
