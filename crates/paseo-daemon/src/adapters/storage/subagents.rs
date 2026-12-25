//! The helpers of agents in the database. Each is described next to its conversation, which is kept
//! like the one of an agent.

use std::sync::Arc;

use paseo_core::agents::subagents::{Child, Subagent};
use paseo_core::timeline::{History, Item};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde_json::json;

use super::Database;
use super::conversations::{self, Conversation, Rows, Saved};

pub struct Subagents {
    database: Arc<Database>,
}

impl Subagents {
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// All helpers of an agent, in no particular order.
    pub fn children(&self, agent: &str) -> rusqlite::Result<Vec<Child>> {
        self.database.read(|sql| children(sql, agent))
    }

    /// Saves what `change` makes of a helper, also if it is a new one. `None` if it was retired.
    pub fn describe(
        &self,
        agent: &str,
        id: &str,
        epoch: &str,
        change: impl FnOnce(Option<Subagent>) -> Subagent,
    ) -> rusqlite::Result<Option<Subagent>> {
        self.database.write(|sql| {
            let known = find(sql, agent, id)?;
            if known.as_ref().is_some_and(|(_, child)| child.retired) {
                return Ok(None);
            }
            let (scope, about) = match known {
                Some((scope, child)) => (scope, child.about),
                None => (conversations::create(sql, agent, Some(id), epoch)?, None),
            };
            let subagent = change(about);
            sql.execute(
                "UPDATE timeline_scopes SET descriptor = ? WHERE id = ?",
                params![json!(subagent).to_string(), scope],
            )?;
            Ok(Some(subagent))
        })
    }

    /// Changes many helpers of an agent together. `change` gives what to save, and a result.
    pub fn change_all<T>(
        &self,
        agent: &str,
        change: impl FnOnce(Vec<Child>) -> (Vec<Subagent>, T),
    ) -> rusqlite::Result<T> {
        self.database.write(|sql| {
            let (changed, result) = change(children(sql, agent)?);
            for subagent in changed {
                sql.execute(
                    "UPDATE timeline_scopes SET descriptor = ? \
                     WHERE agent_id = ? AND subagent_id = ? AND child_retired = 0",
                    params![json!(subagent).to_string(), agent, subagent.id],
                )?;
            }
            Ok(result)
        })
    }

