//! Conversations in the database. A streamed message keeps its pieces apart, so that a new piece
//! never rewrites the message. Of a conversation that is open, only the outline is in memory.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use paseo_core::timeline::{
    Appended, Entry, History, Intent, Item, Outline, Retired, Retirement, Shelf,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::Deserialize;
use serde::de::{Deserializer, Visitor};
use serde_json::{Map, Value, json};

use super::{Database, Moving};

const SCOPE: &str = "SELECT id FROM timeline_scopes WHERE agent_id = ? AND subagent_id IS NULL";

/// The conversation of an agent or a helper, whose entries are read from the database.
pub type Conversation = History<Saved>;

/// The entries of one conversation in the database.
pub struct Saved {
    database: Arc<Database>,
    /// `None` until the first row of a new conversation is saved.
    pub(super) scope: Option<i64>,
    /// For old rows that do not name theirs.
    provider: String,
    /// The entries that this daemon's own form would change, by their first row. They were found
    /// when the conversation was opened, so the others are read without looking again.
    odd: HashSet<u64>,
}

impl Saved {
    pub(super) fn new(database: &Arc<Database>, scope: Option<i64>, provider: &str) -> Self {
        Self {
            database: Arc::clone(database),
            scope,
            provider: provider.into(),
            odd: HashSet::new(),
        }
    }

    /// Reads the saved form of an entry.
    fn entry(&self, seq: u64, row: &str, text: Option<String>) -> serde_json::Result<Entry> {
        if self.odd.contains(&seq) {
            return entry(row, text, &self.provider).map(|(entry, _)| entry);
        }
        let mut entry: Entry = serde_json::from_str(row)?;
        if let Some(text) = text
            && let Item::AssistantMessage { text: empty, .. } | Item::Reasoning { text: empty } =
                &mut entry.item
        {
            *empty = text;
        }
        Ok(entry)
    }
}

impl Shelf for Saved {
    type Error = rusqlite::Error;

    fn read(&self, first: u64, last: u64) -> rusqlite::Result<Vec<Entry>> {
        let Some(scope) = self.scope else {
            return Ok(vec![]);
        };
        self.database
            .read(|sql| entries(sql, scope, (first, last), self))
    }
}

pub struct Conversations {
    pub(super) database: Arc<Database>,
}

impl Conversations {
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// Starts the conversation of a new agent.
    pub fn create(
        &self,
        agent: &str,
        provider: &str,
        epoch: &str,
    ) -> rusqlite::Result<Conversation> {
        let scope = self.database.write(|sql| create(sql, agent, None, epoch))?;
        let shelf = Saved::new(&self.database, Some(scope), provider);
        Ok(History::on(shelf, epoch.into()))
    }

