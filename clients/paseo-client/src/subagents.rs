//! The subagents that providers start inside of an agent, kept up to date for each agent that
//! somebody looked at.
//!
//! Subagents that Paseo runs itself are agents like all others, so they are in the
//! [directory](crate::directory).

mod history;

pub use history::SubagentKey;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use paseo_protocol::{
    ProviderSubagentDescriptorPayload as Said, ProviderSubagentDescriptorPayloadStatus as Status,
    ProviderSubagentListRequestMessage,
    ProviderSubagentTimelineResponseMessagePayload as HistoryAnswer,
    ProviderSubagentUpdateMessagePayload as News,
    ProviderSubagentsArchiveResponseMessagePayloadArchivedItem as Archived,
    SessionEventSubscription, SessionEventsSetSubscriptionRequest, SessionOutboundMessage,
};

use crate::chats::{Load, OpenChat};
use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::time::Moment;
use history::History;

/// The daemon has subagents of providers at all.
const HAS_THEM: &str = "providerSubagents";
/// The daemon knows which subagent started another one.
const NESTS: &str = "providerSubagentNesting";

#[derive(Debug, Clone, PartialEq)]
pub struct Subagent {
    pub said: Said,
    /// It is archived, or will be, or the user hid it. It is in no list then.
    pub is_put_away: bool,
}

impl Subagent {
    /// The subagent that started it. `None` if the agent itself did.
    pub fn starter(&self) -> Option<&str> {
        self.said.parent_subagent_id.as_ref()?.as_deref()
    }
}

/// The subagents of all agents that somebody looked at, at one moment. Copies cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    of: Arc<BTreeMap<String, Arc<[Subagent]>>>,
    chats: Arc<BTreeMap<SubagentKey, Arc<OpenChat>>>,
    nests: bool,
}

impl Shown {
    /// `nests` says whether the daemon tells which subagent started another one.
    pub fn new(nests: bool, all: impl IntoIterator<Item = Subagent>) -> Self {
        let mut of = BTreeMap::<_, Vec<_>>::new();
        for subagent in all {
            let agent = subagent.said.parent_agent_id.clone();
            of.entry(agent).or_default().push(subagent);
        }
        let of = of.into_iter().map(|(agent, all)| (agent, all.into()));
        Self {
            of: Arc::new(of.collect()),
            chats: Arc::default(),
            nests,
        }
    }

    #[must_use]
    pub fn with_chat(mut self, key: SubagentKey, chat: Arc<OpenChat>) -> Self {
        Arc::make_mut(&mut self.chats).insert(key, chat);
        self
    }

    /// What a subagent said and did. `None` until somebody opened it and its first page came.
    pub fn chat(&self, key: &SubagentKey) -> Option<&Arc<OpenChat>> {
        self.chats.get(key)
    }

    /// Also those that are put away.
    pub fn get(&self, agent: &str, id: &str) -> Option<&Subagent> {
        let mut all = self.of.get(agent)?.iter();
        all.find(|subagent| subagent.said.id == id)
    }

    /// Those that a subagent of the agent started, or that the agent itself did. An older daemon
    /// does not tell them apart, so the agent has them all.
    pub fn started_by<'a>(
        &'a self,
        agent: &str,
        subagent: Option<&'a str>,
    ) -> impl Iterator<Item = &'a Subagent> {
        let nests = self.nests;
        let all = self.of.get(agent).into_iter().flat_map(|all| all.iter());
        all.filter(move |own| {
            let is_its = if nests {
                own.starter() == subagent
            } else {
                subagent.is_none()
            };
            is_its && !own.is_put_away
        })
    }
}

/// Hand every effect of the connection to [`Subagents::hear`].
#[derive(Default)]
pub struct Subagents {
    shown: Shown,
    families: BTreeMap<String, Family>,
    histories: BTreeMap<SubagentKey, History>,
    /// The subagents that somebody looks at, with the newest page that each one waits for.
    open: BTreeMap<SubagentKey, Option<QuestionId>>,
    news: Feed,
    questions: HashMap<QuestionId, Asked>,
    has_changed: bool,
}

