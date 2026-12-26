//! The skills that Paseo installs for agent programs: which ones the user wants, and what has to
//! happen so that the user's folders match.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Skills that Paseo installed in the past. Nobody can choose them, but old copies are removed.
pub const RETIRED: [&str; 5] = [
    "paseo-chat",
    "paseo-epic",
    "paseo-loop",
    "paseo-orchestrate",
    "paseo-orchestrator",
];

/// What the user wants to have installed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Selection {
    /// Also those that come with a later version.
    #[default]
    All,
    Custom {
        skills: Vec<String>,
    },
}

impl Selection {
    /// Reads what a client or a file says. All skills, if it says nothing that is known.
    pub fn read(value: &Value) -> Self {
        if value["mode"] != "custom" {
            return Self::All;
        }
        let names = value["skills"].as_array().into_iter().flatten();
        Self::Custom {
            skills: tidy_names(names.filter_map(Value::as_str)),
        }
    }

    fn wants(&self, name: &str) -> bool {
        match self {
            Self::All => true,
            Self::Custom { skills } => skills.iter().any(|skill| skill == name),
        }
    }
}

/// Each name once and in order, without spaces around it.
pub fn tidy_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let names = names.into_iter().map(str::trim);
    let names: BTreeSet<_> = names.filter(|name| !name.is_empty()).collect();
    names.into_iter().map(str::to_owned).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// It is missing in at least one folder.
    Add,
    Update,
    Delete,
}

/// One thing that has to happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: Kind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NotInstalled,
    UpToDate,
    Drift,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub steps: Vec<Step>,
    /// Everything that the user can choose.
    pub available: Vec<String>,
    /// Those that are in at least one folder, also if they are retired.
    pub installed: Vec<String>,
}

impl Status {
    /// Folders can have the user's own files, so only the user can remove them.
    pub fn without_removals(mut self) -> Self {
        self.steps.retain(|step| step.kind != Kind::Delete);
        self
    }

    pub fn removals(&self) -> Vec<String> {
        let steps = self.steps.iter();
        let removed = steps.filter(|step| step.kind == Kind::Delete);
        removed.map(|step| step.name.clone()).collect()
    }
}

/// The files of one skill, each with a sum of its content.
pub type Sums = BTreeMap<String, String>;

/// The skills in one folder.
pub type Shelf = BTreeMap<String, Sums>;

/// A skill in the folder that only Codex reads. Codex finds the others too, so nothing is
/// installed there any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexCopy {
    /// The same folder as one of the installed ones.
    Alias,
    /// Paseo wrote down which files are its own.
    Managed,
    Unmanaged,
}

/// Every name that belongs to Paseo.
pub fn managed(available: impl IntoIterator<Item = String>) -> BTreeSet<String> {
    let retired = RETIRED.map(str::to_owned);
    available.into_iter().chain(retired).collect()
}

/// Compares what is in the folders with what the user wants.
pub fn compare(
    bundle: &Shelf,
    shelves: &[Shelf],
    codex: &BTreeMap<String, CodexCopy>,
    selection: &Selection,
) -> Status {
    let names = managed(bundle.keys().cloned());
    let wanted = |name: &str| bundle.get(name).filter(|_| selection.wants(name));
    let mut steps = vec![];
    for name in &names {
        let found: Vec<_> = shelves.iter().filter_map(|shelf| shelf.get(name)).collect();
        let kind = match wanted(name) {
            Some(_) if found.len() < shelves.len() => Some(Kind::Add),
            Some(files) if !found.iter().all(|found| has_all(found, files)) => Some(Kind::Update),
            Some(_) => None,
            None => (!found.is_empty()).then_some(Kind::Delete),
        };
        let kind = kind.or_else(|| match (codex.get(name)?, wanted(name)) {
            (CodexCopy::Alias, _) | (CodexCopy::Unmanaged, Some(_)) => None,
            (_, None) => Some(Kind::Delete),
            (CodexCopy::Managed, Some(_)) => Some(Kind::Update),
        });
        steps.extend(kind.map(|kind| Step {
            kind,
            name: name.clone(),
        }));
    }
    let is_there = |name: &str| {
        codex.contains_key(name) || shelves.iter().any(|shelf| shelf.contains_key(name))
    };
    let state = if !bundle.keys().any(|name| is_there(name)) {
        State::NotInstalled
    } else if steps.is_empty() {
        State::UpToDate
    } else {
        State::Drift
    };
    Status {
        state,
        steps,
        available: bundle.keys().cloned().collect(),
        installed: names.into_iter().filter(|name| is_there(name)).collect(),
    }
}

