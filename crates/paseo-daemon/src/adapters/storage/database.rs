//! `paseo.db`, with the same tables and versions as in Paseo, so that either daemon can use it.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::adapters::files;

/// SQLite shortens the file with its latest changes to this size once they are in the database.
const LARGEST_LOG: u64 = 64 * 1024 * 1024;

/// The tables of one part of Paseo. Its version is the number of steps that were done.
struct Module {
    name: &'static str,
    steps: &'static [Step],
}

struct Step {
    sql: &'static str,
    /// A daemon that only knows the steps before this one cannot use the tables any more.
    breaking: bool,
}

const fn step(sql: &'static str) -> Step {
    Step {
        sql,
        breaking: false,
    }
}

const MODULES: &[Module] = &[
    Module {
        name: "timeline",
        steps: &[
            step(include_str!("tables/timeline_1.sql")),
            Step {
                sql: include_str!("tables/timeline_2.sql"),
                breaking: true,
            },
        ],
    },
    Module {
        name: "agent_message_queues",
        steps: &[step(include_str!("tables/agent_message_queues_1.sql"))],
    },
    Module {
        name: "agent_subscriptions",
        steps: &[step(include_str!("tables/agent_subscriptions_1.sql"))],
    },
    Module {
        name: "mcp_server",
        steps: &[
            step(include_str!("tables/mcp_server_1.sql")),
            step(include_str!("tables/mcp_server_2.sql")),
        ],
    },
];

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error(
        "it was changed by a newer Paseo: '{module}' needs version {needed}, and this daemon knows version {known}"
    )]
    TooNew {
        module: &'static str,
        needed: usize,
        known: usize,
    },
    #[error("{0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("{0}")]
    File(#[from] std::io::Error),
}

pub struct Database {
    connection: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, OpenError> {
        // The file holds every message. SQLite gives its side files the same mode.
        files::private_file(path)?;
        Self::with(Connection::open(path)?)
    }

    fn with(mut connection: Connection) -> Result<Self, OpenError> {
        connection.busy_timeout(Duration::from_secs(5))?;
        // Looked at first, because the settings below already write to the file.
        for module in MODULES {
            version(&connection, module)?;
        }
        let pages: i64 = connection.pragma_query_value(None, "page_count", |row| row.get(0))?;
        if pages == 0 {
            connection.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        }
        connection.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        connection.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA checkpoint_fullfsync = ON;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;",
        )?;
        connection.pragma_update_and_check(None, "journal_size_limit", LARGEST_LOG, |_| Ok(()))?;
        let change = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        change.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_versions (module TEXT PRIMARY KEY, \
             version INTEGER NOT NULL, min_reader_version INTEGER NOT NULL)",
        )?;
        for module in MODULES {
            update(&change, module)?;
        }
        change.commit()?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    /// Does all of `work` or, after an error, nothing of it.
    pub fn write<T>(
        &self,
        work: impl FnOnce(&Transaction) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        // An open transaction is rolled back when a panic drops it, so the connection stays good.
        let mut connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let change = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let done = work(&change)?;
        change.commit()?;
        Ok(done)
    }

    pub fn read<T>(
        &self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        work(&connection)
    }
}

/// The steps that were done, and the oldest version that can still read the tables.
fn version(connection: &Connection, module: &Module) -> Result<(usize, usize), OpenError> {
    if !connection.table_exists(None, "schema_versions")? {
        return Ok((0, 0));
    }
    let found = connection
        .query_row(
            "SELECT version, min_reader_version FROM schema_versions WHERE module = ?",
            [module.name],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let (done, needed) = found.unwrap_or_default();
    if needed > module.steps.len() {
        return Err(OpenError::TooNew {
            module: module.name,
            needed,
            known: module.steps.len(),
        });
    }
    Ok((done, needed))
}

fn update(change: &Transaction, module: &Module) -> Result<(), OpenError> {
    let (done, needed) = version(change, module)?;
    if done >= module.steps.len() {
        return Ok(());
    }
    let mut needed = needed.max(1);
    for (index, step) in module.steps.iter().enumerate().skip(done) {
        change.execute_batch(step.sql)?;
        if step.breaking {
            needed = index + 1;
        }
    }
    change.execute(
        "INSERT INTO schema_versions (module, version, min_reader_version) VALUES (?, ?, ?) \
         ON CONFLICT (module) DO UPDATE SET version = excluded.version, \
         min_reader_version = excluded.min_reader_version",
        params![module.name, module.steps.len(), needed],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_again_and_refuses_what_a_newer_paseo_changed() {
        let folder = files::TestFolder::new();
        let path = folder.0.join("paseo.db");
        for _ in 0..2 {
            Database::open(&path).unwrap();
        }
        let database = Database::open(&path).unwrap();
        let limit = database.read(|sql| {
            sql.pragma_query_value(None, "journal_size_limit", |row| row.get::<_, i64>(0))
        });
        assert_eq!(limit.unwrap(), 67_108_864);
        let versions = database.read(|sql| {
            sql.prepare("SELECT module, version, min_reader_version FROM schema_versions")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<(String, i64, i64)>>>()
        });
        let want = [
            ("timeline", 2, 2),
            ("agent_message_queues", 1, 1),
            ("agent_subscriptions", 1, 1),
            ("mcp_server", 2, 1),
        ];
        assert_eq!(
            versions.unwrap(),
            want.map(|(name, done, needed)| (name.to_owned(), done, needed))
        );
        database
            .write(|sql| sql.execute("UPDATE schema_versions SET min_reader_version = 3", []))
            .unwrap();
        drop(database);
        let refused = Database::open(&path);
        assert!(matches!(refused, Err(OpenError::TooNew { needed: 3, .. })));
    }
}
