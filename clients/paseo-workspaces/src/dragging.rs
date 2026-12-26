//! Where a tab goes that the user drags over the panes of a workspace.
//!
//! It is as in dnd-kit, which the original uses for this. Everything is in points of the window.

use std::collections::BTreeMap;

use crate::drops::{DropPlace, Insertion};
use crate::launching::Dock;
use crate::panes::PaneId;
use crate::tabs::Subject;

/// Where something is that is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Spot {
    fn right(self) -> f64 {
        self.left + self.width
    }

    fn bottom(self) -> f64 {
        self.top + self.height
    }

    fn middle(self) -> (f64, f64) {
        (self.left + self.width / 2., self.top + self.height / 2.)
    }

    fn has(self, (x, y): (f64, f64)) -> bool {
        (self.left..=self.right()).contains(&x) && (self.top..=self.bottom()).contains(&y)
    }

    fn corners(self) -> [(f64, f64); 4] {
        let (right, bottom) = (self.right(), self.bottom());
        [
            (self.left, self.top),
            (right, self.top),
            (self.left, bottom),
            (right, bottom),
        ]
    }
}

fn distance(one: (f64, f64), other: (f64, f64)) -> f64 {
    (one.0 - other.0).hypot(one.1 - other.1)
}

/// A key that moves a dragged tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// How far a row of tabs has scrolled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolled {
    /// Where the row begins in the window.
    pub left: f64,
    pub width: f64,
    /// How far, and how far it can.
    pub by: f64,
    pub most: f64,
}

/// What a key does with a dragged tab.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// The left and the upper end of its picture.
    pub to: (f64, f64),
    /// The row of this pane has scrolled this far then.
    pub scrolls: Option<(PaneId, f64)>,
    /// The row for the next key.
    pub row: Option<PaneId>,
}

/// What happens to a dragged tab if the user lets it go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabDrop {
    /// It goes between the tabs of this pane.
    InRow { pane: PaneId, place: Insertion },
    /// It is over what this pane shows.
    On { pane: PaneId, place: DropPlace },
}

/// Where the tabs and the contents of all panes are.
#[derive(Debug, Clone, Default)]
pub struct TabPlaces {
    /// The tabs of a pane in their order, also those that are scrolled out of sight. Each has half
    /// of the space between two of them on both sides.
    pub rows: BTreeMap<PaneId, Vec<(Subject, Spot)>>,
    /// What is below the tabs.
    pub contents: BTreeMap<PaneId, Spot>,
    /// The pane that is the explorer. It has a row here and no content, because that takes no tabs.
    pub explorer: Option<PaneId>,
    /// In a narrow window, a tab only changes its place in its row.
    pub is_narrow: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target<'a> {
    Tab(&'a PaneId, usize),
    Content(&'a PaneId),
}

impl<'a> Target<'a> {
    /// The pane, if it is one of its tabs.
    const fn row(self) -> Option<&'a PaneId> {
        match self {
            Self::Tab(pane, _) => Some(pane),
            Self::Content(_) => None,
        }
    }
}

impl TabPlaces {
    /// `held` is where the picture of the dragged tab is. It is another place than that of the
    /// pointer, and has the last word on the side of a tab or a pane. The keyboard has no pointer.
    /// Nothing happens at `None`.
    pub fn drop_of(
        &self,
        tab: &Subject,
        pointer: Option<(f64, f64)>,
        held: Spot,
    ) -> Option<TabDrop> {
        let target = self.target(pointer, held)?;
        if !self.takes(target, tab) {
            return None;
        }
        match target {
            Target::Tab(pane, over) => {
                let row = &self.rows[pane];
                let is_after = held.middle().0 >= row[over].1.middle().0;
                let from = row.iter().position(|(own, _)| own == tab);
                Some(TabDrop::InRow {
                    pane: pane.clone(),
                    place: Insertion::new(over, is_after, from),
                })
            }
            Target::Content(pane) => {
                let spot = self.contents[pane];
                let (x, y) = held.middle();
                spot.has((x, y)).then(|| TabDrop::On {
                    pane: pane.clone(),
                    place: DropPlace::at((x - spot.left, y - spot.top), (spot.width, spot.height)),
                })
            }
        }
    }

