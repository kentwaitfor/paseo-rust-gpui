//! The terminals of each workspace that somebody looks at, kept up to date.
//!
//! What was there stays to see without a connection, and after nobody looks any more.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use paseo_protocol::{
    CreateTerminalResponsePayloadTerminal, ListTerminalsRequest,
    ListTerminalsResponsePayloadTerminalsItem, SessionOutboundMessage, SubscribeTerminalsRequest,
    TerminalActivity, TerminalActivityAttentionReason as Reason, TerminalActivityState,
    TerminalsChangedPayloadTerminalsItem,
};

use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::directory::Progress;
use crate::time::Moment;

/// The workspace that terminals belong to, and the folder that they start in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub workspace: String,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub id: String,
    pub name: String,
    /// From the user, or from the program in it.
    pub title: Option<String>,
    pub mark: Option<Mark>,
}

impl Terminal {
    /// `None` if it has neither a title nor a name.
    pub fn label(&self) -> Option<&str> {
        let label = self.title.as_ref().unwrap_or(&self.name).trim();
        (!label.is_empty()).then_some(label)
    }
}

/// What the program in a terminal does, if it says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Working,
    NeedsInput,
    Finished,
}

impl Mark {
    fn of(activity: &TerminalActivity) -> Option<Self> {
        match (activity.attention_reason.flatten(), activity.state) {
            (Some(Reason::NeedsInput), _) => Some(Self::NeedsInput),
            (Some(Reason::Finished), _) => Some(Self::Finished),
            (None, Some(TerminalActivityState::Working)) => Some(Self::Working),
            (None, Some(TerminalActivityState::Attention)) => Some(Self::NeedsInput),
            (None, Some(TerminalActivityState::Idle) | None) => None,
        }
    }
}

/// The terminals of one workspace. Copies cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct List {
    /// [`Progress::Ready`] once the daemon named them, also after the connection is lost.
    pub progress: Progress,
    pub terminals: Arc<[Terminal]>,
}

impl List {
    pub fn get(&self, id: &str) -> Option<&Terminal> {
        self.terminals.iter().find(|terminal| terminal.id == id)
    }
}

/// The lists that somebody looked at, at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown(Arc<BTreeMap<Place, List>>);

impl Shown {
    /// An empty list if nobody looked at it yet.
    pub fn get(&self, place: &Place) -> List {
        self.0.get(place).cloned().unwrap_or_default()
    }
}

/// Hand every effect of the connection to [`Terminals::hear`].
#[derive(Default)]
pub struct Terminals {
    shown: Shown,
    watched: BTreeMap<Place, Watched>,
    questions: HashMap<QuestionId, Place>,
    has_changed: bool,
}

struct Watched {
    /// How many look at it.
    count: usize,
    /// `None` after the daemon refused it.
    subscription: Option<SubscriptionId>,
}

