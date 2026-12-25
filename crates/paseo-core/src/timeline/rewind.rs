//! Going back to an earlier message. The provider changes its conversation first, and then ours
//! follows. If the daemon stops in between, the saved intent tells what was going on.

use serde::{Deserialize, Serialize};

use super::{Entry, History, Item, Outline, Shelf};

/// What the provider kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Cut {
    /// Everything before the message.
    AtTarget,
    /// Everything up to the turn of an even earlier message, or nothing.
    After {
        #[serde(rename = "retainedMessageId")]
        retained: Option<String>,
    },
}

/// The user wants to go back to a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Intent {
    pub id: String,
    pub message_id: String,
    pub target_seq: u64,
    /// `None` as long as nobody knows whether the provider did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
}

/// What the provider's own conversation says about an intent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The provider never went back.
    Unchanged,
    Applied(Cut),
    Unknown,
}

/// Messages next to each other that went to the provider as one.
struct Group<'a> {
    id: Option<&'a str>,
    /// The message after the group.
    next: Option<&'a Entry>,
    messages: Vec<&'a Entry>,
}

impl<S: Shelf> History<S> {
    /// The message with this id that the user can go back to.
    pub fn message(&self, id: &str) -> Result<Option<Entry>, S::Error> {
        let mut messages = self.messages()?.into_iter();
        Ok(messages.find(|entry| own_id(entry) == Some(id)))
    }

    /// Whether the message with this id went to a provider that the agent had before.
    pub fn is_from_before(&self, id: &str) -> Result<bool, S::Error> {
        let is_it = |entry: &Entry| own_id(entry) == Some(id);
        let messages = self.select(Outline::is_message)?;
        let start = self.segment_start();
        let (earlier, now) = messages.split_at(messages.partition_point(|m| m.seq_start <= start));
        Ok(!now.iter().any(is_it) && earlier.iter().any(is_it))
    }

    /// The row from which the conversation ends after this cut. `None` if the cut does not fit the
    /// conversation, or would keep the message.
    pub fn cut_from(&self, target_seq: u64, cut: &Cut) -> Result<Option<u64>, S::Error> {
        Ok(cut_from(&self.messages()?, target_seq, cut))
    }

    /// Finds out whether the provider went back, from the ids of all messages that it still has.
    pub fn judge(&self, intent: &Intent, provider: &[String]) -> Result<Verdict, S::Error> {
        Ok(judge(&self.messages()?, intent, provider))
    }
}

fn cut_from(messages: &[Entry], target_seq: u64, cut: &Cut) -> Option<u64> {
    let from = match cut {
        Cut::AtTarget => target_seq,
        Cut::After { retained: None } => messages.first()?.seq_start,
        Cut::After { retained } => {
            let groups = groups(messages.iter());
            let kept = groups
                .iter()
                .rev()
                .find(|group| group.id == retained.as_deref())?;
            kept.next?.seq_start
        }
    };
    (from <= target_seq).then_some(from)
}

fn judge(messages: &[Entry], intent: &Intent, provider: &[String]) -> Verdict {
    let known = messages.iter().filter(|entry| {
        !matches!(
            &entry.item,
            Item::UserMessage {
                client_message_id: Some(_),
                ..
            }
        ) || entry.provider_message_id.is_some()
    });
    let groups = groups(known);
    let mut ids = groups.iter().map(|group| group.id);
    // Without any message, the provider may only have failed to repeat them.
    let Some(last) = provider.last() else {
        return Verdict::Unknown;
    };
    if !provider.iter().all(|id| ids.next() == Some(Some(id))) {
        return Verdict::Unknown;
    }
    if provider.len() == groups.len() {
        return Verdict::Unchanged;
    }
    let target = groups.iter().position(|group| {
        let mut messages = group.messages.iter();
        messages.any(|entry| own_id(entry) == Some(&intent.message_id))
    });
    match target {
        Some(target) if provider.len() <= target => Verdict::Applied(Cut::After {
            retained: Some(last.clone()),
        }),
        _ => Verdict::Unknown,
    }
}

