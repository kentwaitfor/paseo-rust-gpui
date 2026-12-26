//! Reads what Codex keeps about earlier threads. Codex reads its own files and answers.

use std::collections::{HashSet, VecDeque};

use indexmap::IndexMap;
use paseo_core::agents::Earlier;
use paseo_core::agents::subagents::Change;
use paseo_core::timeline::{Item, ToolCall, ToolStatus};
use serde_json::{Map, Value, json};

use super::conversation::text;
use super::endpoint::Endpoint;
use super::items;
use super::questions;
use super::rewind::Messages;
use super::server::Server;
use super::subagents::{self, Maker, Subagents};
use super::texts::{Texts, compaction};
use crate::adapters::child::Refusal;
use crate::adapters::files::same_folder;
use crate::providers::{Row, Search};

/// Codex gives no more items at once.
const PAGE: usize = 100;
/// How many threads of helpers are read, with the agent's own one.
const THREADS: usize = 100;
/// The least number of threads to look at for those of one folder.
const LISTED: usize = 50;

/// What a thread and those of its helpers hold.
pub struct Told {
    pub rows: Vec<Row>,
    pub subagents: Vec<Change>,
    /// The helpers, so that the conversation can go on with them.
    pub known: Subagents,
    pub messages: Messages,
}

/// An item, with the times of itself or its turn.
struct Entry {
    item: Value,
    turn: Value,
    started: Value,
    completed: Value,
}

struct Thread {
    rows: Vec<Row>,
    messages: Messages,
    /// The helpers that it started, by their threads.
    helpers: IndexMap<String, Helper>,
    /// How its work goes or went, if Codex can say it.
    status: Option<ToolStatus>,
}

struct Helper {
    /// Its card, as an index of the rows.
    row: usize,
    /// The agent wrote to it since its last outcome.
    asked_again: bool,
    /// A call started it, as in versions of Codex before 0.143. Its own thread knows best how it
    /// went.
    by_call: bool,
}

/// The card of a helper that was found.
struct Found {
    thread: String,
    call: ToolCall,
    by_call: bool,
    /// Which of the threads that were read has the card, and in which row.
    at: (usize, usize),
    /// Its own thread among those, if it can be read.
    own: Option<usize>,
}

