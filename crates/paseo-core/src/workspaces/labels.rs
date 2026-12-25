//! Labels that users put on workspaces, and what changed about them.

use std::collections::VecDeque;

use serde::{Deserialize, Deserializer, Serialize};

use super::{Workspace, Workspaces};
use crate::timeline::plain_text::is_space;

/// Older changes are forgotten. A client that missed one of those gets all labels again.
const REMEMBERED: usize = 256;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    #[default]
    Violet,
    Sky,
    Emerald,
    Orange,
    Pink,
    Indigo,
    Teal,
    Red,
    Amber,
    Blue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
    #[serde(default, deserialize_with = "known_color")]
    pub color: Color,
}

/// A newer version may have saved a color that this one does not know.
fn known_color<'de, D: Deserializer<'de>>(value: D) -> Result<Color, D::Error> {
    let value = serde_json::Value::deserialize(value)?;
    Ok(Color::deserialize(value).unwrap_or_default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LabelError {
    #[error("Label name cannot be empty")]
    Empty,
    #[error("Label not found")]
    NotFound,
    #[error("A label with that name already exists")]
    Taken,
    #[error("Workspace not found")]
    NoWorkspace,
}

impl LabelError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "label_name_empty",
            Self::NotFound => "label_not_found",
            Self::Taken => "label_name_taken",
            Self::NoWorkspace => "workspace_not_found",
        }
    }
}

/// The name without spaces around it, and with single spaces in it.
fn tidy(name: &str) -> Result<String, LabelError> {
    let words = name.split(is_space).filter(|word| !word.is_empty());
    let name = words.collect::<Vec<_>>().join(" ");
    match name.is_empty() {
        true => Err(LabelError::Empty),
        false => Ok(name),
    }
}

/// Names with the same key are the same label.
fn key(name: &str) -> String {
    tidy(name).unwrap_or_default().to_lowercase()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// The label is new, or it is another one than `before`.
    Set {
        label: Label,
        before: Option<String>,
    },
    Gone(String),
}

/// What an edit of a label did.
#[derive(Debug, PartialEq, Eq)]
pub struct Edited {
    pub label: Label,
    /// How many workspaces have another name on them now.
    pub workspaces: usize,
    pub change: Option<Change>,
}

fn find(labels: &[Label], key_of: &str) -> Option<usize> {
    labels.iter().position(|label| key(&label.name) == key_of)
}

impl Workspace {
    fn has_label(&self, key_of: &str) -> bool {
        self.labels.iter().any(|label| key(label) == key_of)
    }
}

impl Workspaces {
    /// Puts a label on a workspace or takes it off. Returns it as it is known, and whether it is
    /// new. The color counts only for a new one.
    pub fn set_label(
        &mut self,
        labels: &mut Vec<Label>,
        id: &str,
        label: Label,
        on: bool,
        now: &str,
    ) -> Result<(Label, bool), LabelError> {
        let name = tidy(&label.name)?;
        let mut workspaces = self.workspaces.iter_mut();
        let workspace = workspaces.find(|one| one.workspace_id == id);
        let workspace = workspace
            .filter(|one| one.archived_at.is_none())
            .ok_or(LabelError::NoWorkspace)?;
        let wanted = key(&name);
        let known = find(labels, &wanted).and_then(|at| labels.get(at));
        let is_new = known.is_none() && on;
        let label = known.cloned().unwrap_or(Label { name, ..label });
        let mut there = workspace.labels.iter();
        match there.position(|one| key(one) == wanted) {
            None if on => workspace.labels.push(label.name.clone()),
            Some(at) if !on => {
                workspace.labels.remove(at);
            }
            _ => return Ok((label.clone(), add(labels, label, is_new))),
        }
        workspace.updated_at = now.into();
        Ok((label.clone(), add(labels, label, is_new)))
    }

    /// Gives a label another name or color, or both. Another label's name is refused, because two
    /// labels that became one could not be told apart again.
    pub fn edit_label(
        &mut self,
        labels: &mut [Label],
        name: &str,
        new_name: Option<&str>,
        color: Option<Color>,
        now: &str,
    ) -> Result<Edited, LabelError> {
        let from = key(&tidy(name)?);
        let new_name = new_name.map(tidy).transpose()?;
        let at = find(labels, &from).ok_or(LabelError::NotFound)?;
        if let Some(name) = &new_name {
            let to = key(name);
            if to != from && find(labels, &to).is_some() {
                return Err(LabelError::Taken);
            }
        }
        let label = labels.get_mut(at).ok_or(LabelError::NotFound)?;
        let before = label.clone();
        let new = Label {
            name: new_name.unwrap_or_else(|| before.name.clone()),
            color: color.unwrap_or(before.color),
        };
        *label = new.clone();
        let workspaces = match new.name == before.name {
            true => 0,
            false => self.replace_label(&from, Some(&new.name), now),
        };
        Ok(Edited {
            change: (new != before).then(|| Change::Set {
                label: new.clone(),
                before: Some(before.name),
            }),
            label: new,
            workspaces,
        })
    }