/// The user can add files of their own.
fn has_all(found: &Sums, files: &Sums) -> bool {
    files.iter().all(|(file, sum)| found.get(file) == Some(sum))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn shelf(skills: &[(&str, &str)]) -> Shelf {
        let files = |sum: &str| Sums::from([("SKILL.md".into(), sum.into())]);
        let skills = skills.iter();
        skills
            .map(|(name, sum)| ((*name).into(), files(sum)))
            .collect()
    }

    fn custom(names: &[&str]) -> Selection {
        Selection::read(&json!({ "mode": "custom", "skills": names }))
    }

    fn steps(status: &Status) -> Vec<(Kind, &str)> {
        let steps = status.steps.iter();
        steps.map(|step| (step.kind, &*step.name)).collect()
    }

    #[test]
    fn a_selection_that_nobody_knows_means_all_skills() {
        for unknown in [
            json!(null),
            json!([]),
            json!({ "mode": "none" }),
            json!("custom"),
        ] {
            assert_eq!(Selection::read(&unknown), Selection::All);
        }
        let messy = json!({ "mode": "custom", "skills": [" b ", "a", 3, "", "b"] });
        let skills = vec!["a".into(), "b".into()];
        assert_eq!(Selection::read(&messy), Selection::Custom { skills });
        let nothing = json!({ "mode": "custom" });
        assert_eq!(
            Selection::read(&nothing),
            Selection::Custom { skills: vec![] }
        );
    }

    #[test]
    fn a_skill_is_added_where_one_folder_has_none_and_updated_where_a_file_differs() {
        let bundle = shelf(&[("a", "1"), ("b", "1"), ("c", "1")]);
        let mut own = shelf(&[("a", "1"), ("b", "old"), ("c", "1")]);
        own.get_mut("c")
            .unwrap()
            .insert("mine.md".into(), "x".into());
        let other = shelf(&[("b", "1"), ("c", "1")]);
        let status = compare(&bundle, &[own, other], &BTreeMap::new(), &Selection::All);
        assert_eq!(steps(&status), [(Kind::Add, "a"), (Kind::Update, "b")]);
        assert_eq!(status.state, State::Drift);
        assert_eq!(status.installed, ["a", "b", "c"]);
    }

    #[test]
    fn what_nobody_wants_or_what_is_retired_is_deleted() {
        let bundle = shelf(&[("a", "1"), ("b", "1")]);
        let disk = shelf(&[("a", "1"), ("b", "1"), ("paseo-loop", "1"), ("theirs", "1")]);
        let status = compare(&bundle, &[disk], &BTreeMap::new(), &custom(&["a", "gone"]));
        assert_eq!(
            steps(&status),
            [(Kind::Delete, "b"), (Kind::Delete, "paseo-loop")]
        );
        assert_eq!(status.removals(), ["b", "paseo-loop"]);
        assert_eq!(status.without_removals().steps, []);
    }

    #[test]
    fn only_a_retired_skill_does_not_count_as_installed() {
        let bundle = shelf(&[("a", "1")]);
        let disk = shelf(&[("paseo-chat", "1")]);
        let status = compare(&bundle, &[disk], &BTreeMap::new(), &custom(&[]));
        assert_eq!(status.state, State::NotInstalled);
        assert_eq!(status.installed, ["paseo-chat"]);
        let empty = compare(&bundle, &[Shelf::new()], &BTreeMap::new(), &custom(&[]));
        assert_eq!((empty.state, empty.steps), (State::NotInstalled, vec![]));
    }

    #[test]
    fn a_copy_for_codex_alone_goes_unless_it_is_the_same_folder_or_the_users() {
        let bundle = shelf(&[("a", "1")]);
        let there = [shelf(&[("a", "1")])];
        let codex = |copy| BTreeMap::from([("a".to_owned(), copy)]);
        let with = |copy, selection: &Selection| {
            let status = compare(&bundle, &there, &codex(copy), selection);
            status.steps.first().map(|step| step.kind)
        };
        assert_eq!(
            with(CodexCopy::Managed, &Selection::All),
            Some(Kind::Update)
        );
        assert_eq!(with(CodexCopy::Unmanaged, &Selection::All), None);
        assert_eq!(with(CodexCopy::Alias, &Selection::All), None);
        let alone = |copy| {
            let status = compare(&bundle, &[Shelf::new()], &codex(copy), &custom(&[]));
            (status.state, status.removals().len())
        };
        assert_eq!(alone(CodexCopy::Unmanaged), (State::Drift, 1));
        assert_eq!(alone(CodexCopy::Alias), (State::UpToDate, 0));
    }
}