#[derive(Default)]
enum Feed {
    #[default]
    None,
    /// The daemon did not agree yet.
    Asked(SubscriptionId),
    Runs(SubscriptionId),
}

/// What the daemon was asked for.
enum Asked {
    List {
        agent: String,
        /// How often something was archived before.
        archivings: u64,
    },
    Newest(SubagentKey),
    Older(SubagentKey),
}

/// The subagents of one agent.
#[derive(Default)]
struct Family {
    /// Whether somebody looked at them. The daemon also tells of others.
    is_followed: bool,
    known: Vec<Said>,
    /// These are about to be archived.
    leaving: BTreeSet<String>,
    /// These are only hidden here, because the daemon can't archive them.
    hidden: BTreeSet<String>,
    /// Grows each time something is archived. A list from before that brings nothing back.
    archivings: u64,
}

impl Subagents {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Whether anything is different since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }

    /// Asks for the subagents of an agent, and keeps them up to date from now on, over all
    /// connections to come. An old daemon has none.
    pub fn follow(&mut self, now: Moment, connection: &mut Connection, agent: &str) {
        self.families.entry(agent.into()).or_default().is_followed = true;
        match self.news {
            Feed::None => self.subscribe(now, connection),
            // All of them are asked for as soon as nothing can be missed any more.
            Feed::Asked(_) => {}
            Feed::Runs(_) => self.ask(now, connection, agent),
        }
    }

    /// Loads what a subagent said and did, and asks for whatever is missing until it is closed.
    pub fn open(&mut self, now: Moment, connection: &mut Connection, key: &SubagentKey) {
        self.follow(now, connection, &key.agent);
        self.open.entry(key.clone()).or_default();
        self.ask_for_newest(now, connection, key);
    }

    /// Nobody looks at the subagent any more. What is there stays, and goes on with what the
    /// daemon tells.
    pub fn close(&mut self, key: &SubagentKey) {
        self.open.remove(key);
    }

    /// Asks for older rows, unless there are none or that runs already.
    pub fn load_older(&mut self, now: Moment, connection: &mut Connection, key: &SubagentKey) {
        if connection.state() != &State::Connected {
            return;
        }
        let Some(history) = self.histories.get_mut(key) else {
            return;
        };
        let Some(start) = history
            .older()
            .filter(|_| history.shown.older != Load::Loading)
        else {
            return;
        };
        history.load_older(Load::Loading);
        let question = connection.ask(now, key.before(&start));
        self.questions.insert(question, Asked::Older(key.clone()));
        self.show_chat(key);
    }

    /// Hides subagents without telling the daemon, until they work again.
    pub fn hide(&mut self, agent: &str, ids: &[String]) {
        self.change(agent, |family| {
            let at_rest = family.at_rest(ids);
            family.hidden.extend(at_rest);
        });
    }

    /// Shows subagents as archived before the daemon agrees. One that works stays.
    pub fn archive(&mut self, agent: &str, ids: &[String]) {
        self.change(agent, |family| {
            let at_rest = family.at_rest(ids);
            family.leaving.extend(at_rest);
            family.archivings += 1;
        });
    }

    /// The daemon archived some of those that it was asked to. The others are back.
    pub fn archived(&mut self, agent: &str, asked: &[String], archived: &[Archived]) {
        self.change(agent, |family| {
            for one in archived {
                let known = family.known.iter_mut();
                for known in known.filter(|known| known.id == one.subagent_id) {
                    known.archived_at = Some(Some(one.archived_at.clone()));
                }
            }
            family.archivings += 1;
            family.leaving.retain(|id| !asked.contains(id));
        });
    }

    /// The daemon archived none of them.
    pub fn not_archived(&mut self, agent: &str, asked: &[String]) {
        self.change(agent, |family| {
            family.leaving.retain(|id| !asked.contains(id));
        });
    }

    /// Takes what is for the subagents, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::State(State::Connected) => {
                self.learn_abilities(connection);
                let is_wanted = self.families.values().any(|family| family.is_followed);
                if is_wanted && matches!(self.news, Feed::None) {
                    self.subscribe(now, connection);
                }
                for key in self.open.keys().cloned().collect::<Vec<_>>() {
                    self.open.insert(key.clone(), None);
                    self.ask_for_newest(now, connection, &key);
                }
                Some(effect)
            }
            // The daemon tells of every change from here on, so nothing is missed.
            Effect::Snapshot(id, _) if self.news.is(id) => {
                self.news = Feed::Runs(id);
                self.ask_for_all(now, connection);
                None
            }
            Effect::Update(id, message) if self.news.is(id) => {
                if let SessionOutboundMessage::AgentProviderSubagentsUpdate(told) = &*message {
                    self.take_news(&told.payload);
                    self.ask_for_missing(now, connection);
                }
                None
            }
            Effect::Refused(id, _) if self.news.is(id) => {
                self.news = Feed::None;
                self.ask_for_all(now, connection);
                None
            }
            Effect::Answer(id, answer) => {
                let Some(asked) = self.questions.remove(&id) else {
                    return Some(Effect::Answer(id, answer));
                };
                // As in the original, nobody hears of a failure.
                self.take_answer(id, asked, answer.ok().as_deref());
                self.ask_for_missing(now, connection);
                None
            }
            other => Some(other),
        }
    }

    fn learn_abilities(&mut self, connection: &Connection) {
        let nests = connection.server().is_some_and(|server| server.can(NESTS));
        if self.shown.nests != nests {
            self.shown.nests = nests;
            self.has_changed = true;
        }
    }

    fn subscribe(&mut self, now: Moment, connection: &mut Connection) {
        // Without a connection, this comes again with the next one.
        if !connection
            .server()
            .is_some_and(|server| server.can(HAS_THEM))
        {
            return;
        }
        let request = SessionEventsSetSubscriptionRequest {
            r#type: Default::default(),
            request_id: String::new(),
            events: vec![SessionEventSubscription::AgentProviderSubagentsUpdate],
            notifications: None,
        };
        self.news = Feed::Asked(connection.subscribe(now, request));
    }

    fn ask_for_all(&mut self, now: Moment, connection: &mut Connection) {
        let followed = self.families.iter().filter(|(_, own)| own.is_followed);
        let agents: Vec<_> = followed.map(|(agent, _)| agent.clone()).collect();
        for agent in agents {
            self.ask(now, connection, &agent);
        }
    }

    fn ask(&mut self, now: Moment, connection: &mut Connection, agent: &str) {
        let is_same =
            |asked: &Asked| matches!(asked, Asked::List { agent: own, .. } if own == agent);
        if self.questions.values().any(is_same) {
            return;
        }
        let question = ProviderSubagentListRequestMessage {
            r#type: Default::default(),
            parent_agent_id: agent.into(),
            request_id: String::new(),
            include_archived: None,
        };
        let asked = Asked::List {
            agent: agent.into(),
            archivings: self.families.get(agent).map_or(0, |own| own.archivings),
        };
        self.questions.insert(connection.ask(now, question), asked);
    }

    fn ask_for_newest(&mut self, now: Moment, connection: &mut Connection, key: &SubagentKey) {
        if connection.state() != &State::Connected {
            return;
        }
        if let Some(waits @ None) = self.open.get_mut(key) {
            let question = connection.ask(now, key.newest());
            *waits = Some(question);
            self.questions.insert(question, Asked::Newest(key.clone()));
        }
    }

    fn ask_for_missing(&mut self, now: Moment, connection: &mut Connection) {
        let is_incomplete =
            |key: &&SubagentKey| self.histories.get(key).is_some_and(|own| own.is_incomplete);
        let keys: Vec<_> = self.open.keys().filter(is_incomplete).cloned().collect();
        for key in keys {
            self.ask_for_newest(now, connection, &key);
        }
    }

    /// Takes an answer, or `None` for a failure.
    fn take_answer(
        &mut self,
        id: QuestionId,
        asked: Asked,
        answer: Option<&SessionOutboundMessage>,
    ) {
        let (key, is_newest) = match asked {
            Asked::List { agent, archivings } => {
                if let Some(SessionOutboundMessage::AgentProviderSubagentsListResponse(answer)) =
                    answer
                    && answer.payload.error.as_deref().is_none_or(str::is_empty)
                {
                    let subagents = &answer.payload.subagents;
                    self.change(&agent, |family| family.take_list(subagents, archivings));
                }
                return;
            }
            Asked::Newest(key) => (key, true),
            Asked::Older(key) => (key, false),
        };
        if is_newest {
            match self.open.get_mut(&key) {
                Some(waits) if *waits == Some(id) => *waits = None,
                // It was closed in the meantime.
                _ => return,
            }
        } else if let Some(history) = self.histories.get_mut(&key) {
            history.load_older(Load::Idle);
        }
        if let Some(SessionOutboundMessage::AgentProviderSubagentsTimelineGetResponse(answer)) =
            answer
        {
            let answer = &answer.payload;
            if is_newest || answer.error.as_deref().is_none_or(str::is_empty) {
                self.take_page(&key, answer);
            }
        }
        self.show_chat(&key);
    }

    fn take_page(&mut self, key: &SubagentKey, answer: &HistoryAnswer) {
        if let Some(said) = answer.descriptor.iter().flatten().next() {
            self.change(&key.agent, |family| family.take_with_page(said));
        }
        let family = self.families.get(&key.agent);
        let said = family.and_then(|family| family.get(&key.id));
        let history = self.histories.entry(key.clone()).or_default();
        history.take(answer, said);
        // Without a provider nobody can say how to show it, so there is still nothing.
        if !history.shown.is_synced {
            self.histories.remove(key);
        }
    }

    fn show_chat(&mut self, key: &SubagentKey) {
        let now = self.histories.get(key).map(|history| &history.shown);
        if self.shown.chats.get(key) == now {
            return;
        }
        let chats = Arc::make_mut(&mut self.shown.chats);
        match now {
            Some(now) => chats.insert(key.clone(), now.clone()),
            None => chats.remove(key),
        };
        self.has_changed = true;
    }

    fn take_news(&mut self, news: &News) {
        match news {
            News::Upsert(news) => {
                let said = &news.subagent;
                self.change(&said.parent_agent_id, |family| family.take(said.clone()));
            }
            News::Remove(news) => self.change(&news.parent_agent_id, |family| {
                family.known.retain(|known| known.id != news.subagent_id);
                family.leaving.remove(&news.subagent_id);
            }),
            News::Timeline(news) => {
                let key = SubagentKey {
                    agent: news.parent_agent_id.clone(),
                    id: news.subagent_id.clone(),
                };
                // What nobody opened does not pile up.
                let Some(history) = self.histories.get_mut(&key) else {
                    return;
                };
                let family = self.families.get(&key.agent);
                history.hear(news, family.and_then(|family| family.get(&key.id)));
                self.show_chat(&key);
            }
        }
    }

    fn change(&mut self, agent: &str, act: impl FnOnce(&mut Family)) {
        let family = self.families.entry(agent.into()).or_default();
        let statuses = family.known.iter();
        let statuses: HashMap<_, _> = statuses.map(|own| (own.id.clone(), own.status)).collect();
        act(family);
        let now = family.shown();
        let before = self.shown.of.get(agent).map_or(&[][..], |before| before);
        if before != &*now {
            Arc::make_mut(&mut self.shown.of).insert(agent.into(), now.into());
            self.has_changed = true;
        }
        self.end_chats(agent, &statuses);
    }

    /// Brings the histories of an agent's subagents in line with what is known of them now.
    fn end_chats(&mut self, agent: &str, before: &HashMap<String, Status>) {
        let Some(family) = self.families.get(agent) else {
            return;
        };
        let mut touched = Vec::new();
        self.histories.retain(|key, history| {
            if key.agent != agent {
                return true;
            }
            let said = family.get(&key.id);
            if said.map(|said| said.status) != before.get(&key.id).copied() {
                history.end(said);
                touched.push(key.clone());
            }
            said.is_some() || !before.contains_key(&key.id)
        });
        for key in touched {
            self.show_chat(&key);
        }
    }
}

