//! Copies conversations from the database of another daemon.

use std::path::Path;

use rusqlite::{Connection, Transaction};

use super::{Conversations, Database};

/// The tables that hold parts of a conversation, each by the scope that it belongs to.
const PARTS: [&str; 5] = [
    "timeline_rows",
    "timeline_text",
    "timeline_source_ranges",
    "timeline_retirements",
    "timeline_retired_keys",
];

/// Where the uploads were, and where they are now.
pub struct Moved<'a> {
    /// The same folder in two ways, because a path can go through a link.
    pub from: [&'a Path; 2],
    pub to: &'a Path,
}

impl Conversations {
    /// Copies what these agents and their helpers said, all or nothing. Agents that have a conversation here keep it.
    /// The database at `path` must be a copy that nobody else uses, because its tables are brought up to date.
    pub fn copy_from(
        &self,
        path: &Path,
        agents: &[&str],
        uploads: &Moved,
    ) -> Result<(), super::database::OpenError> {
        drop(Database::open(path)?);
        let place = path.to_string_lossy();
        self.database
            .read(|sql| sql.execute("ATTACH DATABASE ? AS other", [&place]))?;
        let copied = self.database.write(|sql| {
            // Every scope moves by the same distance, so none meets another.
            let shift = sql.query_row(
                "SELECT COALESCE(MAX(id), 0) FROM main.timeline_scopes",
                [],
                |row| row.get(0),
            )?;
            for agent in agents {
                copy(sql, agent, shift, uploads)?;
            }
            Ok(())
        });
        self.database
            .read(|sql| sql.execute("DETACH DATABASE other", []))?;
        Ok(copied?)
    }
}

fn copy(sql: &Transaction, agent: &str, shift: i64, uploads: &Moved) -> rusqlite::Result<()> {
    let is_here = "SELECT EXISTS (SELECT 1 FROM main.timeline_scopes WHERE agent_id = ?)";
    if sql.query_row(is_here, [agent], |row| row.get(0))? {
        return Ok(());
    }
    let columns = columns(sql, "timeline_scopes")?;
    let moved = columns.replacen("id,", "id + ?1,", 1);
    sql.execute(
        &format!(
            "INSERT INTO main.timeline_scopes ({columns}) \
             SELECT {moved} FROM other.timeline_scopes WHERE agent_id = ?2"
        ),
        (shift, agent),
    )?;
    let in_json = |path: &Path| {
        let path = path.join("").to_string_lossy().into_owned();
        let text = serde_json::Value::String(path).to_string();
        // Without the last quotation mark, because the name of the file follows.
        format!("\"path\":{}", text.trim_end_matches('"'))
    };
    let ([from, also_from], to) = (uploads.from.map(in_json), in_json(uploads.to));
    for table in PARTS {
        let columns = self::columns(sql, table)?;
        let mut moved = columns.replacen("scope_id", "scope_id + ?1", 1);
        let is_rows = table == "timeline_rows";
        if is_rows {
            // Quotation marks inside a text have a backslash, so only real paths match.
            moved = moved.replace(", row", ", REPLACE(REPLACE(row, ?3, ?5), ?4, ?5)");
        }
        let text = format!(
            "INSERT INTO main.{table} ({columns}) SELECT {moved} FROM other.{table} \
             WHERE scope_id IN (SELECT id FROM other.timeline_scopes WHERE agent_id = ?2)"
        );
        match is_rows {
            true => sql.execute(&text, (shift, agent, &from, &also_from, &to))?,
            false => sql.execute(&text, (shift, agent))?,
        };
    }
    Ok(())
}

/// The names of all columns, in order. The other database can have more, which a newer Paseo added.
fn columns(sql: &Connection, table: &str) -> rusqlite::Result<String> {
    let mut names = sql.prepare("SELECT name FROM pragma_table_info(?, 'main') ORDER BY cid")?;
    let names = names.query_map([table], |row| row.get::<_, String>(0))?;
    Ok(names.collect::<rusqlite::Result<Vec<_>>>()?.join(", "))
}
