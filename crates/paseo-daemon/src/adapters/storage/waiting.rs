//! Messages that wait for an agent's next turn, in the database.

use std::collections::BTreeMap;
use std::sync::Arc;

use paseo_core::agents::Target;
use paseo_core::agents::letters::Sender;
use paseo_core::agents::mailbox::Haste;
use rusqlite::{Transaction, params};
use serde_json::{Value, json};

use super::Database;

/// How many messages can wait for one agent.
pub const LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingMessage {
    pub id: String,
    pub text: String,
    pub attached: Vec<Value>,
    /// `None` for the user.
    pub sender: Option<Sender>,
    /// Tells a repeated request from another one with the same id. `None` if the client chose
    /// no id.
    pub fingerprint: Option<String>,
    /// `None` if it waits for the end of the turn.
    pub haste: Option<Haste>,
    /// The user stopped the agent, so it waits for their next message.
    pub held: bool,
    /// The mode that the agent changes to for it.
    pub mode: Option<String>,
    /// The provider that the agent moves to for it.
    pub target: Option<Target>,
    /// It brings its agent back if that is archived.
    pub brings_back: bool,
    /// The daemon stopped while it gave this message to the provider.
    pub interrupted: bool,
}

/// A waiting message as clients see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub seq: i64,
    pub since: String,
    pub text: String,
    pub attached: Vec<Value>,
    /// `None` for the user.
    pub sender: Option<Sender>,
    pub held: bool,
    /// The provider that the agent moves to for it.
    pub target: Option<Target>,
    /// It is on its way to the provider.
    pub leaving: bool,
}

pub struct Waiting {
    database: Arc<Database>,
}

