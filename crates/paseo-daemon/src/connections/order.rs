//! The order of a list of agents, and where its next page begins.

use std::cmp::Ordering;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use paseo_core::agents::{Agent, Reason, Status};
use paseo_protocol::{
    FetchAgentsRequestMessageSortItem as By, FetchAgentsRequestMessageSortItemDirection as Way,
    FetchAgentsRequestMessageSortItemKey as Key,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Sorts by the first difference. A key that comes twice counts once.
pub struct Sorting(Vec<By>);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CursorError {
    #[error("Invalid fetch_agents cursor")]
    Invalid,
    #[error("fetch_agents cursor does not match current sort")]
    OtherSort,
}

/// The last agent of a page, in the form that Paseo gives to clients.
#[derive(Serialize, Deserialize)]
struct Cursor {
    sort: Vec<By>,
    values: Map<String, Value>,
    id: String,
}

impl Sorting {
    pub fn new(wanted: &[By]) -> Self {
        let mut sort: Vec<By> = vec![];
        for by in wanted {
            if sort.iter().all(|known| known.key != by.key) {
                sort.push(by.clone());
            }
        }
        Self(sort)
    }

    pub fn sort(&self, agents: &mut [Agent]) {
        agents.sort_by(|a, b| {
            let others = self.0.iter().map(|by| value(b, by.key));
            self.compare(a, others, &b.id)
        });
    }

    /// Whether an agent comes after the place where the last page ended.
    pub fn after(&self, cursor: &str) -> Result<impl Fn(&Agent) -> bool, CursorError> {
        let bytes = BASE64_URL_SAFE_NO_PAD.decode(cursor.trim_end_matches('='));
        let bytes = bytes.map_err(|_| CursorError::Invalid)?;
        let cursor: Cursor = serde_json::from_slice(&bytes).map_err(|_| CursorError::Invalid)?;
        if cursor.sort != self.0 {
            return Err(CursorError::OtherSort);
        }
        Ok(move |agent: &Agent| {
            let last = self.0.iter().map(|by| {
                let value = cursor.values.get(name(by.key));
                value.cloned().unwrap_or_default()
            });
            self.compare(agent, last, &cursor.id) == Ordering::Greater
        })
    }

    pub fn cursor(&self, last: &Agent) -> Option<String> {
        let values = self.0.iter();
        let values = values.map(|by| (name(by.key).to_owned(), value(last, by.key)));
        let cursor = Cursor {
            sort: self.0.clone(),
            values: values.collect(),
            id: last.id.clone(),
        };
        let text = serde_json::to_vec(&cursor).ok()?;
        Some(BASE64_URL_SAFE_NO_PAD.encode(text))
    }

    fn compare(&self, agent: &Agent, others: impl Iterator<Item = Value>, id: &str) -> Ordering {
        for (by, other) in self.0.iter().zip(others) {
            let order = compare(&value(agent, by.key), &other);
            if order.is_ne() {
                return match by.direction {
                    Way::Asc => order,
                    Way::Desc => order.reverse(),
                };
            }
        }
        agent.id.as_str().cmp(id)
    }
}

fn name(key: Key) -> &'static str {
    match key {
        Key::StatusPriority => "status_priority",
        Key::CreatedAt => "created_at",
        Key::UpdatedAt => "updated_at",
        Key::Title => "title",
        Key::ArchivedAt => "archived_at",
    }
}

fn value(agent: &Agent, key: Key) -> Value {
    let time = |text: &str| {
        let time = text.parse::<jiff::Timestamp>();
        json!(time.map_or(0, |time| time.as_millisecond()))
    };
    match key {
        Key::StatusPriority => json!(urgency(agent)),
        Key::CreatedAt => time(&agent.created_at),
        Key::UpdatedAt => time(&agent.updated_at),
        Key::Title => json!(agent.title.as_deref().unwrap_or_default().to_lowercase()),
        Key::ArchivedAt => agent.archived_at.as_deref().map_or(json!(0), time),
    }
}

/// The smallest number is the most urgent.
fn urgency(agent: &Agent) -> u8 {
    let reason = agent.attention().map(|attention| attention.reason);
    match agent.status() {
        _ if !agent.requests().is_empty() || reason == Some(Reason::Permission) => 0,
        _ if reason == Some(Reason::Error) => 1,
        Status::Running => 2,
        _ if agent.waits_for() > 0 => 2,
        Status::Initializing => 3,
        _ => 4,
    }
}

/// Paseo compares words by the rules of the user's language. This compares letters by their
/// number, which is the same for plain English.
fn compare(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .partial_cmp(&b.as_f64())
            .unwrap_or(Ordering::Equal),
        (Value::Null, Value::Null) => Ordering::Equal,
        (Value::Null, _) => Ordering::Less,
        (_, Value::Null) => Ordering::Greater,
        _ => a.as_str().cmp(&b.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use paseo_core::agents::{Plan, Session};

    use super::*;

    fn agents() -> Vec<Agent> {
        let agent = |id: &str, title: &str, minute: u8| {
            let plan = Plan {
                id: id.into(),
                title: Some(title.into()),
                ..Plan::default()
            };
            Agent::new(
                plan,
                Session::default(),
                &format!("2026-01-01T00:0{minute}:00Z"),
            )
        };
        vec![
            agent("a", "Two", 2),
            agent("b", "one", 1),
            agent("c", "two", 3),
        ]
    }

    #[test]
    fn pages_follow_each_other_without_gaps() {
        let by = |key, direction| By { key, direction };
        let title = by(Key::Title, Way::Desc);
        let sorting = Sorting::new(&[title.clone(), title, by(Key::CreatedAt, Way::Desc)]);
        let mut agents = agents();
        sorting.sort(&mut agents);
        let ids: Vec<_> = agents.iter().map(|agent| &*agent.id).collect();
        assert_eq!(ids, ["c", "a", "b"]);
        let cursor = sorting.cursor(&agents[0]).unwrap();
        let after = sorting.after(&cursor).unwrap();
        let rest: Vec<_> = agents.iter().filter(|agent| after(agent)).collect();
        assert_eq!(rest, [&agents[1], &agents[2]]);

        let other = Sorting::new(&[by(Key::UpdatedAt, Way::Asc)]);
        assert_eq!(other.after(&cursor).err(), Some(CursorError::OtherSort));
        assert_eq!(other.after("odd").err(), Some(CursorError::Invalid));
    }
}