    /// `provider` is for old rows that do not name theirs.
    pub fn load(&self, agent: &str, provider: &str) -> rusqlite::Result<Option<Conversation>> {
        self.database.read(|sql| {
            let scope = sql
                .query_row(
                    "SELECT id, epoch, next_seq FROM timeline_scopes \
                     WHERE agent_id = ? AND subagent_id IS NULL",
                    [agent],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let shelf = |id| Saved::new(&self.database, Some(id), provider);
            scope.map(|scope| history(sql, scope, shelf)).transpose()
        })
    }

    /// Saves a row that was added. `piece` is the row itself, without what it was joined to.
    pub fn add(&self, agent: &str, added: &Appended, piece: &Item) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            let scope = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            add(sql, scope, added, piece)
        })
    }

    /// Adds many rows to a conversation and saves them, all or none.
    pub fn add_all(
        &self,
        agent: &str,
        history: &mut Conversation,
        provider: &str,
        rows: Vec<(Item, String)>,
    ) -> rusqlite::Result<()> {
        let rows = Rows::added_to(history, provider, rows)?;
        self.database.write(|sql| {
            let scope = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            rows.save(sql, scope)
        })?;
        rows.are_saved(history);
        Ok(())
    }

    /// Deletes all that an agent said, and what its helpers said.
    pub fn delete(&self, agent: &str) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            // The tables of rows follow by themselves.
            sql.execute("DELETE FROM timeline_scopes WHERE agent_id = ?", [agent])
                .map(drop)
        })
    }

    /// A rewind that is not finished.
    pub fn rewind(&self, agent: &str) -> rusqlite::Result<Option<Intent>> {
        self.database.read(|sql| {
            let saved: Option<Option<String>> = sql
                .query_row(
                    "SELECT rewind FROM timeline_scopes \
                     WHERE agent_id = ? AND subagent_id IS NULL",
                    [agent],
                    |row| row.get(0),
                )
                .optional()?;
            let read = |saved: String| serde_json::from_str(&saved);
            let intent = saved.flatten().map(read).transpose();
            intent.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
        })
    }

    pub fn set_rewind(&self, agent: &str, intent: Option<&Intent>) -> rusqlite::Result<()> {
        let intent = intent.map(|intent| json!(intent).to_string());
        self.database.write(|sql| {
            let scope: i64 = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            sql.execute(
                "UPDATE timeline_scopes SET rewind = ? WHERE id = ?",
                params![intent, scope],
            )
            .map(drop)
        })
    }

    /// The moves to another provider that are not finished, by agent. Those that this daemon
    /// cannot read are left out.
    pub fn moving(&self) -> rusqlite::Result<Vec<(String, Moving)>> {
        self.database.read(|sql| {
            let mut found = sql.prepare(
                "SELECT agent_id, provider_switch FROM timeline_scopes \
                 WHERE provider_switch IS NOT NULL AND subagent_id IS NULL",
            )?;
            let mut rows = found.query([])?;
            let mut moving = vec![];
            while let Some(row) = rows.next()? {
                let (agent, saved): (String, String) = (row.get(0)?, row.get(1)?);
                match Moving::read(&saved) {
                    Ok(one) => moving.push((agent, one)),
                    Err(error) => tracing::warn!(%error, agent, "an unknown kind of move"),
                }
            }
            Ok(moving)
        })
    }

    pub fn set_moving(&self, agent: &str, moving: Option<&Moving>) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            let scope: i64 = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            set_moving(sql, scope, moving)
        })
    }

    /// Saves the row with which the agent moves to another provider. From here on the move counts.
    pub fn move_over(
        &self,
        agent: &str,
        added: &Appended,
        item: &Item,
        moving: &Moving,
    ) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            let scope: i64 = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            // Another provider can use the same names for its turns and tool calls.
            sql.execute(
                "UPDATE timeline_rows SET identity_live = 0 \
                 WHERE scope_id = ? AND identity_live = 1",
                [scope],
            )?;
            sql.execute(
                "DELETE FROM timeline_retired_keys WHERE scope_id = ?",
                [scope],
            )?;
            add(sql, scope, added, item)?;
            sql.execute(
                "UPDATE timeline_scopes SET active_segment_start_seq = ? WHERE id = ?",
                params![added.seq, scope],
            )?;
            set_moving(sql, scope, Some(moving))
        })
    }

    /// Takes the entries in `left` out of the conversation, which finishes a rewind. The helpers
    /// that they started leave with them. All of it stays in the database.
    pub fn retire(
        &self,
        agent: &str,
        retirement: Retirement,
        left: &[Entry],
        helpers: &[String],
    ) -> rusqlite::Result<()> {
        let Retirement {
            seq,
            retire_from_seq: from,
        } = retirement;
        self.database.write(|sql| {
            let scope: i64 = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            sql.execute(
                "UPDATE timeline_rows SET retired_by = ?2, identity_live = 0 \
                 WHERE scope_id = ?1 AND retired_by IS NULL AND seq_start >= ?3",
                params![scope, seq, from],
            )?;
            let mut forget = sql.prepare(
                "INSERT OR IGNORE INTO timeline_retired_keys (scope_id, kind, key) \
                 VALUES (?, ?, ?)",
            )?;
            let mut has_rows = sql.prepare(
                "SELECT 1 FROM timeline_rows \
                 WHERE scope_id = ? AND turn_id = ? AND retired_by IS NULL",
            )?;
            for entry in left {
                if let Item::ToolCall(call) = &entry.item {
                    forget.execute(params![scope, "identity", call.call_id])?;
                }
                if let Some(turn) = &entry.turn_id
                    && !has_rows.exists(params![scope, turn])?
                {
                    forget.execute(params![scope, "turn", turn])?;
                }
            }
            // Rows that left still count as read.
            sql.execute(
                "UPDATE timeline_source_ranges SET row_seq_start = NULL \
                 WHERE scope_id = ?1 AND start_seq >= ?2 AND row_seq_start >= ?2",
                params![scope, from],
            )?;
            sql.execute(
                "INSERT INTO timeline_source_ranges (scope_id, start_seq, end_seq, row_seq_start) \
                 VALUES (?1, ?2, ?2, NULL)",
                params![scope, seq],
            )?;
            sql.execute(
                "INSERT INTO timeline_retirements (scope_id, seq, retire_from_seq) VALUES (?, ?, ?)",
                params![scope, seq, from],
            )?;
            sql.execute(
                "UPDATE timeline_scopes SET next_seq = ?2 + 1, \
                 min_seq = CASE min_seq WHEN 0 THEN ?2 ELSE min_seq END, \
                 active_count = active_count - ?3, \
                 active_max_seq_end = (SELECT COALESCE(MAX(seq_end), 0) FROM timeline_rows \
                 WHERE scope_id = ?1 AND retired_by IS NULL), \
                 retirement_count = retirement_count + 1, rewind = NULL WHERE id = ?1",
                params![scope, seq, left.len()],
            )?;
            for helper in helpers {
                sql.execute(
                    "UPDATE timeline_scopes SET child_retired = 1 \
                     WHERE agent_id = ? AND subagent_id = ?",
                    [agent, helper],
                )?;
            }
            Ok(())
        })
    }

    /// Saves an entry that changed without a new row.
    pub fn update(&self, agent: &str, entry: &Entry) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            let scope: i64 = sql.query_row(SCOPE, [agent], |row| row.get(0))?;
            save(sql, scope, entry)
        })
    }
}