/// The threads that Codex lists, the last changed first.
pub async fn list(
    server: &Server,
    search: &Search,
    endpoint: Option<&Endpoint>,
) -> Result<Vec<Earlier>, Refusal> {
    let scan = search.scan.min(500);
    let wanted = match &search.cwd {
        Some(_) => scan.max(LISTED),
        None => scan,
    };
    let mut threads: IndexMap<String, Value> = IndexMap::new();
    let mut cursor: Option<String> = None;
    while threads.len() < wanted {
        let mut params = json!({ "limit": wanted - threads.len(), "sortKey": "updated_at" });
        if let Some(cwd) = &search.cwd {
            params["cwd"] = cwd.as_str().into();
        }
        // Otherwise Codex lists those of the provider in its own settings.
        if let Some(endpoint) = endpoint {
            params["modelProviders"] = endpoint.names().collect();
        }
        if let Some(cursor) = &cursor {
            params["cursor"] = cursor.as_str().into();
        }
        let page = server.ask("thread/list", params).await?;
        let before = threads.len();
        for thread in page["data"].as_array().into_iter().flatten() {
            if let Some(id) = text(&thread["id"]) {
                threads.entry(id).or_insert_with(|| thread.clone());
            }
        }
        cursor = text(&page["nextCursor"]);
        // A page without a new thread would repeat for ever.
        if cursor.is_none() || threads.len() == before {
            break;
        }
    }
    let of_folder = |thread: &Value| match &search.cwd {
        Some(cwd) => (thread["cwd"].as_str()).is_some_and(|other| same_folder(other, cwd)),
        None => true,
    };
    let threads = threads.into_iter().filter(|(_, thread)| of_folder(thread));
    let threads = threads.take(search.limit).map(|(id, thread)| {
        let preview = thread["preview"].as_str().map(str::to_owned);
        let name = thread["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty());
        let numbers = [&thread["updatedAt"], &thread["createdAt"]];
        let at = numbers.into_iter().find_map(Value::as_f64).unwrap_or(0.0);
        Earlier {
            id,
            cwd: text(&thread["cwd"]).unwrap_or_default(),
            title: name.map(str::to_owned).or_else(|| preview.clone()),
            first_prompt: preview.clone(),
            last_prompt: preview,
            changed_at: moment(at * 1000.0).unwrap_or_default(),
        }
    });
    Ok(threads.collect())
}

/// Reads a thread and those of its helpers.
pub async fn read(server: &Server, thread: &str, cwd: &str) -> Result<Told, Refusal> {
    let mut known = Subagents::new(thread.into(), cwd.into());
    let mut read = vec![load(server, thread, cwd, false).await?];
    let mut seen = HashSet::from([thread.to_owned()]);
    let mut found: Vec<Found> = vec![];
    let mut next: VecDeque<(usize, usize, Option<Maker>)> = VecDeque::new();
    next.extend((0..read[0].helpers.len()).map(|helper| (0, helper, None)));
    while let Some((above, helper, maker)) = next.pop_front() {
        if seen.len() >= THREADS {
            break;
        }
        let Some((id, helper)) = read[above].helpers.get_index(helper) else {
            continue;
        };
        let (id, by_call, row) = (id.clone(), helper.by_call, helper.row);
        let Item::ToolCall(call) = &read[above].rows[row].item else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let call = ToolCall::clone(call);
        known.enter(&call, [id.clone()], maker);
        if !known.has(&call.call_id, &id) {
            continue;
        }
        let unsettled = by_call && call.status == ToolStatus::Running;
        let own = match load(server, &id, cwd, unsettled).await {
            Ok(own) => {
                let status = own.status.filter(|status| {
                    // A helper that works now was asked again after what the agent heard last.
                    *status == ToolStatus::Running || call.status == ToolStatus::Running
                });
                if let Some(status) = status.filter(|_| by_call) {
                    known.settle(&call.call_id, status);
                }
                let maker = Maker {
                    card: call.call_id.clone(),
                    thread: id.clone(),
                };
                let below = (0..own.helpers.len()).map(|at| (read.len(), at, Some(maker.clone())));
                next.extend(below);
                read.push(own);
                Some(read.len() - 1)
            }
            Err(error) => {
                tracing::debug!(%error, "the history of a Codex helper is not there");
                None
            }
        };
        found.push(Found {
            thread: id,
            call,
            by_call,
            at: (above, row),
            own,
        });
    }
    for Found { call, at, .. } in found.iter().filter(|found| found.by_call) {
        if let Some(call) = known.card(&call.call_id) {
            read[at.0].rows[at.1].item = call.clone().into();
        }
    }
    let mut subagents = vec![];
    for Found {
        thread, call, own, ..
    } in found
    {
        subagents.extend(known.described(&call.call_id, &thread));
        let rows = own.map(|own| std::mem::take(&mut read[own].rows));
        let rows = rows.into_iter().flatten();
        subagents.extend(rows.map(|Row { item, at }| Change::Item {
            id: thread.clone(),
            item,
            at,
        }));
    }
    Ok(Told {
        rows: std::mem::take(&mut read[0].rows),
        messages: std::mem::take(&mut read[0].messages),
        subagents,
        known,
    })
}

/// Whether Codex keeps a thread in a form that it reads in pages.
pub async fn has_pages(server: &Server, thread: &str) -> Result<bool, Refusal> {
    let about = json!({ "threadId": thread, "includeTurns": false });
    let about = server.ask("thread/read", about).await?;
    Ok(about["thread"]["historyMode"] == "paginated")
}

async fn load(
    server: &Server,
    thread: &str,
    cwd: &str,
    ask_status: bool,
) -> Result<Thread, Refusal> {
    let about = json!({ "threadId": thread, "includeTurns": false });
    let about = server.ask("thread/read", about).await?;
    let about = &about["thread"];
    if about["historyMode"] == "paginated" {
        let entries = pages(server, thread).await?;
        let mut status = status_of(about, &Value::Null);
        if status.is_none() && ask_status {
            let last = json!({
                "threadId": thread, "limit": 1, "sortDirection": "desc", "itemsView": "notLoaded",
            });
            // Not every version of Codex can answer this.
            let last = server
                .ask("thread/turns/list", last)
                .await
                .unwrap_or_default();
            status = status_of(&Value::Null, &last["data"][0]["status"]);
        }
        return Ok(told(entries, cwd, status));
    }
    let whole = json!({ "threadId": thread, "includeTurns": true });
    let mut whole = server.ask("thread/read", whole).await?;
    let whole = &mut whole["thread"];
    let turns = whole["turns"].as_array_mut().map(std::mem::take);
    let turns = turns.unwrap_or_default();
    let last = turns.last().map(|turn| turn["status"].clone());
    let status = status_of(whole, &last.unwrap_or_default());
    let entries = turns.into_iter().flat_map(|mut turn| {
        let items = turn["items"].as_array_mut().map(std::mem::take);
        let entries = items.into_iter().flatten().map(move |item| Entry {
            item,
            turn: turn["id"].clone(),
            started: turn["startedAt"].clone(),
            completed: turn["completedAt"].clone(),
        });
        entries.collect::<Vec<_>>()
    });
    Ok(told(entries.collect(), cwd, status))
}

async fn pages(server: &Server, thread: &str) -> Result<Vec<Entry>, Refusal> {
    let mut entries = vec![];
    let mut cursors = HashSet::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut params = json!({ "threadId": thread, "limit": PAGE, "sortDirection": "asc" });
        if let Some(cursor) = &cursor {
            params["cursor"] = cursor.as_str().into();
        }
        let mut page = server.ask("thread/items/list", params).await?;
        let items = page["data"].as_array_mut().map(std::mem::take);
        entries.extend(items.into_iter().flatten().map(|mut entry| Entry {
            item: entry["item"].take(),
            turn: entry["turnId"].take(),
            started: entry["startedAtMs"].take(),
            completed: entry["completedAtMs"].take(),
        }));
        let Some(next) = page["nextCursor"].as_str() else {
            return Ok(entries);
        };
        if !cursors.insert(next.to_owned()) {
            return Err(Refusal::Refused {
                code: 0,
                message: format!("Codex repeated history cursor for thread {thread}"),
            });
        }
        cursor = Some(next.into());
    }
}

