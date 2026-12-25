//! Goes back to an earlier message. Codex copies the conversation up to there, and the agent goes
//! on in the copy. Files stay as they are: Codex cannot take them back.

use indexmap::IndexMap;
use paseo_core::timeline::Cut;
use serde_json::{Map, Value, json};

use super::setup::{NORMAL, Version};
use super::{Talk, history};
use crate::adapters::child::lock;
use crate::providers::{Extent, ProviderError, Rewound};

/// From this version on, Codex can no longer take turns off the end of a conversation.
const NO_ROLLBACK_SINCE: Version = Version(0, 156, 0);

/// The user's messages in a conversation, in order. Each has Codex's name for its turn, if Codex
/// said it. A message for a running turn shares the name of that turn.
#[derive(Debug, Default)]
pub struct Messages(IndexMap<String, Option<String>>);

impl Messages {
    /// `false` if the message was there already.
    pub fn add(&mut self, name: &str, turn: Option<&str>) -> bool {
        if name.is_empty() {
            return false;
        }
        let turn = turn.filter(|turn| !turn.is_empty()).map(str::to_owned);
        if let Some(known) = self.0.get_mut(name) {
            *known = turn.or(known.take());
            return false;
        }
        self.0.insert(name.into(), turn);
        true
    }

    pub fn names(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    fn turn(&self, at: usize) -> Option<&str> {
        self.0.get_index(at)?.1.as_deref()
    }

    /// The first message in the turn of this one.
    fn turn_start(&self, at: usize) -> usize {
        let Some(turn) = self.turn(at) else {
            return at;
        };
        let before = (0..at).rev();
        let same = before.take_while(|before| self.turn(*before) == Some(turn));
        at - same.count()
    }

    /// The first message in the last `turns` turns.
    fn last_turns(&self, turns: usize) -> usize {
        let mut start = self.0.len();
        for _ in 0..turns {
            let Some(last) = start.checked_sub(1) else {
                break;
            };
            start = self.turn_start(last);
        }
        start
    }

    /// What is left if everything from `first` on is gone. Codex only removes whole turns, so the
    /// earlier messages of the target's turn go too.
    fn cut(&self, target: usize, first: usize) -> Cut {
        if first == target {
            return Cut::AtTarget;
        }
        let kept = first.checked_sub(1).and_then(|last| self.0.get_index(last));
        Cut::After {
            retained: kept.map(|(name, _)| name.clone()),
        }
    }
}

impl Talk {
    /// Nothing changes for the agent until the copy is ready.
    pub async fn go_back(&self, message: &str, extent: Extent) -> Result<Rewound, ProviderError> {
        if extent != Extent::Conversation {
            let what = extent.name();
            let why = format!("Provider does not support rewinding {what}");
            return Err(ProviderError(why));
        }
        // An interrupted turn's commands must be over first.
        drop(self.ending.lock().await);
        self.load().await?;
        self.look_back().await?;
        let (copy, cut) = self.copy_before(message).await?;
        let version = self.offer.version;
        let instructions = &self.instructions;
        instructions
            .renew(&self.server, version, &copy, &Map::new())
            .await?;

        let mut metadata = Value::Object(lock(&self.conversation).saved().metadata);
        metadata["threadId"] = copy.as_str().into();
        instructions.note(&copy, &mut metadata);
        let metadata = metadata.as_object().cloned().unwrap_or_default();
        let saved = {
            let mut conversation = lock(&self.conversation);
            conversation.go_on_in(copy.clone(), metadata);
            conversation.saved()
        };
        self.background.follow(copy.clone());
        // From here on the agent is in the copy, whatever happens.
        *self.unread.lock().await = true;
        let mut saved = saved;
        let cut = match self.look_back().await {
            Ok(rows) => {
                let gone = {
                    let mut conversation = lock(&self.conversation);
                    let gone = conversation.retain_questions(&rows);
                    saved = conversation.saved();
                    gone
                };
                self.publish(gone).await;
                Some(cut)
            }
            Err(error) => {
                tracing::warn!(%error, "the rewound Codex conversation cannot be read");
                None
            }
        };
        Ok(Rewound {
            cut,
            saved: Some(saved),
        })
    }

