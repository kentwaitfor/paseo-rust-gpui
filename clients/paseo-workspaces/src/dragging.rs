//! Where a tab goes that the user drags over the panes of a workspace.
//!
//! It is as in dnd-kit, which the original uses for this. Everything is in points of the window.

use std::collections::BTreeMap;

use crate::drops::{DropPlace, Insertion};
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

    fn from_corners(self, to: (f64, f64)) -> f64 {
        [self.left, self.right()]
            .iter()
            .flat_map(|x| [self.top, self.bottom()].map(|y| distance((*x, y), to)))
            .sum()
    }
}

fn distance(one: (f64, f64), other: (f64, f64)) -> f64 {
    (one.0 - other.0).hypot(one.1 - other.1)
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
}

#[derive(Clone, Copy)]
enum Target<'a> {
    Tab(&'a PaneId, usize),
    Content(&'a PaneId),
}

impl TabPlaces {
    /// `held` is where the picture of the dragged tab is. It is another place than that of the
    /// pointer, and has the last word on the side of a tab or a pane. Nothing happens at `None`.
    pub fn drop_of(&self, tab: &Subject, pointer: (f64, f64), held: Spot) -> Option<TabDrop> {
        match self.target(pointer, held)? {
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

    /// The tab under the pointer or, without one, the pane. If neither is there, the nearest of
    /// them all.
    fn target(&self, pointer: (f64, f64), held: Spot) -> Option<Target<'_>> {
        let tabs = self.rows.iter().flat_map(|(pane, row)| {
            let spots = row.iter().enumerate();
            spots.map(move |(at, (_, spot))| (Target::Tab(pane, at), *spot))
        });
        let contents = self.contents.iter();
        let contents = contents.map(|(pane, spot)| (Target::Content(pane), *spot));
        let under = |(_, spot): &(Target<'_>, Spot)| spot.has(pointer);
        let to_corners = |spot: Spot| spot.from_corners(pointer);
        let to_middle = |spot: Spot| distance(spot.middle(), held.middle());
        nearest(tabs.clone().filter(under), to_corners)
            .or_else(|| nearest(contents.clone().filter(under), to_corners))
            .or_else(|| nearest(tabs.chain(contents), to_middle))
    }
}

fn nearest<'a>(
    targets: impl Iterator<Item = (Target<'a>, Spot)>,
    far: impl Fn(Spot) -> f64,
) -> Option<Target<'a>> {
    let nearest = targets.min_by(|(_, one), (_, other)| far(*one).total_cmp(&far(*other)));
    nearest.map(|(target, _)| target)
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
        places().drop_of(&tab("a"), (x, y), held)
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
        let drop = places().drop_of(&tab("a"), (510., 114.), held);
        assert_eq!(drop, None, "it is still over the other pane");
        let held = spot(104., 4., 100., 28.);
        let drop = places().drop_of(&tab("a"), (110., 18.), held);
        assert_eq!(drop, in_row("left", 2, 1));
    }

    #[test]
    fn elsewhere_the_nearest_one_takes_it() {
        assert_eq!(drop_at(350., 10.), in_row("left", 2, 1));
        assert_eq!(drop_at(-100., 236.), None, "but it has to be over a pane");
        let none = TabPlaces::default();
        let held = spot(0., 0., 1., 1.);
        assert_eq!(none.drop_of(&tab("a"), (0., 0.), held), None);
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