    /// Where an arrow key brings the picture of a dragged tab: to the nearest tab or pane on that
    /// side. `None` if there is none. `scrolled` tells about the row of a pane.
    ///
    /// `row` is the one that scrolls if it has to, at first that of the tab itself. A row counts only
    /// if it has no room for its tabs. In Paseo it is
    /// not always the one below the tab, because dnd-kit looks again only once it has changed.
    pub fn step(
        &self,
        tab: &Subject,
        arrow: Arrow,
        held: Spot,
        row: Option<PaneId>,
        scrolled: impl Fn(&PaneId) -> Option<Scrolled>,
    ) -> Option<Step> {
        let over = self.target(None, held)?;
        // Paseo only lets a row scroll if its tabs have no room.
        let scrolling = |target: Target<'_>| {
            let has_more = |pane: &&PaneId| scrolled(pane).is_some_and(|row| row.most > 0.);
            target.row().filter(has_more).cloned()
        };
        let is_there = |spot: Spot| match arrow {
            Arrow::Left => spot.left < held.left,
            Arrow::Right => spot.left > held.left,
            Arrow::Up => spot.top < held.top,
            Arrow::Down => spot.top > held.top,
        };
        let far = |spot: Spot| {
            let corners = spot.corners().into_iter().zip(held.corners());
            corners.map(|(one, other)| distance(one, other)).sum()
        };
        let there = || self.targets().filter(|(_, spot)| is_there(*spot));
        let others = there().filter(|(target, _)| *target != over);
        // One that it is over already is only the goal without another one.
        let (goal, spot) = nearest(others, far).or_else(|| nearest(there(), far))?;
        let mut to = (spot.left, spot.top);
        if let Target::Tab(pane, at) = goal {
            let from = self.rows[pane].iter().position(|(own, _)| own == tab);
            if row == scrolling(goal) && from.is_some_and(|from| from < at) {
                // It ends where that tab ends. If neither side is as long, it begins there.
                let by = (held.width - spot.width, held.height - spot.height);
                if by.0 == 0. || by.1 == 0. {
                    to = (to.0 - by.0, to.1 - by.1);
                }
            }
        }
        let mut scrolls = None;
        if let Some((pane, own)) = row.as_ref().and_then(|pane| Some((pane, scrolled(pane)?))) {
            let (at, moved) = own.follow(arrow, (held.left, held.top), to);
            to = moved;
            scrolls = (at != own.by).then(|| (pane.clone(), at));
        }
        let row = if scrolls.is_none() && scrolling(over) == row {
            row
        } else {
            let (left, top) = to;
            let over = self.target(None, Spot { left, top, ..held });
            over.and_then(scrolling)
        };
        Some(Step { to, scrolls, row })
    }

    fn takes(&self, target: Target<'_>, tab: &Subject) -> bool {
        let (Target::Tab(pane, _) | Target::Content(pane)) = target;
        let dock = match self.explorer.as_ref() == Some(pane) {
            true => Dock::Explorer,
            false => Dock::Main,
        };
        let is_own = |pane| self.rows[pane].iter().any(|(own, _)| own == tab);
        tab.fits(dock) && (!self.is_narrow || target.row().is_some_and(is_own))
    }

    fn targets(&self) -> impl Iterator<Item = (Target<'_>, Spot)> + Clone {
        let tabs = self.rows.iter().flat_map(|(pane, row)| {
            let spots = row.iter().enumerate();
            spots.map(move |(at, (_, spot))| (Target::Tab(pane, at), *spot))
        });
        let contents = self.contents.iter();
        tabs.chain(contents.map(|(pane, spot)| (Target::Content(pane), *spot)))
    }

    /// The tab under the pointer or, without one, the pane. If neither is there, the nearest of
    /// them all.
    fn target(&self, pointer: Option<(f64, f64)>, held: Spot) -> Option<Target<'_>> {
        let under = pointer.and_then(|pointer| {
            let under = self.targets().filter(|(_, spot)| spot.has(pointer));
            let far = |spot: Spot| {
                let corners = spot.corners().into_iter();
                corners.map(|corner| distance(corner, pointer)).sum()
            };
            let tabs = under.clone().filter(|(target, _)| target.row().is_some());
            nearest(tabs, far).or_else(|| nearest(under, far))
        });
        let to_middle = |spot: Spot| distance(spot.middle(), held.middle());
        let nearest = under.or_else(|| nearest(self.targets(), to_middle));
        nearest.map(|(target, _)| target)
    }
}

impl Scrolled {
    /// The picture of a tab over this row wants to go `from` a place `to` another one. How far the
    /// row has scrolled then, and where the picture is.
    fn follow(self, arrow: Arrow, from: (f64, f64), to: (f64, f64)) -> (f64, (f64, f64)) {
        let (start, end) = (self.left, self.left + self.width);
        let half = self.width / 2.;
        let (can_scroll, seen) = match arrow {
            Arrow::Right => (self.by < self.most, to.0.max(start).min(end - half)),
            Arrow::Left => (self.by > 0., to.0.max(start + half).min(end)),
            Arrow::Up | Arrow::Down => return (self.by, to),
        };
        if !can_scroll || seen == to.0 {
            return (self.by, to);
        }
        let wanted = self.by + to.0 - from.0;
        let has_room = match arrow {
            Arrow::Left => wanted >= 0.,
            _ => wanted <= self.most,
        };
        if has_room && to.1 == from.1 {
            // The row goes there instead.
            return (wanted, from);
        }
        let at = wanted.clamp(0., self.most);
        (at, (to.0 + self.by - at, to.1))
    }
}

