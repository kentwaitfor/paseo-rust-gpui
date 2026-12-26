//! What the user put where in the list of workspaces, in Paseo's name and shape.

use std::collections::BTreeSet;

use paseo_ui::storage::Storage;
use paseo_workspaces::{HostId, Order, ProjectKey, WorkspaceKey};
use serde_json::{Map, Value, json};

const NAME: &str = "sidebar-project-workspace-order";
const VERSION: u64 = 3;

/// All that a version of Paseo kept here.
const FIELDS: [&str; 5] = [
    "projectOrder",
    "pinnedWorkspaceOrder",
    "workspaceOrderByProject",
    "projectOrderByServerId",
    "workspaceOrderByServerAndProject",
];

/// Something that is not in the right shape counts as nothing, with all that is beside it.
pub(crate) fn read(storage: &dyn Storage) -> Order {
    let text = storage.read(NAME);
    let kept = text.and_then(|text| serde_json::from_str::<Value>(&text).ok());
    kept.as_ref().and_then(order).unwrap_or_default()
}

fn order(kept: &Value) -> Option<Order> {
    let kept = kept.as_object()?;
    let is_known = kept.keys().all(|key| key == "state" || key == "version");
    let version = kept.get("version");
    let state = kept.get("state")?.as_object()?;
    let has_known = state.keys().all(|key| FIELDS.contains(&&**key));
    if !is_known || !has_known || version.is_some_and(|version| !version.is_u64()) {
        return None;
    }
    let list = |name| state.get(name).map_or(Some(vec![]), texts);
    let lists = |name| state.get(name).map_or(Some(vec![]), texts_by_key);
    let mut projects = list(FIELDS[0])?;
    let pinned = list(FIELDS[1])?;
    let mut workspaces = lists(FIELDS[2])?;
    let old_projects = lists(FIELDS[3])?;
    let old_workspaces = lists(FIELDS[4])?;
    // Once each daemon had its own orders. Later versions leave them alone.
    if version.and_then(Value::as_u64) != Some(VERSION) {
        let old = old_projects.into_iter().flat_map(|(_, own)| own);
        projects.extend(old.map(|key| key.trim().to_owned()));
        for (scope, own) in old_workspaces {
            let Some((host, project)) = scope.split_once("::") else {
                continue;
            };
            let (host, project) = (host.trim(), project.trim());
            if host.is_empty() || project.is_empty() {
                continue;
            }
            let before = format!("{host}:");
            let own = own.iter().map(|key| key.trim());
            let own = own
                .filter(|key| !key.is_empty())
                .map(|key| match key.starts_with(&before) {
                    true => key.to_owned(),
                    false => format!("{before}{key}"),
                });
            match workspaces.iter_mut().find(|(key, _)| key == project) {
                Some((_, known)) => known.extend(own),
                None => workspaces.push((project.to_owned(), own.collect())),
            }
        }
    }
    let keys = |own| -> Vec<_> { once(own).iter().filter_map(|key| workspace(key)).collect() };
    let workspaces = workspaces.into_iter();
    let workspaces = workspaces.filter(|(project, _)| !project.trim().is_empty());
    Some(Order {
        projects: once(projects).into_iter().map(ProjectKey).collect(),
        pinned: keys(pinned),
        workspaces: workspaces
            .map(|(project, own)| (ProjectKey(project), keys(own)))
            .collect(),
    })
}

fn texts(said: &Value) -> Option<Vec<String>> {
    let all = said.as_array()?.iter();
    all.map(|own| own.as_str().map(str::to_owned)).collect()
}

fn texts_by_key(said: &Value) -> Option<Vec<(String, Vec<String>)>> {
    let all = said.as_object()?.iter();
    all.map(|(key, own)| Some((key.clone(), texts(own)?)))
        .collect()
}

/// Each of them where it is first, and none without letters.
fn once(all: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut all = all;
    all.retain(|key| !key.trim().is_empty() && seen.insert(key.clone()));
    all
}

