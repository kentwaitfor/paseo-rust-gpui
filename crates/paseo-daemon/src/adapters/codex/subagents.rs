//! Follows the agents that Codex starts by itself. Each has a thread of its own on the same
//! server, and a card in the conversation that started it.

use std::collections::{HashMap, HashSet, VecDeque};

use indexmap::{IndexMap, IndexSet};
use paseo_core::agents::subagents::{Change, Description, Status};
use paseo_core::timeline::{Item, ToolCall, ToolStatus};
use serde_json::Value;

use super::conversation::text;
use super::items;
use super::texts::{Texts, compaction};
use crate::providers::What;

/// As much as Paseo keeps of threads whose start was not told yet.
const WAITING_THREADS: usize = 32;
const WAITING_NOTICES: usize = 128;

pub struct Subagents {
    /// The agent's own thread.
    root: String,
    cwd: String,
    /// By the id of the call that started the helper.
    cards: HashMap<String, Card>,
    /// The card of each helper's thread.
    owners: HashMap<String, String>,
    /// What was said about threads that nobody started yet.
    waiting: IndexMap<String, VecDeque<(String, Value)>>,
    texts: Texts,
    /// The messages to a helper that were shown, by its thread and their id.
    asked: HashSet<(String, String)>,
    /// The threads that shorten their history now.
    compacting: HashSet<String>,
    /// What each running tool call does, for the question whether it may.
    details: HashMap<String, Value>,
}

/// A call that is about helpers.
struct Card {
    call: ToolCall,
    maker: Option<Maker>,
    /// The items that told about it.
    told_by: HashSet<String>,
    threads: IndexSet<String>,
}

/// The helper that made a call.
#[derive(Clone)]
pub struct Maker {
    pub card: String,
    pub thread: String,
}

/// What a finished call says about a helper.
pub struct Outcome {
    pub thread: String,
    pub status: ToolStatus,
    /// The helper only ended, which does not change how its work went.
    keeps_end: bool,
}

impl Outcome {
    /// Whether it counts for a helper whose status was `before`.
    pub fn changes(&self, before: ToolStatus) -> bool {
        let stays = self.keeps_end || self.status == ToolStatus::Running;
        self.status != before && !(is_over(before) && stays)
    }
}

impl Subagents {
    pub fn new(root: String, cwd: String) -> Self {
        Self {
            root,
            cwd,
            cards: HashMap::new(),
            owners: HashMap::new(),
            waiting: IndexMap::new(),
            texts: Texts::of_helpers(),
            asked: HashSet::new(),
            compacting: HashSet::new(),
            details: HashMap::new(),
        }
    }

    /// What a helper's running tool call does.
    pub fn detail(&self, call: &str) -> Option<&Value> {
        self.details.get(call)
    }

    /// A turn of the agent begins. As in Paseo, that also clears what a helper said so far, so a
    /// message that it is in the middle of is shown again when it is finished.
    pub fn turn_began(&mut self) {
        self.texts.forget();
        self.asked.clear();
        self.details.clear();
    }

    pub fn turn_ended(&mut self) {
        self.turn_began();
        self.waiting.clear();
    }

    /// Takes over an item of the agent's own thread. `None` if it is not about helpers.
    pub fn item(&mut self, item: &Value) -> Option<Vec<What>> {
        if !is_about_helpers(item) {
            return None;
        }
        let (over, mut news) = self.follow(item);
        if !over && let Some(call) = items::tool_call(item, &self.cwd) {
            let (threads, told) = self.register(&call, item, None);
            news.extend(told);
            news.push(What::Item(call.into()));
            news.extend(self.catch_up(&threads));
        }
        Some(news)
    }

