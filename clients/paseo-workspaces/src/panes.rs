//! The panes of an open workspace: beside each other and below each other, each with tabs of its
//! own.
//!
//! They are kept as Paseo keeps them, with the docked pane for files and changes among them. That
//! one is drawn elsewhere and never has the focus here.

use std::collections::{BTreeMap, BTreeSet};

/// What Paseo calls it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaneId(pub String);

/// What Paseo calls it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Row,
    Column,
}

/// Where something is, seen from a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl Side {
    const fn direction(self) -> Direction {
        match self {
            Self::Left | Self::Right => Direction::Row,
            Self::Above | Self::Below => Direction::Column,
        }
    }

    const fn is_after(self) -> bool {
        matches!(self, Self::Right | Self::Below)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Pane(PaneId),
    Group(Group),
}

/// Two or more nodes that share a place.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    id: GroupId,
    direction: Direction,
    parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub node: Node,
    /// How much of the group it takes. Together, those of a group are 1.
    pub share: f64,
}

/// No part of a group can be made smaller by hand.
const LEAST: f64 = 0.1;
/// With the outermost group and the panes in the innermost one.
const DEEPEST: usize = 5;

impl Group {
    /// What is left if there are fewer than two parts. Shares that make no sense count as 1.
    pub fn node(id: GroupId, direction: Direction, mut parts: Vec<Part>) -> Option<Node> {
        if parts.len() < 2 {
            return parts.pop().map(|part| part.node);
        }
        let mut group = Self {
            id,
            direction,
            parts,
        };
        group.fill();
        Some(Node::Group(group))
    }

    pub const fn id(&self) -> &GroupId {
        &self.id
    }

    pub const fn direction(&self) -> Direction {
        self.direction
    }

    /// From left to right, or from top to bottom.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    fn fill(&mut self) {
        let shares = filled(self.parts.iter().map(|part| part.share));
        for (part, share) in self.parts.iter_mut().zip(shares) {
            part.share = share;
        }
    }
}

impl Node {
    fn depth(&self) -> usize {
        match self {
            Self::Pane(_) => 1,
            Self::Group(group) => {
                let depths = group.parts.iter().map(|part| part.node.depth());
                1 + depths.max().unwrap_or(0)
            }
        }
    }

    /// From left to right and from top to bottom.
    pub fn panes(&self) -> Vec<&PaneId> {
        match self {
            Self::Pane(id) => vec![id],
            Self::Group(group) => {
                let panes = group.parts.iter().flat_map(|part| part.node.panes());
                panes.collect()
            }
        }
    }

    fn groups(&self) -> Vec<&GroupId> {
        match self {
            Self::Pane(_) => vec![],
            Self::Group(group) => {
                let inner = group.parts.iter().flat_map(|part| part.node.groups());
                [&group.id].into_iter().chain(inner).collect()
            }
        }
    }

    fn is(&self, pane: &PaneId) -> bool {
        matches!(self, Self::Pane(own) if own == pane)
    }

    /// Puts `new` beside `pane`, which gives half of its place. `around` is for the group that this
    /// may need. False if `pane` is not here.
    fn put_beside(&mut self, pane: &PaneId, side: Side, new: &PaneId, around: &GroupId) -> bool {
        match self {
            Self::Pane(own) if own == pane => {
                let half = |pane: &PaneId| Part {
                    node: Self::Pane(pane.clone()),
                    share: 0.5,
                };
                let parts = match side.is_after() {
                    true => vec![half(pane), half(new)],
                    false => vec![half(new), half(pane)],
                };
                *self = Self::Group(Group {
                    id: around.clone(),
                    direction: side.direction(),
                    parts,
                });
            }
            Self::Pane(_) => return false,
            Self::Group(group) => {
                let at = group.parts.iter().position(|part| part.node.is(pane));
                if let Some(at) = at.filter(|_| group.direction == side.direction()) {
                    let share = group.parts[at].share / 2.;
                    group.parts[at].share = share;
                    let part = Part {
                        node: Self::Pane(new.clone()),
                        share,
                    };
                    group.parts.insert(at + usize::from(side.is_after()), part);
                } else {
                    let mut parts = group.parts.iter_mut();
                    if !parts.any(|part| part.node.put_beside(pane, side, new, around)) {
                        return false;
                    }
                }
                // The original does it too, and of panes that are equally near, the last digits of
                // the shares decide.
                group.fill();
            }
        }
        true
    }