/// A thread that is not loaded can have a turn that never ended. Only the thread itself says that
/// it still works.
fn status_of(thread: &Value, last_turn: &Value) -> Option<ToolStatus> {
    if thread["status"]["type"] == "active" {
        return Some(ToolStatus::Running);
    }
    match last_turn.as_str()? {
        "completed" => Some(ToolStatus::Completed),
        "failed" => Some(ToolStatus::Failed),
        "interrupted" => Some(ToolStatus::Canceled),
        _ => None,
    }
}

/// The rows for what a thread holds.
fn told(entries: Vec<Entry>, cwd: &str, status: Option<ToolStatus>) -> Thread {
    let mut rows: Vec<Row> = vec![];
    let mut helpers: IndexMap<String, Helper> = IndexMap::new();
    let mut texts = Texts::default();
    let mut messages = Messages::default();
    for Entry {
        item,
        turn,
        started,
        completed,
    } in entries
    {
        for thread in subagents::asked_again(&item) {
            if let Some(helper) = helpers.get_mut(&thread) {
                helper.asked_again = true;
            }
        }
        if let Some((threads, outcomes)) = subagents::outcomes(&item) {
            for outcome in outcomes {
                let Some(helper) = helpers.get_mut(&outcome.thread) else {
                    continue;
                };
                let Item::ToolCall(call) = &mut rows[helper.row].item else {
                    continue;
                };
                let anew = std::mem::take(&mut helper.asked_again);
                if anew || outcome.changes(call.status) {
                    items::settle_helper(call, outcome.status);
                }
            }
            if !threads.is_empty() && threads.iter().all(|thread| helpers.contains_key(thread)) {
                continue;
            }
        }
        let call = items::tool_call(&item, cwd);
        let activity = subagents::activity(&item);
        let ended = match item["kind"].as_str() {
            // Only what the user stopped counts as stopped. All else in a saved thread is over.
            Some("interrupted") => ToolStatus::Canceled,
            _ => ToolStatus::Completed,
        };
        if let Some(helper) = activity.and_then(|thread| helpers.get(thread)) {
            if let Item::ToolCall(card) = &mut rows[helper.row].item {
                items::settle_helper(card, ended);
                if let Some(call) = call {
                    card.detail["subAgentType"] = call.detail["subAgentType"].clone();
                }
            }
            continue;
        }
        let row = match (item["type"].as_str(), call) {
            (Some("userMessage"), _) => Some(subagents::asked(&item)),
            (Some("contextCompaction"), _) => Some(compaction(false)),
            // As in Paseo, one without a text is shown too.
            (Some("agentMessage"), _) => {
                let said = || Item::AssistantMessage {
                    text: item["text"].as_str().unwrap_or_default().into(),
                    message_id: text(&item["id"]),
                };
                Some(questions::row(&item).unwrap_or_else(said))
            }
            (_, Some(mut call)) => {
                if activity.is_some() {
                    items::settle_helper(&mut call, ended);
                }
                Some(call.into())
            }
            _ => texts.finished(&item).flatten(),
        };
        let Some(row) = row else { continue };
        if let Item::UserMessage { message_id, .. } = &row {
            messages.add(message_id.as_deref().unwrap_or_default(), turn.as_str());
        }
        let own = ["timestamp", "createdAt", "created_at"];
        let own = own.iter().find_map(|name| time(&item[*name]));
        let at = own.or_else(|| match &row {
            Item::UserMessage { .. } => time(&started).or_else(|| time(&completed)),
            _ => time(&completed).or_else(|| time(&started)),
        });
        for thread in subagents::spawned(&item) {
            let helper = Helper {
                row: rows.len(),
                asked_again: false,
                by_call: activity.is_none(),
            };
            helpers.insert(thread, helper);
        }
        rows.push(Row { item: row, at });
    }
    Thread {
        rows,
        messages,
        helpers,
        status,
    }
}