impl Waiting {
    pub fn new(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// The messages of all agents, by agent and in order. Messages with parts that this daemon
    /// cannot deliver stay in the database.
    pub fn all(&self) -> rusqlite::Result<BTreeMap<String, Vec<WaitingMessage>>> {
        self.database.read(|sql| {
            let mut rows = sql.prepare(
                "SELECT recipient_id, id_json, text_json, fingerprint_json, held, \
                 state = 'dispatching', provider_switch_json, attachments_json, \
                 source_json, urgency, session_mode_json, unarchive \
                 FROM agent_message_queue_items ORDER BY recipient_id, seq",
            )?;
            let mut rows = rows.query([])?;
            let mut found: BTreeMap<String, Vec<_>> = BTreeMap::new();
            while let Some(row) = rows.next()? {
                let agent: String = row.get(0)?;
                let text = |index| {
                    let text: Option<String> = row.get(index)?;
                    Ok::<_, rusqlite::Error>(text.and_then(|text| serde_json::from_str(&text).ok()))
                };
                let source: Option<String> = row.get(8)?;
                let sender = source.as_deref().map(sender);
                let target: Option<String> = row.get(6)?;
                let target = target.as_deref().map(serde_json::from_str);
                let (Some(id), Some(message), Ok(target), Some(sender)) = (
                    text(1)?,
                    text(2)?,
                    target.transpose(),
                    sender.map_or(Some(None), |one| one.map(Some)),
                ) else {
                    tracing::warn!(
                        agent,
                        "a waiting message cannot be delivered by this daemon"
                    );
                    continue;
                };
                found.entry(agent).or_default().push(WaitingMessage {
                    id,
                    text: message,
                    attached: attached(&row.get::<_, String>(7)?),
                    sender,
                    fingerprint: text(3)?,
                    haste: haste(row.get::<_, Option<String>>(9)?.as_deref()),
                    held: row.get(4)?,
                    mode: text(10)?,
                    target,
                    brings_back: row.get(11)?,
                    interrupted: row.get(5)?,
                });
            }
            Ok(found)
        })
    }

    /// The messages of one agent, in order.
    pub fn list(&self, agent: &str) -> rusqlite::Result<Vec<Listed>> {
        self.database.read(|sql| {
            let mut rows = sql.prepare(
                "SELECT id_json, seq, enqueued_at, text_json, held, state = 'dispatching', \
                 attachments_json, source_json, provider_switch_json FROM agent_message_queue_items \
                 WHERE recipient_id = ? ORDER BY seq",
            )?;
            let rows = rows.query_map([agent], |row| {
                let text = |index| {
                    let text: String = row.get(index)?;
                    Ok::<_, rusqlite::Error>(serde_json::from_str(&text).unwrap_or(text))
                };
                Ok(Listed {
                    id: text(0)?,
                    seq: row.get(1)?,
                    since: row.get(2)?,
                    text: text(3)?,
                    attached: attached(&row.get::<_, String>(6)?),
                    sender: row.get::<_, Option<String>>(7)?.as_deref().and_then(sender),
                    held: row.get(4)?,
                    target: row
                        .get::<_, Option<String>>(8)?
                        .and_then(|target| serde_json::from_str(&target).ok()),
                    leaving: row.get(5)?,
                })
            })?;
            rows.collect()
        })
    }

    /// Adds a message at the end, or before the one with the id `before`.
    pub fn add(
        &self,
        agent: &str,
        message: &WaitingMessage,
        before: Option<&str>,
        now: &str,
    ) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            // The numbers go on after messages are gone, so that none is used twice.
            let last: i64 = sql.query_row(
                "INSERT INTO agent_message_queue_recipients (recipient_id, next_seq) VALUES (?, 2) \
                 ON CONFLICT (recipient_id) DO UPDATE SET next_seq = next_seq + 1 \
                 RETURNING next_seq - 1",
                [agent],
                |row| row.get(0),
            )?;
            let place = match before {
                Some(before) => make_place(sql, agent, before)?,
                None => None,
            };
            let seq = place.unwrap_or(last);
            sql.execute(
                "INSERT INTO agent_message_queue_items (recipient_id, id_json, seq, enqueued_at, \
                 text_json, attachments_json, unarchive, clear_pending_permissions, held, state, \
                 fingerprint_json, source_json, urgency, session_mode_json, provider_switch_json) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?, 'queued', ?, ?, ?, ?, ?)",
                params![
                    agent,
                    json!(message.id).to_string(),
                    seq,
                    now,
                    json!(message.text).to_string(),
                    json!(message.attached).to_string(),
                    message.brings_back,
                    message.held,
                    message
                        .fingerprint
                        .as_ref()
                        .map(|print| json!(print).to_string()),
                    message
                        .sender
                        .as_ref()
                        .and_then(Sender::to_json)
                        .map(|form| form.to_string()),
                    message.haste.map(name),
                    message.mode.as_ref().map(|mode| json!(mode).to_string()),
                    message.target.as_ref().map(|to| json!(to).to_string()),
                ],
            )
            .map(drop)
        })
    }

    pub fn hold(&self, agent: &str, held: bool) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            sql.execute(
                "UPDATE agent_message_queue_items SET held = ?2, \
                 urgency = CASE ?2 WHEN 1 THEN NULL ELSE urgency END WHERE recipient_id = ?1",
                params![agent, held],
            )
            .map(drop)
        })
    }

    /// The messages go now, also those that were held.
    pub fn hurry(&self, agent: &str, ids: &[&str], haste: Haste) -> rusqlite::Result<()> {
        let change = "UPDATE agent_message_queue_items SET held = 0, urgency = ?3 \
                      WHERE recipient_id = ?1 AND id_json = ?2";
        self.each(agent, ids, change, Some(name(haste)))
    }

    /// The messages wait for the end of the turn after all.
    pub fn calm(&self, agent: &str, ids: &[&str]) -> rusqlite::Result<()> {
        let change = "UPDATE agent_message_queue_items SET urgency = ?3 \
                      WHERE recipient_id = ?1 AND id_json = ?2";
        self.each(agent, ids, change, None)
    }

    /// The messages are on their way to the provider since `now`, or came back with `None`.
    pub fn deliver(&self, agent: &str, ids: &[&str], now: Option<&str>) -> rusqlite::Result<()> {
        self.each(
            agent,
            ids,
            "UPDATE agent_message_queue_items SET dispatch_attempted_at = ?3, \
             state = CASE WHEN ?3 IS NULL THEN 'queued' ELSE 'dispatching' END \
             WHERE recipient_id = ?1 AND id_json = ?2",
            now,
        )
    }

    pub fn remove(&self, agent: &str, ids: &[&str]) -> rusqlite::Result<()> {
        self.each(
            agent,
            ids,
            "DELETE FROM agent_message_queue_items \
             WHERE recipient_id = ?1 AND id_json = ?2 AND ?3 IS NULL",
            None,
        )
    }

    /// Drops every message for an agent.
    pub fn clear(&self, agent: &str) -> rusqlite::Result<()> {
        let all = "DELETE FROM agent_message_queue_items WHERE recipient_id = ?";
        self.database
            .write(|sql| sql.execute(all, [agent]).map(drop))
    }

    fn each(
        &self,
        agent: &str,
        ids: &[&str],
        change: &str,
        value: Option<&str>,
    ) -> rusqlite::Result<()> {
        self.database.write(|sql| {
            let mut change = sql.prepare(change)?;
            for id in ids {
                change.execute(params![agent, json!(id).to_string(), value])?;
            }
            Ok(())
        })
    }
}