impl Feed {
    fn is(&self, id: SubscriptionId) -> bool {
        matches!(self, Self::Asked(own) | Self::Runs(own) if *own == id)
    }
}

impl Family {
    fn shown(&self) -> Vec<Subagent> {
        let shown = |said: &Said| Subagent {
            is_put_away: is_archived(said)
                || self.leaving.contains(&said.id)
                || self.hidden.contains(&said.id),
            said: said.clone(),
        };
        self.known.iter().map(shown).collect()
    }

    fn get(&self, id: &str) -> Option<&Said> {
        self.known.iter().find(|known| known.id == id)
    }

    /// Those that don't work, or that nobody knows.
    fn at_rest(&self, ids: &[String]) -> Vec<String> {
        let works = |id: &&String| {
            self.get(id)
                .is_some_and(|own| own.status == Status::Running)
        };
        ids.iter().filter(|id| !works(id)).cloned().collect()
    }

    fn put(&mut self, said: Said) {
        match self.known.iter_mut().find(|known| known.id == said.id) {
            Some(known) => *known = said,
            None => self.known.push(said),
        }
    }

    /// Whatever was hidden or about to go is back if it works.
    fn settle(&mut self, said: &Said) {
        if is_archived(said) {
            self.leaving.remove(&said.id);
            self.archivings += 1;
        } else if said.status == Status::Running {
            self.leaving.remove(&said.id);
            self.hidden.remove(&said.id);
        }
    }

