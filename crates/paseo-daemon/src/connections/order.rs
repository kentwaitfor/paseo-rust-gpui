//! The order of a list, and where its next page begins.

use std::cmp::{Ordering, Reverse};

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use paseo_core::agents::{Agent, Reason, Status};
use paseo_core::search::Closeness;
use paseo_protocol::{
    CreationSnapshotWorkspace as Workspace, CreationSnapshotWorkspaceStatus as Standing,
    FetchAgentsRequestMessageSortItem, FetchAgentsRequestMessageSortItemDirection as AgentWay,
    FetchAgentsRequestMessageSortItemKey as AgentKey, FetchWorkspacesRequestMessageSortItem,
    FetchWorkspacesRequestMessageSortItemDirection as WorkspaceWay,
    FetchWorkspacesRequestMessageSortItemKey as WorkspaceKey,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::agents::Snapshot;

/// Something that a client can put in an order.
pub trait Row {
    type Key: Copy + PartialEq + Serialize + DeserializeOwned;
    /// The request for this list, as errors name it.
    const LIST: &'static str;
    fn id(&self) -> &str;
    fn value(&self, key: Self::Key) -> Value;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Asc,
    Desc,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct By<K> {
    pub key: K,
    #[serde(rename = "direction")]
    pub way: Way,
}

impl From<&FetchAgentsRequestMessageSortItem> for By<AgentKey> {
    fn from(asked: &FetchAgentsRequestMessageSortItem) -> Self {
        let way = match asked.direction {
            AgentWay::Asc => Way::Asc,
            AgentWay::Desc => Way::Desc,
        };
        Self {
            key: asked.key,
            way,
        }
    }
}

impl From<&FetchWorkspacesRequestMessageSortItem> for By<WorkspaceKey> {
    fn from(asked: &FetchWorkspacesRequestMessageSortItem) -> Self {
        let way = match asked.direction {
            WorkspaceWay::Asc => Way::Asc,
            WorkspaceWay::Desc => Way::Desc,
        };
        Self {
            key: asked.key,
            way,
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CursorError {
    #[error("Invalid {0} cursor")]
    Invalid(&'static str),
    #[error("{0} cursor does not match current sort")]
    OtherSort(&'static str),
    #[error("{0} cursor does not match current query")]
    OtherQuery(&'static str),
}

/// What a client asked for at a time.
#[derive(Debug, Clone, Default)]
pub struct Window {
    pub limit: usize,
    /// Where the last page ended.
    pub cursor: Option<String>,
}

pub struct Page<T> {
    pub rows: Vec<T>,
    /// Rows in all pages.
    pub total: usize,
    pub has_more: bool,
    pub next: Option<String>,
}

impl Window {
    /// Cuts a page out of rows that are in their order.
    fn cut<T>(
        &self,
        total: usize,
        mut rows: Vec<T>,
        cursor: impl Fn(&T) -> Option<String>,
    ) -> Page<T> {
        let has_more = rows.len() > self.limit;
        rows.truncate(self.limit);
        Page {
            next: rows.last().filter(|_| has_more).and_then(cursor),
            total,
            has_more,
            rows,
        }
    }
}

fn read<T: DeserializeOwned>(cursor: &str) -> Option<T> {
    let bytes = BASE64_URL_SAFE_NO_PAD.decode(cursor.trim_end_matches('='));
    serde_json::from_slice(&bytes.ok()?).ok()
}

fn write(cursor: &impl Serialize) -> Option<String> {
    let text = serde_json::to_vec(cursor).ok()?;
    Some(BASE64_URL_SAFE_NO_PAD.encode(text))
}

/// Sorts by the first difference. A key that comes twice counts once.
pub struct Sorting<R: Row>(Vec<By<R::Key>>);

/// The last row of a page, in the form that Paseo gives to clients.
#[derive(Serialize, Deserialize)]
struct Cursor<K> {
    sort: Vec<By<K>>,
    values: Map<String, Value>,
    id: String,
}

impl<R: Row> Sorting<R> {
    pub fn new(wanted: impl IntoIterator<Item = By<R::Key>>) -> Self {
        let mut sort: Vec<By<R::Key>> = vec![];
        for by in wanted {
            if sort.iter().all(|known| known.key != by.key) {
                sort.push(by);
            }
        }
        Self(sort)
    }

    pub fn page(&self, mut rows: Vec<R>, window: &Window) -> Result<Page<R>, CursorError> {
        let total = rows.len();
        rows.sort_by(|a, b| {
            let others = self.0.iter().map(|by| b.value(by.key));
            self.compare(a, others, b.id())
        });
        if let Some(cursor) = &window.cursor {
            let last: Cursor<R::Key> = read(cursor).ok_or(CursorError::Invalid(R::LIST))?;
            if last.sort != self.0 {
                return Err(CursorError::OtherSort(R::LIST));
            }
            rows.retain(|row| {
                let values = self.0.iter();
                let values = values.map(|by| last.values.get(&name(by.key)));
                let values = values.map(|value| value.cloned().unwrap_or_default());
                self.compare(row, values, &last.id).is_gt()
            });
        }
        Ok(window.cut(total, rows, |last| self.cursor(last)))
    }

    fn cursor(&self, last: &R) -> Option<String> {
        let values = self.0.iter();
        let values = values.map(|by| (name(by.key), last.value(by.key)));
        write(&Cursor {
            sort: self.0.clone(),
            values: values.collect(),
            id: last.id().to_owned(),
        })
    }

    fn compare(&self, row: &R, others: impl Iterator<Item = Value>, id: &str) -> Ordering {
        for (by, other) in self.0.iter().zip(others) {
            let order = compare(&row.value(by.key), &other);
            if order.is_ne() {
                return match by.way {
                    Way::Asc => order,
                    Way::Desc => order.reverse(),
                };
            }
        }
        row.id().cmp(id)
    }
}

/// Where a row stands in a list without an order that the client chose: what suits best comes
/// first, then the newest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Rank {
    group: (u8, u8),
    newest: Reverse<i64>,
    id: String,
}

impl Rank {
    pub fn of_agent_found(agent: &Agent, closeness: Closeness) -> Self {
        Self::of_agent(agent, (closeness as u8, 0))
    }

    /// Agents that want something from the user come first, then those that work.
    pub fn of_agent_by_need(agent: &Agent) -> Self {
        let busy = match agent.status() {
            Status::Running => 0,
            Status::Initializing => 1,
            Status::Idle => 2,
            Status::Error => 3,
            Status::Closed => 4,
        };
        Self::of_agent(agent, (u8::from(agent.attention().is_none()), busy))
    }

    fn of_agent(agent: &Agent, rank: (u8, u8)) -> Self {
        let times = [
            Some(&agent.updated_at),
            Some(&agent.created_at),
            agent.last_user_message_at.as_ref(),
            agent.archived_at.as_ref(),
            agent.attention().map(|attention| &attention.since),
        ];
        let newest = times.into_iter().flatten().map(|at| time(at)).max();
        Self {
            group: rank,
            newest: Reverse(newest.unwrap_or(0)),
            id: agent.id.clone(),
        }
    }

    pub fn of_workspace(workspace: &Workspace, closeness: Closeness) -> Self {
        Self {
            group: (closeness as u8, 0),
            newest: Reverse(last_used(workspace)),
            id: workspace.id.clone(),
        }
    }
}

/// How the places of a list came about, so that a cursor is not used for another list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Search(String),
    Need,
    Newest,
}

/// Puts rows in the order of their ranks.
pub fn page<R: Row>(
    reading: &Basis,
    mut rows: Vec<(Rank, R)>,
    window: &Window,
) -> Result<Page<R>, CursorError> {
    let total = rows.len();
    rows.sort_by(|(a, _), (b, _)| a.cmp(b));
    if let Some(cursor) = &window.cursor {
        let (before, last): (Basis, Rank) = read(cursor).ok_or(CursorError::Invalid(R::LIST))?;
        match (&before, reading) {
            (before, now) if before == now => {}
            (Basis::Search(_), Basis::Search(_)) => {
                return Err(CursorError::OtherQuery(R::LIST));
            }
            (Basis::Need, _) | (_, Basis::Need) => return Err(CursorError::Invalid(R::LIST)),
            _ => return Err(CursorError::OtherSort(R::LIST)),
        }
        rows.retain(|(rank, _)| *rank > last);
    }
    let page = window.cut(total, rows, |(last, _)| write(&(reading, last)));
    Ok(Page {
        rows: page.rows.into_iter().map(|(_, row)| row).collect(),
        total,
        has_more: page.has_more,
        next: page.next,
    })
}

fn name(key: impl Serialize) -> String {
    let name = serde_json::to_value(key).unwrap_or_default();
    name.as_str().unwrap_or_default().to_owned()
}

fn time(text: &str) -> i64 {
    let time = text.parse::<jiff::Timestamp>();
    time.map_or(0, |time| time.as_millisecond())
}

impl Row for Snapshot {
    type Key = AgentKey;
    const LIST: &'static str = "fetch_agents";

    fn id(&self) -> &str {
        &self.id
    }

    fn value(&self, key: AgentKey) -> Value {
        match key {
            AgentKey::StatusPriority => json!(urgency(self)),
            AgentKey::CreatedAt => json!(time(&self.created_at)),
            AgentKey::UpdatedAt => json!(time(&self.updated_at)),
            AgentKey::Title => json!(self.title.as_deref().unwrap_or_default().to_lowercase()),
            AgentKey::ArchivedAt => json!(self.archived_at.as_deref().map_or(0, time)),
        }
    }
}

impl Row for Workspace {
    type Key = WorkspaceKey;
    const LIST: &'static str = "fetch_workspaces";

    fn id(&self) -> &str {
        &self.id
    }

    fn value(&self, key: WorkspaceKey) -> Value {
        match key {
            WorkspaceKey::StatusPriority => json!(match self.status {
                Standing::NeedsInput => 0,
                Standing::Failed => 1,
                Standing::Running => 2,
                Standing::Waiting => 3,
                Standing::Attention => 4,
                Standing::Done => 5,
            }),
            WorkspaceKey::ActivityAt => match last_used(self) {
                0 => Value::Null,
                at => json!(at),
            },
            WorkspaceKey::Name => json!(self.name.to_lowercase()),
            WorkspaceKey::ProjectId => {
                json!(
                    self.project_id
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                )
            }
        }
    }
}

/// When somebody last wrote or changed something in a workspace.
fn last_used(workspace: &Workspace) -> i64 {
    let times = [
        workspace.last_user_message_at.iter().flatten().next(),
        workspace.updated_at.as_ref(),
        workspace.created_at.as_ref(),
    ];
    let times = times.into_iter().flatten().map(|at| time(at));
    times.max().unwrap_or(0)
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

    fn agents() -> Vec<Snapshot> {
        let agent = |id: &str, title: &str, minute: u8| {
            let plan = Plan {
                id: id.into(),
                title: Some(title.into()),
                ..Plan::default()
            };
            let at = format!("2026-01-01T00:0{minute}:00Z");
            Agent::new(plan, Session::default(), &at).into()
        };
        vec![
            agent("a", "Two", 2),
            agent("b", "one", 1),
            agent("c", "two", 3),
        ]
    }

    fn ids<R: Row>(page: &Page<R>) -> Vec<&str> {
        page.rows.iter().map(Row::id).collect()
    }

    fn window(limit: usize, cursor: Option<&String>) -> Window {
        Window {
            limit,
            cursor: cursor.cloned(),
        }
    }

    #[test]
    fn pages_follow_each_other_without_gaps() {
        let by = |key, way| By { key, way };
        let title = by(AgentKey::Title, Way::Desc);
        let sorting = Sorting::new([title.clone(), title, by(AgentKey::CreatedAt, Way::Desc)]);
        let first = sorting.page(agents(), &window(1, None)).unwrap();
        assert_eq!(
            (ids(&first), first.total, first.has_more),
            (vec!["c"], 3, true)
        );
        let second = sorting
            .page(agents(), &window(5, first.next.as_ref()))
            .unwrap();
        assert_eq!(
            (ids(&second), second.total, second.next.as_ref()),
            (vec!["a", "b"], 3, None)
        );

        let other = Sorting::new([by(AgentKey::UpdatedAt, Way::Asc)]);
        let refused = |cursor: Option<&String>| other.page(agents(), &window(1, cursor)).err();
        assert_eq!(
            refused(first.next.as_ref()),
            Some(CursorError::OtherSort("fetch_agents"))
        );
        assert_eq!(
            refused(Some(&"odd".into())),
            Some(CursorError::Invalid("fetch_agents"))
        );
    }

    #[test]
    fn what_fits_best_comes_first_and_a_cursor_belongs_to_one_search() {
        let rows = || {
            let how = [Closeness::InsideWord, Closeness::Word, Closeness::Word];
            let rows = agents().into_iter().zip(how);
            rows.map(|(agent, how)| (Rank::of_agent_found(&agent, how), agent))
                .collect()
        };
        let search = Basis::Search("zeta".into());
        let first = page(&search, rows(), &window(2, None)).unwrap();
        assert_eq!((ids(&first), first.total), (vec!["c", "b"], 3));
        let next = window(2, first.next.as_ref());
        assert_eq!(ids(&page(&search, rows(), &next).unwrap()), ["a"]);
        let other = Basis::Search("eta".into());
        let refused = page(&other, rows(), &next).err();
        assert_eq!(refused, Some(CursorError::OtherQuery("fetch_agents")));
        let refused = page(&Basis::Need, rows(), &next).err();
        assert_eq!(refused, Some(CursorError::Invalid("fetch_agents")));
    }
}
