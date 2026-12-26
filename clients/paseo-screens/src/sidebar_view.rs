//! How the user arranged the list of workspaces, in Paseo's name and shape.

use paseo_ui::storage::Storage;
use paseo_workspaces::{Arrange, Arrangement, Grouping, LabelName, Labelled, ProjectKey, Sort};
use serde_json::{Map, Value, json};

const NAME: &str = "sidebar-view";
/// Where the first versions kept it.
const OLD_NAME: &str = "sidebar-group-mode";
const VERSION: u64 = 8;

/// What Paseo keeps with the arrangement and the port does not use yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Rest {
    /// The daemons whose workspaces are to see. Empty for all.
    hosts: Vec<String>,
}

/// Something that is not in the right shape counts as nothing, with all that is beside it.
struct Broken;

pub(crate) fn read(storage: &dyn Storage) -> (Arrangement, Rest) {
    let text = storage.read(NAME).or_else(|| storage.read(OLD_NAME));
    let kept = text.and_then(|text| serde_json::from_str(&text).ok());
    let state = kept.as_ref().and_then(state);
    state
        .and_then(|state| arrangement(state).ok())
        .unwrap_or_default()
}

fn state(kept: &Value) -> Option<&Map<String, Value>> {
    let kept = kept.as_object()?;
    let is_known = kept.keys().all(|key| key == "state" || key == "version");
    let version = kept.get("version");
    let has_version = version.is_none_or(Value::is_u64);
    let state = kept.get("state")?;
    state.as_object().filter(|_| is_known && has_version)
}

fn arrangement(state: &Map<String, Value>) -> Result<(Arrangement, Rest), Broken> {
    let mut own = Arrangement::default();
    let grouping = state.get("groupMode").map(grouping).transpose()?;
    let sort = state.get("workspaceSort").map(sort).transpose()?;
    let shows_background = match state.get("showBackground") {
        Some(shows) => shows.as_bool().ok_or(Broken)?,
        None => false,
    };
    let hosts = state.get("hostFilters").map(texts).transpose()?;
    let old_host = match state.get("hostFilter") {
        None | Some(Value::Null) => None,
        Some(host) => Some(host.as_str().ok_or(Broken)?),
    };
    let projects = state.get("projectFilters").map(texts).transpose()?;
    let labels = match state.get("labelFilter") {
        Some(filter) => texts(filter.get("labels").ok_or(Broken)?)?,
        None => vec![],
    };
    // Once each daemon had its own, and there was nothing else.
    if let Some(all) = state.get("groupModeByServerId") {
        let all = all.as_object().ok_or(Broken)?.values();
        let all = all.map(self::grouping).collect::<Result<Vec<_>, _>>()?;
        if !all.is_empty() {
            own.group_by(match all.contains(&Grouping::State) {
                true => Grouping::State,
                false => Grouping::Project,
            });
            return Ok((own, Rest::default()));
        }
    }
    own.group_by(grouping.unwrap_or_default());
    own.sort = sort.unwrap_or_default();
    own.shows_background = shows_background;
    let projects = projects.unwrap_or_default().into_iter();
    own.filter.projects = projects.map(ProjectKey).collect();
    for label in labels {
        let label = LabelName::new(&label).map_or(Labelled::Not, |name| Labelled::With(name.key()));
        if !own.filter.labels.contains(&label) {
            own.apply(&Arrange::Label(label));
        }
    }
    let old_host = old_host.filter(|host| !host.is_empty());
    let hosts = hosts.unwrap_or_else(|| old_host.map(str::to_owned).into_iter().collect());
    Ok((own, Rest { hosts }))
}

fn grouping(said: &Value) -> Result<Grouping, Broken> {
    let word = said.as_str().ok_or(Broken)?;
    // Paseo had groups by label for a while.
    if word == "label" {
        return Ok(Grouping::Project);
    }
    let mut all = Grouping::ALL.into_iter();
    all.find(|own| own.word() == word).ok_or(Broken)
}

fn sort(said: &Value) -> Result<Sort, Broken> {
    let word = said.as_str().ok_or(Broken)?;
    let mut all = Sort::ALL.into_iter();
    all.find(|own| own.word() == word).ok_or(Broken)
}

fn texts(said: &Value) -> Result<Vec<String>, Broken> {
    let all = said.as_array().ok_or(Broken)?.iter();
    all.map(|own| own.as_str().map(str::to_owned).ok_or(Broken))
        .collect()
}

