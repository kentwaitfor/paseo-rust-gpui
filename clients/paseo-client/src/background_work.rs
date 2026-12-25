//! What the agent that the user looks at runs in the background, kept up to date.
//!
//! The daemon tells of every change, and is asked for the whole list once after each connection.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use paseo_protocol::{
    AgentBackgroundWorkItem, AgentBackgroundWorkListRequestMessage,
    AgentBackgroundWorkStopRequestMessage, AgentBackgroundWorkSummary, SessionEventSubscription,
    SessionEventsSetSubscriptionRequest, SessionOutboundMessage,
};

use crate::chat::Time;
use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::time::Moment;

/// The daemon lists what runs in the background.
const LISTS: &str = "agentBackgroundWork";
/// It can also stop some of that.
const STOPS: &str = "agentBackgroundWorkStop";

/// What the daemon needs to stop something, and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StopToken(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Shell,
    Monitor,
    /// It starts the agent now and then. In between, the agent does nothing for it.
    Heartbeat,
    Other,
}

impl Kind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Shell => "Shell",
            Self::Monitor => "Monitor",
            Self::Heartbeat | Self::Other => "Other work",
        }
    }
}

/// Something that runs in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub description: Option<String>,
    pub command: Option<String>,
    /// `None` if the daemon tells no time that can be read.
    pub since: Option<Time>,
    pub can_stop: bool,
    pub token: Option<StopToken>,
}

impl Item {
    fn new(sent: &AgentBackgroundWorkItem, daemon_stops: bool) -> Self {
        let token = sent.stop_token.clone().filter(|_| daemon_stops);
        Self {
            id: sent.id.clone(),
            kind: match &*sent.kind {
                "shell" => Kind::Shell,
                "monitor" => Kind::Monitor,
                "heartbeat" => Kind::Heartbeat,
                _ => Kind::Other,
            },
            description: sent.description.clone(),
            command: sent.command.clone(),
            since: Time::parse(&sent.started_at),
            can_stop: daemon_stops && sent.can_stop == Some(true),
            token: token.map(StopToken),
        }
    }

    pub fn title(&self) -> &str {
        let title = self.description.as_deref().or(self.command.as_deref());
        title.unwrap_or(self.kind.label())
    }

    /// Only if it says more than the title.
    pub fn command(&self) -> Option<&str> {
        let command = self.command.as_deref();
        command.filter(|command| !command.is_empty() && *command != self.title())
    }
}

/// How far the list is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Progress {
    /// It is on its way. What there is can be old.
    #[default]
    Waiting,
    Ready,
    Failed,
}

/// How it goes with stopping something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopping {
    Asked,
    /// Nobody knows whether it goes on.
    Failed,
}

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub item: Item,
    /// The daemon still lists it.
    pub is_live: bool,
    pub stopping: Option<Stopping>,
}

/// What one agent runs in the background. Copies cost little.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    pub progress: Progress,
    /// `None` until the daemon told it once.
    pub items: Option<Arc<[Item]>>,
    /// What the user stops, or tried to.
    pub stops: Arc<BTreeMap<StopToken, (Stopping, Item)>>,
}

impl Work {
    fn lists(&self, token: Option<&StopToken>) -> bool {
        let mut items = self.items.iter().flat_map(|items| items.iter());
        items.any(|item| item.token.as_ref() == token)
    }

    /// What the daemon lists, and after it what the user stopped and it does not list any more.
    pub fn rows(&self) -> Vec<Row> {
        let row = |item: &Item, is_live| Row {
            item: item.clone(),
            is_live,
            stopping: item
                .token
                .as_ref()
                .and_then(|token| self.stops.get(token))
                .map(|(stopping, _)| *stopping),
        };
        let items = self.items.iter().flat_map(|items| items.iter());
        let listed = items.filter(|item| item.kind != Kind::Heartbeat);
        let gone = self.stops.iter();
        let gone = gone.filter(|(token, _)| !self.lists(Some(token)));
        listed
            .map(|item| row(item, true))
            .chain(gone.map(|(_, (_, item))| row(item, false)))
            .collect()
    }

    /// How many there are. What the daemon says of the agent counts until it sends the list. If
    /// that fails, all of it counts, so that the user can try again.
    pub fn count(&self, said: Option<&AgentBackgroundWorkSummary>) -> usize {
        let rows = self.rows();
        let listed = rows.iter().filter(|row| row.is_live).count();
        let count = match (&self.items, self.progress) {
            (Some(_), _) => listed,
            (None, Progress::Failed) => amount(said.map_or(0, |said| said.count)),
            (None, _) => amount(said.map_or(0, running)),
        };
        if count == 0 { rows.len() } else { count }
    }
}

/// How much of it keeps the agent busy. An old daemon does not say it apart.
pub fn running(said: &AgentBackgroundWorkSummary) -> i64 {
    said.running_count.unwrap_or(said.count)
}

