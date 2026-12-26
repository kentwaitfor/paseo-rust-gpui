//! What the agents that the user looks at run in the background, kept up to date.
//!
//! The daemon tells of every change, and is asked for the whole list of each one once after each
//! connection.

use std::collections::{BTreeMap, BTreeSet, HashMap};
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

/// What agents run, by their IDs. Copies cost little.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub agents: BTreeMap<String, Work>,
}

impl Shown {
    pub fn get(&self, agent: &str) -> Work {
        self.agents.get(agent).cloned().unwrap_or_default()
    }
}

/// Hand every effect of the connection to [`BackgroundWork::hear`].
#[derive(Default)]
pub struct BackgroundWork {
    /// All that are followed.
    shown: Shown,
    /// Of all of them. `None` if the daemon does not tell of changes.
    news: Option<SubscriptionId>,
    /// The daemon tells of every change by now.
    is_told: bool,
    /// Whose list each question is for. Only what the last one for an agent brings counts.
    asked: HashMap<QuestionId, String>,
    stops: HashMap<QuestionId, (String, StopToken)>,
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

    /// Follows these agents from now on, and no others.
    pub fn follow(&mut self, now: Moment, connection: &mut Connection, agents: &BTreeSet<String>) {
        if self.shown.agents.keys().eq(agents) {
            return;
        }
        self.has_changed = true;
        self.shown.agents.retain(|agent, _| agents.contains(agent));
        if self.shown.agents.is_empty() {
            self.end(now, connection);
        }
        self.forget(connection, |agent| !agents.contains(agent));
        let known: BTreeSet<_> = self.shown.agents.keys().cloned().collect();
        let new: Vec<_> = agents.difference(&known).cloned().collect();
        let work = new.iter().map(|agent| (agent.clone(), Work::default()));
        self.shown.agents.extend(work);
        if self.is_told {
            for agent in &new {
                self.ask(now, connection, agent);
            }
        } else {
            self.start(now, connection);
        }
    }

    /// Does what the user wants with the work of this agent.
    pub fn act(&mut self, now: Moment, connection: &mut Connection, agent: &str, wish: Wish) {
        match wish {
            Wish::Stop(token) => self.stop(now, connection, agent, token),
            Wish::Dismiss(token) => self.change(agent, |work| {
                Arc::make_mut(&mut work.stops).remove(&token);
            }),
            Wish::Retry => {
                self.change(agent, |work| work.progress = Progress::Waiting);
                if self.is_told {
                    self.ask(now, connection, agent);
                } else {
                    self.start(now, connection);
                }
            }
        }
    }