    /// Without this pane, and without the groups that they leave with a single part. `None` if
    /// nothing is left.
    pub(crate) fn without(&self, pane: &PaneId) -> Option<Self> {
        match self {
            Self::Pane(own) => (own != pane).then(|| self.clone()),
            Self::Group(_) if !self.panes().contains(&pane) => Some(self.clone()),
            Self::Group(group) => {
                let parts = group.parts.iter().filter_map(|part| {
                    Some(Part {
                        node: part.node.without(pane)?,
                        share: part.share,
                    })
                });
                Group::node(group.id.clone(), group.direction, parts.collect())
            }
        }
    }

    /// The nearest pane before it, or else after it, in the innermost group that has one.
    fn nearest(&self, pane: &PaneId, is_open: &impl Fn(&PaneId) -> bool) -> Option<PaneId> {
        let Self::Group(group) = self else {
            return None;
        };
        let at = (group.parts.iter()).position(|part| part.node.panes().contains(&pane))?;
        let inner = group.parts[at].node.nearest(pane, is_open);
        let in_part = |part: &Part, is_last: bool| {
            let panes = part.node.panes().into_iter().filter(|id| is_open(id));
            let mut panes: Vec<_> = panes.cloned().collect();
            if is_last {
                panes.pop()
            } else {
                panes.into_iter().next()
            }
        };
        inner
            .or_else(|| (group.parts[..at].iter().rev()).find_map(|part| in_part(part, true)))
            .or_else(|| (group.parts[at + 1..].iter()).find_map(|part| in_part(part, false)))
    }

    fn places<'a>(&'a self, within: Area, into: &mut Vec<(&'a PaneId, Area)>) {
        match self {
            Self::Pane(id) => into.push((id, within)),
            Self::Group(group) => {
                let mut start = 0.;
                for part in &group.parts {
                    let end = start + part.share;
                    part.node
                        .places(within.part(group.direction, start, end), into);
                    start = end;
                }
            }
        }
    }
}

/// A part of the whole place, whose sides are from 0 to 1.
#[derive(Debug, Clone, Copy)]
struct Area {
    across: Span,
    down: Span,
}

#[derive(Debug, Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    const WHOLE: Self = Self { start: 0., end: 1. };

    fn part(self, start: f64, end: f64) -> Self {
        let size = self.end - self.start;
        Self {
            start: self.start + size * start,
            end: self.start + size * end,
        }
    }

    fn gap(self, other: Self) -> f64 {
        (self.start - other.end).max(other.start - self.end).max(0.)
    }

    fn overlap(self, other: Self) -> f64 {
        (self.end.min(other.end) - self.start.max(other.start)).max(0.)
    }

    fn between_centers(self, other: Self) -> f64 {
        (f64::midpoint(self.start, self.end) - f64::midpoint(other.start, other.end)).abs()
    }
}

impl Area {
    const WHOLE: Self = Self {
        across: Span::WHOLE,
        down: Span::WHOLE,
    };

    fn part(self, direction: Direction, start: f64, end: f64) -> Self {
        match direction {
            Direction::Row => Self {
                across: self.across.part(start, end),
                ..self
            },
            Direction::Column => Self {
                down: self.down.part(start, end),
                ..self
            },
        }
    }