    fn take(&mut self, mut said: Said) {
        self.settle(&said);
        if !is_archived(&said)
            && said.status != Status::Running
            && let Some(known) = self.get(&said.id).filter(|known| is_archived(known))
        {
            said.archived_at = known.archived_at.clone();
        }
        self.put(said);
    }

    /// Takes what a page of its history says about a subagent. What is known can be newer.
    fn take_with_page(&mut self, said: &Said) {
        let is_newer = match self.get(&said.id) {
            None => true,
            Some(known) => match said.updated_at.cmp(&known.updated_at) {
                Ordering::Less => false,
                Ordering::Greater => true,
                Ordering::Equal if known.status == Status::Running => {
                    is_archived(known) || !is_archived(said)
                }
                Ordering::Equal => {
                    !is_archived(known) || is_archived(said) || said.status == Status::Running
                }
            },
        };
        if is_newer {
            self.put(said.clone());
        }
        if self.get(&said.id).is_some_and(is_archived) {
            self.leaving.remove(&said.id);
            self.archivings += 1;
        }
    }

    /// Takes a list that was asked for when this often something was archived.
    fn take_list(&mut self, all: &[Said], archivings: u64) {
        let is_old = archivings != self.archivings;
        let archived = self.known.iter().filter(|known| is_archived(known));
        let archived: BTreeSet<_> = archived.map(|known| known.id.clone()).collect();
        let leaving = &self.leaving;
        self.known
            .retain(|known| is_archived(known) || leaving.contains(&known.id));
        for said in all {
            let is_gone = archived.contains(&said.id) || self.leaving.contains(&said.id);
            if !(is_old && is_gone) {
                self.settle(said);
                self.put(said.clone());
            }
        }
    }
}

