//! Arrow keys move a dragged tab as in Paseo's app. `keyed-tabs.ts` recorded it there.

use std::collections::BTreeMap;

use paseo_workspaces::{Arrow, PaneId, Scrolled, Spot, Subject, TabDrop, TabPlaces};
use serde::Deserialize;

#[derive(Deserialize)]
struct Look {
    key: Option<String>,
    /// Where the picture of the dragged tab is.
    ghost: Option<[f64; 4]>,
    /// The tab with the focus.
    focus: Option<String>,
    panes: Vec<Pane>,
}

#[derive(Deserialize)]
struct Pane {
    tabs: Vec<Tab>,
    content: [f64; 4],
    /// Where it begins, how wide it is, how far it has scrolled, and how far it can.
    row: [f64; 4],
    /// The middle of the mark for the dragged tab.
    mark: Option<f64>,
}

#[derive(Deserialize)]
struct Tab {
    name: String,
    spot: [f64; 4],
}

const fn spot([left, top, width, height]: [f64; 4]) -> Spot {
    Spot {
        left,
        top,
        width,
        height,
    }
}

fn pane(at: usize) -> PaneId {
    PaneId(at.to_string())
}

fn tab(name: &str) -> Subject {
    Subject::Terminal(name.into())
}

impl Look {
    fn places(&self) -> TabPlaces {
        let panes = || self.panes.iter().enumerate();
        let row = |own: &Pane| {
            let tabs = own.tabs.iter();
            tabs.map(|own| (tab(&own.name), spot(own.spot))).collect()
        };
        TabPlaces {
            rows: panes().map(|(at, own)| (pane(at), row(own))).collect(),
            contents: panes()
                .map(|(at, own)| (pane(at), spot(own.content)))
                .collect(),
            ..TabPlaces::default()
        }
    }

    fn scrolled(&self, id: &PaneId) -> Option<Scrolled> {
        let own = self.panes.get(id.0.parse::<usize>().ok()?)?;
        let [left, width, by, most] = own.row;
        Some(Scrolled {
            left,
            width,
            by,
            most,
        })
    }

    fn names(&self) -> Vec<Vec<String>> {
        let row = |own: &Pane| own.tabs.iter().map(|tab| tab.name.clone()).collect();
        self.panes.iter().map(row).collect()
    }
}

/// Where Paseo draws something that belongs here. It moves by whole points from where it was.
fn drawn(to: (f64, f64), from: Spot) -> (f64, f64) {
    let near = |to: f64, from: f64| from + (to - from + 0.5).floor();
    (near(to.0, from.left), near(to.1, from.top))
}

#[test]
fn keys_bring_a_tab_to_the_same_places_as_in_paseo() {
    let stories: Vec<Vec<Look>> =
        serde_json::from_str(include_str!("original-keyed-tabs.json")).expect("stories");
    let (mut steps, mut drops) = (0, 0);
    for (number, story) in stories.iter().enumerate() {
        let [start, lifted, ..] = &story[..] else {
            panic!("story {number} is too short");
        };
        let own = start.focus.as_deref().expect("a tab with the focus");
        let mut tabs = start.panes.iter().flat_map(|pane| &pane.tabs);
        let from = tabs.find(|tab| tab.name == own).expect("the tab").spot;
        let from = spot(from);
        let [_, _, width, height] = lifted.ghost.expect("it is in the air");
        let mut held = Spot {
            width,
            height,
            ..from
        };
        let is_own = |pane: &Pane| pane.tabs.iter().any(|tab| tab.name == own);
        let row = start.panes.iter().position(is_own);
        let mut row = row.filter(|at| start.panes[*at].row[3] > 0.).map(pane);
        let mut drop = lifted.places().drop_of(&tab(own), None, held);
        for (at, pair) in story.windows(2).enumerate().skip(1) {
            let [before, after] = pair else {
                unreachable!("there are two");
            };
            let here = format!("story {number}, key {at}");
            let arrow = match after.key.as_deref() {
                Some("ArrowLeft") => Arrow::Left,
                Some("ArrowRight") => Arrow::Right,
                Some("ArrowUp") => Arrow::Up,
                Some("ArrowDown") => Arrow::Down,
                Some("Tab") => {
                    let mut rows = before.names();
                    if let Some(TabDrop::InRow { pane, place }) = &drop {
                        for row in &mut rows {
                            row.retain(|name| name != own);
                        }
                        let row = pane.0.parse::<usize>().expect("a number");
                        rows[row].insert(place.index, own.into());
                    }
                    // A page to choose something new makes room for a tab.
                    let is_new = |name: &String| name.chars().all(char::is_uppercase);
                    for row in rows.iter_mut().filter(|row| row.len() > 1) {
                        row.retain(|name| !is_new(name));
                    }
                    if !is_new(&own.into()) {
                        assert_eq!(rows, after.names(), "{here}");
                        drops += 1;
                    }
                    break;
                }
                // From then on something else may have the focus.
                Some("Space" | "Enter") => break,
                _ => continue,
            };
            let scrolled = |pane: &PaneId| before.scrolled(pane);
            let step = before
                .places()
                .step(&tab(own), arrow, held, row.clone(), scrolled);
            let mut by: BTreeMap<PaneId, f64> = (0..before.panes.len())
                .map(|at| (pane(at), before.panes[at].row[2]))
                .collect();
            if let Some(step) = step {
                (held.left, held.top) = step.to;
                row = step.row;
                by.extend(step.scrolls);
            }
            let [left, top, ..] = after.ghost.expect("it is in the air");
            assert_eq!(drawn((held.left, held.top), from), (left, top), "{here}");
            let shown = after.panes.iter().map(|pane| pane.row[2]);
            assert!(by.into_values().eq(shown), "{here}");
            drop = after.places().drop_of(&tab(own), None, held);
            for (at, own) in after.panes.iter().enumerate() {
                let ends = own.tabs.iter().map(|tab| tab.spot[0]);
                let last = own.tabs.last().map(|tab| tab.spot[0] + tab.spot[2]);
                let ends: Vec<f64> = ends.chain(last).collect();
                let mark = match &drop {
                    Some(TabDrop::InRow { pane: over, place }) if *over == pane(at) => {
                        Some(ends[place.mark])
                    }
                    _ => None,
                };
                assert_eq!(mark, own.mark, "{here}");
            }
            steps += 1;
        }
    }
    assert!(steps >= 80 && drops >= 6, "{steps} steps, {drops} drops");
}