    /// Takes over what the server says about another thread.
    pub fn notice(&mut self, thread: &str, method: &str, params: &Value) -> Vec<What> {
        let known = [
            "thread/started",
            "turn/started",
            "turn/completed",
            "item/started",
            "item/completed",
            "item/agentMessage/delta",
            "item/reasoning/summaryTextDelta",
            "thread/compacted",
        ];
        if !known.contains(&method) {
            return vec![];
        }
        let Some(card) = self.owners.get(thread).cloned() else {
            self.wait(thread, method, params);
            return vec![];
        };
        match method {
            "thread/started" | "turn/started" => self.has_status(&card, ToolStatus::Running),
            "turn/completed" => {
                let mut news = self.compacted(thread);
                let status = match params["turn"]["status"].as_str() {
                    Some("failed") => ToolStatus::Failed,
                    Some("interrupted") => ToolStatus::Canceled,
                    _ => ToolStatus::Completed,
                };
                news.extend(self.has_status(&card, status));
                news
            }
            "thread/compacted" => self.compacted(thread),
            "item/started" => self.helper_item(thread, card, &params["item"], true),
            "item/completed" => self.helper_item(thread, card, &params["item"], false),
            _ => {
                let Some(piece) = self.texts.piece(method, params) else {
                    return vec![];
                };
                let mut news = vec![said(thread, piece)];
                news.extend(self.works(&card));
                news
            }
        }
    }

    fn wait(&mut self, thread: &str, method: &str, params: &Value) {
        if !self.waiting.contains_key(thread) && self.waiting.len() >= WAITING_THREADS {
            self.waiting.shift_remove_index(0);
        }
        let waiting = self.waiting.entry(thread.into()).or_default();
        if waiting.len() >= WAITING_NOTICES {
            waiting.pop_front();
        }
        waiting.push_back((method.into(), params.clone()));
    }

    /// What was said about these threads before the agent's own thread told that it started them.
    fn catch_up(&mut self, threads: &[String]) -> Vec<What> {
        let mut news = vec![];
        for thread in threads {
            for (method, params) in self.waiting.shift_remove(thread).into_iter().flatten() {
                news.extend(self.notice(thread, &method, &params));
            }
        }
        news
    }

    fn helper_item(
        &mut self,
        thread: &str,
        card: String,
        item: &Value,
        started: bool,
    ) -> Vec<What> {
        if !started && let Some(id) = item["id"].as_str() {
            self.details.remove(id);
        }
        match item["type"].as_str() {
            Some("userMessage") => return self.was_asked(thread, &card, item),
            Some("contextCompaction") => {
                let mut news = if started {
                    self.compacting.insert(thread.into());
                    vec![said(thread, compaction(true))]
                } else {
                    self.compacted(thread)
                };
                news.extend(self.changed(&card, None, None));
                return news;
            }
            _ => {}
        }
        let (over, mut news) = self.follow(item);
        if over {
            return news;
        }
        if let Some(call) = items::tool_call(item, &self.cwd) {
            if started {
                self.details
                    .insert(call.call_id.clone(), call.detail.clone());
            }
            let maker = Maker {
                card: card.clone(),
                thread: thread.into(),
            };
            let (threads, told) = self.register(&call, item, Some(maker));
            news.extend(told);
            news.push(said(thread, call.into()));
            news.extend(match started {
                true => self.works(&card),
                false => self.changed(&card, None, None),
            });
            news.extend(self.catch_up(&threads));
        } else if !started && let Some(rest) = self.texts.finished(item) {
            news.extend(rest.map(|rest| said(thread, rest)));
            news.extend(self.changed(&card, None, None));
        }
        news
    }

    fn was_asked(&mut self, thread: &str, card: &str, item: &Value) -> Vec<What> {
        let Some(id) = text(&item["id"]) else {
            return vec![];
        };
        if !self.asked.insert((thread.into(), id)) {
            return vec![];
        }
        let mut news = vec![said(thread, asked(item))];
        news.extend(self.works(card));
        news
    }

    fn compacted(&mut self, thread: &str) -> Vec<What> {
        let was = self.compacting.remove(thread);
        let done = was.then(|| said(thread, compaction(false)));
        done.into_iter().collect()
    }