fn is_archived(said: &Said) -> bool {
    said.archived_at.iter().flatten().next().is_some()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(id: &str, status: &str) -> Said {
        serde_json::from_value(json!({
            "id": id,
            "parentAgentId": "agent",
            "provider": "mock",
            "title": null,
            "description": null,
            "status": status,
            "createdAt": "2026-01-01T00:00:00.000Z",
            "updatedAt": "2026-01-01T00:00:00.000Z",
            "toolCallId": null,
        }))
        .unwrap()
    }

    fn archived(id: &str) -> Archived {
        Archived {
            subagent_id: id.into(),
            archived_at: "2026-01-02T00:00:00.000Z".into(),
        }
    }

    fn with(all: &[Said]) -> Subagents {
        let mut subagents = Subagents::default();
        subagents.change("agent", |family| family.take_list(all, 0));
        assert!(subagents.take_changed());
        subagents
    }

    fn ids(subagents: &Subagents) -> Vec<&str> {
        let listed = subagents.shown().started_by("agent", None);
        listed.map(|own| &*own.said.id).collect()
    }

    fn own(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).into()).collect()
    }

    #[test]
    fn what_works_cannot_be_archived() {
        let mut subagents = with(&[said("a", "running"), said("b", "failed")]);
        subagents.archive("agent", &own(&["a", "b"]));
        assert_eq!(ids(&subagents), ["a"]);
        subagents.archived("agent", &own(&["a", "b"]), &[archived("b")]);
        assert_eq!(ids(&subagents), ["a"]);
        assert!(subagents.shown().get("agent", "b").unwrap().is_put_away);
    }

    #[test]
    fn what_the_daemon_did_not_archive_is_back() {
        let mut subagents = with(&[said("a", "completed"), said("b", "completed")]);
        let both = own(&["a", "b"]);
        subagents.archive("agent", &both);
        subagents.not_archived("agent", &both);
        assert_eq!(ids(&subagents), ["a", "b"]);
        subagents.archive("agent", &both);
        subagents.archived("agent", &both, &[archived("a")]);
        assert_eq!(ids(&subagents), ["b"]);
    }

    #[test]
    fn a_list_from_before_brings_nothing_back() {
        let all = [said("a", "completed"), said("b", "completed")];
        let mut subagents = with(&all);
        subagents.archive("agent", &own(&["a"]));
        subagents.change("agent", |family| family.take_list(&all, 0));
        assert_eq!(ids(&subagents), ["b"]);
        subagents.archived("agent", &own(&["a"]), &[archived("a")]);
        subagents.change("agent", |family| family.take_list(&all, 1));
        assert_eq!(ids(&subagents), ["b"]);
        // One that was asked for afterwards counts.
        subagents.change("agent", |family| family.take_list(&all, 2));
        assert_eq!(ids(&subagents), ["a", "b"]);
    }

    #[test]
    fn what_works_again_is_back() {
        let mut subagents = with(&[said("a", "completed"), said("b", "completed")]);
        subagents.hide("agent", &own(&["a"]));
        subagents.archive("agent", &own(&["b"]));
        assert!(ids(&subagents).is_empty());
        for id in ["a", "b"] {
            subagents.change("agent", |family| family.take(said(id, "completed")));
        }
        assert!(ids(&subagents).is_empty());
        for id in ["a", "b"] {
            subagents.change("agent", |family| family.take(said(id, "running")));
        }
        assert_eq!(ids(&subagents), ["a", "b"]);
    }

    #[test]
    fn only_newer_daemons_say_which_subagent_started_another() {
        let mut inner = said("b", "running");
        inner.parent_subagent_id = Some(Some("a".into()));
        let mut subagents = with(&[said("a", "running"), inner]);
        assert_eq!(ids(&subagents), ["a", "b"]);
        assert_eq!(subagents.shown().started_by("agent", Some("a")).count(), 0);
        subagents.shown.nests = true;
        assert_eq!(ids(&subagents), ["a"]);
        assert_eq!(subagents.shown().started_by("agent", Some("a")).count(), 1);
    }
}