impl Terminals {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Whether anything is different since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }

    /// Keeps a list up to date until as many calls of [`Self::unwatch`] follow.
    pub fn watch(&mut self, now: Moment, connection: &mut Connection, place: &Place) {
        if let Some(watched) = self.watched.get_mut(place) {
            watched.count += 1;
            if watched.subscription.is_some() {
                return;
            }
        } else {
            let watched = Watched {
                count: 1,
                subscription: None,
            };
            self.watched.insert(place.clone(), watched);
        }
        self.subscribe(now, connection, place);
    }

    pub fn unwatch(&mut self, now: Moment, connection: &mut Connection, place: &Place) {
        let Some(watched) = self.watched.get_mut(place) else {
            return;
        };
        watched.count -= 1;
        if watched.count == 0
            && let Some(watched) = self.watched.remove(place)
            && let Some(id) = watched.subscription
        {
            connection.unsubscribe(now, id);
        }
    }

    /// Shows a terminal that the daemon just made, before the daemon lists it.
    pub fn created(&mut self, place: &Place, terminal: Terminal) {
        self.change(place, |list| {
            let mut terminals = list.terminals.to_vec();
            match terminals.iter_mut().find(|own| own.id == terminal.id) {
                Some(own) => *own = terminal,
                None => terminals.push(terminal),
            }
            list.terminals = terminals.into();
        });
    }

    /// Hides a terminal that the user closes. It comes back if the daemon goes on listing it.
    pub fn close(&mut self, id: &str) {
        let has = |list: &List| list.get(id).is_some();
        let lists = self.shown.0.iter().filter(|(_, list)| has(list));
        let places: Vec<_> = lists.map(|(place, _)| place.clone()).collect();
        for place in places {
            self.change(&place, |list| {
                let left = list.terminals.iter().filter(|terminal| terminal.id != id);
                list.terminals = left.cloned().collect();
            });
        }
    }

    /// Asks for all lists again that somebody looks at.
    pub fn refresh(&mut self, now: Moment, connection: &mut Connection) {
        let places: Vec<_> = self.watched.keys().cloned().collect();
        for place in places {
            self.ask(now, connection, place);
        }
    }

    fn ask(&mut self, now: Moment, connection: &mut Connection, place: Place) {
        let asked = ListTerminalsRequest {
            r#type: Default::default(),
            cwd: Some(place.folder.clone()),
            workspace_id: Some(place.workspace.clone()),
            request_id: String::new(),
        };
        let question = connection.ask(now, asked);
        self.questions.insert(question, place);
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
                let refused = self.watched.iter();
                let refused = refused.filter(|(_, watched)| watched.subscription.is_none());
                let places: Vec<_> = refused.map(|(place, _)| place.clone()).collect();
                for place in places {
                    self.subscribe(now, connection, &place);
                }
                Some(effect)
            }
            Effect::Snapshot(id, ref message) | Effect::Update(id, ref message) => {
                let Some(place) = self.place_of(id) else {
                    return Some(effect);
                };
                if let SessionOutboundMessage::TerminalsChanged(told) = &**message {
                    let own = told
                        .payload
                        .terminals
                        .iter()
                        .filter(|one| one.workspace_id.as_ref() == Some(&place.workspace));
                    self.take(&place, own.map(Into::into).collect());
                }
                None
            }
            Effect::Refused(id, failure) => {
                let Some(place) = self.place_of(id) else {
                    return Some(Effect::Refused(id, failure));
                };
                if let Some(watched) = self.watched.get_mut(&place) {
                    watched.subscription = None;
                }
                // Paseo's app gets the list separately, so it has one here too.
                self.ask(now, connection, place);
                None
            }
            Effect::Answer(id, answer) => {
                let Some(place) = self.questions.remove(&id) else {
                    return Some(Effect::Answer(id, answer));
                };
                match answer {
                    Ok(message) => {
                        if let SessionOutboundMessage::ListTerminalsResponse(answer) = &*message {
                            let terminals = answer.payload.terminals.iter();
                            self.take(&place, terminals.map(Into::into).collect());
                        }
                    }
                    // The list stays as it is if the daemon tells more, or told something before.
                    Err(failure) => {
                        let watched = self.watched.get(&place);
                        if watched.is_none_or(|watched| watched.subscription.is_none()) {
                            self.change(&place, |list| {
                                if list.progress != Progress::Ready {
                                    list.progress = Progress::Failed(failure);
                                }
                            });
                        }
                    }
                }
                None
            }
            other => Some(other),
        }
    }

    fn subscribe(&mut self, now: Moment, connection: &mut Connection, place: &Place) {
        let asked = SubscribeTerminalsRequest {
            r#type: Default::default(),
            request_id: None,
            cwd: Some(place.folder.clone()),
            workspace_id: Some(place.workspace.clone()),
        };
        let id = connection.subscribe(now, asked);
        if let Some(watched) = self.watched.get_mut(place) {
            watched.subscription = Some(id);
        }
        self.change(place, |list| {
            if list.progress != Progress::Ready {
                list.progress = Progress::Loading;
            }
        });
    }

    fn place_of(&self, id: SubscriptionId) -> Option<Place> {
        let mut watched = self.watched.iter();
        let found = watched.find(|(_, watched)| watched.subscription == Some(id));
        found.map(|(place, _)| place.clone())
    }

    fn take(&mut self, place: &Place, terminals: Arc<[Terminal]>) {
        self.change(place, |list| {
            *list = List {
                progress: Progress::Ready,
                terminals,
            };
        });
    }

    fn change(&mut self, place: &Place, act: impl FnOnce(&mut List)) {
        let before = self.shown.get(place);
        let mut list = before.clone();
        act(&mut list);
        if list != before {
            Arc::make_mut(&mut self.shown.0).insert(place.clone(), list);
            self.has_changed = true;
        }
    }
}

