//! The panes of a workspace as Paseo keeps them.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::panes::{Direction, Group, GroupId, Node, PaneId, Panes, Part};

const ROW: &str = "horizontal";
const COLUMN: &str = "vertical";

/// `None` if there are no panes that make sense. `sizes` is what the user made of the groups.
pub fn read(layout: &Value, docked: Option<PaneId>, sizes: &Value) -> Option<Panes> {
    let numbers = |list: &Value| -> Option<Vec<f64>> {
        let list = list.as_array()?;
        list.iter().map(Value::as_f64).collect()
    };
    let sizes = sizes.as_object().into_iter().flatten();
    let sizes: BTreeMap<_, _> = sizes
        .filter_map(|(group, sizes)| Some((GroupId(group.clone()), numbers(sizes)?)))
        .collect();
    let focused = name(&layout["focusedPaneId"]).map(PaneId);
    Panes::kept(node(&layout["root"])?, docked, focused.as_ref(), sizes)
}

fn node(kept: &Value) -> Option<Node> {
    if kept["kind"] == "pane" {
        return name(&kept["pane"]["id"]).map(|id| Node::Pane(PaneId(id)));
    }
    let group = &kept["group"];
    let direction = match group["direction"].as_str()? {
        ROW => Direction::Row,
        COLUMN => Direction::Column,
        _ => return None,
    };
    let parts = group["children"].as_array()?.iter().enumerate();
    let parts = parts.filter_map(|(at, child)| {
        let share = group["sizes"][at].as_f64().unwrap_or_default();
        node(child).map(|node| Part { node, share })
    });
    Group::node(GroupId(name(&group["id"])?), direction, parts.collect())
}

fn name(kept: &Value) -> Option<String> {
    let name = kept.as_str()?.trim();
    (!name.is_empty()).then(|| name.into())
}

/// `pane` tells what is in a pane.
pub fn write(node: &Node, pane: &impl Fn(&PaneId) -> Value) -> Value {
    match node {
        Node::Pane(id) => json!({ "kind": "pane", "pane": pane(id) }),
        Node::Group(group) => {
            let parts = group.parts().iter();
            let children: Vec<_> = parts.clone().map(|part| write(&part.node, pane)).collect();
            json!({ "kind": "group", "group": {
                "id": group.id().0,
                "direction": match group.direction() {
                    Direction::Row => ROW,
                    Direction::Column => COLUMN,
                },
                "children": children,
                "sizes": parts.map(|part| part.share).collect::<Vec<_>>(),
            } })
        }
    }
}

/// What the user made of the groups, or `None` if that is nothing.
pub fn sizes(panes: &Panes) -> Option<Value> {
    let sizes = panes.shares().iter();
    let sizes: Map<_, _> = sizes
        .map(|(group, sizes)| (group.0.clone(), json!(sizes)))
        .collect();
    (!sizes.is_empty()).then(|| sizes.into())
}
