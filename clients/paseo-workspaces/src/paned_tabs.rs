//! Which tabs are in which pane, and what each pane shows.
//!
//! No pane is ever without tabs. If nothing else is in it, it has a [`Subject::New`], which the next
//! tab replaces. Only the explorer can be empty, when its last tab closes or goes elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use crate::dragging::TabDrop;
use crate::drops::DropPlace;
use crate::explorer::{Explorer, OpensRequest};
use crate::launching::Dock;
use crate::panes::{GroupId, PaneId, Panes, Side};
use crate::tabs::{Subject, Tabs};

/// The tabs of one pane, from left to right.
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

/// Who closes a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closes {
    ByUser,
    /// What it shows is gone, or is in another one.
    ByItself,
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

/// What the original takes out of a workspace by mistake when a tab moves and leaves nothing behind.
/// It is still here with a new tab, but nothing can use it before it comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// The only pane gave its last tab to the explorer. Until the next start, or until the user opens
    /// something at the side, all tabs go to the explorer.
    Panes,
    /// It gave its last tab away. It comes back when the user opens it.
    Explorer,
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
    explorer: Explorer,
    /// The user went to a tab of the explorer and has to see it.
    goes_to_explorer: bool,
    lost: Option<Lost>,
    /// While tabs close and open by themselves, the last tab of a pane led back to the explorer.
    /// What comes then goes there too.
    leads_to_explorer: bool,
}