fn workspace(key: &str) -> Option<WorkspaceKey> {
    let (host, id) = key.split_once(':')?;
    Some(WorkspaceKey {
        host: HostId(host.to_owned()),
        id: id.to_owned(),
    })
}

pub(crate) fn write(storage: &dyn Storage, own: &Order) {
    let texts = |own: &[WorkspaceKey]| -> Value { own.iter().map(ToString::to_string).collect() };
    let projects = own.projects.iter().map(|ProjectKey(key)| key.as_str());
    let workspaces = own.workspaces.iter();
    let workspaces = workspaces.map(|(ProjectKey(project), own)| (project.clone(), texts(own)));
    let kept = json!({
        "state": {
            "projectOrder": projects.collect::<Value>(),
            "pinnedWorkspaceOrder": texts(&own.pinned),
            "workspaceOrderByProject": workspaces.collect::<Map<_, _>>(),
        },
        "version": VERSION,
    });
    storage.write(NAME, &kept.to_string());
}

/// Written after the tests of Paseo's `sidebar-order-store.ts`.
#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    /// What is written after reading this.
    fn kept(version: u64, state: &Value) -> Value {
        let storage = Memory::default();
        let text = json!({ "state": state, "version": version });
        storage.write(NAME, &text.to_string());
        write(&storage, &read(&storage));
        let text = storage.read(NAME).unwrap();
        let kept: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(kept["version"], 3);
        kept["state"].clone()
    }

    fn state(projects: Value, pinned: Value, workspaces: Value) -> Value {
        json!({
            "projectOrder": projects,
            "pinnedWorkspaceOrder": pinned,
            "workspaceOrderByProject": workspaces,
        })
    }

    #[test]
    fn it_keeps_what_the_user_put_where() {
        for own in [
            state(json!([]), json!([]), json!({})),
            state(
                json!(["b", "a"]),
                json!(["h:y", "h:x"]),
                json!({ "a": ["h:old", "h:new"] }),
            ),
            // Keys have the names of folders in them, which can end like this.
            state(
                json!(["project "]),
                json!(["host:workspace "]),
                json!({ "project ": ["host:b ", "host:a "] }),
            ),
        ] {
            for version in [1, 3] {
                assert_eq!(kept(version, &own), own);
            }
        }
    }

    #[test]
    fn it_understands_older_versions() {
        let old = json!({
            "projectOrderByServerId": { "host-a": ["project-a"], "host-b": [" project-a ", "b"] },
            "workspaceOrderByServerAndProject": {
                "host-a::project-a": ["main", " feature"],
                "host-b::project-a": ["host-b:main"],
                "host-b": ["lost"],
                " ::project-a": ["lost"],
            },
        });
        let new = state(
            json!(["project-a", "b"]),
            json!([]),
            json!({ "project-a": ["host-a:main", "host-a:feature", "host-b:main"] }),
        );
        assert_eq!(kept(0, &old), new);
        assert_eq!(kept(3, &old), state(json!([]), json!([]), json!({})));

        let twice =
            json!({ "pinnedWorkspaceOrder": ["host-a:one", "host-a:one", "", "host-b:two"] });
        let once = state(json!([]), json!(["host-a:one", "host-b:two"]), json!({}));
        assert_eq!(kept(2, &twice), once);
    }

    #[test]
    fn one_broken_part_breaks_all_of_it() {
        for broken in [
            json!({ "projectOrder": ["a"], "pinnedWorkspaceOrder": "a" }),
            json!({ "projectOrder": ["a", 1] }),
            json!({ "projectOrder": ["a"], "more": 1 }),
            json!({ "projectOrder": ["a"], "workspaceOrderByProject": { "a": null } }),
        ] {
            let nothing = state(json!([]), json!([]), json!({}));
            assert_eq!(kept(3, &broken), nothing, "{broken}");
        }
    }
}
