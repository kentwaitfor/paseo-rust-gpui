//! The conversations of helpers that OpenCode starts by itself. Each belongs to the agent's one,
//! or to the one of another helper.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use futures_util::future::BoxFuture;
use indexmap::{IndexMap, IndexSet};
use paseo_core::agents::subagents::{Change, Description, Status};
use paseo_core::timeline::Item;
use serde_json::Value;
use tokio::time::Instant;

use super::super::child::lock;
use super::follower::place;
use super::history::{self, is_settled};
use super::http::Failure;
use super::talk::Talk;
use super::timeline::{Step, Timeline, Voice};
use super::wire::{Answer, End, Event, Kind, Message, Page, Session};
use crate::providers::What;

/// How long to wait for more news of a helper, and for more pieces of what it says.
const SOON: Duration = Duration::from_millis(25);
const PIECES: Duration = Duration::from_millis(50);
/// How many of the newest messages are remembered by their names.
const KEPT: usize = 32;

#[derive(Default)]
pub struct Children {
    all: IndexMap<String, Child>,
    /// Those with news.
    waiting: IndexSet<String>,
    /// When to look at them.
    pub look_at: Option<Instant>,
}

#[derive(Default)]
struct Child {
    parent: String,
    /// It has the agent's variables.
    equipped: bool,
    /// `None` while nothing goes on, to save memory.
    timeline: Option<Timeline>,
    /// The names of the newest messages.
    known: Vec<String>,
    /// Everything up to this message was shown when the helper rested.
    rested_at: Option<String>,
    updated: u64,
    rests: bool,
    /// What was last told about it.
    about: Option<Description>,
}

impl Child {
    fn of(parent: &str) -> Self {
        Self {
            parent: parent.into(),
            timeline: Some(Timeline::default()),
            ..Self::default()
        }
    }

    fn timeline(&mut self) -> &mut Timeline {
        self.timeline.get_or_insert_default()
    }
}

/// Those that work now.
pub type Active = HashMap<String, Value>;

pub async fn active(talk: &Talk) -> Result<Active, Failure> {
    let answer: Answer<Active> = talk.api.get("/api/session/active", &[]).await?;
    Ok(answer.data)
}

pub async fn session(talk: &Talk, id: &str) -> Result<Session, Failure> {
    let path = format!("/api/session/{id}");
    let answer: Answer<Session> = talk.api.get(&path, &[]).await?;
    Ok(answer.data)
}

fn tell(talk: &Talk, change: Change) {
    let state = lock(&talk.state);
    if state.is_open {
        state.tell(What::Subagent(change));
    }
}

fn say(talk: &Talk, id: &str, item: Item, at: Option<String>) {
    let id = id.into();
    tell(talk, Change::Item { id, item, at });
}

impl Children {
    /// The connection is a new one.
    pub fn stop_hearing(&mut self) {
        let timelines = self.all.values_mut().filter_map(|c| c.timeline.as_mut());
        timelines.for_each(Timeline::stop_hearing);
    }

    fn wait(&mut self, id: &str, time: Duration) {
        self.waiting.insert(id.into());
        let then = Instant::now() + time;
        self.look_at = Some(self.look_at.map_or(then, |at| at.min(then)));
    }

    /// Takes over an event about any conversation.
    pub fn hear(&mut self, talk: &Talk, event: &Event) {
        let id = event.text("sessionID");
        match event.kind.as_str() {
            "session.deleted" => return self.remove(talk, id),
            "form.created" => {
                let form = event.data.get("form");
                let id = form.and_then(|form| form.get("sessionID")?.as_str());
                if let Some(id) = id.filter(|id| self.all.contains_key(*id)) {
                    self.wait(id, SOON);
                }
                return;
            }
            "session.created" => {
                let parent = event.text("parentID");
                if !id.is_empty() && (parent == talk.id || self.all.contains_key(parent)) {
                    let new = || Child::of(parent);
                    self.all.entry(id.into()).or_insert_with(new);
                    self.wait(id, SOON);
                }
                return;
            }
            _ => {}
        }
        let Some(child) = self.all.get_mut(id) else {
            return;
        };
        let (voice, begins) = match event.kind.as_str() {
            "session.text.started" => (Voice::Text, true),
            "session.text.delta" => (Voice::Text, false),
            "session.reasoning.started" => (Voice::Reasoning, true),
            "session.reasoning.delta" => (Voice::Reasoning, false),
            "session.tool.input.delta" | "session.tool.progress" | "session.compaction.delta" => {
                return self.wait(id, PIECES);
            }
            _ => return self.wait(id, SOON),
        };
        child.rests = false;
        let place = place(event, voice);
        let is_told = child.about.is_some();
        let timeline = child.timeline();
        if begins {
            timeline.begins(place);
        }
        if is_told && timeline.follows(place) {
            if !begins && let Some(item) = timeline.hears(place, event.text("delta")) {
                say(talk, id, item, None);
            }
            return;
        }
        // The message itself has to come first.
        if !begins {
            timeline.holds(place, event.text("delta"));
        }
        self.wait(id, PIECES);
    }