fn amount(sent: i64) -> usize {
    sent.try_into().unwrap_or_default()
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    Stop(StopToken),
    /// Hides something that does not run any more and could not be stopped.
    Dismiss(StopToken),
    /// Gets the list again.
    Retry,
}

/// What the agent with this ID runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub agent: Option<String>,
    pub work: Work,
}

impl Shown {
    pub fn get(&self, agent: &str) -> Work {
        match &self.agent {
            Some(own) if own == agent => self.work.clone(),
            _ => Work::default(),
        }
    }
}

/// Hand every effect of the connection to [`BackgroundWork::hear`].
#[derive(Default)]
pub struct BackgroundWork {
    shown: Shown,
    /// `None` if the daemon does not tell of changes.
    news: Option<SubscriptionId>,
    /// Only what the last question brings counts.
    asked: Option<QuestionId>,
    stops: HashMap<QuestionId, StopToken>,
    has_changed: bool,
}

impl BackgroundWork {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Whether anything is different since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }

    /// Follows this agent from now on, and no other.
    pub fn follow(&mut self, now: Moment, connection: &mut Connection, agent: Option<&str>) {
        if self.shown.agent.as_deref() == agent {
            return;
        }
        self.end(now, connection);
        self.shown = Shown {
            agent: agent.map(Into::into),
            work: Work::default(),
        };
        self.has_changed = true;
        self.start(now, connection);
    }

    pub fn act(&mut self, now: Moment, connection: &mut Connection, wish: Wish) {
        match wish {
            Wish::Stop(token) => self.stop(now, connection, token),
            Wish::Dismiss(token) => self.change(|work| {
                Arc::make_mut(&mut work.stops).remove(&token);
            }),
            Wish::Retry => {
                self.change(|work| work.progress = Progress::Waiting);
                match self.news {
                    Some(_) => self.ask(now, connection),
                    None => self.start(now, connection),
                }
            }
        }
    }

    /// Takes what is for the list, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::State(State::Connected) => {
                self.start(now, connection);
                Some(effect)
            }
            Effect::Interrupted => {
                self.interrupt();
                Some(effect)
            }
            // The daemon tells of every change from here on, so nothing is missed.
            Effect::Snapshot(id, _) if self.news == Some(id) => {
                self.ask(now, connection);
                None
            }
            Effect::Update(id, message) if self.news == Some(id) => {
                if let SessionOutboundMessage::AgentBackgroundWorkUpdate(told) = &*message
                    && self.shown.agent.as_ref() == Some(&told.payload.agent_id)
                {
                    self.take(connection, &told.payload.items);
                }
                None
            }
            Effect::Refused(id, _) if self.news == Some(id) => {
                self.news = None;
                self.fail();
                None
            }
            Effect::Answer(id, answer) => {
                let message = answer.as_deref().ok();
                if let Some(token) = self.stops.remove(&id) {
                    self.stopped(&token, message);
                } else if self.asked == Some(id) {
                    self.asked = None;
                    match message {
                        Some(SessionOutboundMessage::AgentBackgroundWorkListResponse(list))
                            if is_fine(list.payload.error.as_ref()) =>
                        {
                            self.take(connection, &list.payload.items);
                        }
                        _ => self.fail(),
                    }
                } else {
                    return Some(Effect::Answer(id, answer));
                }
                None
            }
            other => Some(other),
        }
    }

    /// Without a connection, this comes again with the next one.
    fn start(&mut self, now: Moment, connection: &mut Connection) {
        let Some(server) = connection.server().filter(|_| self.shown.agent.is_some()) else {
            return;
        };
        if !server.can(LISTS) {
            self.end(now, connection);
            self.fail();
        } else if self.news.is_none() {
            let request = SessionEventsSetSubscriptionRequest {
                r#type: Default::default(),
                request_id: String::new(),
                events: vec![SessionEventSubscription::AgentBackgroundWorkUpdate],
                notifications: None,
            };
            self.news = Some(connection.subscribe(now, request));
        }
    }

    fn end(&mut self, now: Moment, connection: &mut Connection) {
        if let Some(id) = self.news.take() {
            connection.unsubscribe(now, id);
        }
        if let Some(asked) = self.asked.take() {
            connection.forget(asked);
        }
        // The daemon goes on with these.
        for (asked, _) in self.stops.drain() {
            connection.forget(asked);
        }
    }

    fn interrupt(&mut self) {
        self.asked = None;
        self.stops.clear();
        self.change(|work| {
            work.progress = Progress::Waiting;
            for (stopping, _) in Arc::make_mut(&mut work.stops).values_mut() {
                *stopping = Stopping::Failed;
            }
        });
    }

    fn ask(&mut self, now: Moment, connection: &mut Connection) {
        let Some(agent) = self.shown.agent.clone() else {
            return;
        };
        self.change(|work| work.progress = Progress::Waiting);
        let question = AgentBackgroundWorkListRequestMessage {
            r#type: Default::default(),
            agent_id: agent,
            request_id: String::new(),
        };
        self.asked = Some(connection.ask(now, question));
    }

    fn stop(&mut self, now: Moment, connection: &mut Connection, token: StopToken) {
        let work = &self.shown.work;
        let mut items = work.items.iter().flat_map(|items| items.iter());
        let item = items.find(|item| item.token.as_ref() == Some(&token));
        let (Some(item), Some(agent)) = (item.cloned(), self.shown.agent.clone()) else {
            return;
        };
        if matches!(work.stops.get(&token), Some((Stopping::Asked, _))) {
            return;
        }
        let question = AgentBackgroundWorkStopRequestMessage {
            r#type: Default::default(),
            agent_id: agent,
            item_id: item.id.clone(),
            stop_token: token.0.clone(),
            request_id: String::new(),
        };
        self.stops
            .insert(connection.ask(now, question), token.clone());
        self.change(|work| {
            Arc::make_mut(&mut work.stops).insert(token, (Stopping::Asked, item));
        });
    }

    fn stopped(&mut self, token: &StopToken, answer: Option<&SessionOutboundMessage>) {
        let is_done = matches!(
            answer,
            Some(SessionOutboundMessage::AgentBackgroundWorkStopResponse(answer))
                if is_fine(answer.payload.error.as_ref())
        );
        self.change(|work| {
            let stops = Arc::make_mut(&mut work.stops);
            if is_done {
                stops.remove(token);
            } else if let Some((stopping, _)) = stops.get_mut(token) {
                *stopping = Stopping::Failed;
            }
        });
    }

    fn take(&mut self, connection: &Connection, items: &[AgentBackgroundWorkItem]) {
        // An answer that is on its way is older.
        self.asked = None;
        let stops = connection.server().is_some_and(|server| server.can(STOPS));
        let items = items.iter().map(|item| Item::new(item, stops)).collect();
        self.change(|work| {
            work.progress = Progress::Ready;
            work.items = Some(items);
        });
    }

    fn fail(&mut self) {
        self.asked = None;
        self.change(|work| work.progress = Progress::Failed);
    }

    fn change(&mut self, act: impl FnOnce(&mut Work)) {
        let before = self.shown.work.clone();
        act(&mut self.shown.work);
        self.has_changed |= self.shown.work != before;
    }
}

