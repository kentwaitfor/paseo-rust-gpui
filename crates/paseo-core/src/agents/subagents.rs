//! Helpers that a provider starts by itself. They belong to the agent that they help, and each has
//! a conversation of its own.

use serde::{Deserialize, Serialize};

use crate::timeline::{Entry, Item};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Running,
    Completed,
    Failed,
    Canceled,
}

/// What is known about a helper. This is also its saved form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subagent {
    pub id: String,
    pub parent_agent_id: String,
    /// The helper that started this one. `None` if it was the agent.
    pub parent_subagent_id: Option<String>,
    pub provider: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub status: Status,
    pub created_at: String,
    pub updated_at: String,
    /// The agent's tool call that started it.
    pub tool_call_id: Option<String>,
    pub cwd: Option<String>,
    /// A short text of the provider, ready to be shown.
    pub subtitle: Option<String>,
    pub archived_at: Option<String>,
}

/// What a provider tells about its helpers.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Described(Box<Description>),
    /// Something that the helper said or did, and when, if the provider knows.
    Item {
        id: String,
        item: Item,
        at: Option<String>,
    },
    Removed {
        id: String,
    },
}

impl Change {
    /// The id of the helper.
    pub fn id(&self) -> &str {
        match self {
            Self::Described(description) => &description.id,
            Self::Item { id, .. } | Self::Removed { id } => id,
        }
    }
}

/// A part of what is known. The outer `None` leaves a field as it is, and the inner one clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Description {
    pub id: String,
    pub title: Option<Option<String>>,
    pub description: Option<Option<String>>,
    /// `None` says nothing about whether the helper still works, so a finished one stays finished.
    pub status: Option<Status>,
    pub tool_call_id: Option<Option<String>>,
    pub cwd: Option<Option<String>>,
    pub subtitle: Option<Option<String>>,
    pub parent_subagent_id: Option<Option<String>>,
    pub at: Option<String>,
}

impl Description {
    /// The helper as it is from now on. `known` is what was known before.
    pub fn onto(self, known: Option<Subagent>, agent: &str, provider: &str, now: &str) -> Subagent {
        let at = self.at.unwrap_or_else(|| now.into());
        let mut subagent = known.unwrap_or_else(|| Subagent {
            id: self.id,
            parent_agent_id: agent.into(),
            parent_subagent_id: None,
            provider: provider.into(),
            title: None,
            description: None,
            status: Status::Running,
            created_at: at.clone(),
            updated_at: String::new(),
            tool_call_id: None,
            cwd: None,
            subtitle: None,
            archived_at: None,
        });
        subagent.provider = provider.into();
        subagent.updated_at = at;
        if let Some(status) = self.status {
            subagent.status = status;
            // One that works again is no longer put away.
            if status == Status::Running {
                subagent.archived_at = None;
            }
        }
        for (field, new) in [
            (&mut subagent.title, self.title),
            (&mut subagent.description, self.description),
            (&mut subagent.tool_call_id, self.tool_call_id),
            (&mut subagent.cwd, self.cwd),
            (&mut subagent.subtitle, self.subtitle),
            (&mut subagent.parent_subagent_id, self.parent_subagent_id),
        ] {
            if let Some(new) = new {
                *field = new;
            }
        }
        subagent
    }
}

/// A helper as it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Child {
    pub id: String,
    /// `None` until the provider describes it. It is not listed before that.
    pub about: Option<Subagent>,
    /// The agent went back to before it started this helper. Later news of it does not count.
    pub retired: bool,
}

/// The helpers to show, the oldest first.
pub fn listed(children: Vec<Child>, archived_too: bool) -> Vec<Subagent> {
    let mut list: Vec<Subagent> = children
        .into_iter()
        .filter(|child| !child.retired)
        .filter_map(|child| child.about)
        .filter(|subagent| archived_too || subagent.archived_at.is_none())
        .collect();
    list.sort_by(|one, other| one.created_at.cmp(&other.created_at));
    list
}

/// The helpers that the tool calls in `left` started, and all below them. They leave the
/// conversation together with those calls.
pub fn started_by(left: &[Entry], children: Vec<Child>) -> Vec<String> {
    let known = children.into_iter().filter(|child| !child.retired);
    let mut others: Vec<Subagent> = known.filter_map(|child| child.about).collect();
    let calls = |child: &Subagent| {
        left.iter().any(|entry| {
            matches!(&entry.item, Item::ToolCall(call)
                if child.tool_call_id.as_ref() == Some(&call.call_id))
                && entry.provider == child.provider
        })
    };
    let mut found: Vec<Subagent> = others.extract_if(.., |child| calls(child)).collect();
    let mut next = 0;
    while let Some(parent) = found.get(next).map(|parent| parent.id.clone()) {
        found.extend(others.extract_if(.., |child| {
            child.parent_subagent_id.as_ref() == Some(&parent)
        }));
        next += 1;
    }
    found.into_iter().map(|child| child.id).collect()
}

/// Which helpers to put away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// `None` means all.
    pub ids: Option<Vec<String>>,
    /// Only those that this helper started, or with `Some(None)` those that the agent started.
    pub parent: Option<Option<String>>,
}