    /// Takes over what an item says about known helpers. Also whether that is all there is to it,
    /// so that it needs no card of its own.
    fn follow(&mut self, item: &Value) -> (bool, Vec<What>) {
        if let Some((threads, outcomes)) = outcomes(item) {
            let mut news = vec![];
            for outcome in outcomes {
                let Some(id) = self.owners.get(&outcome.thread).cloned() else {
                    continue;
                };
                let before = self.cards.get(&id).map(|card| card.call.status);
                if before.is_some_and(|before| outcome.changes(before)) {
                    news.extend(self.changed(&id, Some(outcome.status), None));
                }
            }
            // If its start has a card, its end belongs there too.
            let has_card = item["id"]
                .as_str()
                .is_some_and(|id| self.cards.contains_key(id));
            let all_known = threads
                .iter()
                .all(|thread| self.owners.contains_key(thread));
            return (!has_card && !threads.is_empty() && all_known, news);
        }
        let Some(thread) = activity(item) else {
            return (false, vec![]);
        };
        let Some(id) = self.owners.get(thread).cloned() else {
            return (false, vec![]);
        };
        let Some(card) = self.cards.get_mut(&id) else {
            return (false, vec![]);
        };
        if let Some(teller) = text(&item["id"])
            && !card.told_by.insert(teller)
        {
            return (true, vec![]);
        }
        let status = match card.call.status {
            _ if item["kind"] == "interrupted" => Some(ToolStatus::Canceled),
            status if is_over(status) => None,
            _ => Some(ToolStatus::Running),
        };
        let looks = items::tool_call(item, &self.cwd);
        let kind = looks.and_then(|looks| text(&looks.detail["subAgentType"]));
        (true, self.changed(&id, status, kind))
    }

    /// Notes a call that is about helpers. Gives the threads that it started.
    fn register(
        &mut self,
        call: &ToolCall,
        item: &Value,
        maker: Option<Maker>,
    ) -> (Vec<String>, Vec<What>) {
        if !is_about_helpers(item) {
            return (vec![], vec![]);
        }
        let mut threads = spawned(item);
        threads.retain(|thread| *thread != self.root);
        let threads: Vec<_> = threads.into_iter().collect();
        self.enter(call, threads.iter().cloned(), maker);
        let mut news = vec![];
        if let Some(card) = self.cards.get_mut(&call.call_id) {
            if activity(item).is_some() {
                card.told_by.extend(text(&item["id"]));
            }
            let own = threads
                .iter()
                .filter(|thread| card.threads.contains(*thread));
            news.extend(own.map(|thread| card.describe(thread)));
        }
        (threads, news)
    }

    /// Notes a card and the threads that belong to it. A thread stays with its first card.
    pub fn enter(
        &mut self,
        call: &ToolCall,
        threads: impl IntoIterator<Item = String>,
        maker: Option<Maker>,
    ) {
        let id = &call.call_id;
        let card = self.cards.entry(id.clone()).or_insert_with(|| Card {
            call: call.clone(),
            maker: None,
            told_by: HashSet::new(),
            threads: IndexSet::new(),
        });
        card.call = call.clone();
        if card.maker.is_none() {
            card.maker = maker;
        }
        for thread in threads {
            let owner = self.owners.entry(thread.clone()).or_insert(id.clone());
            if owner == id {
                card.threads.insert(thread);
            }
        }
    }

    pub fn has(&self, card: &str, thread: &str) -> bool {
        self.owners.get(thread).is_some_and(|owner| owner == card)
    }

    pub fn card(&self, id: &str) -> Option<&ToolCall> {
        self.cards.get(id).map(|card| &card.call)
    }

    pub fn settle(&mut self, card: &str, status: ToolStatus) {
        if let Some(card) = self.cards.get_mut(card) {
            items::settle_helper(&mut card.call, status);
        }
    }

    /// What is known about one of a card's helpers.
    pub fn described(&self, card: &str, thread: &str) -> Option<Change> {
        Some(self.cards.get(card)?.description(thread))
    }

    /// Adds the helpers from before the conversation was opened again.
    pub fn remember(&mut self, earlier: Self) {
        for (id, card) in earlier.cards {
            self.cards.entry(id).or_insert(card);
        }
        for (thread, card) in earlier.owners {
            self.owners.entry(thread).or_insert(card);
        }
    }

    /// The helper does something, which does not wake up one that is over.
    fn works(&mut self, card: &str) -> Vec<What> {
        let over = self
            .cards
            .get(card)
            .is_some_and(|card| is_over(card.call.status));
        let status = (!over).then_some(ToolStatus::Running);
        self.changed(card, status, None)
    }

