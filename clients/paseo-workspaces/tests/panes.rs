//! Compares what becomes of the panes of a workspace with what the original app makes of them.
//! `compare/record-panes.mjs` recorded it.

use std::collections::{BTreeMap, BTreeSet};

use paseo_workspaces::{Direction, GroupId, Node, PaneGroup, PaneId, Panes, Part, Side, moved};
use serde::Deserialize;

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    told: Told,
    root: Tree,
    canvas: Tree,
    focused: String,
    next: BTreeMap<String, Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Told {
    Split {
        pane: String,
        position: String,
    },
    Close(String),
    Focus(String),
    Resize {
        group: String,
        index: usize,
        by: f64,
    },
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Tree {
    Pane(String),
    Group {
        id: String,
        direction: String,
        sizes: Vec<f64>,
        children: Vec<Self>,
    },
}

fn side(name: &str) -> Side {
    match name {
        "left" => Side::Left,
        "right" => Side::Right,
        "top" | "up" => Side::Above,
        "bottom" | "down" => Side::Below,
        _ => panic!("no side: {name}"),
    }
}

fn is_same(node: &Node, tree: &Tree) -> bool {
    match (node, tree) {
        (Node::Pane(pane), Tree::Pane(id)) => pane.0 == *id,
        (Node::Group(group), Tree::Group { id, .. }) => {
            let Tree::Group {
                direction,
                sizes,
                children,
                ..
            } = tree
            else {
                return false;
            };
            let own = match group.direction() {
                Direction::Row => "horizontal",
                Direction::Column => "vertical",
            };
            let parts = group.parts();
            let mut pairs = parts.iter().zip(sizes).zip(children);
            group.id().0 == *id
                && own == direction
                && parts.len() == children.len()
                && pairs.all(|((part, size), child)| {
                    (part.share - size).abs() < 1e-9 && is_same(&part.node, child)
                })
        }
        _ => false,
    }
}

fn shares_of(node: &Node, id: &str) -> Option<Vec<f64>> {
    let Node::Group(group) = node else {
        return None;
    };
    if group.id().0 == id {
        return Some(group.parts().iter().map(|part| part.share).collect());
    }
    let mut parts = group.parts().iter();
    parts.find_map(|part| shares_of(&part.node, id))
}

/// Which of our panes and groups are which of the recorded ones. The recording takes a name again once
/// it is free, and we never do.
struct Names {
    /// Ours, by those of the recording. Only of what is there.
    ours: BTreeMap<String, String>,
    /// All of ours that there ever were.
    used: BTreeSet<String>,
}

impl Names {
    fn new() -> Self {
        // These are the same everywhere.
        let fixed = ["main", "explorer", "workspace-root"].map(String::from);
        Self {
            ours: fixed
                .iter()
                .map(|name| (name.clone(), name.clone()))
                .collect(),
            used: fixed.into(),
        }
    }

    fn follow(&mut self, root: &Node, recorded: &Tree) {
        let mut there = BTreeSet::new();
        names_in(recorded, &mut there);
        self.ours.retain(|name, _| there.contains(name));
        self.pair(root, recorded);
    }

    /// Learns the names of what is new. What is in another place than in the recording stays as it
    /// is, so that the comparison finds it.
    fn pair(&mut self, node: &Node, recorded: &Tree) {
        let (own, name) = match (node, recorded) {
            (Node::Pane(pane), Tree::Pane(name)) => (&pane.0, name),
            (Node::Group(group), Tree::Group { id, .. }) => (&group.id().0, id),
            _ => return,
        };
        if !self.ours.contains_key(name) {
            assert!(self.used.insert(own.clone()), "{own} is not a new name");
            self.ours.insert(name.clone(), own.clone());
        }
        if let (Node::Group(group), Tree::Group { children, .. }) = (node, recorded) {
            for (part, child) in group.parts().iter().zip(children) {
                self.pair(&part.node, child);
            }
        }
    }

    fn recorded(&self, own: &str) -> String {
        let mut names = self.ours.iter();
        let name = names.find(|(_, ours)| *ours == own).map(|(name, _)| name);
        name.unwrap_or_else(|| panic!("{own} is not in the recording"))
            .clone()
    }

    fn node(&self, node: &Node) -> Node {
        match node {
            Node::Pane(pane) => Node::Pane(PaneId(self.recorded(&pane.0))),
            Node::Group(group) => {
                let part = |part: &Part| Part {
                    node: self.node(&part.node),
                    share: part.share,
                };
                let id = GroupId(self.recorded(&group.id().0));
                let parts = group.parts().iter().map(part).collect();
                PaneGroup::node(id, group.direction(), parts).unwrap()
            }
        }
    }

    /// The same panes with the names of the recording.
    fn panes(&self, panes: &Panes) -> Panes {
        let pane = |own: &PaneId| PaneId(self.recorded(&own.0));
        let shares = self.ours.iter().filter_map(|(name, own)| {
            let shares = panes.shares().get(&GroupId(own.clone()))?;
            Some((GroupId(name.clone()), shares.clone()))
        });
        let (docked, focused) = (panes.docked().map(pane), pane(panes.focused()));
        let renamed = Panes::kept(
            self.node(panes.root()),
            docked,
            Some(&focused),
            shares.collect(),
        );
        renamed.expect("no name is there twice")
    }
}

fn names_in(tree: &Tree, names: &mut BTreeSet<String>) {
    match tree {
        Tree::Pane(name) => {
            names.insert(name.clone());
        }
        Tree::Group { id, children, .. } => {
            names.insert(id.clone());
            for child in children {
                names_in(child, names);
            }
        }
    }
}

#[test]
fn panes_are_as_in_the_original() {
    for (number, story) in include_str!("original-panes.jsonl").lines().enumerate() {
        let steps: Vec<Step> = serde_json::from_str(story).unwrap();
        let (mut own, mut names) = (Panes::new(), Names::new());
        for (at, step) in steps.into_iter().enumerate() {
            let place = format!("story {number}, step {at}: {:?}", step.told);
            match &step.told {
                Told::Split { pane, position } => {
                    own.split(&PaneId(names.ours[pane].clone()), side(position));
                }
                Told::Close(pane) => {
                    own.close(&PaneId(names.ours[pane].clone()));
                }
                Told::Focus(pane) => own.focus(&PaneId(names.ours[pane].clone())),
                Told::Resize { group, index, by } => {
                    let group = &names.ours[group];
                    let shares = shares_of(&own.canvas(), group).unwrap();
                    own.resize(&GroupId(group.clone()), &moved(&shares, *index, *by));
                }
            }
            names.follow(own.root(), &step.root);
            let panes = names.panes(&own);
            assert!(is_same(panes.root(), &step.root), "{place}\n{panes:#?}");
            let canvas = panes.canvas();
            assert!(is_same(&canvas, &step.canvas), "{place}\n{canvas:#?}");
            assert_eq!(panes.focused().0, step.focused, "{place}");
            for (name, next) in step.next {
                let own = panes.neighbor(side(&name)).map(|pane| pane.0.clone());
                assert_eq!(own, next, "{place}, {name}\n{canvas:#?}");
            }
        }
    }
}

fn pane(name: &str) -> PaneId {
    PaneId(name.into())
}

fn row(name: &str, parts: &[&str]) -> Node {
    let part = |name: &&str| Part {
        node: Node::Pane(pane(name)),
        share: 1.,
    };
    let parts = parts.iter().map(part).collect();
    PaneGroup::node(GroupId(name.into()), Direction::Row, parts).unwrap()
}

#[test]
fn kept_panes_have_to_make_sense() {
    let kept = |root: Node, focused: &str| {
        let docked = Some(pane("explorer"));
        Panes::kept(root, docked, Some(&pane(focused)), BTreeMap::new())
    };
    let good = kept(row("g", &["a", "b", "explorer"]), "b").unwrap();
    assert_eq!(good.focused(), &pane("b"));
    assert_eq!(good.open(), [&pane("a"), &pane("b")]);
    for nowhere in ["c", "explorer"] {
        let panes = kept(row("g", &["a", "b", "explorer"]), nowhere).unwrap();
        assert_eq!(panes.focused(), &pane("a"));
    }
    assert_eq!(kept(row("g", &["a", "a"]), "a"), None);
    assert_eq!(kept(Node::Pane(pane("explorer")), "explorer"), None);
}

#[test]
fn the_docked_pane_can_t_be_used_as_another() {
    let mut panes = Panes::new();
    let before = panes.clone();
    let docked = panes.docked().unwrap().clone();
    assert_eq!(panes.split(&docked, Side::Left), None);
    assert!(!panes.close(&docked));
    panes.focus(&docked);
    assert_eq!(panes, before);
}
