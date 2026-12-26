//! Which tabs are in which pane, and what each pane shows.
//!
//! No pane is ever without tabs. If nothing else is in it, it has a [`Subject::New`], which the next
//! tab replaces.

use std::collections::{BTreeMap, BTreeSet};

use crate::dragging::TabDrop;
use crate::drops::DropPlace;
use crate::panes::{GroupId, PaneId, Panes, Side};
use crate::tabs::{Subject, Tabs};

/// The tabs of one pane, from left to right. Only for a moment there are none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Row {
    open: Vec<Subject>,
    selected: Option<Subject>,
    /// What was to see last comes first. Without those that the user never saw.
    recent: Vec<Subject>,
    /// How many of the recent ones stay as they are while another one is to see, with that one.
    alive: usize,
}

/// Why a tab leaves its row. In both cases the tab from which it was opened comes before those beside
/// it, first the one to the right.
#[derive(Clone, Copy)]
enum Leaves {
    /// It closes.
    Closes,
    /// It goes to another pane. The user goes on with what was to see before.
    Moves,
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

    /// The new tab that is alone here.
    fn only_new(&self) -> Option<&Subject> {
        match &*self.open {
            [new @ Subject::New(_)] => Some(new),
            _ => None,
        }
    }

    fn rename(&mut self, before: &Subject, after: &Subject) {
        let all = self.open.iter_mut().chain(&mut self.recent);
        for subject in all.chain(&mut self.selected) {
            if subject == before {
                *subject = after.clone();
            }
        }
    }

    /// Only what is to see now counts as seen since `before`.
    fn settle(&mut self, before: &Self) {
        let is_open = |own: &Subject| self.open.contains(own);
        let alive = before.recent.iter().take(before.alive);
        self.alive = alive.filter(|own| is_open(own)).count();
        self.recent = (before.recent.iter().filter(|own| is_open(own)).cloned()).collect();
        if let Some(shown) = self
            .selected
            .clone()
            .filter(|_| self.selected != before.selected)
        {
            self.show(shown);
        }
    }