    /// How far another one is on this side, and how well it fits. The least is the best. `None` if
    /// it is not on this side.
    fn rank(self, side: Side, other: Self) -> Option<[f64; 4]> {
        const TOLERANCE: f64 = 0.000_001;
        let distance = match side {
            Side::Left => self.across.start - other.across.end,
            Side::Right => other.across.start - self.across.end,
            Side::Above => self.down.start - other.down.end,
            Side::Below => other.down.start - self.down.end,
        };
        let (own, other) = match side.direction() {
            Direction::Row => (self.down, other.down),
            Direction::Column => (self.across, other.across),
        };
        (distance >= -TOLERANCE).then(|| {
            [
                distance,
                own.gap(other),
                -own.overlap(other),
                own.between_centers(other),
            ]
        })
    }
}

/// How far the names of new panes and groups are counted. This is nothing that people see, so panes
/// with different counts can be the same.
#[derive(Debug, Clone, Copy, Default)]
struct Count(u32);

impl PartialEq for Count {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The panes of a workspace, of which one has the focus. There is always one.
#[derive(Debug, Clone, PartialEq)]
pub struct Panes {
    root: Node,
    docked: Option<PaneId>,
    focused: PaneId,
    /// What the user made of the groups. It counts as long as a group has as many parts.
    shares: BTreeMap<GroupId, Vec<f64>>,
    named: Count,
}

impl Panes {
    /// The pane that a workspace starts with. It stays when its last tab closes.
    pub const MAIN: &str = "main";
    const DOCKED: &str = "explorer";
    const OUTERMOST: &str = "workspace-root";
    const SHARES: [f64; 2] = [0.78, 0.22];

    /// As a workspace starts.
    pub fn new() -> Self {
        let main = PaneId(Self::MAIN.into());
        let docked = PaneId(Self::DOCKED.into());
        let part = |pane: &PaneId, share| Part {
            node: Node::Pane(pane.clone()),
            share,
        };
        let root = Node::Group(Group {
            id: GroupId(Self::OUTERMOST.into()),
            direction: Direction::Row,
            parts: vec![part(&main, Self::SHARES[0]), part(&docked, Self::SHARES[1])],
        });
        Self {
            root,
            docked: Some(docked),
            focused: main,
            shares: BTreeMap::new(),
            named: Count::default(),
        }
    }

    /// As they were kept. `None` if a pane or a group is there twice, or if there is none but the
    /// docked one. Without a focus that makes sense, the first pane has it.
    pub fn kept(
        root: Node,
        docked: Option<PaneId>,
        focused: Option<&PaneId>,
        shares: BTreeMap<GroupId, Vec<f64>>,
    ) -> Option<Self> {
        let (panes, groups) = (root.panes(), root.groups());
        if panes.iter().collect::<BTreeSet<_>>().len() < panes.len()
            || groups.iter().collect::<BTreeSet<_>>().len() < groups.len()
        {
            return None;
        }
        let mut open = panes
            .into_iter()
            .filter(|pane| Some(*pane) != docked.as_ref());
        let first = open.next()?;
        let focused = focused
            .filter(|focused| *focused == first || open.any(|pane| pane == *focused))
            .unwrap_or(first)
            .clone();
        Some(Self {
            root,
            docked,
            focused,
            shares,
            named: Count::default(),
        })
    }

    /// With the docked pane, as they are kept.
    pub const fn root(&self) -> &Node {
        &self.root
    }

    pub const fn docked(&self) -> Option<&PaneId> {
        self.docked.as_ref()
    }

    /// What the user made of the groups, also of some that are gone.
    pub const fn shares(&self) -> &BTreeMap<GroupId, Vec<f64>> {
        &self.shares
    }

    pub const fn focused(&self) -> &PaneId {
        &self.focused
    }

    /// Without the docked one, from left to right and from top to bottom.
    pub fn open(&self) -> Vec<&PaneId> {
        let mut panes = self.root.panes();
        panes.retain(|pane| self.is_open(pane));
        panes
    }

    fn is_open(&self, pane: &PaneId) -> bool {
        Some(pane) != self.docked.as_ref()
    }

    fn has(&self, pane: &PaneId) -> bool {
        self.open().contains(&pane)
    }

    pub fn is_split(&self) -> bool {
        self.open().len() > 1
    }

