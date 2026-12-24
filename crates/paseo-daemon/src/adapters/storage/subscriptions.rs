//! Which agent follows which, so that a restart loses no news.
//!
//! Paseo can also follow agents on other computers. This daemon can't yet, and leaves those rows
//! as they are.

use std::sync::Arc;

use paseo_core::agents::following::Following;
use rusqlite::{OptionalExtension, Row, params};
use uuid::Uuid;

use super::Database;

pub struct Subscriptions {
    database: Arc<Database>,
}

const COLUMNS: &str = "id, subscriber_agent_id, target_agent_id, bound_to_parent, \
                       last_notified_turn_id, created_at";

impl Subscriptions {
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// The oldest first.
    pub fn all(&self) -> rusqlite::Result<Vec<Following>> {
        self.database.read(|sql| {
            let mut rows = sql.prepare(&format!(
                "SELECT {COLUMNS} FROM agent_subscriptions WHERE target_server_id IS NULL \
                 ORDER BY created_at, id"
            ))?;
            rows.query_map([], following)?.collect()
        })
    }

    /// Lets an agent follow another one. If it does already, only what is given here changes.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "agents begin to follow with tools")
    )]
    pub fn add(
        &self,
        follower: &str,
        followed: &str,
        by_birth: Option<bool>,
        last: Option<&str>,
        now: &str,
    ) -> rusqlite::Result<Following> {
        self.database.write(|sql| {
            let known: Option<String> = sql
                .query_row(
                    "SELECT id FROM agent_subscriptions WHERE subscriber_agent_id = ? \
                     AND target_agent_id = ? AND target_server_id IS NULL",
                    [follower, followed],
                    |row| row.get(0),
                )
                .optional()?;
            let id = known.unwrap_or_else(|| Uuid::new_v4().to_string());
            sql.query_row(
                &format!(
                    "INSERT INTO agent_subscriptions ({COLUMNS}, updated_at) \
                     VALUES (?1, ?2, ?3, COALESCE(?4, 0), ?5, ?6, ?6) \
                     ON CONFLICT (id) DO UPDATE SET updated_at = ?6, \
                     bound_to_parent = COALESCE(?4, bound_to_parent), \
                     last_notified_turn_id = COALESCE(?5, last_notified_turn_id) \
                     RETURNING {COLUMNS}"
                ),
                params![id, follower, followed, by_birth, last, now],
                following,
            )
        })
    }

    /// The follower knows about this turn.
    pub fn note(&self, id: &str, turn: &str, now: &str) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            sql.execute(
                "UPDATE agent_subscriptions SET last_notified_turn_id = ?2, updated_at = ?3 \
                 WHERE id = ?1",
                [id, turn, now],
            )
            .map(drop)
        })
    }

    pub fn remove(&self, id: &str) -> rusqlite::Result<()> {
        let one = "DELETE FROM agent_subscriptions WHERE id = ?";
        self.database.write(|sql| sql.execute(one, [id]).map(drop))
    }

    /// Forgets everything that an agent follows, also on other computers.
    pub fn remove_follower(&self, agent: &str) -> rusqlite::Result<()> {
        let all = "DELETE FROM agent_subscriptions WHERE subscriber_agent_id = ?";
        self.database
            .write(|sql| sql.execute(all, [agent]).map(drop))
    }
}

fn following(row: &Row) -> rusqlite::Result<Following> {
    Ok(Following {
        id: row.get(0)?,
        follower: row.get(1)?,
        followed: row.get(2)?,
        by_birth: row.get(3)?,
        last: row.get(4)?,
        since: row.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn an_agent_follows_another_one_only_once() {
        let folder = TestFolder::new();
        let database = Arc::new(Database::open(&folder.0.join("paseo.db")).unwrap());
        let remote =
            "INSERT INTO agent_subscriptions VALUES ('r', 'a', 'b', 's', 0, NULL, '0', '0')";
        database
            .write(|sql| sql.execute(remote, []).map(drop))
            .unwrap();
        let subscriptions = Subscriptions::new(Arc::clone(&database));
        let first = subscriptions.add("a", "b", Some(true), None, "1").unwrap();
        assert_eq!((first.by_birth, first.last.as_deref()), (true, None));
        subscriptions.note(&first.id, "t", "2").unwrap();
        let again = subscriptions.add("a", "b", None, None, "3").unwrap();
        let last = Some("t".into());
        assert_eq!(again, Following { last, ..first });
        let other = subscriptions.add("c", "b", None, Some("u"), "2").unwrap();
        assert_eq!((other.by_birth, other.last.as_deref()), (false, Some("u")));
        assert_eq!(subscriptions.all().unwrap(), [again.clone(), other.clone()]);

        subscriptions.remove(&again.id).unwrap();
        assert_eq!(subscriptions.all().unwrap(), [other]);
        let count = || {
            let all = "SELECT count(*) FROM agent_subscriptions";
            database.read(|sql| sql.query_row(all, [], |row| row.get::<_, i64>(0)))
        };
        // The one on another computer is still there.
        assert_eq!(count().unwrap(), 2);
        subscriptions.remove_follower("a").unwrap();
        assert_eq!(count().unwrap(), 1);
    }
}