/// Rows that were added to a conversation and are not saved yet. They are kept apart because the
/// conversation may read from the database while they are added, and not while they are saved.
pub(super) struct Rows(Vec<Row>);

struct Row {
    seq: u64,
    entry: Entry,
    joined: bool,
    piece: Item,
}

impl Rows {
    pub(super) fn added_to(
        history: &mut Conversation,
        provider: &str,
        rows: Vec<(Item, String)>,
    ) -> rusqlite::Result<Self> {
        let add = |(item, at): (Item, String)| {
            let piece = item.limited();
            let added = history.append(provider, piece.clone(), None, &at)?;
            Ok(Row {
                seq: added.seq,
                entry: added.entry.clone(),
                joined: added.joined,
                piece,
            })
        };
        rows.into_iter()
            .map(add)
            .collect::<Result<_, _>>()
            .map(Self)
    }

    pub(super) fn save(&self, sql: &Transaction, scope: i64) -> rusqlite::Result<()> {
        for row in &self.0 {
            let added = Appended {
                seq: row.seq,
                entry: &row.entry,
                joined: row.joined,
            };
            add(sql, scope, &added, &row.piece)?;
        }
        Ok(())
    }

    pub(super) fn are_saved(&self, history: &mut Conversation) {
        for row in &self.0 {
            history.shelved(row.entry.seq_start, true);
        }
    }
}

fn set_moving(sql: &Transaction, scope: i64, moving: Option<&Moving>) -> rusqlite::Result<()> {
    sql.execute(
        "UPDATE timeline_scopes SET provider_switch = ? WHERE id = ?",
        params![moving.map(Moving::write), scope],
    )
    .map(drop)
}