    fn has_status(&mut self, card: &str, status: ToolStatus) -> Vec<What> {
        self.changed(card, Some(status), None)
    }

    /// Tells about the helpers of a card, and shows the card again if it looks different now.
    fn changed(&mut self, id: &str, status: Option<ToolStatus>, kind: Option<String>) -> Vec<What> {
        let Some(card) = self.cards.get_mut(id) else {
            return vec![];
        };
        let mut call = card.call.clone();
        call.status = status.unwrap_or(call.status);
        call.error = match call.status {
            ToolStatus::Failed => Some(call.error.unwrap_or_else(items::helper_failed)),
            _ => None,
        };
        if let Some(kind) = kind {
            call.detail["subAgentType"] = kind.into();
        }
        let looks_different = call != card.call;
        card.call = call;
        let mut news: Vec<_> = card
            .threads
            .iter()
            .map(|thread| card.describe(thread))
            .collect();
        // The card of a helper's helper is in the conversation of the first one.
        let elsewhere = card.maker.as_ref().is_some_and(|maker| maker.card != id);
        if looks_different && !elsewhere {
            news.push(What::Item(card.call.clone().into()));
        }
        news
    }
}

impl Card {
    fn describe(&self, thread: &str) -> What {
        What::Subagent(self.description(thread))
    }

    fn description(&self, thread: &str) -> Change {
        let detail = &self.call.detail;
        let title = detail["subAgentType"].as_str().unwrap_or("Codex subagent");
        let maker = self.maker.as_ref().map(|maker| maker.thread.clone());
        Change::Described(Box::new(Description {
            id: thread.into(),
            title: Some(Some(title.into())),
            description: Some(detail["description"].as_str().map(str::to_owned)),
            status: Some(match self.call.status {
                ToolStatus::Running => Status::Running,
                ToolStatus::Completed => Status::Completed,
                ToolStatus::Failed => Status::Failed,
                ToolStatus::Canceled => Status::Canceled,
            }),
            tool_call_id: Some(Some(self.call.call_id.clone())),
            parent_subagent_id: Some(maker),
            ..Description::default()
        }))
    }
}

fn said(thread: &str, item: Item) -> What {
    What::Subagent(Change::Item {
        id: thread.into(),
        item,
        at: None,
    })
}

fn is_over(status: ToolStatus) -> bool {
    status != ToolStatus::Running
}

fn is_about_helpers(item: &Value) -> bool {
    item["type"] == "collabAgentToolCall" || item["type"] == "subAgentActivity"
}

/// The thread of the helper that an item tells about.
pub fn activity(item: &Value) -> Option<&str> {
    let kinds = ["started", "interacted", "interrupted"];
    let kind = item["kind"].as_str()?;
    let thread = item["agentThreadId"].as_str()?;
    (item["type"] == "subAgentActivity" && kinds.contains(&kind)).then_some(thread)
}

/// The words in what Codex got or keeps of a message.
pub fn words(content: &Value) -> String {
    let parts = content.as_array().into_iter().flatten();
    let parts = parts.filter(|part| part["type"] == "text");
    let parts: Vec<_> = parts.filter_map(|part| part["text"].as_str()).collect();
    parts.join("\n")
}

/// The message in an item.
pub fn asked(item: &Value) -> Item {
    let client = ["clientId", "client_id", "clientUserMessageId"];
    let client = client.iter().map(|name| &item[*name]);
    let client = client.into_iter().find(|id| !id.is_null());
    Item::UserMessage {
        text: words(&item["content"]),
        message_id: text(&item["id"]),
        client_message_id: client.and_then(text),
        images: vec![],
    }
}

/// The threads that got another message from the agent.
pub fn asked_again(item: &Value) -> IndexSet<String> {
    let sent = item["type"] == "collabAgentToolCall"
        && item["tool"] == "sendInput"
        && item["status"] == "completed"
        && item["error"].is_null();
    if sent {
        receivers(item)
    } else {
        IndexSet::new()
    }
}

fn receivers(item: &Value) -> IndexSet<String> {
    let threads = item["receiverThreadIds"].as_array().into_iter().flatten();
    threads.filter_map(text).collect()
}