    /// Takes a label off everywhere. Returns its name if it was known, and from how many workspaces
    /// it is gone.
    pub fn delete_label(
        &mut self,
        labels: &mut Vec<Label>,
        name: &str,
        now: &str,
    ) -> Result<(Option<String>, usize), LabelError> {
        let gone = key(&tidy(name)?);
        let Some(at) = find(labels, &gone) else {
            return Ok((None, 0));
        };
        let label = labels.remove(at);
        Ok((Some(label.name), self.replace_label(&gone, None, now)))
    }

    /// How many workspaces have a label, archived ones too.
    pub fn count_labeled(&self, name: &str) -> Result<usize, LabelError> {
        let wanted = key(&tidy(name)?);
        let workspaces = self.workspaces.iter();
        Ok(workspaces.filter(|one| one.has_label(&wanted)).count())
    }

    fn replace_label(&mut self, from: &str, to: Option<&str>, now: &str) -> usize {
        let workspaces = self.workspaces.iter_mut();
        let labeled = workspaces.filter(|one| one.has_label(from));
        labeled
            .map(|workspace| {
                let labels = std::mem::take(&mut workspace.labels).into_iter();
                let labels = labels.filter_map(|label| match key(&label) == from {
                    true => to.map(str::to_owned),
                    false => Some(label),
                });
                workspace.labels = labels.collect();
                workspace.updated_at = now.into();
            })
            .count()
    }
}

fn add(labels: &mut Vec<Label>, label: Label, is_new: bool) -> bool {
    if is_new {
        labels.push(label);
    }
    is_new
}

/// The latest changes, numbered, for clients that keep a copy of the labels.
pub struct Journal {
    /// Its name, which is another one after a restart.
    pub count: String,
    pub last: u64,
    changes: VecDeque<(u64, Change)>,
}

/// What a client has to do to have the labels as they are.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    /// These are all labels, not only the changed ones.
    pub whole: bool,
    pub labels: Vec<Label>,
    pub gone: Vec<(String, u64)>,
}

impl Journal {
    pub fn new(count: String) -> Self {
        Self {
            count,
            last: 0,
            changes: VecDeque::new(),
        }
    }

    /// Returns the number of the change.
    pub fn add(&mut self, change: Change) -> u64 {
        self.last += 1;
        self.changes.push_back((self.last, change));
        if self.changes.len() > REMEMBERED {
            self.changes.pop_front();
        }
        self.last
    }

    /// What is new after a number of a count, or all of `labels`.
    pub fn read(&self, labels: &[Label], after: Option<(&str, u64)>) -> News {
        let oldest = self.changes.front().map_or(self.last + 1, |(seq, _)| *seq);
        let after = after.filter(|(count, after)| {
            *count == self.count && *after <= self.last && after + 1 >= oldest
        });
        let Some((_, after)) = after else {
            return News {
                whole: true,
                labels: labels.to_vec(),
                gone: vec![],
            };
        };
        let mut set: Vec<(String, &Label)> = vec![];
        let mut gone: Vec<(String, (String, u64))> = vec![];
        // The client knows these. Labels that came and went in the meantime are no news.
        let mut known: Vec<String> = vec![];
        let mut lose = |set: &mut Vec<_>, gone: &mut Vec<_>, name: &str, seq| {
            let key = name.to_lowercase();
            let was_set = take(set, &key);
            if !was_set || known.contains(&key) {
                put(gone, key.clone(), (name.to_owned(), seq));
                known.push(key);
            }
        };
        for (seq, change) in self.changes.iter().filter(|(seq, _)| *seq > after) {
            match change {
                Change::Gone(name) => lose(&mut set, &mut gone, name, *seq),
                Change::Set { label, before } => {
                    if let Some(before) = before {
                        lose(&mut set, &mut gone, before, *seq);
                    }
                    let key = label.name.to_lowercase();
                    take(&mut gone, &key);
                    put(&mut set, key, label);
                }
            }
        }
        News {
            whole: false,
            labels: set.into_iter().map(|(_, label)| label.clone()).collect(),
            gone: gone.into_iter().map(|(_, gone)| gone).collect(),
        }
    }
}

/// Replaces what is there under the key, or adds it at the end.
fn put<T>(list: &mut Vec<(String, T)>, key: String, value: T) {
    match list.iter_mut().find(|(one, _)| *one == key) {
        Some((_, there)) => *there = value,
        None => list.push((key, value)),
    }
}