    /// What is to draw, without the docked pane.
    pub fn canvas(&self) -> Node {
        let docked = self.docked.as_ref();
        let node = docked.and_then(|docked| self.root.without(docked));
        let mut node = node.unwrap_or_else(|| self.root.clone());
        self.share(&mut node);
        node
    }

    /// Without the docked pane, all parts of a group are as large as each other until the user
    /// changes that.
    fn share(&self, node: &mut Node) {
        let Node::Group(group) = node else {
            return;
        };
        let count = group.parts.len();
        let own = self.shares.get(&group.id);
        let own = own.filter(|shares| shares.len() == count);
        for (at, part) in group.parts.iter_mut().enumerate() {
            match own {
                Some(shares) => part.share = shares[at],
                None if self.docked.is_some() => part.share = 1. / count as f64,
                None => {}
            }
            self.share(&mut part.node);
        }
    }

    pub fn focus(&mut self, pane: &PaneId) {
        if self.has(pane) {
            self.focused = pane.clone();
        }
    }

    /// The pane that the workspace started with, or the first one without it.
    pub(crate) fn focus_first(&mut self) {
        let open = self.open();
        let main = open.iter().find(|pane| pane.0 == Self::MAIN);
        if let Some(first) = main.or(open.first()).map(|pane| (*pane).clone()) {
            self.focused = first;
        }
    }

    /// Puts the docked pane at the right of the one with the focus, if there is a place for it. Gives
    /// back its name, which is a new one then. As in the original, the user is in the first pane after
    /// it.
    pub(crate) fn dock_again(&mut self) -> Option<PaneId> {
        let (number, new, around) = self.new_names();
        let mut root = self.root.without(self.docked.as_ref()?)?;
        root.put_beside(&self.focused, Side::Right, &new, &around);
        if root.depth() <= DEEPEST {
            self.root = root;
            self.named = number;
            self.docked = Some(new);
        }
        self.focus_first();
        self.docked.clone()
    }

    /// Puts a new pane beside another one and gives it the focus. `None` if there is no such pane,
    /// or if the groups would be too deep in each other.
    pub fn split(&mut self, pane: &PaneId, side: Side) -> Option<PaneId> {
        if !self.has(pane) {
            return None;
        }
        let (number, new, around) = self.new_names();
        let mut root = self.root.clone();
        root.put_beside(pane, side, &new, &around);
        if root.depth() > DEEPEST {
            return None;
        }
        self.root = root;
        self.named = number;
        self.focused = new.clone();
        Some(new)
    }

    /// Puts a new pane at the right of all others, also of the docked one, and gives it the focus. `None`
    /// if the groups would be too deep in each other.
    pub(crate) fn split_all(&mut self) -> Option<PaneId> {
        let (number, new, around) = self.new_names();
        let parts = vec![
            Part {
                node: self.root.clone(),
                share: 0.7,
            },
            Part {
                node: Node::Pane(new.clone()),
                share: 0.3,
            },
        ];
        let root = Group::node(around, Direction::Row, parts)?;
        if root.depth() > DEEPEST {
            return None;
        }
        self.root = root;
        self.named = number;
        self.focused = new.clone();
        Some(new)
    }

    /// Names for a pane and a group. Paseo takes random ones. As there, none comes again after its
    /// pane has closed: a closed tab remembers its pane, and the shares of a group stay.
    fn new_names(&self) -> (Count, PaneId, GroupId) {
        let (panes, shares) = (self.root.panes(), &self.shares);
        let groups = self.root.groups();
        let mut names = (self.named.0 + 1..).map(|number| {
            let pane = PaneId(format!("pane_{number}"));
            let group = GroupId(format!("group_{number}"));
            (Count(number), pane, group)
        });
        names
            .find(|(_, pane, group)| {
                !(panes.contains(&pane) || groups.contains(&group) || shares.contains_key(group))
            })
            .expect("there are fewer panes than numbers")
    }