/// What Paseo calls it.
fn name(haste: Haste) -> &'static str {
    match haste {
        Haste::Join => "steer",
        Haste::Replace => "interrupt",
    }
}

fn haste(text: Option<&str>) -> Option<Haste> {
    let mut all = [Haste::Join, Haste::Replace].into_iter();
    all.find(|haste| Some(name(*haste)) == text)
}

fn attached(text: &str) -> Vec<Value> {
    serde_json::from_str(text).unwrap_or_default()
}

fn sender(text: &str) -> Option<Sender> {
    Sender::from_json(&serde_json::from_str(text).ok()?)
}

/// Moves a message and those after it back by one, as far as there is no room, and returns the
/// number that is free then. `None` if there is no such message.
fn make_place(sql: &Transaction, agent: &str, before: &str) -> rusqlite::Result<Option<i64>> {
    let mut rows = sql.prepare(
        "SELECT id_json, seq FROM agent_message_queue_items WHERE recipient_id = ?1 AND seq >= \
         (SELECT seq FROM agent_message_queue_items WHERE recipient_id = ?1 AND id_json = ?2) \
         ORDER BY seq",
    )?;
    let rows = rows.query_map(params![agent, json!(before).to_string()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let Some(free) = rows.first().map(|(_, seq)| *seq) else {
        return Ok(None);
    };
    let close = (free..)
        .zip(&rows)
        .take_while(|(want, (_, seq))| want == seq);
    // The last one first, so that no two have the same number.
    for (seq, (id, _)) in close.collect::<Vec<_>>().into_iter().rev() {
        sql.execute(
            "UPDATE agent_message_queue_items SET seq = ? WHERE recipient_id = ? AND id_json = ?",
            params![seq + 1, agent, id],
        )?;
    }
    Ok(Some(free))
}

#[cfg(test)]
mod tests {
    use paseo_core::agents::letters::From;

    use super::*;
    use crate::adapters::files::TestFolder;

    #[test]
    fn messages_keep_their_order_and_what_happened_to_them() {
        let folder = TestFolder::new();
        let database = Database::open(&folder.0.join("paseo.db")).unwrap();
        let waiting = Waiting::new(Arc::new(database));
        let message = |id: &str| WaitingMessage {
            id: id.into(),
            text: format!("text of {id}"),
            fingerprint: (id != "b").then(|| "f".into()),
            attached: vec![json!({ "type": "text" })],
            sender: (id == "c").then(|| {
                Sender::Agent(From {
                    agent: "z".into(),
                    ..From::default()
                })
            }),
            haste: (id == "c").then_some(Haste::Join),
            held: false,
            mode: (id == "a").then(|| "plan".into()),
            target: (id == "c").then(|| Target {
                provider: "p".into(),
                ..Target::default()
            }),
            brings_back: id != "c",
            interrupted: false,
        };
        for id in ["b", "a", "c"] {
            waiting.add("x", &message(id), None, "now").unwrap();
        }
        let hasty = |waiting: &Waiting| waiting.all().unwrap()["x"][2].haste;
        assert_eq!(hasty(&waiting), Some(Haste::Join));
        // A message that is held no longer hurries.
        waiting.hold("x", true).unwrap();
        assert_eq!(hasty(&waiting), None);
        waiting.deliver("x", &["a", "c"], Some("now")).unwrap();
        waiting.deliver("x", &["c"], None).unwrap();
        waiting.remove("x", &["b"]).unwrap();
        let mut want = [message("a"), message("c")];
        want[0].interrupted = true;
        for message in &mut want {
            message.held = true;
            message.haste = None;
        }
        assert_eq!(waiting.all().unwrap()["x"], want);
        waiting.add("x", &message("d"), Some("c"), "now").unwrap();
        let order: Vec<_> = (waiting.list("x").unwrap().into_iter())
            .map(|one| (one.seq, one.id))
            .collect();
        assert_eq!(order, [(2, "a".into()), (3, "d".into()), (4, "c".into())]);
        waiting.add("y", &message("a"), None, "now").unwrap();
        waiting.clear("x").unwrap();
        assert_eq!(waiting.all().unwrap().keys().collect::<Vec<_>>(), ["y"]);
    }
}