    /// `parent` is the tab from which it was opened.
    fn remove(&mut self, subject: &Subject, leaves: Leaves, parent: Option<&Subject>) {
        let Some(at) = self.open.iter().position(|open| open == subject) else {
            return;
        };
        self.open.remove(at);
        if let Some(at) = self.recent.iter().position(|recent| recent == subject) {
            self.recent.remove(at);
            self.alive -= usize::from(at < self.alive);
        }
        if self.selected.as_ref() == Some(subject) {
            let before = match leaves {
                Leaves::Closes => None,
                Leaves::Moves => self.recent.first(),
            };
            let parent = parent.filter(|parent| self.open.contains(parent));
            let beside = || self.open.get(at).or(self.open.last());
            let next = before.or(parent).or_else(beside).cloned();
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
#[derive(Debug, Clone, PartialEq)]
pub struct PanedTabs {
    panes: Panes,
    /// One for each pane.
    rows: BTreeMap<PaneId, Row>,
    /// From which tab another one was opened. Both are there.
    parents: BTreeMap<Subject, Subject>,
    /// How many new tabs there were.
    news: u64,
    /// The pane for what the user wants beside the rest. It can be gone.
    side: Option<PaneId>,
}

impl Default for PanedTabs {
    fn default() -> Self {
        Self::kept(Panes::default(), |_| (vec![], None), vec![])
    }
}

impl PanedTabs {
    /// As they were kept, with what each pane has and shows. Of a tab that is there twice, the first
    /// one counts. A pane that shows none of its tabs shows the last one.
    /// Each of `parents` comes after the tab that was opened from it.
    pub(crate) fn kept(
        panes: Panes,
        mut kept: impl FnMut(&PaneId) -> (Vec<Subject>, Option<Subject>),
        parents: Vec<(Subject, Subject)>,
    ) -> Self {
        let mut tabs = Self {
            panes,
            rows: BTreeMap::new(),
            parents: BTreeMap::new(),
            news: 0,
            side: None,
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
            tabs.rows.insert(id.clone(), row);
            tabs.fill(&id);
        }
        for (child, parent) in parents {
            tabs.attach(&child, &parent);
        }
        tabs
    }

    /// Whether there is no difference that lasts until the next start.
    pub(crate) fn is_kept_as(&self, other: &Self) -> bool {
        fn lasting<'a>(tabs: &'a PanedTabs, pane: &PaneId) -> Vec<&'a Subject> {
            let row = tabs.row(pane).iter();
            row.filter(|subject| subject.lasts()).collect()
        }
        let is_same = |pane: &PaneId| {
            lasting(self, pane) == lasting(other, pane) && self.kept_in(pane) == other.kept_in(pane)
        };
        self.panes == other.panes
            && self.side() == other.side()
            && self.lasting_parents().eq(other.lasting_parents())
            && self.panes.open().into_iter().all(is_same)
    }

    /// What this pane shows after the next start. `None` for a new tab.
    pub(crate) fn kept_in(&self, pane: &PaneId) -> Option<&Subject> {
        let selected = self.selected_in(pane).filter(|subject| subject.lasts());
        let mut row = self.row(pane).iter();
        selected.or_else(|| row.rfind(|subject| subject.lasts()))
    }

    /// Each tab that was opened from another one, with that one, if both are there after the next
    /// start.
    pub(crate) fn lasting_parents(&self) -> impl Iterator<Item = (&Subject, &Subject)> {
        let parents = self.parents.iter();
        parents.filter(|(child, parent)| child.lasts() && parent.lasts())
    }

    pub const fn panes(&self) -> &Panes {
        &self.panes
    }

    /// The tabs of a pane, from left to right.
    pub fn row(&self, pane: &PaneId) -> &[Subject] {
        self.rows.get(pane).map_or(&[], |row| &row.open)
    }

    /// `None` if there is no such pane.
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

    /// The tab from which this one was opened, while that is there.
    pub fn parent_of(&self, subject: &Subject) -> Option<&Subject> {
        self.parents.get(subject)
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

    /// The same in this pane, or in the first one if it is not there.
    pub(crate) fn add_in(&mut self, pane: &PaneId, subject: Subject) {
        if self.pane_of(&subject).is_none() {
            let open = self.panes.open();
            let pane = if open.contains(&pane) { pane } else { open[0] };
            self.insert(&pane.clone(), subject, |row| row.len());
        }
    }

    /// Puts a tab that is not there yet behind what the pane shows. It takes the place of a new one
    /// that is alone there.
    fn insert(&mut self, pane: &PaneId, subject: Subject, at: impl Fn(&[Subject]) -> usize) {
        let row = self.row_mut(pane);
        let new = row.only_new().cloned();
        if let Some(new) = new.filter(|_| !matches!(subject, Subject::New(_))) {
            row.rename(&new, &subject);
            self.tidy();
            return;
        }
        row.open.insert(at(&row.open), subject.clone());
        if row.selected.is_none() {
            row.show(subject);
        }
    }

    /// Opens a new tab at the end of this pane and shows it, however many are there.
    pub(crate) fn add_new(&mut self, pane: &PaneId) -> Subject {
        let new = self.next_new();
        self.add_in(pane, new.clone());
        self.select(&new);
        new
    }

    fn next_new(&mut self) -> Subject {
        self.news += 1;
        Subject::New(self.news)
    }

    /// Without any other tab, a pane gets a new one.
    fn fill(&mut self, pane: &PaneId) {
        if self.row(pane).is_empty() {
            let new = self.next_new();
            let row = self.row_mut(pane);
            row.open.push(new.clone());
            row.show(new);
        }
    }

    /// The user opened a tab from another one, and comes back there when it closes.
    pub(crate) fn attach(&mut self, child: &Subject, parent: &Subject) {
        let is_there = [child, parent].map(|tab| self.pane_of(tab).is_some());
        if child != parent && is_there == [true; 2] {
            self.parents.insert(child.clone(), parent.clone());
        }
    }

    /// Forgets from where tabs were opened that are gone.
    fn tidy(&mut self) {
        let open: BTreeSet<_> = self.all().cloned().collect();
        let parents = &mut self.parents;
        parents.retain(|child, parent| open.contains(child) && open.contains(parent));
    }

    /// Some tabs closed and others opened by themselves since `before`. The user goes back to what they
    /// saw, unless it is gone, and what was to see only in between does not count.
    pub(crate) fn stay_as(&mut self, before: &Self) {
        if let Some(shown) = before.selected() {
            self.select(shown);
        }
        for (pane, row) in &mut self.rows {
            if let Some(before) = before.rows.get(pane) {
                row.settle(before);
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
            None if is_there => self.insert(pane, subject.clone(), |open| {
                let mut after = open.iter();
                let after = after.position(|open| Some(open) == place.after.as_ref());
                let at = after.map_or(place.at, |after| after + 1);
                at.min(open.len())
            }),
            None => self.add(subject.clone()),
        }
        self.select(subject);
    }

    /// Another subject takes over a tab, which stays where it is, also between those that were opened
    /// from one another. If that one is open already, the tab closes and the user goes to the other
    /// one.
    pub(crate) fn replace(&mut self, before: &Subject, after: &Subject) {
        let parents = std::mem::take(&mut self.parents);
        let is_new = self.pane_of(after).is_none();
        let renamed = |subject: Subject| match is_new && subject == *before {
            true => after.clone(),
            false => subject,
        };
        let parents = parents.into_iter();
        self.parents = parents
            .map(|(child, parent)| (renamed(child), renamed(parent)))
            .collect();
        self.rename(before, after);
    }

    /// The same for the agent that starts from a draft. As in the original, nothing is known after it
    /// of the tab from which the draft was opened.
    pub(crate) fn convert(&mut self, draft: &Subject, agent: &Subject) {
        self.rename(draft, agent);
    }

    fn rename(&mut self, before: &Subject, after: &Subject) {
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
        self.row_mut(&pane).rename(before, after);
        self.tidy();
    }

    /// Closes it. A pane goes with its last tab, except the one that the workspace started with and
    /// the only one, which get a new tab instead. They go with that, but never the only pane. When
    /// the last tab of a pane closes, the user goes to the one from which it was opened.
    pub(crate) fn remove(&mut self, subject: &Subject) {
        let Some(pane) = self.pane_of(subject).cloned() else {
            return;
        };
        let parent = self.parents.get(subject).cloned();
        let row = self.row_mut(&pane);
        if row.only_new().is_some() {
            self.close_pane(&pane);
            return;
        }
        row.remove(subject, Leaves::Closes, parent.as_ref());
        if row.open.is_empty() {
            if pane.0 == Panes::MAIN || !self.panes.is_split() {
                self.fill(&pane);
            } else {
                self.close_pane(&pane);
            }
            if let Some(parent) = parent {
                self.select(&parent);
            }
        }
        self.tidy();
    }

    /// Closes a pane with all its tabs. Nothing changes if it is the only one.
    pub(crate) fn close_pane(&mut self, pane: &PaneId) {
        if self.panes.close(pane) {
            self.rows.remove(pane);
            self.tidy();
        }
    }

    /// Puts a tab at the end of a pane and shows it there. A pane goes with its last tab, whichever
    /// it is. If that is a new one, only its pane goes, because there is nothing to move.
    pub(crate) fn move_to(&mut self, subject: &Subject, pane: &PaneId) {
        if !self.panes.open().contains(&pane) {
            return;
        }
        let from = self.pane_of(subject).filter(|from| *from != pane).cloned();
        if let Some(from) = from
            && self.rows[&from].only_new().is_some()
        {
            self.close_pane(&from);
        } else if let Some(parents) = self.take(subject, pane) {
            self.insert(pane, subject.clone(), |row| row.len());
            self.parents = parents;
            self.tidy();
            self.select(subject);
        }
    }

    /// The pane that stays at the side, if there is one.
    pub fn side(&self) -> Option<&PaneId> {
        let side = self.side.as_ref();
        side.filter(|side| self.rows.contains_key(side))
    }

    pub(crate) fn keep_side(&mut self, side: PaneId) {
        self.side = Some(side);
    }

    /// The same. A new one has the focus and a new tab. `None` if there is no place for it.
    pub(crate) fn ensure_side(&mut self) -> Option<PaneId> {
        if let Some(side) = self.side() {
            return Some(side.clone());
        }
        let side = self.panes.split_all()?;
        self.fill(&side);
        self.side = Some(side.clone());
        Some(side)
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
        let parents = match subject {
            Some(subject) => next.take(subject, pane)?,
            None => next.parents.clone(),
        };
        let new = next.panes.split(pane, side)?;
        if let Some(subject) = subject {
            let row = next.row_mut(&new);
            row.open.push(subject.clone());
            row.show(subject.clone());
        }
        next.fill(&new);
        next.parents = parents;
        next.tidy();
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

    /// Takes a tab out of its pane, which goes if it has no other one and is not `stays`. Gives back
    /// from where tabs were opened, for when it is in its new place. `None` if there is no such tab.
    fn take(&mut self, subject: &Subject, stays: &PaneId) -> Option<BTreeMap<Subject, Subject>> {
        let pane = self.pane_of(subject)?.clone();
        let parents = self.parents.clone();
        let row = self.row_mut(&pane);
        row.remove(subject, Leaves::Moves, parents.get(subject));
        if row.open.is_empty() {
            if pane == *stays {
                self.fill(&pane);
            } else {
                self.close_pane(&pane);
            }
        }
        Some(parents)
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

    /// Another subject takes over a tab, as what the user picks does in a new one.
    pub fn replace(&mut self, before: &Subject, after: &Subject) {
        if self.has(before) {
            self.want(after);
        }
        self.paned.replace(before, after);
        self.rename_parents(before, after);
    }

    /// An agent takes over the tab of the draft from which it starts.
    pub fn convert(&mut self, draft: &Subject, agent: &Subject) {
        self.paned.convert(draft, agent);
    }

    /// Opens a new tab in this pane, or in the first one if it is not there.
    pub fn go_to_new_tab(&mut self, pane: &PaneId) -> Subject {
        let new = self.paned.add_new(pane);
        self.uncover();
        new
    }

    /// Goes to it as [`Self::go_to`] does. The user came from another tab, and goes back there when
    /// it closes.
    pub fn go_to_from(&mut self, parent: &Subject, subject: Subject) {
        self.go_to(subject.clone());
        self.paned.attach(&subject, parent);
    }

    /// Puts a pane with a new tab beside another one. `None` if there is no place for it.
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

    /// The user dragged a tab and let it go here.
    pub fn drop_tab(&mut self, subject: &Subject, drop: &TabDrop) {
        let Some(from) = self.paned.pane_of(subject).cloned() else {
            return;
        };
        match drop {
            TabDrop::InRow { pane, place } => {
                let row = self.paned.row(pane);
                let mut order: Vec<_> = row.iter().filter(|own| *own != subject).cloned().collect();
                order.insert(place.index.min(order.len()), subject.clone());
                if from != *pane {
                    self.move_to(subject, pane);
                }
                self.order(pane, &order);
            }
            TabDrop::On { pane, place } => match place {
                DropPlace::Middle if from == *pane => {}
                DropPlace::Middle => self.move_to(subject, pane),
                DropPlace::Beside(side) => {
                    self.split_with(subject, pane, *side);
                }
            },
        }
    }

    /// Gives the focus to the pane on this side. False if there is none.
    pub fn focus_beside(&mut self, side: Side) -> bool {
        let Some(pane) = self.paned.panes().neighbor(side).cloned() else {
            return false;
        };
        self.focus_pane(&pane);
        true
    }

    /// Moves the tab that shows to the pane on this side. False if there is none.
    pub fn move_beside(&mut self, side: Side) -> bool {
        let pane = self.paned.panes().neighbor(side).cloned();
        let (Some(pane), Some(subject)) = (pane, self.selected().cloned()) else {
            return false;
        };
        self.move_to(&subject, &pane);
        true
    }

    /// Orders the tabs of a pane from left to right.
    pub fn order(&mut self, pane: &PaneId, order: &[Subject]) {
        self.paned.order(pane, order);
    }

    /// Closes a pane with all its tabs, unless it is the only one. They close one by one, agents and
    /// terminals first, so the last one decides where the user goes.
    pub fn close_pane(&mut self, pane: &PaneId) {
        if self.paned.panes().is_split() {
            let mut tabs = self.paned.row(pane).to_vec();
            tabs.sort_by_key(|tab| match tab {
                Subject::Agent(_) => 0,
                Subject::Terminal(_) => 1,
                _ => 2,
            });
            tabs.iter().for_each(|tab| self.remove(tab));
            self.paned.close_pane(pane);
        }
    }

    /// The user moved a divider of this group. See [`moved`](crate::moved).
    pub fn resize(&mut self, group: &GroupId, shares: &[f64]) {
        self.paned.resize(group, shares);
    }
}
