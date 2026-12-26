//! What the user can change about an agent that exists.

use serde_json::{Map, Value};

use super::Agent;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Mode(String),
    /// `None` leaves the model to the provider.
    Model(Option<String>),
    /// `None` leaves it to the provider how hard the model thinks.
    Thinking(Option<String>),
    /// New values for some of the provider's options. `null` takes one away.
    Options(Map<String, Value>),
}

/// Puts new values into options. `null` takes one away.
pub fn patch(options: &mut Map<String, Value>, new: &Map<String, Value>) {
    for (name, value) in new {
        if value.is_null() {
            options.shift_remove(name);
        } else {
            options.insert(name.clone(), value.clone());
        }
    }
}

impl Change {
    /// Notes the change in what the provider needs to open the conversation again. See
    /// [`super::Session::metadata`]. `in_full` keeps the name of a choice that is taken away.
    pub fn note(&self, metadata: &mut Map<String, Value>, in_full: bool) {
        let (name, value) = match self {
            Self::Mode(mode) => ("modeId", Some(mode)),
            Self::Model(model) => ("model", model.as_ref()),
            Self::Thinking(thinking) => ("thinkingOptionId", thinking.as_ref()),
            Self::Options(_) => return,
        };
        if value.is_some() || in_full {
            metadata.insert(name.into(), value.cloned().into());
        } else {
            metadata.shift_remove(name);
        }
    }
}

impl Agent {
    /// Takes over a change that the provider accepted.
    pub fn change(&mut self, change: &Change) {
        match change {
            Change::Mode(mode) => {
                self.config.mode = Some(mode.clone());
                self.session.mode = Some(mode.clone());
                self.note(change);
                self.note_thinking();
            }
            Change::Model(model) => {
                self.config.model.clone_from(model);
                self.session.model.clone_from(model);
                self.note(change);
                self.note_thinking();
            }
            // It is only noted later, as in Paseo.
            Change::Thinking(thinking) => {
                self.config.thinking.clone_from(thinking);
                self.session.thinking.clone_from(thinking);
                self.session.thinking_left_out = false;
            }
            Change::Options(new) => {
                let mut options = self.config.provider_options.take().unwrap_or_default();
                patch(&mut options, new);
                self.config.provider_options = Some(options).filter(|options| !options.is_empty());
            }
        }
    }

    /// Notes how hard the model thinks in [`super::Session::metadata`].
    pub(super) fn note_thinking(&mut self) {
        // The provider may have chosen it.
        let thinking = self.session.thinking.as_ref();
        let thinking = thinking.or(self.config.thinking.as_ref()).cloned();
        self.note(&Change::Thinking(thinking));
    }

    fn note(&mut self, change: &Change) {
        let session = &mut self.session;
        if !session.metadata.is_empty() && !session.metadata_fixed {
            change.note(&mut session.metadata, session.metadata_in_full);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::agents::{Plan, Session};

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn a_change_is_there_when_the_conversation_opens_again() {
        let session = Session {
            metadata: map(json!({ "cwd": "/w", "model": "a" })),
            ..Session::default()
        };
        let mut agent = Agent::new(Plan::default(), session, "0");
        agent.change(&Change::Mode("plan".into()));
        agent.change(&Change::Model(Some("b".into())));
        agent.change(&Change::Thinking(Some("low".into())));
        assert_eq!(agent.config.mode.as_deref(), Some("plan"));
        assert_eq!(agent.model(), Some("b"));
        assert_eq!(agent.session.thinking.as_deref(), Some("low"));
        let saved = json!({ "cwd": "/w", "model": "b", "modeId": "plan" });
        assert_eq!(agent.session.metadata, map(saved));

        agent.change(&Change::Model(None));
        assert_eq!((agent.model(), &agent.config.model), (None, &None));
        let saved = json!({ "cwd": "/w", "modeId": "plan", "thinkingOptionId": "low" });
        assert_eq!(agent.session.metadata, map(saved));

        agent.session.metadata_in_full = true;
        agent.change(&Change::Thinking(None));
        assert_eq!(agent.session.metadata["thinkingOptionId"], "low");
        let request = serde_json::from_value(
            json!({ "id": "r", "provider": "p", "name": "n", "kind": "tool" }),
        );
        agent.ask(request.unwrap(), "1");
        assert_eq!(agent.session.metadata["thinkingOptionId"], Value::Null);
    }

    #[test]
    fn fixed_details_take_over_only_the_providers_name_for_the_conversation() {
        let saved = |title: &str| map(json!({ "model": "a", "modeId": "ask", "title": title }));
        let session = Session {
            metadata: saved("Mine"),
            metadata_fixed: true,
            ..Session::default()
        };
        let mut agent = Agent::new(Plan::default(), session, "0");
        agent.change(&Change::Model(Some("b".into())));
        agent.changed_mode("code".into());
        assert_eq!(agent.session.metadata, saved("Mine"));
        assert_eq!(
            (agent.model(), agent.config.mode.as_deref()),
            (Some("b"), Some("code"))
        );

        agent.learned("title".into(), "Theirs".into());
        agent.learned("updatedAt".into(), "1".into());
        assert_eq!(agent.session.metadata, saved("Theirs"));
        assert_eq!(agent.title_to_open(), Some("Mine"));
        assert_eq!(agent.session.facts.len(), 2);
    }

    #[test]
    fn nothing_is_saved_for_a_conversation_that_cannot_be_opened_again() {
        let mut agent = Agent::new(Plan::default(), Session::default(), "0");
        agent.change(&Change::Mode("plan".into()));
        assert!(agent.session.metadata.is_empty());
    }

    #[test]
    fn null_takes_an_option_away_and_the_others_stay() {
        let mut agent = Agent::new(Plan::default(), Session::default(), "0");
        agent.change(&Change::Options(map(json!({ "a": 1, "b": 2 }))));
        agent.change(&Change::Options(map(json!({ "a": null, "c": 3 }))));
        let options = agent.config.provider_options.clone();
        assert_eq!(options, Some(map(json!({ "b": 2, "c": 3 }))));
        agent.change(&Change::Options(map(json!({ "b": null, "c": null }))));
        assert_eq!(agent.config.provider_options, None);
    }
}