/// Whether something was there.
fn take<T>(list: &mut Vec<(String, T)>, key: &str) -> bool {
    let before = list.len();
    list.retain(|(one, _)| one != key);
    list.len() < before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(name: &str, color: Color) -> Label {
        let name = name.into();
        Label { name, color }
    }

    fn known(labels: &[&[&str]]) -> Workspaces {
        let workspaces = labels.iter().enumerate().map(|(at, labels)| {
            serde_json::from_value(serde_json::json!({
                "workspaceId": format!("w{at}"), "projectId": null, "cwd": "/a",
                "kind": "directory", "displayName": "a", "createdAt": "t", "updatedAt": "t",
                "archivedAt": null, "labels": labels,
            }))
            .unwrap()
        });
        Workspaces {
            projects: vec![],
            workspaces: workspaces.collect(),
        }
    }

    #[test]
    fn a_label_is_the_same_whatever_its_spaces_and_capitals() {
        let mut known = known(&[&[]]);
        let mut labels = vec![];
        let mut set = |name, color, on| {
            let set = known.set_label(&mut labels, "w0", label(name, color), on, "now");
            (set, known.workspaces[0].labels.clone(), labels.len())
        };
        let qa = label("Needs QA", Color::Blue);
        assert_eq!(
            set(" Needs \n QA ", Color::Blue, true),
            (Ok((qa.clone(), true)), vec!["Needs QA".into()], 1)
        );
        assert_eq!(
            set("needs qa", Color::Red, true),
            (Ok((qa.clone(), false)), vec!["Needs QA".into()], 1)
        );
        assert_eq!(
            set("NEEDS QA", Color::Red, false),
            (Ok((qa, false)), vec![], 1)
        );
        assert_eq!(set(" ", Color::Red, true).0, Err(LabelError::Empty));
        // Taking off a label that nobody knows does not make it.
        assert_eq!(set("new", Color::Red, false).2, 1);
    }

    #[test]
    fn an_edit_reaches_workspaces_only_with_a_new_name() {
        let mut known = known(&[&["a", "b"], &["b"], &["A"]]);
        let mut labels = vec![label("a", Color::Red), label("b", Color::Red)];
        let mut edit = |name, new, color| known.edit_label(&mut labels, name, new, color, "now");
        let recolored = edit("A", None, Some(Color::Sky)).unwrap();
        assert_eq!(recolored.workspaces, 0);
        assert_eq!(
            recolored.change,
            Some(Change::Set {
                label: label("a", Color::Sky),
                before: Some("a".into())
            })
        );
        assert_eq!(edit("a", Some("a"), None).unwrap().change, None);
        assert_eq!(edit("a", Some("B"), None), Err(LabelError::Taken));
        assert_eq!(edit("c", Some("b"), None), Err(LabelError::NotFound));
        assert_eq!(edit("a", Some("A 1"), None).unwrap().workspaces, 2);
        assert_eq!(known.workspaces[0].labels, ["A 1", "b"]);
        assert_eq!(known.count_labeled("a 1"), Ok(2));
        let gone = known.delete_label(&mut labels, "B", "now");
        assert_eq!(gone, Ok((Some("b".into()), 2)));
        assert_eq!(known.delete_label(&mut labels, "B", "now"), Ok((None, 0)));
        assert!(known.workspaces[1].labels.is_empty());
    }

    #[test]
    fn a_client_hears_only_of_what_it_knows_and_what_is_left() {
        let mut journal = Journal::new("c".into());
        let set = |name: &str, before: Option<&str>| Change::Set {
            label: label(name, Color::Red),
            before: before.map(Into::into),
        };
        journal.add(set("a", None));
        journal.add(set("b", None));
        journal.add(Change::Gone("b".into()));
        journal.add(set("A2", Some("a")));
        let all = [label("A2", Color::Red)];
        let read = |after| journal.read(&all, Some(("c", after)));
        assert_eq!(read(0).labels, all);
        assert_eq!(read(0).gone, []);
        assert_eq!(read(1).gone, [("a".into(), 4)]);
        assert_eq!(read(2).gone, [("b".into(), 3), ("a".into(), 4)]);
        assert!(!read(4).whole && read(4).labels.is_empty());
        assert!(read(5).whole);
        assert!(journal.read(&all, Some(("other", 4))).whole);
        assert!(journal.read(&all, None).whole);
    }

    #[test]
    fn a_color_that_is_not_known_becomes_the_first_one() {
        let read: Vec<Label> = serde_json::from_str(
            r#"[{"name":"a","color":"beige"},{"name":"b"},{"name":"c","color":"blue"}]"#,
        )
        .unwrap();
        let colors: Vec<_> = read.iter().map(|label| label.color).collect();
        assert_eq!(colors, [Color::Violet, Color::Violet, Color::Blue]);
        assert!(serde_json::from_str::<Label>(r#"{"color":"blue"}"#).is_err());
    }
}