impl Selection {
    fn has(&self, subagent: &Subagent) -> bool {
        let ids = self.ids.as_ref();
        ids.is_none_or(|ids| ids.contains(&subagent.id))
            && (self.parent.as_ref()).is_none_or(|parent| *parent == subagent.parent_subagent_id)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Archived {
    /// All that are put away now, with those that were before.
    pub all: Vec<Subagent>,
    /// Those that changed.
    pub changed: Vec<Subagent>,
    /// The ids of those that still work.
    pub skipped: Vec<String>,
}

/// Puts away the helpers that are done.
pub fn archive(children: Vec<Child>, selection: &Selection, now: &str) -> Archived {
    let mut archived = Archived::default();
    for mut subagent in listed(children, true) {
        if !selection.has(&subagent) {
            continue;
        }
        if subagent.status == Status::Running {
            archived.skipped.push(subagent.id);
            continue;
        }
        if subagent.archived_at.is_none() {
            subagent.archived_at = Some(now.into());
            archived.changed.push(subagent.clone());
        }
        archived.all.push(subagent);
    }
    archived
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{History, ToolCall, ToolStatus};

    fn described(id: &str, status: Status, at: &str) -> Description {
        Description {
            id: id.into(),
            status: Some(status),
            at: Some(at.into()),
            ..Description::default()
        }
    }

    fn child(description: Description) -> Child {
        Child {
            id: description.id.clone(),
            about: Some(description.onto(None, "a", "p", "now")),
            retired: false,
        }
    }

    #[test]
    fn a_description_changes_only_what_it_names() {
        let first = Description {
            title: Some(Some("Explore".into())),
            cwd: Some(Some("/w".into())),
            ..described("c", Status::Running, "1")
        };
        let first = first.onto(None, "a", "p", "now");
        let done = described("c", Status::Completed, "2").onto(Some(first), "a", "p", "now");
        assert_eq!(done.title.as_deref(), Some("Explore"));
        assert_eq!((&*done.created_at, &*done.updated_at), ("1", "2"));
        let later = Description {
            id: "c".into(),
            cwd: Some(None),
            ..Description::default()
        };
        let later = later.onto(Some(done), "a", "p", "now");
        assert_eq!(later.status, Status::Completed);
        assert_eq!((later.cwd, &*later.updated_at), (None, "now"));
    }

    #[test]
    fn a_helper_comes_back_only_when_it_works_again() {
        let done = described("c", Status::Completed, "1").onto(None, "a", "p", "now");
        let away = Subagent {
            archived_at: Some("2".into()),
            ..done
        };
        let late = described("c", Status::Failed, "3").onto(Some(away), "a", "p", "now");
        assert_eq!(late.archived_at.as_deref(), Some("2"));
        let again = described("c", Status::Running, "4").onto(Some(late), "a", "p", "now");
        assert_eq!(again.archived_at, None);
    }

    #[test]
    fn helpers_leave_with_the_call_that_started_them() {
        let from = |id: &str, call: Option<&str>, parent: Option<&str>| {
            child(Description {
                tool_call_id: Some(call.map(Into::into)),
                parent_subagent_id: Some(parent.map(Into::into)),
                ..described(id, Status::Completed, id)
            })
        };
        let mut history = History::new("e".into());
        let call = |id: &str| {
            Item::ToolCall(Box::new(ToolCall {
                call_id: id.into(),
                name: "Task".into(),
                mcp: None,
                status: ToolStatus::Completed,
                error: None,
                detail: serde_json::json!({}),
                metadata: None,
                agent_message: None,
            }))
        };
        for id in ["first", "second"] {
            history.append("p", call(id), None, "now").unwrap();
        }
        history.append("other", call("third"), None, "now").unwrap();
        let (_, left) = history.retire(2).unwrap();
        let mut earlier = from("1", Some("second"), None);
        earlier.retired = true;
        let children = vec![
            earlier,
            from("2", None, Some("3")),
            from("3", None, Some("4")),
            from("4", Some("second"), None),
            from("5", Some("first"), None),
            from("6", Some("third"), None),
            from("7", None, None),
        ];
        assert_eq!(started_by(&left, children), ["4", "3", "2"]);
    }

    #[test]
    fn puts_away_what_is_done_among_the_chosen() {
        let below = |id: &str, parent: &str, status, at: &str| {
            child(Description {
                parent_subagent_id: Some(Some(parent.into())),
                ..described(id, status, at)
            })
        };
        let mut earlier = child(described("earlier", Status::Failed, "0"));
        earlier.about.as_mut().unwrap().archived_at = Some("1".into());
        let mut gone = child(described("gone", Status::Completed, "0"));
        gone.retired = true;
        let children = vec![
            below("nested-running", "done", Status::Running, "4"),
            below("nested", "done", Status::Completed, "3"),
            child(described("working", Status::Running, "2")),
            child(described("done", Status::Completed, "1")),
            earlier,
            gone,
        ];
        let ids = |list: &[Subagent]| -> Vec<String> {
            list.iter().map(|subagent| subagent.id.clone()).collect()
        };
        assert_eq!(
            ids(&listed(children.clone(), false)),
            ["done", "working", "nested", "nested-running"]
        );
        let of_the_agent = Selection {
            parent: Some(None),
            ids: None,
        };
        let archived = archive(children.clone(), &of_the_agent, "5");
        assert_eq!(ids(&archived.all), ["earlier", "done"]);
        assert_eq!(archived.all[0].archived_at.as_deref(), Some("1"));
        assert_eq!(archived.all[1].archived_at.as_deref(), Some("5"));
        assert_eq!(ids(&archived.changed), ["done"]);
        assert_eq!(archived.skipped, ["working"]);
        let some = Selection {
            parent: Some(Some("done".into())),
            ids: Some(vec!["nested-running".into(), "done".into()]),
        };
        let archived = archive(children, &some, "5");
        assert_eq!(archived.all, []);
        assert_eq!(archived.skipped, ["nested-running"]);
    }
}