/// What left a conversation in earlier rewinds.
fn retired(sql: &Connection, scope: i64) -> rusqlite::Result<Retired> {
    let mut retired = Retired::default();
    let mut found = sql.prepare(
        "SELECT seq, retire_from_seq FROM timeline_retirements WHERE scope_id = ? ORDER BY seq",
    )?;
    let retirements = found.query_map([scope], |row| {
        Ok(Retirement {
            seq: row.get(0)?,
            retire_from_seq: row.get(1)?,
        })
    })?;
    retired.retirements = retirements.collect::<Result<_, _>>()?;
    let mut found =
        sql.prepare("SELECT kind, key FROM timeline_retired_keys WHERE scope_id = ?")?;
    let keys = found.query_map([scope], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    for key in keys {
        match key? {
            (kind, turn) if kind == "turn" => retired.turns.insert(turn),
            (_, call) => retired.tool_calls.insert(call),
        };
    }
    Ok(retired)
}

/// Starts the conversation of an agent, or of a helper that its provider started.
pub(super) fn create(
    sql: &Transaction,
    agent: &str,
    subagent: Option<&str>,
    epoch: &str,
) -> rusqlite::Result<i64> {
    sql.execute(
        "INSERT INTO timeline_scopes (agent_id, subagent_id, epoch, next_seq, min_seq, \
         active_count, active_max_seq_end, retirement_count) VALUES (?, ?, ?, 1, 0, 0, 0, 0)",
        params![agent, subagent, epoch],
    )?;
    Ok(sql.last_insert_rowid())
}

/// Reads the outline of a conversation by its id, its epoch and the number of its next row.
pub(super) fn history(
    sql: &Connection,
    (id, epoch, next_seq): (i64, String, u64),
    shelf: impl FnOnce(i64) -> Saved,
) -> rusqlite::Result<Conversation> {
    let mut shelf = shelf(id);
    let mut rows = sql.prepare(
        "SELECT seq_start, row FROM timeline_rows \
         WHERE scope_id = ? AND retired_by IS NULL ORDER BY seq_start",
    )?;
    let rows = rows.query_map([id], |row| {
        Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut outlines = vec![];
    for row in rows {
        let (seq, row) = row?;
        match entry(&row, None, &shelf.provider) {
            Ok((entry, is_odd)) => {
                outlines.push(Outline::of(&entry));
                if is_odd {
                    shelf.odd.insert(seq);
                }
            }
            // The rest of the conversation is worth more than none of it.
            Err(error) => tracing::error!(%error, scope = id, seq, "a row cannot be read"),
        }
    }
    let retired = retired(sql, id)?;
    Ok(History::restore(shelf, epoch, outlines, next_seq, retired))
}

/// The entries that begin in these rows.
fn entries(
    sql: &Connection,
    scope: i64,
    (first, last): (u64, u64),
    shelf: &Saved,
) -> rusqlite::Result<Vec<Entry>> {
    let mut texts = texts(sql, scope, (first, last))?;
    let mut rows = sql.prepare_cached(
        "SELECT seq_start, row FROM timeline_rows WHERE scope_id = ? AND retired_by IS NULL \
         AND seq_start BETWEEN ? AND ? ORDER BY seq_start",
    )?;
    let rows = rows.query_map(params![scope, first, last], |row| {
        Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut entries = vec![];
    for row in rows {
        let (seq, row) = row?;
        // One that cannot be read was reported when the conversation was opened.
        entries.extend(shelf.entry(seq, &row, texts.remove(&seq)));
    }
    Ok(entries)
}

pub(super) fn add(
    sql: &Transaction,
    scope: i64,
    added: &Appended,
    piece: &Item,
) -> rusqlite::Result<()> {
    let Appended { seq, entry, joined } = *added;
    if joined {
        save(sql, scope, entry)?;
        sql.execute(
            "UPDATE timeline_rows SET span_start = 0 WHERE scope_id = ? \
             AND retired_by IS NULL AND span_start = 1 AND seq_start > ? AND seq_start <= ?",
            params![scope, entry.seq_start, entry.seq_end],
        )?;
    } else {
        insert(sql, scope, entry)?;
    }
    if let Some(text) = piece.streamed_text() {
        sql.execute(
            "INSERT INTO timeline_text (scope_id, seq_start, seq, text_json) \
             VALUES (?, ?, ?, ?)",
            params![scope, entry.seq_start, seq, json!(text).to_string()],
        )?;
    }
    cover(sql, scope, seq, entry.seq_start)?;
    sql.execute(
        "UPDATE timeline_scopes SET next_seq = ?2 + 1, \
         min_seq = CASE min_seq WHEN 0 THEN ?2 ELSE min_seq END, \
         active_count = active_count + ?3, \
         active_max_seq_end = MAX(active_max_seq_end, ?2) WHERE id = ?1",
        params![scope, seq, !joined],
    )?;
    Ok(())
}

fn insert(sql: &Transaction, scope: i64, entry: &Entry) -> rusqlite::Result<()> {
    let identity = match &entry.item {
        Item::ToolCall(call) => Some(&call.call_id),
        _ => None,
    };
    if let Some(identity) = identity {
        sql.execute(
            "UPDATE timeline_rows SET identity_live = 0 \
             WHERE scope_id = ? AND identity = ? AND identity_live = 1",
            params![scope, identity],
        )?;
    }
    let row = fields(entry);
    let client_message = match &entry.item {
        Item::UserMessage {
            client_message_id, ..
        } => client_message_id.as_ref(),
        _ => None,
    };
    sql.execute(
        "INSERT INTO timeline_rows (scope_id, seq_start, seq_end, retired_by, span_start, \
         identity, identity_live, turn_id, turn_trigger, item_type, client_message_id, row) \
         VALUES (?1, ?2, ?3, NULL, \
         (SELECT active_max_seq_end < ?2 FROM timeline_scopes WHERE id = ?1), \
         ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            scope,
            entry.seq_start,
            entry.seq_end,
            identity,
            identity.is_some(),
            entry.turn_id,
            starts_turn(&entry.item),
            entry.item.kind(),
            client_message,
            Value::Object(row).to_string(),
        ],
    )?;
    Ok(())
}

/// Writes an entry over its earlier form, and keeps fields that this daemon does not know.
fn save(sql: &Transaction, scope: i64, entry: &Entry) -> rusqlite::Result<()> {
    let place = params![scope, entry.seq_start];
    let known: String = sql.query_row(
        "SELECT row FROM timeline_rows WHERE scope_id = ? AND seq_start = ?",
        place,
        |row| row.get(0),
    )?;
    let mut row: Map<String, Value> = serde_json::from_str(&known).unwrap_or_default();
    row.extend(fields(entry));
    sql.execute(
        "UPDATE timeline_rows SET seq_end = ?, turn_id = ?, turn_trigger = ?, row = ? \
         WHERE scope_id = ? AND seq_start = ?",
        params![
            entry.seq_end,
            entry.turn_id,
            starts_turn(&entry.item),
            Value::Object(row).to_string(),
            scope,
            entry.seq_start,
        ],
    )?;
    Ok(())
}

/// Remembers which entry a row went into.
fn cover(sql: &Transaction, scope: i64, seq: u64, entry: u64) -> rusqlite::Result<()> {
    let longer = sql.execute(
        "UPDATE timeline_source_ranges SET end_seq = ?2 WHERE scope_id = ?1 AND row_seq_start = ?3 \
         AND end_seq + 1 = ?2 AND start_seq = \
         (SELECT MAX(start_seq) FROM timeline_source_ranges WHERE scope_id = ?1)",
        params![scope, seq, entry],
    )?;
    if longer == 0 {
        sql.execute(
            "INSERT INTO timeline_source_ranges (scope_id, start_seq, end_seq, row_seq_start) \
             VALUES (?1, ?2, ?2, ?3)",
            params![scope, seq, entry],
        )?;
    }
    Ok(())
}

/// The names under which messages from other agents and from the daemon show up as tool calls.
const DELIVERED: [&str; 6] = [
    "heartbeat",
    "agent_message",
    "agent_finished",
    "agent_errored",
    "agent_needs_permission",
    "agent_closed",
];

fn starts_turn(item: &Item) -> bool {
    match item {
        Item::UserMessage { .. } => true,
        Item::ToolCall(call) => DELIVERED.contains(&call.name.as_str()),
        item => matches!(item.kind(), "user_message" | "provider_switch"),
    }
}

/// The saved form of an entry. Its streamed text has a table of its own.
fn fields(entry: &Entry) -> Map<String, Value> {
    let mut row = match json!(entry) {
        Value::Object(row) => row,
        _ => Map::new(),
    };
    if entry.item.streamed_text().is_some() {
        row["item"]["text"] = "".into();
    }
    row.insert("seq".into(), entry.seq_end.into());
    row
}

/// Reads the saved form of an entry, and tells whether its own fields do not say it all.
fn entry(row: &str, text: Option<String>, provider: &str) -> serde_json::Result<(Entry, bool)> {
    let mut row: Value = serde_json::from_str(row)?;
    if let Some(text) = text {
        row["item"]["text"] = text.into();
    }
    let mut is_odd = row["provider"].is_null();
    if is_odd {
        row["provider"] = provider.into();
    }
    let mut entry = Entry::deserialize(&row)?;
    if row["item"].is_object()
        && json!(entry.item) != row["item"]
        && let Value::Object(fields) = row["item"].take()
    {
        // The daemon's own form would lose something, such as pictures in a message.
        entry.item = Item::Other(fields);
        is_odd = true;
    }
    Ok((entry, is_odd))
}

/// Streamed text by the first row of its message.
fn texts(
    sql: &Connection,
    scope: i64,
    (first, last): (u64, u64),
) -> rusqlite::Result<HashMap<u64, String>> {
    let mut rows = sql.prepare_cached(
        "SELECT seq_start, text_json FROM timeline_text WHERE scope_id = ? \
         AND seq_start BETWEEN ? AND ? ORDER BY seq_start, seq",
    )?;
    let rows = rows.query_map(params![scope, first, last], |row| {
        Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut joined: HashMap<u64, String> = HashMap::new();
    for row in rows {
        let (seq, piece) = row?;
        // Joined before reading, because a piece can end in the middle of an emoji.
        let inside = piece
            .strip_prefix('"')
            .and_then(|piece| piece.strip_suffix('"'));
        joined
            .entry(seq)
            .or_default()
            .push_str(inside.unwrap_or_default());
    }
    let read = |(seq, inside)| {
        let text = serde_json::from_str::<Lossy>(&format!("\"{inside}\""));
        let text = text.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        Ok((seq, text.0))
    };
    joined.into_iter().map(read).collect()
}

/// Text in which half an emoji becomes a replacement character instead of an error.
struct Lossy(String);

impl<'de> Deserialize<'de> for Lossy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Bytes;
        impl Visitor<'_> for Bytes {
            type Value = Lossy;

            fn expecting(&self, out: &mut fmt::Formatter) -> fmt::Result {
                out.write_str("text")
            }

            fn visit_bytes<E>(self, bytes: &[u8]) -> Result<Lossy, E> {
                Ok(Lossy(String::from_utf8_lossy(bytes).into_owned()))
            }
        }
        deserializer.deserialize_bytes(Bytes)
    }
}

#[cfg(test)]
mod tests {
    use paseo_core::timeline::{Metric, Part, ToolStatus};

    use super::*;
    use crate::adapters::files::TestFolder;
    use paseo_core::timeline::ToolCall;

    fn store() -> (TestFolder, Conversations) {
        let folder = TestFolder::new();
        let database = Database::open(&folder.0.join("paseo.db")).unwrap();
        (folder, Conversations::new(Arc::new(database)))
    }

    fn assert_same(one: &Conversation, other: &Conversation) {
        assert_eq!(one.epoch, other.epoch);
        assert_eq!(one.entries().unwrap(), other.entries().unwrap());
        assert_eq!(one.next_seq(), other.next_seq());
        assert_eq!(one.segment_start(), other.segment_start());
        assert_eq!(one.retired(), other.retired());
        for part in [Part::Latest, Part::Before(3), Part::After(1)] {
            let read = |from: &Conversation| from.page(part, 2, true).unwrap();
            assert_eq!(read(one), read(other));
        }
    }

    fn tool(status: ToolStatus) -> Item {
        Item::from(ToolCall {
            mcp: None,
            call_id: "c".into(),
            agent_message: None,
            name: "Bash".into(),
            status,
            error: None,
            detail: json!({ "type": "shell" }),
            metadata: None,
        })
    }

    #[test]
    fn a_conversation_reads_back_as_it_was() {
        let (_folder, store) = store();
        let text = |text: &str| Item::AssistantMessage {
            text: text.into(),
            message_id: Some("m".into()),
        };
        let mut history = store.create("a", "p", "e").unwrap();
        let rows = [
            Item::UserMessage {
                text: "hi".into(),
                message_id: Some("u".into()),
                client_message_id: Some("u".into()),
                images: vec![],
            },
            text("one \"two\""),
            text("\nthree 🙂"),
            tool(ToolStatus::Running),
            text("four"),
            tool(ToolStatus::Completed),
        ];
        for item in rows {
            let added = history.append("p", item.clone(), Some("t"), "now").unwrap();
            let start = added.entry.seq_start;
            store.add("a", &added, &item).unwrap();
            history.shelved(start, true);
        }
        let facts = vec![Metric::new("Model", "x")];
        let entry = history.set_metrics("t", facts).unwrap().unwrap();
        store.update("a", entry).unwrap();
        assert_same(&store.load("a", "p").unwrap().unwrap(), &history);
        assert!(store.load("b", "p").unwrap().is_none());
    }

    /// The values follow from the code that writes these tables in Paseo.
    #[test]
    fn keeps_the_counts_and_ranges_that_paseo_reads() {
        let (_folder, store) = store();
        let mut history = store.create("a", "p", "e").unwrap();
        for item in [
            tool(ToolStatus::Running),
            Item::Reasoning { text: "x".into() },
            tool(ToolStatus::Completed),
        ] {
            let added = history.append("p", item.clone(), None, "now").unwrap();
            let start = added.entry.seq_start;
            store.add("a", &added, &item).unwrap();
            history.shelved(start, true);
        }
        let list = |query: &str| {
            store.database.read(|sql| {
                sql.prepare(query)?
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<rusqlite::Result<Vec<(i64, i64, i64)>>>()
            })
        };
        let scope = list("SELECT next_seq, active_count, active_max_seq_end FROM timeline_scopes");
        assert_eq!(scope.unwrap(), [(4, 2, 3)]);
        let rows = list("SELECT seq_start, seq_end, span_start FROM timeline_rows");
        assert_eq!(rows.unwrap(), [(1, 3, 1), (2, 2, 0)]);
        let ranges = list("SELECT start_seq, end_seq, row_seq_start FROM timeline_source_ranges");
        assert_eq!(ranges.unwrap(), [(1, 1, 1), (2, 2, 2), (3, 3, 1)]);
    }

    /// The values follow from the code that writes these tables in Paseo.
    #[test]
    fn a_rewind_leaves_what_paseo_reads() {
        let (_folder, store) = store();
        let mut history = store.create("a", "p", "e").unwrap();
        let rows = [
            (Item::Reasoning { text: "x".into() }, "one"),
            (tool(ToolStatus::Running), "two"),
            (Item::Reasoning { text: "y".into() }, "two"),
        ];
        for (item, turn) in rows {
            let added = history
                .append("p", item.clone(), Some(turn), "now")
                .unwrap();
            let start = added.entry.seq_start;
            store.add("a", &added, &item).unwrap();
            history.shelved(start, true);
        }
        let intent = Intent {
            id: "i".into(),
            message_id: "m".into(),
            target_seq: 2,
            cut: None,
        };
        store.set_rewind("a", Some(&intent)).unwrap();
        assert_eq!(store.rewind("a").unwrap(), Some(intent));
        let (retirement, left) = history.retire(2).unwrap();
        store.retire("a", retirement, &left, &[]).unwrap();
        assert_eq!(store.rewind("a").unwrap(), None);
        assert_same(&store.load("a", "p").unwrap().unwrap(), &history);

        let list = |query: &str| {
            store.database.read(|sql| {
                sql.prepare(query)?
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<rusqlite::Result<Vec<(i64, i64, Option<i64>)>>>()
            })
        };
        let counts = "SELECT next_seq, active_count, active_max_seq_end FROM timeline_scopes";
        assert_eq!(list(counts).unwrap(), [(5, 1, Some(1))]);
        let rows = "SELECT seq_start, seq_end, retired_by FROM timeline_rows";
        let gone = [(1, 1, None), (2, 2, Some(4)), (3, 3, Some(4))];
        assert_eq!(list(rows).unwrap(), gone);
        let ranges = "SELECT start_seq, end_seq, row_seq_start FROM timeline_source_ranges";
        let read = [(1, 1, Some(1)), (2, 2, None), (3, 3, None), (4, 4, None)];
        assert_eq!(list(ranges).unwrap(), read);
        let keys = "SELECT COUNT(*), SUM(kind = 'turn' AND key = 'two'), \
                    SUM(kind = 'identity' AND key = 'c') FROM timeline_retired_keys";
        assert_eq!(list(keys).unwrap(), [(2, 1, Some(1))]);
    }

    #[test]
    fn keeps_what_it_does_not_know_and_mends_text_that_was_cut_in_an_emoji() {
        let (_folder, store) = store();
        store.create("a", "p", "e").unwrap();
        let picture = json!({ "type": "user_message", "text": "look", "images": [1] });
        let row = |item: &Value, seq: u64| {
            let ranges = json!([{ "startSeq": seq, "endSeq": seq }]);
            json!({ "item": item, "timestamp": "0", "seqStart": seq, "seqEnd": seq,
                "sourceSeqRanges": ranges, "collapsed": [], "future": true })
            .to_string()
        };
        let reply = json!({ "type": "assistant_message", "text": "" });
        store
            .database
            .write(|sql| {
                for (seq, item, kind) in [
                    (1, &picture, "user_message"),
                    (2, &reply, "assistant_message"),
                ] {
                    sql.execute(
                        "INSERT INTO timeline_rows VALUES (1, ?1, ?1, NULL, 1, NULL, 0, NULL, 0, ?2, NULL, ?3)",
                        params![seq, kind, row(item, seq)],
                    )?;
                }
                sql.execute(
                    r#"INSERT INTO timeline_text VALUES (1, 2, 2, '"a\ud83d"'), (1, 2, 3, '"\ude42b\ud83d"')"#,
                    [],
                )
            })
            .unwrap();
        let history = store.load("a", "p").unwrap().unwrap();
        let entries = history.entries().unwrap();
        let items: Vec<_> = entries.iter().map(|entry| &entry.item).collect();
        assert_eq!(json!(items[0]), picture);
        let text = items[1].streamed_text().unwrap();
        assert!(text.starts_with("a🙂b") && text.contains('\u{fffd}'));
        store.update("a", &entries[1]).unwrap();
        let saved: String = store
            .database
            .read(|sql| {
                sql.query_row(
                    "SELECT row FROM timeline_rows WHERE seq_start = 2",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert!(saved.contains(r#""future":true"#));
    }
}