pub(crate) fn write(storage: &dyn Storage, own: &Arrangement, rest: &Rest) {
    let projects = own.filter.projects.iter().map(|ProjectKey(key)| key);
    let labels = own.filter.labels.iter().map(|label| match label {
        Labelled::Not => "",
        Labelled::With(key) => key.as_str(),
    });
    let kept = json!({
        "state": {
            "showBackground": own.shows_background,
            "groupMode": own.grouping().word(),
            "workspaceSort": own.sort.word(),
            "hostFilters": rest.hosts,
            "projectFilters": projects.collect::<Vec<_>>(),
            "labelFilter": { "labels": labels.collect::<Vec<_>>() },
        },
        "version": VERSION,
    });
    storage.write(NAME, &kept.to_string());
}

/// Written after the tests of Paseo's `sidebar-view-store.ts`.
#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    /// What is written after reading this.
    fn kept(state: Value) -> Value {
        let storage = Memory::default();
        let text = json!({ "state": state, "version": 1 });
        storage.write(NAME, &text.to_string());
        let (own, rest) = read(&storage);
        write(&storage, &own, &rest);
        let text = storage.read(NAME).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// With this instead of what is there at first.
    fn wanted(changes: Value) -> Value {
        let mut state = json!({
            "showBackground": false,
            "groupMode": "project",
            "workspaceSort": "created",
            "hostFilters": [],
            "projectFilters": [],
            "labelFilter": { "labels": [] },
        });
        for (name, value) in changes.as_object().unwrap() {
            state[name] = value.clone();
        }
        json!({ "state": state, "version": 8 })
    }

    #[test]
    fn it_keeps_what_the_user_chose() {
        for state in [
            json!({}),
            json!({ "groupMode": "none", "workspaceSort": "statusChange" }),
            json!({ "groupMode": "status", "hostFilters": ["host-a", "host-b"] }),
            json!({ "workspaceSort": "manual", "showBackground": true }),
            json!({ "projectFilters": ["b", "a"], "labelFilter": { "labels": ["", "urgent"] } }),
        ] {
            assert_eq!(kept(state.clone()), wanted(state));
        }
    }

    #[test]
    fn it_understands_older_versions() {
        let by_host = json!({ "host-a": "project", "host-b": "status" });
        for (state, changes) in [
            (
                json!({ "groupModeByServerId": by_host, "workspaceSort": "manual" }),
                json!({ "groupMode": "status" }),
            ),
            (
                json!({ "groupMode": "status", "hostFilter": "host-a" }),
                json!({ "groupMode": "status", "hostFilters": ["host-a"] }),
            ),
            (json!({ "hostFilter": null }), json!({})),
            (json!({ "groupMode": "label" }), json!({})),
            (
                json!({ "labelFilter": { "labels": [" Urgent ", "BLOCKED", "urgent"], "match": "all" } }),
                json!({ "labelFilter": { "labels": ["urgent", "blocked"] } }),
            ),
            (
                json!({ "groupMode": "status", "fieldFromANewerBuild": true }),
                json!({ "groupMode": "status" }),
            ),
        ] {
            assert_eq!(kept(state), wanted(changes));
        }
        let storage = Memory::default();
        let old = r#"{"state":{"groupModeByServerId":{"host-a":"status"}},"version":0}"#;
        storage.write(OLD_NAME, old);
        assert_eq!(read(&storage).0.grouping(), Grouping::State);
        storage.write(NAME, r#"{"state":{"groupMode":"none"},"version":2}"#);
        assert_eq!(read(&storage).0.grouping(), Grouping::None);
    }

    #[test]
    fn one_broken_part_breaks_all_of_it() {
        for broken in [
            json!({ "projectFilters": "project-a" }),
            json!({ "workspaceSort": "size" }),
            json!({ "labelFilter": {} }),
            json!({ "hostFilters": [1] }),
        ] {
            let mut state = json!({ "groupMode": "status" });
            for (name, value) in broken.as_object().unwrap() {
                state[name] = value.clone();
            }
            assert_eq!(kept(state), wanted(json!({})), "{broken}");
        }
        let storage = Memory::default();
        for text in ["", "7", r#"{"state":{"groupMode":"none"},"more":1}"#] {
            storage.write(NAME, text);
            assert_eq!(read(&storage), Default::default(), "{text}");
        }
    }
}