fn is_fine(error: Option<&String>) -> bool {
    error.is_none_or(String::is_empty)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn item(more: &Value) -> Item {
        let mut sent = json!({
            "id": "i", "kind": "shell", "description": null, "command": null,
            "startedAt": "2026-01-01T00:00:00.000Z",
        });
        let more = more.as_object().unwrap().clone();
        sent.as_object_mut().unwrap().extend(more);
        Item::new(&serde_json::from_value(sent).unwrap(), true)
    }

    fn said(count: i64, running: Option<i64>) -> AgentBackgroundWorkSummary {
        AgentBackgroundWorkSummary {
            count,
            running_count: running,
            heartbeat_count: None,
        }
    }

    #[test]
    fn a_command_is_the_title_if_nothing_describes_it() {
        for (sent, title, command) in [
            (json!({ "command": "ls" }), "ls", None),
            (
                json!({ "command": "ls", "description": "List" }),
                "List",
                Some("ls"),
            ),
            (json!({ "command": "ls", "description": "ls" }), "ls", None),
            (json!({}), "Shell", None),
            (json!({ "kind": "watch" }), "Other work", None),
        ] {
            let item = item(&sent);
            assert_eq!((item.title(), item.command()), (title, command), "{sent}");
        }
    }

    #[test]
    fn the_list_counts_more_than_what_is_said_of_the_agent() {
        let mut work = Work::default();
        assert_eq!(work.count(None), 0);
        assert_eq!(work.count(Some(&said(3, Some(1)))), 1);
        assert_eq!(work.count(Some(&said(3, None))), 3);
        work.progress = Progress::Failed;
        assert_eq!(work.count(Some(&said(3, Some(1)))), 3);
        let heartbeat = item(&json!({ "kind": "heartbeat" }));
        work.items = Some([item(&json!({})), heartbeat.clone()].into());
        assert_eq!(work.count(Some(&said(3, Some(1)))), 1);
        work.items = Some([heartbeat].into());
        assert_eq!(work.count(Some(&said(3, Some(1)))), 0);
    }

    #[test]
    fn what_is_gone_while_it_is_stopped_stays_to_see() {
        let own = item(&json!({ "canStop": true, "stopToken": "t" }));
        let stops = BTreeMap::from([(StopToken("t".into()), (Stopping::Failed, own.clone()))]);
        let mut work = Work {
            progress: Progress::Ready,
            items: Some([own].into()),
            stops: stops.into(),
        };
        let shown = |work: &Work| {
            let rows = work.rows();
            let rows = rows.iter().map(|row| (row.is_live, row.stopping));
            (rows.collect::<Vec<_>>(), work.count(None))
        };
        let failed = Some(Stopping::Failed);
        assert_eq!(shown(&work), (vec![(true, failed)], 1));
        work.items = Some([].into());
        assert_eq!(shown(&work), (vec![(false, failed)], 1));
    }
}