/// The generated messages have the same terminal under different names.
macro_rules! reads {
    ($($sent:ty),+) => {
        $(impl From<&$sent> for Terminal {
            fn from(sent: &$sent) -> Self {
                let activity = sent.activity.as_ref().and_then(Option::as_ref);
                Self {
                    id: sent.id.clone(),
                    name: sent.name.clone(),
                    title: sent.title.clone(),
                    mark: activity.and_then(Mark::of),
                }
            }
        })+
    };
}

reads!(
    CreateTerminalResponsePayloadTerminal,
    ListTerminalsResponsePayloadTerminalsItem,
    TerminalsChangedPayloadTerminalsItem
);

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn terminal(more: &Value) -> Terminal {
        let mut sent = json!({ "id": "t", "name": "Terminal 1", "workspaceId": "here" });
        let more = more.as_object().unwrap().clone();
        sent.as_object_mut().unwrap().extend(more);
        let sent: TerminalsChangedPayloadTerminalsItem = serde_json::from_value(sent).unwrap();
        (&sent).into()
    }

    fn named(id: &str) -> Terminal {
        terminal(&json!({ "id": id }))
    }

    fn ids(terminals: &Terminals, place: &Place) -> Vec<String> {
        let list = terminals.shown().get(place);
        list.terminals.iter().map(|one| one.id.clone()).collect()
    }

    #[test]
    fn a_title_counts_more_than_a_name() {
        for (sent, label) in [
            (json!({}), Some("Terminal 1")),
            (json!({ "title": " vim " }), Some("vim")),
            // The original does not fall back to the name here.
            (json!({ "title": " " }), None),
            (json!({ "name": "" }), None),
        ] {
            assert_eq!(terminal(&sent).label(), label, "{sent}");
        }
    }

    #[test]
    fn a_reason_for_attention_counts_more_than_the_state() {
        for (state, reason, mark) in [
            ("idle", json!(null), None),
            ("working", json!(null), Some(Mark::Working)),
            ("attention", json!(null), Some(Mark::NeedsInput)),
            ("attention", json!("finished"), Some(Mark::Finished)),
            ("working", json!("needs_input"), Some(Mark::NeedsInput)),
        ] {
            let activity = json!({ "state": state, "attentionReason": reason, "changedAt": 1 });
            let shown = terminal(&json!({ "activity": activity }));
            assert_eq!(shown.mark, mark, "{activity}");
        }
        assert_eq!(terminal(&json!({ "activity": null })).mark, None);
    }

    #[test]
    fn what_the_user_does_shows_at_once() {
        let place = |workspace: &str| Place {
            workspace: workspace.into(),
            folder: "/".into(),
        };
        let (here, there) = (place("here"), place("there"));
        let mut terminals = Terminals::default();
        terminals.take(&here, [named("a"), named("b")].into());
        terminals.take(&there, [named("c")].into());
        assert!(terminals.take_changed());

        terminals.created(&here, named("d"));
        // The daemon can be faster with its list.
        terminals.created(&here, named("a"));
        assert_eq!(ids(&terminals, &here), ["a", "b", "d"]);
        terminals.close("b");
        assert_eq!(ids(&terminals, &here), ["a", "d"]);
        assert_eq!(ids(&terminals, &there), ["c"]);
        assert!(terminals.take_changed());
        terminals.close("b");
        assert!(!terminals.take_changed());
    }
}