/// The threads that an item started.
pub fn spawned(item: &Value) -> IndexSet<String> {
    if let Some(thread) = activity(item) {
        let started = (item["kind"] == "started").then(|| thread.to_owned());
        return started.into_iter().collect();
    }
    let spawns = item["type"] == "collabAgentToolCall" && item["tool"] == "spawnAgent";
    if spawns {
        receivers(item)
    } else {
        IndexSet::new()
    }
}

/// If the agent waited for helpers or ended them: which ones, and how their work went.
pub fn outcomes(item: &Value) -> Option<(IndexSet<String>, Vec<Outcome>)> {
    let tool = item["tool"].as_str()?;
    if item["type"] != "collabAgentToolCall" || !["wait", "closeAgent"].contains(&tool) {
        return None;
    }
    let states = item["agentsStates"].as_object().into_iter().flatten();
    let outcomes = states.filter_map(|(thread, state)| {
        let said = state["status"].as_str()?;
        Some(Outcome {
            thread: thread.clone(),
            status: items::helper_status(said, tool),
            keeps_end: said == "shutdown" || tool == "closeAgent",
        })
    });
    let outcomes: Vec<_> = outcomes.collect();
    let mut threads = receivers(item);
    threads.extend(outcomes.iter().map(|outcome| outcome.thread.clone()));
    Some((threads, outcomes))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn helpers() -> Subagents {
        Subagents::new("root".into(), "/work".into())
    }

    fn started(id: &str, kind: &str, thread: &str) -> Value {
        json!({
            "type": "subAgentActivity", "id": id, "kind": kind, "agentThreadId": thread,
            "agentPath": format!("/root/{thread}"),
        })
    }

    fn collab(id: &str, tool: &str, states: Value) -> Value {
        let threads: Vec<_> = states.as_object().unwrap().keys().cloned().collect();
        let states = states.as_object().unwrap().iter();
        let states = states.map(|(thread, status)| (thread.clone(), json!({ "status": status })));
        json!({
            "type": "collabAgentToolCall", "id": id, "tool": tool, "status": "completed",
            "receiverThreadIds": threads, "agentsStates": states.collect::<serde_json::Map<_, _>>(),
        })
    }

    fn hears(helpers: &mut Subagents, thread: &str, method: &str, params: Value) -> Vec<String> {
        shown(helpers.notice(thread, method, &params))
    }

    /// Each piece of news in a few words.
    fn shown(news: Vec<What>) -> Vec<String> {
        let word = |item: Item| match item {
            Item::ToolCall(call) => format!("{} {:?}", call.call_id, call.status),
            Item::AssistantMessage { text, .. } => format!("says {text}"),
            Item::UserMessage { text, .. } => format!("asked {text}"),
            other => format!("{other:?}"),
        };
        let words = news.into_iter().map(|what| match what {
            What::Item(item) => format!("card {}", word(item)),
            What::Subagent(Change::Item { id, item, .. }) => format!("{id}: {}", word(item)),
            What::Subagent(Change::Described(about)) => {
                let below = about.parent_subagent_id.flatten();
                let below = below
                    .map(|above| format!(" below {above}"))
                    .unwrap_or_default();
                format!("{}{below} is {:?}", about.id, about.status.unwrap())
            }
            other => format!("{other:?}"),
        });
        words.collect()
    }

    #[test]
    fn a_helper_is_heard_also_before_its_start_is_told() {
        let mut helpers = helpers();
        let asked = json!({ "item": {
            "type": "userMessage", "id": "u", "content": [{ "type": "text", "text": "Look" }],
        } });
        assert!(hears(&mut helpers, "one", "item/started", asked.clone()).is_empty());
        let start = started("a", "started", "one");
        let news = shown(helpers.item(&start).unwrap());
        let expected = [
            "one is Running",
            "card a Running",
            "one: asked Look",
            "one is Running",
        ];
        assert_eq!(news, expected);
        // The same item again, and the same message.
        assert!(helpers.item(&start).unwrap().is_empty());
        assert!(hears(&mut helpers, "one", "item/completed", asked).is_empty());

        let end = |status: &str| json!({ "turn": { "status": status } });
        let news = hears(&mut helpers, "one", "turn/completed", end("failed"));
        assert_eq!(news, ["one is Failed", "card a Failed"]);
        // Only a new turn wakes it up.
        let late = json!({ "itemId": "m", "delta": "x" });
        let news = hears(&mut helpers, "one", "item/agentMessage/delta", late);
        assert_eq!(news, ["one: says x", "one is Failed"]);
        let news = hears(&mut helpers, "one", "turn/started", end("inProgress"));
        assert_eq!(news, ["one is Running", "card a Running"]);
        let stop = started("b", "interrupted", "one");
        let news = shown(helpers.item(&stop).unwrap());
        assert_eq!(news, ["one is Canceled", "card a Canceled"]);
    }

    #[test]
    fn a_wait_tells_how_the_helpers_did_and_has_no_card() {
        let mut helpers = helpers();
        let spawn = collab("s", "spawnAgent", json!({ "one": "pendingInit" }));
        let news = shown(helpers.item(&spawn).unwrap());
        assert_eq!(news, ["one is Running", "card s Running"]);
        let wait = collab("w", "wait", json!({ "one": "completed" }));
        let news = shown(helpers.item(&wait).unwrap());
        assert_eq!(news, ["one is Completed", "card s Completed"]);
        // Its end does not change how its work went.
        let close = collab("c", "closeAgent", json!({ "one": "running" }));
        assert!(helpers.item(&close).unwrap().is_empty());
        let other = collab("o", "closeAgent", json!({ "other": "running" }));
        assert_eq!(shown(helpers.item(&other).unwrap()), ["card o Canceled"]);
    }

    #[test]
    fn a_helpers_helper_has_its_card_in_the_first_ones_conversation() {
        let mut helpers = helpers();
        helpers.item(&started("a", "started", "one"));
        let spawn = json!({ "item": collab("s", "spawnAgent", json!({ "two": "running" })) });
        let news = hears(&mut helpers, "one", "item/completed", spawn);
        assert_eq!(
            news,
            [
                "two below one is Running",
                "one: s Running",
                "one is Running"
            ]
        );
        let end = json!({ "turn": { "status": "completed" } });
        let news = hears(&mut helpers, "two", "turn/completed", end);
        assert_eq!(news, ["two below one is Completed"]);
    }

    #[test]
    fn a_message_goes_on_after_the_agents_turn() {
        let mut helpers = helpers();
        helpers.item(&started("a", "started", "one"));
        let piece = |text: &str| json!({ "itemId": "m", "delta": text });
        let whole = json!({ "item": { "type": "agentMessage", "id": "m", "text": "ab" } });
        let method = "item/agentMessage/delta";
        hears(&mut helpers, "one", method, piece("a"));
        helpers.turn_ended();
        hears(&mut helpers, "one", method, piece("b"));
        // Paseo repeats it.
        let news = hears(&mut helpers, "one", "item/completed", whole);
        assert_eq!(news, ["one: says b", "one is Running"]);
    }

    #[test]
    fn an_older_message_ends_what_makes_a_helpers_conversation_shorter() {
        let mut helpers = helpers();
        helpers.item(&started("a", "started", "one"));
        let item = json!({ "item": { "type": "contextCompaction", "id": "c" } });
        hears(&mut helpers, "one", "item/started", item);
        let news = helpers.notice("one", "thread/compacted", &json!({}));
        let ended = |what: &What| matches!(what, What::Subagent(Change::Item { item, .. }) if *item == compaction(false));
        assert!(matches!(&news[..], [what] if ended(what)));
        assert!(hears(&mut helpers, "one", "thread/compacted", json!({})).is_empty());
    }

    #[test]
    fn only_so_much_is_kept_of_unknown_threads() {
        let mut helpers = helpers();
        let piece = json!({ "itemId": "m", "delta": "x" });
        for at in 0..=WAITING_THREADS {
            hears(
                &mut helpers,
                &format!("t{at}"),
                "item/agentMessage/delta",
                piece.clone(),
            );
        }
        for _ in 0..=WAITING_NOTICES {
            hears(&mut helpers, "t1", "item/agentMessage/delta", piece.clone());
        }
        assert!(!helpers.waiting.contains_key("t0"));
        assert_eq!(helpers.waiting["t1"].len(), WAITING_NOTICES);
    }
}