    /// What a helper said and did. `provider` is for old rows that do not name theirs.
    pub fn load(
        &self,
        agent: &str,
        id: &str,
        provider: &str,
    ) -> rusqlite::Result<Option<Conversation>> {
        self.database.read(|sql| {
            sql.query_row(
                "SELECT id, epoch, next_seq FROM timeline_scopes \
                 WHERE agent_id = ? AND subagent_id = ?",
                [agent, id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .map(|scope| {
                let shelf = |id| Saved::new(&self.database, Some(id), provider);
                conversations::history(sql, scope, shelf)
            })
            .transpose()
        })
    }

    /// What a new helper says, of which nothing is saved yet.
    pub fn begin(&self, provider: &str, epoch: String) -> Conversation {
        History::on(Saved::new(&self.database, None, provider), epoch)
    }

    /// Adds rows to what a helper said and saves them, all or none. `false` if it was retired.
    pub fn add(
        &self,
        agent: &str,
        id: &str,
        history: &mut Conversation,
        provider: &str,
        rows: Vec<(Item, String)>,
    ) -> rusqlite::Result<bool> {
        let rows = Rows::added_to(history, provider, rows)?;
        let scope = self.database.write(|sql| {
            let scope = match find(sql, agent, id)? {
                Some((_, child)) if child.retired => return Ok(None),
                Some((scope, _)) => scope,
                None => conversations::create(sql, agent, Some(id), &history.epoch)?,
            };
            rows.save(sql, scope)?;
            Ok(Some(scope))
        })?;
        if scope.is_none() {
            return Ok(false);
        }
        history.shelf_mut().scope = scope;
        rows.are_saved(history);
        Ok(true)
    }

    /// Deletes a helper and all that it said. `false` if it was retired.
    pub fn remove(&self, agent: &str, id: &str) -> rusqlite::Result<bool> {
        self.database.write(|sql| match find(sql, agent, id)? {
            Some((_, child)) if child.retired => Ok(false),
            Some((scope, _)) => {
                sql.execute("DELETE FROM timeline_scopes WHERE id = ?", [scope])?;
                Ok(true)
            }
            None => Ok(true),
        })
    }
}

const COLUMNS: &str = "SELECT id, subagent_id, descriptor, child_retired FROM timeline_scopes";

fn find(sql: &Transaction, agent: &str, id: &str) -> rusqlite::Result<Option<(i64, Child)>> {
    sql.query_row(
        &format!("{COLUMNS} WHERE agent_id = ? AND subagent_id = ?"),
        [agent, id],
        child,
    )
    .optional()
}

fn children(sql: &Connection, agent: &str) -> rusqlite::Result<Vec<Child>> {
    sql.prepare(&format!(
        "{COLUMNS} WHERE agent_id = ? AND subagent_id IS NOT NULL"
    ))?
    .query_map([agent], |row| Ok(child(row)?.1))?
    .collect()
}

fn child(row: &Row) -> rusqlite::Result<(i64, Child)> {
    let id: String = row.get(1)?;
    let about: Option<String> = row.get(2)?;
    let about = about.and_then(|about| {
        serde_json::from_str(&about)
            // The other helpers are worth more than none of them.
            .inspect_err(|error| tracing::error!(%error, id, "a helper cannot be read"))
            .ok()
    });
    let retired = row.get(3)?;
    Ok((row.get(0)?, Child { id, about, retired }))
}

#[cfg(test)]
mod tests {
    use paseo_core::agents::subagents::{Description, Selection, Status, archive};

    use super::*;
    use crate::adapters::files::TestFolder;

    fn open(folder: &TestFolder) -> Subagents {
        let database = Database::open(&folder.0.join("paseo.db")).unwrap();
        Subagents::new(Arc::new(database))
    }

    fn describe(store: &Subagents, agent: &str, id: &str, status: Status) -> Option<Subagent> {
        let description = Description {
            id: id.into(),
            status: Some(status),
            ..Description::default()
        };
        let change = |known| description.onto(known, agent, "p", "now");
        store.describe(agent, id, "e", change).unwrap()
    }

    fn said(text: &str) -> (Item, String) {
        let item = Item::AssistantMessage {
            text: text.into(),
            message_id: None,
        };
        (item, "now".into())
    }

    #[test]
    fn helpers_and_what_they_said_outlive_the_daemon() {
        let folder = TestFolder::new();
        let store = open(&folder);
        // It can speak before it is described.
        let mut history = store.begin("p", "e".into());
        for text in ["one ", "two"] {
            let rows = vec![said(text)];
            assert!(store.add("a", "c", &mut history, "p", rows).unwrap());
        }
        assert_eq!(store.children("a").unwrap()[0].about, None);
        describe(&store, "a", "c", Status::Completed);
        describe(&store, "b", "c", Status::Running);
        let archived = store
            .change_all("a", |children| {
                let archived = archive(children, &Selection::default(), "later");
                (archived.changed.clone(), archived)
            })
            .unwrap();
        assert_eq!(archived.changed.len(), 1);
        drop(store);

        let store = open(&folder);
        let about = store.children("a").unwrap().remove(0).about.unwrap();
        assert_eq!(about, archived.all[0]);
        let loaded = store.load("a", "c", "p").unwrap().unwrap();
        assert_eq!(loaded.entries().unwrap(), history.entries().unwrap());
        assert_eq!((&*loaded.epoch, loaded.next_seq()), ("e", 3));
        assert!(store.remove("a", "c").unwrap());
        assert_eq!(store.children("a").unwrap(), []);
        assert!(store.load("a", "c", "p").unwrap().is_none());
        assert_eq!(store.children("b").unwrap().len(), 1);
    }

    #[test]
    fn late_news_of_a_retired_helper_do_not_count() {
        let folder = TestFolder::new();
        let store = open(&folder);
        describe(&store, "a", "c", Status::Running);
        store
            .database
            .write(|sql| sql.execute("UPDATE timeline_scopes SET child_retired = 1", []))
            .unwrap();
        assert_eq!(describe(&store, "a", "c", Status::Completed), None);
        let mut history = store.begin("p", "e".into());
        let late = vec![said("late")];
        assert!(!store.add("a", "c", &mut history, "p", late).unwrap());
        assert!(!store.remove("a", "c").unwrap());
        let children = store.children("a").unwrap();
        assert_eq!(children[0].about.as_ref().unwrap().status, Status::Running);
    }
}