fn own_id(entry: &Entry) -> Option<&str> {
    match &entry.item {
        Item::UserMessage { message_id, .. } => message_id.as_deref(),
        _ => None,
    }
}

fn groups<'a>(messages: impl Iterator<Item = &'a Entry>) -> Vec<Group<'a>> {
    let mut groups: Vec<Group> = vec![];
    for entry in messages {
        let id = entry.provider_message_id.as_deref().or(own_id(entry));
        match groups.last_mut() {
            Some(last) if id.is_some() && last.id == id => last.messages.push(entry),
            last => {
                if let Some(last) = last {
                    last.next = Some(entry);
                }
                groups.push(Group {
                    id,
                    next: None,
                    messages: vec![entry],
                });
            }
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conversation() -> History {
        let mut history = History::new("e".into());
        for (index, provider) in ["A", "B", "B", "C"].into_iter().enumerate() {
            let id = format!("m{index}");
            let message = Item::UserMessage {
                text: id.clone(),
                message_id: Some(id.clone()),
                client_message_id: Some(id.clone()),
                images: vec![],
            };
            history.append("p", message, Some(&id), "now").unwrap();
            assert!(
                history
                    .name_message(&id, None, provider, &id)
                    .unwrap()
                    .is_some()
            );
            let answer = Item::Reasoning { text: "…".into() };
            history.append("p", answer, Some(&id), "now").unwrap();
        }
        history
    }

    fn after(retained: Option<&str>) -> Cut {
        let retained = retained.map(Into::into);
        Cut::After { retained }
    }

    #[test]
    fn a_cut_ends_the_conversation_at_the_message_or_earlier() {
        let history = conversation();
        let target = history.message("m3").unwrap().unwrap().seq_start;
        assert_eq!(target, 7);
        assert_eq!(history.cut_from(target, &Cut::AtTarget).unwrap(), Some(7));
        assert_eq!(
            history.cut_from(target, &after(Some("B"))).unwrap(),
            Some(7)
        );
        assert_eq!(
            history.cut_from(target, &after(Some("A"))).unwrap(),
            Some(3)
        );
        assert_eq!(history.cut_from(target, &after(None)).unwrap(), Some(1));
        assert_eq!(history.cut_from(target, &after(Some("C"))).unwrap(), None);
        assert_eq!(history.cut_from(3, &after(Some("B"))).unwrap(), None);
        assert_eq!(
            history.cut_from(target, &after(Some("other"))).unwrap(),
            None
        );
    }

    #[test]
    fn the_messages_of_the_provider_tell_what_it_did() {
        let history = conversation();
        let intent = Intent {
            id: "i".into(),
            message_id: "m2".into(),
            target_seq: 5,
            cut: None,
        };
        let judge = |ids: &[&str]| {
            let ids: Vec<_> = ids.iter().map(|id| (*id).to_owned()).collect();
            history.judge(&intent, &ids).unwrap()
        };
        assert_eq!(judge(&["A", "B", "C"]), Verdict::Unchanged);
        assert_eq!(judge(&["A"]), Verdict::Applied(after(Some("A"))));
        assert_eq!(judge(&["A", "B"]), Verdict::Unknown);
        assert_eq!(judge(&["B"]), Verdict::Unknown);
        assert_eq!(judge(&[]), Verdict::Unknown);
    }

    #[test]
    fn an_intent_has_the_form_that_paseo_saves() {
        let saved = r#"{"id":"i","messageId":"m","targetSeq":3,"cut":{"kind":"after","retainedMessageId":null}}"#;
        let intent: Intent = serde_json::from_str(saved).unwrap();
        assert_eq!(intent.cut, Some(after(None)));
        assert_eq!(serde_json::to_string(&intent).unwrap(), saved);
    }
}