/// A time as text, or a number of seconds or milliseconds.
fn time(value: &Value) -> Option<String> {
    if let Some(number) = value.as_f64() {
        let is_exact = number > 1e12;
        return moment(if is_exact { number } else { number * 1000.0 });
    }
    let text = value.as_str()?.trim();
    let time: Result<jiff::Timestamp, _> = text.parse();
    time.ok().map(|_| text.into())
}

#[expect(clippy::cast_possible_truncation, reason = "a time has no such size")]
fn moment(milliseconds: f64) -> Option<String> {
    let at = jiff::Timestamp::from_millisecond(milliseconds as i64);
    at.ok().map(|at| format!("{at:.3}"))
}

/// The settings that a thread was used with, from the answer to its opening.
pub struct Used {
    pub name: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub options: Map<String, Value>,
}

impl Used {
    pub fn from(opened: &Value) -> Self {
        let name = opened["thread"]["name"].as_str().map(str::trim);
        let mut options = Map::new();
        let style = &opened["collaborationMode"];
        let is_whole = style["settings"]["model"].is_string();
        if let Some(mode @ ("plan" | "default")) = style["mode"].as_str().filter(|_| is_whole) {
            options.insert("plan_mode".into(), (mode == "plan").into());
        }
        Self {
            name: name.filter(|name| !name.is_empty()).map(str::to_owned),
            model: text(&opened["model"]),
            thinking: text(&opened["reasoningEffort"]),
            options,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(items: impl IntoIterator<Item = Value>) -> Vec<Entry> {
        let entries = items.into_iter().map(|item| Entry {
            item,
            turn: json!("t"),
            started: json!(1_797_768_000),
            completed: json!(1_797_768_001_500_i64),
        });
        entries.collect()
    }

    fn call(id: &str, tool: &str, state: &str) -> Value {
        json!({
            "type": "collabAgentToolCall", "id": id, "tool": tool, "status": "completed",
            "receiverThreadIds": ["one"], "agentsStates": { "one": { "status": state } },
        })
    }

    /// The cards that are left, each with its status.
    fn cards(items: impl IntoIterator<Item = Value>) -> Vec<(String, ToolStatus)> {
        let rows = told(entries(items), "/work", None).rows.into_iter();
        let cards = rows.map(|row| match row.item {
            Item::ToolCall(call) => (call.call_id, call.status),
            other => panic!("{other:?}"),
        });
        cards.collect()
    }

    #[test]
    fn a_message_has_the_time_of_its_start_and_a_reply_that_of_its_end() {
        let asked = json!({
            "type": "userMessage", "id": "u", "content": [{ "type": "text", "text": "Hi" }],
        });
        let reply = json!({ "type": "agentMessage", "id": "m", "text": "Yes" });
        let thread = told(entries([asked, reply]), "/work", None);
        let times: Vec<_> = thread.rows.iter().map(|row| row.at.as_deref()).collect();
        let expected = ["2026-12-20T12:00:00.000Z", "2026-12-20T12:00:01.500Z"];
        assert_eq!(times, expected.map(Some));
    }

    #[test]
    fn a_card_shows_the_last_outcome_of_its_helper() {
        let spawn = || call("s", "spawnAgent", "pendingInit");
        let wait = |state| call("w", "wait", state);
        let one = |status| vec![("s".to_owned(), status)];
        assert_eq!(cards([spawn()]), one(ToolStatus::Running));
        assert_eq!(cards([spawn(), wait("errored")]), one(ToolStatus::Failed));
        // It was over before the agent closed it.
        let closed = [
            spawn(),
            wait("completed"),
            call("c", "closeAgent", "running"),
        ];
        assert_eq!(cards(closed), one(ToolStatus::Completed));
        // After another message, the close stopped new work.
        let again = [
            spawn(),
            wait("completed"),
            call("i", "sendInput", "running"),
            call("c", "closeAgent", "running"),
        ];
        let sent = ("i".to_owned(), ToolStatus::Completed);
        assert_eq!(
            cards(again),
            [one(ToolStatus::Canceled), vec![sent]].concat()
        );
    }

    #[test]
    fn a_saved_helper_is_over_unless_the_user_stopped_it() {
        let told = |kind: &str, path: &str| {
            json!({
                "type": "subAgentActivity", "id": kind, "kind": kind, "agentThreadId": "one",
                "agentPath": path,
            })
        };
        let start = told("started", "/root/first");
        let card = |status| vec![("started".to_owned(), status)];
        assert_eq!(cards([start.clone()]), card(ToolStatus::Completed));
        let stopped = [start, told("interrupted", "/root/second")];
        assert_eq!(cards(stopped), card(ToolStatus::Canceled));
    }
}
