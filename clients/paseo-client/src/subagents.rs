//! The subagents that providers start inside of an agent, kept up to date for each agent that
//! somebody looked at.
//!
//! Subagents that Paseo runs itself are agents like all others, so they are in the
//! [directory](crate::directory).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use paseo_protocol::{
    ProviderSubagentDescriptorPayload as Said, ProviderSubagentDescriptorPayloadStatus as Status,
    ProviderSubagentListRequestMessage, ProviderSubagentUpdateMessagePayload as News,
    ProviderSubagentsArchiveResponseMessagePayloadArchivedItem as Archived,
    SessionEventSubscription, SessionEventsSetSubscriptionRequest, SessionOutboundMessage,
};

use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::time::Moment;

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
            nests,
        }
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

/// A list that the daemon was asked for.
struct Asked {
    agent: String,
    /// How often something was archived before.
    archivings: u64,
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
                if let Ok(message) = answer
                    && let SessionOutboundMessage::AgentProviderSubagentsListResponse(answer) =
                        &*message
                    && answer.payload.error.as_deref().is_none_or(str::is_empty)
                {
                    let subagents = &answer.payload.subagents;
                    self.change(&asked.agent, |family| {
                        family.take_list(subagents, asked.archivings);
                    });
                }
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
        if self.questions.values().any(|asked| asked.agent == agent) {
            return;
        }
        let question = ProviderSubagentListRequestMessage {
            r#type: Default::default(),
            parent_agent_id: agent.into(),
            request_id: String::new(),
            include_archived: None,
        };
        let asked = Asked {
            agent: agent.into(),
            archivings: self.families.get(agent).map_or(0, |own| own.archivings),
        };
        self.questions.insert(connection.ask(now, question), asked);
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
            // Only an open subagent needs these.
            News::Timeline(_) => {}
        }
    }

    fn change(&mut self, agent: &str, act: impl FnOnce(&mut Family)) {
        let family = self.families.entry(agent.into()).or_default();
        act(family);
        let now = family.shown();
        let before = self.shown.of.get(agent).map_or(&[][..], |before| before);
        if before != &*now {
            Arc::make_mut(&mut self.shown.of).insert(agent.into(), now.into());
            self.has_changed = true;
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