    fn remove(&mut self, talk: &Talk, id: &str) {
        self.waiting.shift_remove(id);
        if self.waiting.is_empty() {
            self.look_at = None;
        }
        if self.all.shift_remove(id).is_none() {
            return;
        }
        // OpenCode deletes the helpers of a helper with it.
        for child in self.of(id) {
            self.remove(talk, &child);
        }
        tell(talk, Change::Removed { id: id.into() });
    }

    fn of(&self, parent: &str) -> Vec<String> {
        let own = self.all.iter().filter(|(_, child)| child.parent == parent);
        own.map(|(id, _)| id.clone()).collect()
    }

    /// Gives the agent's variables to all helpers again, because the server may be a new one.
    pub async fn equip(&mut self, talk: &Talk) -> Result<(), Failure> {
        let ids: Vec<_> = self.all.keys().cloned().collect();
        for id in ids {
            match talk.binding.equip_other(&id).await {
                Err(error) if error.is_missing_session() => self.remove(talk, &id),
                Err(error) if !error.is_missing_folder() => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Looks at those with news.
    pub async fn look(&mut self, talk: &Talk) {
        self.look_at = None;
        let waiting = std::mem::take(&mut self.waiting);
        let active = match active(talk).await {
            Ok(active) => active,
            Err(error) => {
                tracing::warn!(%error, "what OpenCode's helpers do is not known");
                return;
            }
        };
        for id in waiting {
            let Some(parent) = self.all.get(&id).map(|child| child.parent.clone()) else {
                continue;
            };
            let looked = async {
                let about = session(talk, &id).await?;
                self.compare(talk, &about, &parent, &active, true).await
            };
            match looked.await {
                Err(error) if error.is_missing_session() => self.remove(talk, &id),
                Err(error) => tracing::warn!(%error, "a helper of OpenCode was not read"),
                Ok(_) => {}
            }
        }
    }

    /// Finds all helpers of the agent, and what they did meanwhile.
    pub async fn look_at_all(&mut self, talk: &Talk) -> Result<(), Failure> {
        let active = active(talk).await?;
        self.look_below(talk, talk.id.clone(), &active).await
    }

    fn look_below<'a>(
        &'a mut self,
        talk: &'a Talk,
        parent: String,
        active: &'a Active,
    ) -> BoxFuture<'a, Result<(), Failure>> {
        Box::pin(async move {
            let before = self.of(&parent);
            let mut seen = HashSet::new();
            let mut cursor: Option<String> = None;
            loop {
                let place = match &cursor {
                    Some(cursor) => ("cursor", cursor.as_str()),
                    None => ("parentID", parent.as_str()),
                };
                let query = [place, ("limit", "100")];
                let page: Page<Session> = talk.api.get("/api/session", &query).await?;
                for child in page.data {
                    self.look_from(talk, &child, &parent, active).await?;
                    seen.insert(child.id);
                }
                cursor = page.cursor.next;
                if cursor.is_none() {
                    break;
                }
            }
            // A change can move one to a page that was read already.
            for id in before.iter().filter(|id| !seen.contains(*id)) {
                match session(talk, id).await {
                    Ok(child) => self.look_from(talk, &child, &parent, active).await?,
                    Err(error) if error.is_missing_session() => self.remove(talk, id),
                    Err(error) => tracing::warn!(%error, "a helper of OpenCode was not read"),
                }
            }
            Ok(())
        })
    }

    /// Looks at one helper and all below it.
    async fn look_from(
        &mut self,
        talk: &Talk,
        child: &Session,
        parent: &str,
        active: &Active,
    ) -> Result<(), Failure> {
        let news = self.compare(talk, child, parent, active, false).await?;
        if news || !self.of(&child.id).is_empty() {
            self.look_below(talk, child.id.clone(), active).await?;
        }
        Ok(())
    }

    /// Tells what is new about a helper. `false` if there is nothing to look at.
    async fn compare(
        &mut self,
        talk: &Talk,
        session: &Session,
        parent: &str,
        active: &Active,
        has_news: bool,
    ) -> Result<bool, Failure> {
        let id = &session.id;
        let about = describe(session, &talk.id, active.contains_key(id));
        let works = about.status == Some(Status::Running);
        let asks = || lock(&talk.state).requests.has_any_of(id);
        let is_same = self.all.get(id).is_some_and(|child| {
            child.equipped
                && child.rests
                && !works
                && child.updated == session.time.updated
                && child.about.as_ref() == Some(&about)
        });
        if !has_news && is_same && !asks() {
            return Ok(false);
        }
        let ready = async {
            talk.compare_requests(id).await?;
            let new = || Child::of(parent);
            let child = self.all.entry(id.clone()).or_insert_with(new);
            if !child.equipped {
                talk.binding.equip_other(id).await?;
                child.equipped = true;
            }
            Ok(child)
        };
        let child = match ready.await {
            Ok(child) => child,
            // Nothing can be read before the folder is back.
            Err(error) if Failure::is_missing_folder(&error) => return Ok(false),
            Err(error) => return Err(error),
        };
        if child.about.as_ref() != Some(&about) {
            child.about = Some(about.clone());
            tell(talk, Change::Described(Box::new(about)));
        }

        let messages = history::since(&talk.api, id, &child.known).await?;
        let shown = |message: &Message| Some(&message.id) == child.rested_at.as_ref();
        let start = messages
            .iter()
            .rposition(shown)
            .map_or(0, |place| place + 1);
        let timeline = child.timeline();
        for message in messages.get(start..).unwrap_or_default() {
            let mut steps: Vec<Step> = vec![];
            timeline.read_one(message, &mut steps);
            for step in steps {
                let item = talk.row(step).await;
                say(talk, id, item, Some(time(message.time.created)));
            }
        }
        for item in timeline.catch_up() {
            say(talk, id, item, None);
        }
        let is_open = timeline.is_open();
        child.remember(&messages);
        child.updated = child.updated.max(session.time.updated);
        let unsettled =
            |message: &Message| matches!(message.kind, Kind::Assistant(_)) && !is_settled(message);
        child.rests = !works && !is_open && !messages.iter().any(unsettled) && !asks();
        if child.rests {
            if let Some(last) = messages.last() {
                child.rested_at = Some(last.id.clone());
            }
            child.timeline = None;
        }
        Ok(true)
    }
}

impl Child {
    fn remember(&mut self, messages: &[Message]) {
        for message in messages {
            if !self.known.contains(&message.id) {
                self.known.push(message.id.clone());
            }
        }
        let old = self.known.len().saturating_sub(KEPT);
        self.known.drain(..old);
    }
}

fn describe(session: &Session, agent: &str, works: bool) -> Description {
    let status = match session.outcome {
        _ if works => Status::Running,
        Some(End::Failed) => Status::Failed,
        Some(End::Interrupted) => Status::Canceled,
        _ => Status::Completed,
    };
    let parent = session.parent.clone().filter(|parent| parent != agent);
    Description {
        id: session.id.clone(),
        parent_subagent_id: Some(parent),
        title: Some(session.title.clone()),
        subtitle: subtitle(session).map(Some),
        status: Some(status),
        cwd: Some(Some(session.location.directory.clone())),
        at: Some(time(session.time.updated)),
        ..Description::default()
    }
}

fn time(milliseconds: u64) -> String {
    let time = i64::try_from(milliseconds).unwrap_or_default();
    let time = jiff::Timestamp::from_millisecond(time).unwrap_or_default();
    format!("{time:.3}")
}

/// The helper's mode, model, way of thinking and size in one line.
fn subtitle(session: &Session) -> Option<String> {
    let some = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    let model = session.model.as_ref();
    let parts = [
        session.agent.as_deref().and_then(some),
        model.and_then(|model| some(&model.id)),
        model.and_then(|model| thinking(model.variant.as_deref()?)),
        size(session.tokens.sum()),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    Some(parts.join(" · ")).filter(|text| !text.is_empty())
}

fn thinking(name: &str) -> Option<String> {
    let name = name.trim();
    if name == "xhigh" {
        return Some("Extra High".into());
    }
    let words = name.split(|c: char| c == '-' || c == '_' || c.is_whitespace());
    let words = words.filter(|word| !word.is_empty()).map(|word| {
        let mut letters = word.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).collect::<String>()
    });
    let words: Vec<_> = words.collect();
    (!name.is_empty()).then(|| words.join(" "))
}

fn size(tokens: u64) -> Option<String> {
    match tokens {
        0 => None,
        1..1000 => Some(format!("{tokens} tokens")),
        _ => {
            let hundreds = tokens.saturating_add(50) / 100;
            let (whole, rest) = (hundreds / 10, hundreds % 10);
            let rest = if rest == 0 {
                String::new()
            } else {
                format!(".{rest}")
            };
            Some(format!("{whole}{rest}k tokens"))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_helper_is_described_in_one_line() {
        let session = |tokens: u64, variant: &str| -> Session {
            serde_json::from_value(json!({
                "id": "c", "parentID": "p", "agent": "explore", "title": "Look",
                "model": { "id": "small", "providerID": "x", "variant": variant },
                "tokens": { "input": tokens, "output": 0, "reasoning": 0,
                            "cache": { "read": 0, "write": 0 } },
                "location": { "directory": "/top/work" }, "time": { "updated": 1000 },
            }))
            .unwrap()
        };
        let line = |tokens, variant| subtitle(&session(tokens, variant)).unwrap();
        assert_eq!(line(0, "xhigh"), "explore · small · Extra High");
        assert_eq!(
            line(999, "very_high"),
            "explore · small · Very High · 999 tokens"
        );
        assert_eq!(line(1249, "max"), "explore · small · Max · 1.2k tokens");
        assert_eq!(line(12_960, " "), "explore · small · 13k tokens");

        let about = describe(&session(1, "max"), "p", true);
        assert_eq!(about.parent_subagent_id, Some(None));
        assert_eq!(about.at.as_deref(), Some("1970-01-01T00:00:01.000Z"));
        let about = describe(&session(1, "max"), "other", false);
        assert_eq!(about.parent_subagent_id, Some(Some("p".into())));
        assert_eq!(about.status, Some(Status::Completed));
    }
}