impl Default for PanedTabs {
    fn default() -> Self {
        let explorer = Explorer::default();
        let mut tabs = Self::kept(Panes::default(), |_| (vec![], None), vec![], explorer);
        if let Some(docked) = tabs.panes.docked().cloned() {
            tabs.row_mut(&docked).show(Subject::CHANGES_TREE);
        }
        tabs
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
        explorer: Explorer,
    ) -> Self {
        let mut tabs = Self {
            panes,
            rows: BTreeMap::new(),
            parents: BTreeMap::new(),
            news: 0,
            side: None,
            explorer,
            goes_to_explorer: false,
            lost: None,
            leads_to_explorer: false,
        };
        let ids: Vec<_> = tabs.panes.root().panes().into_iter().cloned().collect();
        for id in ids {
            let (open, selected) = kept(&id);
            let mut row = Row::default();
            let dock = tabs.dock_of(&id);
            for subject in open.into_iter().filter(|subject| subject.fits(dock)) {
                if !row.open.contains(&subject) && tabs.pane_of(&subject).is_none() {
                    row.open.push(subject);
                }
            }
            let selected = selected.filter(|selected| row.open.contains(selected));
            if let Some(selected) = selected.or_else(|| row.open.last().cloned()) {
                row.show(selected);
            }
            tabs.rows.insert(id.clone(), row);
            match dock {
                Dock::Main => tabs.fill(&id),
                Dock::Explorer => tabs.fill_explorer(),
            }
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
            && self.lost == other.lost
            && self.side() == other.side()
            && self.explorer == other.explorer
            && self.lasting_parents().eq(other.lasting_parents())
            && self.panes.root().panes().into_iter().all(is_same)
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

    pub const fn lost(&self) -> Option<Lost> {
        self.lost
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

    /// Those of all panes and of the explorer, in the order in which they are read.
    pub fn all(&self) -> impl Iterator<Item = &Subject> {
        let panes = self.panes.root().panes().into_iter();
        panes.flat_map(|pane| self.row(pane))
    }

    pub const fn explorer(&self) -> &Explorer {
        &self.explorer
    }

    pub fn dock_of(&self, pane: &PaneId) -> Dock {
        match self.panes.docked() == Some(pane) {
            true => Dock::Explorer,
            false => Dock::Main,
        }
    }

    /// Whether tabs can go there.
    fn has_pane(&self, pane: &PaneId) -> bool {
        let lost = match self.dock_of(pane) {
            Dock::Main => Lost::Panes,
            Dock::Explorer => Lost::Explorer,
        };
        self.rows.contains_key(pane) && self.lost != Some(lost)
    }

    /// Where a tab goes that is meant for this pane. If it can't be there, that is the first pane in
    /// which it can be, and then the explorer although that is closed.
    fn place_for(&self, subject: &Subject, pane: &PaneId) -> Option<PaneId> {
        let fits = |pane: &PaneId| subject.fits(self.dock_of(pane));
        if self.has_pane(pane) && fits(pane) {
            return Some(pane.clone());
        }
        let is_seen = |pane: &PaneId| match self.dock_of(pane) {
            Dock::Main => self.has_pane(pane),
            Dock::Explorer => self.explorer.is_open,
        };
        let mut all = self.panes.root().panes().into_iter();
        let first = all.find(|pane| is_seen(pane) && fits(pane));
        let docked = self.panes.docked();
        let docked = docked.filter(|docked| self.has_pane(docked) && fits(docked));
        first.or(docked).cloned()
    }

    /// The tabs that stay as they are: of each pane, what it shows and some that it showed before.
    pub fn alive(&self) -> impl Iterator<Item = &Subject> {
        let rows = self.rows.values();
        rows.flat_map(|row| &row.recent[..row.alive])
    }

    pub(crate) fn focus(&mut self, pane: &PaneId) {
        self.panes.focus(pane);
    }

    /// Shows it where it is, and gives that pane the focus. The explorer opens for it, but never has
    /// the focus.
    pub(crate) fn select(&mut self, subject: &Subject) {
        if let Some(pane) = self.pane_of(subject).cloned() {
            if self.dock_of(&pane) == Dock::Explorer {
                self.goes_to_explorer = true;
            }
            self.show(subject);
        }
    }

    /// The same, but the explorer stays as it is.
    fn show(&mut self, subject: &Subject) {
        if let Some(pane) = self.pane_of(subject).cloned() {
            self.panes.focus(&pane);
            self.row_mut(&pane).show(subject.clone());
        }
    }

    /// Opens it in the pane with the focus, behind what that shows. Nothing changes if it is open
    /// somewhere.
    pub(crate) fn add(&mut self, subject: Subject) {
        let docked = self.panes.docked().filter(|_| self.leads_to_explorer);
        let pane = docked.unwrap_or(self.panes.focused()).clone();
        self.add_in(&pane, subject);
    }

    /// The same in this pane, or in the first one if it can't be there.
    pub(crate) fn add_in(&mut self, pane: &PaneId, subject: Subject) {
        if self.pane_of(&subject).is_none()
            && let Some(pane) = self.place_for(&subject, pane)
        {
            self.insert(&pane, subject, |row| row.len());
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
        let at = at(&row.open).min(row.open.len());
        row.open.insert(at, subject.clone());
        if row.selected.is_none() {
            row.show(subject);
        }
    }

    /// Opens a new tab at the end of this pane and shows it, however many are there.
    pub(crate) fn add_new(&mut self, pane: &PaneId) -> Subject {
        let new = self.next_new();
        self.add_in(pane, new.clone());
        self.show(&new);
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

    /// So does the explorer when the app starts, with what it has at first.
    fn fill_explorer(&mut self) {
        if let Some(docked) = self.panes.docked().cloned()
            && self.row(&docked).is_empty()
        {
            let row = self.row_mut(&docked);
            row.open = vec![Subject::FILES, Subject::CHANGES_TREE];
            row.show(Subject::CHANGES_TREE);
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
        self.leads_to_explorer = false;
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
        let is_there = self.has_pane(pane) && subject.fits(self.dock_of(pane));
        match self.pane_of(subject) {
            Some(own) if is_there && own != pane => self.bring(subject, pane),
            Some(_) => {}
            None if is_there => self.insert(pane, subject.clone(), |open| {
                let mut after = open.iter();
                let after = after.position(|open| Some(open) == place.after.as_ref());
                let at = after.map_or(place.at, |after| after + 1);
                at.min(open.len())
            }),
            None => self.add(subject.clone()),
        }
        self.goes_to_explorer |= is_there && self.dock_of(pane) == Dock::Explorer;
        self.select(subject);
    }

    /// Another subject takes over a tab, which stays where it is, also between those that were opened
    /// from one another. If that one is open already, the tab closes and the user goes to the other
    /// one.
    pub(crate) fn replace(&mut self, before: &Subject, after: &Subject) {
        if self
            .pane_of(before)
            .is_some_and(|pane| !self.has_pane(pane))
        {
            return;
        }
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
            self.remove(before, Closes::ByItself);
            self.show(after);
            return;
        }
        self.row_mut(&pane).rename(before, after);
        self.tidy();
    }

    /// Closes it. A pane goes with its last tab, except the one that the workspace started with and
    /// the only one, which get a new tab instead. They go with that, but never the only pane. When
    /// the last tab of a pane closes, the user goes to the one from which it was opened. The explorer
    /// stays without its last tab, and closes if the user closed that.
    pub(crate) fn remove(&mut self, subject: &Subject, closes: Closes) {
        let Some(pane) = self.pane_of(subject).cloned() else {
            return;
        };
        let parent = self.parents.get(subject).cloned();
        let dock = self.dock_of(&pane);
        let row = self.row_mut(&pane);
        if row.only_new().is_some() {
            self.close_pane(&pane);
            return;
        }
        let was_shown = row.selected.as_ref() == Some(subject);
        row.remove(subject, Leaves::Closes, parent.as_ref());
        if row.open.is_empty() {
            let is_docked = dock == Dock::Explorer;
            if is_docked && closes == Closes::ByUser {
                self.open_explorer(false);
            }
            if is_docked || pane.0 == Panes::MAIN || !self.panes.is_split() {
                self.fill(&pane);
            } else {
                let had_focus = self.panes.focused() == &pane;
                let is_beside = self.explorer.is_open && self.panes.is_beside_docked(&pane);
                self.close_pane(&pane);
                if had_focus && is_beside {
                    self.panes.focus_first();
                }
            }
            if let Some(parent) = parent {
                self.select(&parent);
                let leads_to = self.pane_of(&parent).map(|pane| self.dock_of(pane));
                self.leads_to_explorer |=
                    closes == Closes::ByItself && leads_to == Some(Dock::Explorer);
            }
        } else if dock == Dock::Explorer && was_shown {
            // As in the original, going to another tab than the last one opens it.
            let row = self.row_mut(&pane);
            let goes_there = row.selected.as_ref() != row.open.last();
            self.goes_to_explorer |= goes_there;
        }
        self.tidy();
    }

    /// Closes a pane with all its tabs. Nothing changes if it is the only one. The explorer keeps its
    /// tabs.
    pub(crate) fn close_pane(&mut self, pane: &PaneId) {
        if self.dock_of(pane) == Dock::Explorer {
            self.open_explorer(false);
        } else if self.panes.close(pane) {
            self.rows.remove(pane);
            self.tidy();
        }
    }

    /// Puts a tab at the end of a pane and shows it there. A pane goes with its last tab, whichever
    /// it is. If that is a new one, only its pane goes, because there is nothing to move. A pane stays
    /// that gives its last tab to the explorer, and so does the explorer that gives its own away.
    pub(crate) fn move_to(&mut self, subject: &Subject, pane: &PaneId) {
        let dock = self.dock_of(pane);
        if !self.has_pane(pane) || !subject.fits(dock) {
            return;
        }
        let own = self.pane_of(subject).cloned();
        if own.as_ref().is_some_and(|own| !self.has_pane(own)) {
            return;
        }
        let from = own.filter(|from| from != pane);
        if let Some(from) = from.filter(|_| dock == Dock::Main)
            && self.rows[&from].only_new().is_some()
        {
            self.close_pane(&from);
        } else {
            self.carry(subject, pane, dock == Dock::Explorer);
        }
    }

    /// The user goes to it in another pane than its own, so it moves there. Here, a pane also goes if
    /// it gives its last tab to the explorer. It stays where it is while that is closed. If it was the
    /// last one of the explorer or of all panes, see [`Lost`].
    pub(crate) fn bring(&mut self, subject: &Subject, pane: &PaneId) {
        let is_open = self.dock_of(pane) == Dock::Main || self.explorer.is_open;
        if is_open && self.has_pane(pane) && subject.fits(self.dock_of(pane)) {
            let is_same = self.pane_of(subject) == Some(pane);
            let lost = self.last_of(subject).filter(|_| !is_same);
            self.carry(subject, pane, false);
            self.lose(lost);
        }
    }

    /// Of what it is the last tab.
    fn last_of(&self, subject: &Subject) -> Option<Lost> {
        let pane = self.pane_of(subject)?;
        match self.dock_of(pane) {
            _ if self.row(pane).len() > 1 => None,
            Dock::Explorer => Some(Lost::Explorer),
            Dock::Main => (!self.panes.is_split()).then_some(Lost::Panes),
        }
    }

    fn lose(&mut self, lost: Option<Lost>) {
        self.explorer.is_open &= lost != Some(Lost::Explorer);
        self.lost = self.lost.or(lost);
    }

    fn carry(&mut self, subject: &Subject, pane: &PaneId, stays: bool) {
        let focused = self.panes.focused().clone();
        if let Some(parents) = self.take(subject, pane, stays) {
            self.insert(pane, subject.clone(), |row| row.len());
            self.parents = parents;
            self.tidy();
            self.show(subject);
            if self.dock_of(pane) == Dock::Explorer && !self.has_pane(&focused) {
                self.panes.focus_first();
            }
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
        if self.lost == Some(Lost::Panes) {
            self.lost = None;
            let others = self.panes.open().into_iter().filter(|own| **own != side);
            for other in others.cloned().collect::<Vec<_>>() {
                self.close_pane(&other);
            }
        }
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
        let has_no_place = subject.is_some_and(|subject| !subject.fits(Dock::Main));
        if has_no_place || !self.has_pane(pane) {
            return None;
        }
        let lost = subject.and_then(|subject| self.last_of(subject));
        let mut next = self.clone();
        next.lose(lost.filter(|lost| *lost == Lost::Explorer));
        let parents = match subject {
            Some(subject) => next.take(subject, pane, false)?,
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

    /// The user opens the explorer in a wide window, or closes it.
    pub(crate) fn open_explorer(&mut self, is_open: bool) {
        match self.lost {
            Some(Lost::Panes) if !is_open => return,
            Some(Lost::Explorer) if is_open => {
                let before = self.panes.docked().cloned();
                let after = self.panes.dock_again();
                let row = before.and_then(|before| self.rows.remove(&before));
                if let (Some(row), Some(after)) = (row, after) {
                    self.rows.insert(after, row);
                }
                self.lost = None;
            }
            _ => {}
        }
        self.explorer.is_open = is_open;
    }

    pub(crate) const fn widen_explorer(&mut self, width: f32) {
        self.explorer.width = width;
    }

    /// Whether the user went to a tab of the explorer since this was asked last.
    pub(crate) const fn take_way_to_explorer(&mut self) -> bool {
        std::mem::replace(&mut self.goes_to_explorer, false)
    }

    /// There is a pull request. Unless it has a tab, it gets one once, and the user stays where they
    /// are. False if nothing is different now.
    pub(crate) fn found_request(&mut self, place: OpensRequest) -> bool {
        if std::mem::replace(&mut self.explorer.had_request, true) {
            return false;
        }
        let subject = Subject::PULL_REQUEST;
        if self.pane_of(&subject).is_some() {
            return true;
        }
        let docked = self.panes.docked().cloned();
        let focused = self.panes.focused().clone();
        let pane = match place {
            OpensRequest::Explorer if self.lost == Some(Lost::Explorer) => None,
            OpensRequest::Explorer => docked.clone(),
            OpensRequest::Main => Some(PaneId(Panes::MAIN.into())),
            OpensRequest::Side => self.ensure_side(),
        };
        let pane = pane.unwrap_or_else(|| focused.clone());
        let Some(pane) = self.place_for(&subject, &pane) else {
            return true;
        };
        let is_docked = docked.as_ref() == Some(&pane);
        self.insert(&pane, subject, |row| {
            let mut row = row.iter().filter(|_| is_docked);
            let changes = row.position(|own| *own == Subject::CHANGES_TREE);
            changes.map_or(usize::MAX, |at| at + 1)
        });
        self.panes.focus(&focused);
        true
    }

    /// Takes a tab out of its pane, which goes if it has no other one, does not get it back and does not `stay`. Gives back
    /// from where tabs were opened, for when it is in its new place. `None` if there is no such tab.
    fn take(
        &mut self,
        subject: &Subject,
        to: &PaneId,
        stays: bool,
    ) -> Option<BTreeMap<Subject, Subject>> {
        let pane = self.pane_of(subject)?.clone();
        let parents = self.parents.clone();
        let row = self.row_mut(&pane);
        row.remove(subject, Leaves::Moves, parents.get(subject));
        if row.open.is_empty() {
            // The original is left without any pane if the only one gives its last tab to the explorer.
            let is_only = self.dock_of(&pane) == Dock::Explorer || !self.panes.is_split();
            if pane == *to || stays || is_only {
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

    pub const fn explorer(&self) -> &Explorer {
        self.paned.explorer()
    }

    /// The user opens the explorer in a wide window, or closes it. It can't close if it is all that
    /// is left, see [`Lost`].
    pub fn open_explorer(&mut self, is_open: bool) {
        self.paned.open_explorer(is_open);
    }

    /// The user dragged its edge.
    pub const fn widen_explorer(&mut self, width: f32) {
        self.paned.widen_explorer(width);
    }

    /// Whether the user went to a tab of the explorer since this was asked last, so it has to open.
    pub const fn take_way_to_explorer(&mut self) -> bool {
        self.paned.take_way_to_explorer()
    }

    /// Goes to it in the explorer. If it is open in a pane, it moves there, unless the explorer is
    /// closed. In a wide window the explorer has to open first.
    pub fn go_to_in_explorer(&mut self, subject: &Subject) {
        match self.paned.panes().docked().cloned() {
            Some(docked) => self.go_to_in(&docked, subject),
            None => self.go_to(subject.clone()),
        }
    }

    /// Goes to the pull request. If it has no tab, it gets one here.
    pub fn go_to_request(&mut self, place: OpensRequest) {
        let subject = Subject::PULL_REQUEST;
        if place == OpensRequest::Explorer && self.paned.lost() == Some(Lost::Explorer) {
            // The new one shows at once, wherever the tab is.
            self.open_explorer(true);
        }
        let docked = self.paned.panes().docked().cloned();
        match (place, docked) {
            (OpensRequest::Explorer, Some(docked)) => self.paned.add_in(&docked, subject.clone()),
            (OpensRequest::Side, _) if !self.has(&subject) => {
                if let Some(side) = self.paned.ensure_side() {
                    self.paned.add_in(&side, subject.clone());
                }
            }
            _ => {}
        }
        self.go_to(subject);
    }

    /// There is a pull request, which gets a tab once. False if nothing is different now.
    pub fn found_request(&mut self, place: OpensRequest) -> bool {
        self.paned.found_request(place)
    }

    pub fn focus_pane(&mut self, pane: &PaneId) {
        self.paned.focus(pane);
    }

    /// Goes to it in this pane. If it is open in another one, it moves here.
    pub fn go_to_in(&mut self, pane: &PaneId, subject: &Subject) {
        if self.paned.pane_of(subject) != Some(pane) {
            if subject.fits(self.paned.dock_of(pane)) {
                self.paned.focus(pane);
            }
            self.paned.add_in(pane, subject.clone());
            if self.paned.pane_of(subject) != Some(pane) {
                self.paned.bring(subject, pane);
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
    /// terminals first, so the last one decides where the user goes. The explorer
    /// only closes, and keeps them.
    pub fn close_pane(&mut self, pane: &PaneId) {
        if self.paned.dock_of(pane) == Dock::Explorer {
            self.paned.close_pane(pane);
        } else if self.paned.panes().is_split() {
            let mut tabs = self.paned.row(pane).to_vec();
            tabs.sort_by_key(|tab| match tab {
                Subject::Agent(_) => 0,
                Subject::Terminal(_) => 1,
                _ => 2,
            });
            tabs.iter().for_each(|tab| self.remove(tab, Closes::ByUser));
            self.paned.close_pane(pane);
        }
    }

    /// The user moved a divider of this group. See [`moved`](crate::moved).
    pub fn resize(&mut self, group: &GroupId, shares: &[f64]) {
        self.paned.resize(group, shares);
    }
}