fn nearest<'a>(
    targets: impl Iterator<Item = (Target<'a>, Spot)>,
    far: impl Fn(Spot) -> f64,
) -> Option<(Target<'a>, Spot)> {
    targets.min_by(|(_, one), (_, other)| far(*one).total_cmp(&far(*other)))
}

/// How fast a row of tabs scrolls while the pointer is `at` this place in its `width`, in points for
/// each second. It only scrolls to a side to which the pointer has moved since the drag started,
/// `went` to the left or to the right.
pub fn row_speed(at: f64, width: f64, went: (bool, bool)) -> f64 {
    /// How much of the width at each end makes it scroll.
    const PART: f64 = 0.2;
    /// Where the pointer is at the very end. Beyond that, it is faster.
    const AT_END: f64 = 10. / 0.005;
    let part = width * PART;
    if part <= 0. {
        return 0.;
    }
    if at >= width - part {
        let is_wanted = f64::from(u8::from(went.1));
        (at - (width - part)) / part * AT_END * is_wanted
    } else if at <= part {
        let is_wanted = f64::from(u8::from(went.0));
        (at - part) / part * AT_END * is_wanted
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::Side;

    fn pane(name: &str) -> PaneId {
        PaneId(name.into())
    }

    fn tab(name: &str) -> Subject {
        Subject::Terminal(name.into())
    }

    fn spot(left: f64, top: f64, width: f64, height: f64) -> Spot {
        Spot {
            left,
            top,
            width,
            height,
        }
    }

    /// Two panes beside each other, each with two tabs of 100 points and a content of 500 x 400.
    fn places() -> TabPlaces {
        let mut places = TabPlaces::default();
        for (name, left, tabs) in [("left", 0., ["a", "b"]), ("right", 501., ["c", "d"])] {
            let tabs = tabs.iter().zip([4., 104.]);
            let tabs = tabs.map(|(own, far)| (tab(own), spot(left + far, 4., 100., 28.)));
            places.rows.insert(pane(name), tabs.collect());
            let content = spot(left, 36., 500., 400.);
            places.contents.insert(pane(name), content);
        }
        places
    }

    /// The user took hold of the first tab in its middle and is at this point now.
    fn drop_at(x: f64, y: f64) -> Option<TabDrop> {
        let held = spot(x - 50., y - 14., 100., 28.);
        places().drop_of(&tab("a"), Some((x, y)), held)
    }

    fn in_row(name: &str, mark: usize, index: usize) -> Option<TabDrop> {
        let place = Insertion { mark, index };
        let pane = pane(name);
        Some(TabDrop::InRow { pane, place })
    }

    fn on(name: &str, place: DropPlace) -> Option<TabDrop> {
        let pane = pane(name);
        Some(TabDrop::On { pane, place })
    }

    #[test]
    fn a_tab_goes_before_or_after_the_one_under_the_pointer() {
        assert_eq!(drop_at(150., 18.), in_row("left", 1, 0));
        assert_eq!(drop_at(154., 18.), in_row("left", 2, 1));
        assert_eq!(drop_at(520., 18.), in_row("right", 0, 0));
        assert_eq!(drop_at(700., 18.), in_row("right", 2, 2));
    }

    #[test]
    fn what_a_pane_shows_takes_it_at_a_side_or_in_the_middle() {
        assert_eq!(drop_at(750., 236.), on("right", DropPlace::Middle));
        let left = DropPlace::Beside(Side::Left);
        assert_eq!(drop_at(510., 236.), on("right", left));
        let below = DropPlace::Beside(Side::Below);
        assert_eq!(drop_at(250., 430.), on("left", below));
    }

    #[test]
    fn its_picture_decides_about_the_side_of_what_the_pointer_is_over() {
        let held = spot(200., 100., 100., 28.);
        let drop = places().drop_of(&tab("a"), Some((510., 114.)), held);
        assert_eq!(drop, None, "it is still over the other pane");
        let held = spot(104., 4., 100., 28.);
        let drop = places().drop_of(&tab("a"), Some((110., 18.)), held);
        assert_eq!(drop, in_row("left", 2, 1));
    }

    #[test]
    fn elsewhere_the_nearest_one_takes_it() {
        assert_eq!(drop_at(350., 10.), in_row("left", 2, 1));
        assert_eq!(drop_at(-10., 430.), None, "but it has to be over a pane");
        let none = TabPlaces::default();
        let held = spot(0., 0., 1., 1.);
        assert_eq!(none.drop_of(&tab("a"), Some((0., 0.)), held), None);
    }

    #[test]
    fn a_row_scrolls_at_its_ends() {
        let went = (true, true);
        assert_eq!(row_speed(250., 500., went), 0.);
        assert_eq!(row_speed(500., 500., went), 2000.);
        assert_eq!(row_speed(450., 500., went), 1000.);
        assert_eq!(row_speed(-100., 500., went), -4000.);
        assert_eq!(row_speed(0., 500., (false, true)), 0.);
        assert_eq!(row_speed(500., 500., (true, false)), 0.);
    }
}