    /// Whether no other pane is nearer than the docked one.
    pub(crate) fn is_beside_docked(&self, pane: &PaneId) -> bool {
        let nearest = self.root.nearest(pane, &|_| true);
        nearest.is_some() && nearest == self.docked
    }

    /// The nearest pane gets its focus, or the first one if the docked one is the nearest. False if there is no such pane, or no other one.
    pub fn close(&mut self, pane: &PaneId) -> bool {
        if !self.has(pane) || !self.is_split() {
            return false;
        }
        let nearest = self.root.nearest(pane, &|pane| self.is_open(pane));
        let Some(root) = self.root.without(pane) else {
            return false;
        };
        self.root = root;
        if self.focused == *pane
            && let Some(nearest) = nearest
        {
            self.focused = nearest;
        }
        true
    }

    /// The user moved a divider of this group. See [`moved`].
    pub fn resize(&mut self, group: &GroupId, shares: &[f64]) {
        self.shares.insert(group.clone(), limited(shares));
    }

    /// The pane that is the nearest on this side of the one with the focus.
    pub fn neighbor(&self, side: Side) -> Option<&PaneId> {
        let mut places = Vec::new();
        self.root.places(Area::WHOLE, &mut places);
        places.retain(|(pane, _)| self.is_open(pane));
        let (_, own) = places.iter().find(|(pane, _)| **pane == self.focused)?;
        let others = places.iter().filter(|(pane, _)| **pane != self.focused);
        let ranked = others.filter_map(|(pane, area)| Some((own.rank(side, *area)?, *pane)));
        let best = ranked.min_by(|(one, first), (other, second)| {
            let ranks = one
                .iter()
                .zip(other)
                .map(|(one, other)| one.total_cmp(other));
            ranks
                .fold(std::cmp::Ordering::Equal, std::cmp::Ordering::then)
                .then(first.cmp(second))
        });
        best.map(|(_, pane)| pane)
    }
}

impl Default for Panes {
    fn default() -> Self {
        Self::new()
    }
}

/// The shares of a group after the divider behind the part `at` moved by this much of the group.
/// Only the two parts beside it change.
pub fn moved(shares: &[f64], at: usize, by: f64) -> Vec<f64> {
    let mut shares = shares.to_vec();
    if let Some([before, after]) = shares.get_mut(at..).and_then(|rest| rest.first_chunk_mut()) {
        let both = *before + *after;
        let least = LEAST.min(both / 2.);
        if both > 0. {
            *before = (*before + by).max(least).min(both - least);
            *after = both - *before;
        }
    }
    shares
}

/// Makes them 1 together.
fn filled(shares: impl Iterator<Item = f64>) -> Vec<f64> {
    let makes_sense = |share: &f64| share.is_finite() && *share > 0.;
    let shares: Vec<_> = shares
        .map(|share| Some(share).filter(makes_sense).unwrap_or(1.))
        .collect();
    let total: f64 = shares.iter().sum();
    shares.into_iter().map(|share| share / total).collect()
}

/// Makes them 1 together, with none below the least. The larger ones give what that takes.
fn limited(shares: &[f64]) -> Vec<f64> {
    let count = shares.len() as f64;
    let shares = filled(shares.iter().copied());
    if count * LEAST > 1. {
        return vec![1. / count; shares.len()];
    }
    let mut is_least = vec![false; shares.len()];
    loop {
        let fixed = is_least.iter().filter(|is_least| **is_least).count();
        let room = 1. - fixed as f64 * LEAST;
        let others = shares.iter().zip(&is_least);
        let others: f64 = others.filter(|(_, is)| !**is).map(|(share, _)| share).sum();
        let result = shares.iter().zip(&is_least).map(|(share, is_least)| {
            if *is_least {
                LEAST
            } else {
                share / others * room
            }
        });
        let result: Vec<_> = result.collect();
        let mut has_news = false;
        for (is_least, share) in is_least.iter_mut().zip(&result) {
            if !*is_least && *share < LEAST {
                *is_least = true;
                has_news = true;
            }
        }
        if !has_news {
            return filled(result.into_iter());
        }
    }
}