    /// Takes what is for the lists, and gives back everything else.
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
                self.is_told = true;
                for agent in self.agents() {
                    self.ask(now, connection, &agent);
                }
                None
            }
            Effect::Update(id, message) if self.news == Some(id) => {
                if let SessionOutboundMessage::AgentBackgroundWorkUpdate(told) = &*message {
                    self.take(connection, &told.payload.agent_id, &told.payload.items);
                }
                None
            }
            Effect::Refused(id, _) if self.news == Some(id) => {
                self.news = None;
                self.is_told = false;
                self.fail_all();
                None
            }
            Effect::Answer(id, answer) => {
                let message = answer.as_deref().ok();
                if let Some((agent, token)) = self.stops.remove(&id) {
                    self.stopped(&agent, &token, message);
                } else if let Some(agent) = self.asked.remove(&id) {
                    match message {
                        Some(SessionOutboundMessage::AgentBackgroundWorkListResponse(list))
                            if is_fine(list.payload.error.as_ref()) =>
                        {
                            self.take(connection, &agent, &list.payload.items);
                        }
                        _ => self.fail(&agent),
                    }
                } else {
                    return Some(Effect::Answer(id, answer));
                }
                None
            }
            other => Some(other),
        }
    }

    fn agents(&self) -> Vec<String> {
        self.shown.agents.keys().cloned().collect()
    }

    /// Without a connection, this comes again with the next one.
    fn start(&mut self, now: Moment, connection: &mut Connection) {
        let is_wanted = !self.shown.agents.is_empty();
        let Some(server) = connection.server().filter(|_| is_wanted) else {
            return;
        };
        if !server.can(LISTS) {
            self.end(now, connection);
            self.fail_all();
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
        self.is_told = false;
        if let Some(id) = self.news.take() {
            connection.unsubscribe(now, id);
        }
        self.forget(connection, |_| true);
    }

    /// Waits for no answer any more that is about one of these agents.
    fn forget(&mut self, connection: &mut Connection, is_left: impl Fn(&str) -> bool) {
        let asked = self.asked.extract_if(|_, agent| is_left(agent));
        let asked = asked.map(|(id, _)| id);
        // The daemon goes on with these.
        let stops = self.stops.extract_if(|_, (agent, _)| is_left(agent));
        for id in asked.chain(stops.map(|(id, _)| id)) {
            connection.forget(id);
        }
    }

    fn interrupt(&mut self) {
        self.is_told = false;
        self.asked.clear();
        self.stops.clear();
        for agent in self.agents() {
            self.change(&agent, |work| {
                work.progress = Progress::Waiting;
                for (stopping, _) in Arc::make_mut(&mut work.stops).values_mut() {
                    *stopping = Stopping::Failed;
                }
            });
        }
    }

    fn ask(&mut self, now: Moment, connection: &mut Connection, agent: &str) {
        if !self.shown.agents.contains_key(agent) {
            return;
        }
        self.change(agent, |work| work.progress = Progress::Waiting);
        let question = AgentBackgroundWorkListRequestMessage {
            r#type: Default::default(),
            agent_id: agent.to_owned(),
            request_id: String::new(),
        };
        self.ignore_answers(agent);
        self.asked
            .insert(connection.ask(now, question), agent.to_owned());
    }

    /// Those that are on their way to what is asked of this agent are older.
    fn ignore_answers(&mut self, agent: &str) {
        self.asked.retain(|_, own| own != agent);
    }

    fn stop(&mut self, now: Moment, connection: &mut Connection, agent: &str, token: StopToken) {
        let Some(work) = self.shown.agents.get(agent) else {
            return;
        };
        let mut items = work.items.iter().flat_map(|items| items.iter());
        let item = items.find(|item| item.token.as_ref() == Some(&token));
        let Some(item) = item.cloned() else {
            return;
        };
        if matches!(work.stops.get(&token), Some((Stopping::Asked, _))) {
            return;
        }
        let question = AgentBackgroundWorkStopRequestMessage {
            r#type: Default::default(),
            agent_id: agent.to_owned(),
            item_id: item.id.clone(),
            stop_token: token.0.clone(),
            request_id: String::new(),
        };
        self.stops.insert(
            connection.ask(now, question),
            (agent.to_owned(), token.clone()),
        );
        self.change(agent, |work| {
            Arc::make_mut(&mut work.stops).insert(token, (Stopping::Asked, item));
        });
    }

    fn stopped(&mut self, agent: &str, token: &StopToken, answer: Option<&SessionOutboundMessage>) {
        let is_done = matches!(
            answer,
            Some(SessionOutboundMessage::AgentBackgroundWorkStopResponse(answer))
                if is_fine(answer.payload.error.as_ref())
        );
        self.change(agent, |work| {
            let stops = Arc::make_mut(&mut work.stops);
            if is_done {
                stops.remove(token);
            } else if let Some((stopping, _)) = stops.get_mut(token) {
                *stopping = Stopping::Failed;
            }
        });
    }

    fn take(&mut self, connection: &Connection, agent: &str, items: &[AgentBackgroundWorkItem]) {
        self.ignore_answers(agent);
        let stops = connection.server().is_some_and(|server| server.can(STOPS));
        let items = items.iter().map(|item| Item::new(item, stops)).collect();
        self.change(agent, |work| {
            work.progress = Progress::Ready;
            work.items = Some(items);
        });
    }

    fn fail(&mut self, agent: &str) {
        self.ignore_answers(agent);
        self.change(agent, |work| work.progress = Progress::Failed);
    }

    fn fail_all(&mut self) {
        for agent in self.agents() {
            self.fail(&agent);
        }
    }

    /// Nothing happens to an agent that is not followed.
    fn change(&mut self, agent: &str, act: impl FnOnce(&mut Work)) {
        if let Some(work) = self.shown.agents.get_mut(agent) {
            let before = work.clone();
            act(work);
            self.has_changed |= *work != before;
        }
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
