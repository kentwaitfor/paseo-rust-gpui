//! Compares what becomes of the panes of a workspace with what the original app makes of them.
//! `compare/record-panes.mjs` recorded it.

use std::collections::BTreeMap;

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

#[test]
fn panes_are_as_in_the_original() {
    for (number, story) in include_str!("original-panes.jsonl").lines().enumerate() {
        let steps: Vec<Step> = serde_json::from_str(story).unwrap();
        let mut panes = Panes::new();
        for (at, step) in steps.into_iter().enumerate() {
            match &step.told {
                Told::Split { pane, position } => {
                    panes.split(&PaneId(pane.clone()), side(position));
                }
                Told::Close(pane) => {
                    panes.close(&PaneId(pane.clone()));
                }
                Told::Focus(pane) => panes.focus(&PaneId(pane.clone())),
                Told::Resize { group, index, by } => {
                    let shares = shares_of(&panes.canvas(), group).unwrap();
                    panes.resize(&GroupId(group.clone()), &moved(&shares, *index, *by));
                }
            }
            let place = format!("story {number}, step {at}: {:?}", step.told);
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