    /// Copies the conversation up to the turn of a message. Gives the name of the copy.
    async fn copy_before(&self, message: &str) -> Result<(String, Cut), ProviderError> {
        let thread = self.thread();
        let (target, turn) = {
            let conversation = lock(&self.conversation);
            let messages = conversation.messages();
            let target = messages.0.get_index_of(message).ok_or_else(|| {
                ProviderError(format!(
                    "Codex could not find user message {message} in the current thread"
                ))
            })?;
            (target, messages.turn(target).map(str::to_owned))
        };
        let settings = lock(&self.turn).clone();
        let speed = self
            .offer
            .speed(settings.model.as_deref(), &settings.options);
        let mut params = json!({
            "threadId": thread,
            "cwd": self.cwd,
            "model": settings.model,
            "serviceTier": Some(speed).filter(|speed| speed != NORMAL),
            "excludeTurns": true,
            "persistExtendedHistory": true,
        });
        // The copy does not have these by itself.
        settings.configure(&mut params);
        self.instructions.add_to(&mut params);

        let too_new = (self.offer.version).is_some_and(|version| version >= NO_ROLLBACK_SINCE);
        if too_new || history::has_pages(&self.server, &thread).await? {
            let turn = turn.ok_or_else(|| {
                ProviderError(format!(
                    "Codex could not find the turn containing user message {message}"
                ))
            })?;
            params["beforeTurnId"] = turn.into();
            let copy = self.server.ask("thread/fork", params).await?;
            let conversation = lock(&self.conversation);
            let messages = conversation.messages();
            let cut = messages.cut(target, messages.turn_start(target));
            return Ok((name(&copy)?, cut));
        }
        let copy = name(&self.server.ask("thread/fork", params).await?)?;
        let turns = lock(&self.conversation).messages().0.len() - target;
        let shorten = json!({ "threadId": copy, "numTurns": turns });
        let shortened = self.server.ask("thread/rollback", shorten).await?;
        let conversation = lock(&self.conversation);
        let messages = conversation.messages();
        Ok((
            name(&shortened)?,
            messages.cut(target, messages.last_turns(turns)),
        ))
    }
}

fn name(answer: &Value) -> Result<String, ProviderError> {
    let id = answer["thread"]["id"].as_str();
    id.map(str::to_owned)
        .ok_or_else(|| ProviderError("Codex did not name the rewound conversation".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(all: &[(&str, &str)]) -> Messages {
        let mut messages = Messages::default();
        for (name, turn) in all {
            assert!(messages.add(name, Some(turn)));
        }
        messages
    }

    fn after(name: &str) -> Cut {
        Cut::After {
            retained: Some(name.into()),
        }
    }

    #[test]
    fn a_message_takes_the_ones_before_it_in_its_turn_along() {
        let messages = messages(&[("a", "1"), ("b", "2"), ("c", "2"), ("d", "3")]);
        let cut = |target| messages.cut(target, messages.turn_start(target));
        assert_eq!(cut(1), Cut::AtTarget);
        assert_eq!(cut(2), after("a"));
        assert_eq!(cut(3), Cut::AtTarget);
        // Two messages from the end, but three with the turns that they are in.
        assert_eq!(messages.last_turns(2), 1);
        assert_eq!(messages.last_turns(9), 0);
    }

    #[test]
    fn nothing_is_left_before_the_first_turn() {
        let messages = messages(&[("a", "1"), ("b", "1")]);
        assert_eq!(messages.cut(1, 0), Cut::After { retained: None });
    }

    #[test]
    fn a_message_counts_once_and_keeps_its_turn() {
        let mut messages = messages(&[("a", "1")]);
        assert!(!messages.add("a", None));
        assert!(!messages.add("", Some("2")));
        assert_eq!(messages.turn(0), Some("1"));
        assert_eq!(messages.names(), ["a"]);
    }
}
