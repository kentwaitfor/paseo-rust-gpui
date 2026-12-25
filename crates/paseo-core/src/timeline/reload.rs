//! What a provider's own copy of a conversation adds to ours. The user may have gone on with the
//! conversation outside Paseo.

use super::{Entry, History, Item, Outline, Shelf};

/// What to do with the provider's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difference {
    /// It holds no message that ours lacks.
    None,
    /// Its items from this one on belong at the end of ours.
    More(usize),
    /// They are not the same conversation any more, and why.
    Diverged(&'static str),
}

#[derive(PartialEq)]
struct Prompt<'a> {
    name: Option<&'a str>,
    text: &'a str,
}

struct Theirs<'a> {
    prompt: Prompt<'a>,
    sent_as: Option<&'a str>,
    /// Its place among the items.
    start: usize,
}

impl<S: Shelf> History<S> {
    /// Compares the user's messages, because the provider may tell the rest of a turn in another
    /// way than when it ran.
    pub fn compare<'a>(
        &self,
        items: impl IntoIterator<Item = &'a Item>,
    ) -> Result<Difference, S::Error> {
        Ok(compare(&self.select(Outline::is_message)?, items))
    }
}

fn compare<'a>(messages: &[Entry], items: impl IntoIterator<Item = &'a Item>) -> Difference {
    let (ours, last_is_undelivered) = delivered(messages);
    let theirs = prompts(items);
    let nameless = |prompt: &Prompt| prompt.name.is_none();
    if ours.iter().any(nameless) || theirs.iter().any(|one| nameless(&one.prompt)) {
        return Difference::Diverged("a message has no name from the provider");
    }
    if ours.len() > theirs.len() {
        return Difference::Diverged("the provider lacks messages");
    }
    // Messages that went together share a name.
    let twice = |pair: &[Theirs]| {
        pair[0].prompt.name == pair[1].prompt.name && pair[0].sent_as == pair[1].sent_as
    };
    if theirs.windows(2).any(twice) {
        return Difference::Diverged("the provider has two messages with one name");
    }
    if ours
        .iter()
        .zip(&theirs)
        .any(|(own, one)| *own != one.prompt)
    {
        return Difference::Diverged("the provider has other messages");
    }
    match theirs.get(ours.len()) {
        None => Difference::None,
        Some(_) if last_is_undelivered => {
            Difference::Diverged("the provider never got the last message")
        }
        Some(next) => Difference::More(next.start),
    }
}

/// The messages that the provider has, and whether it lacks the last one.
fn delivered(messages: &[Entry]) -> (Vec<Prompt<'_>>, bool) {
    let (mut prompts, mut last_is_undelivered) = (vec![], false);
    for entry in messages {
        let Item::UserMessage {
            text,
            message_id,
            client_message_id,
            ..
        } = &entry.item
        else {
            continue;
        };
        let name = entry.provider_message_id.as_deref();
        last_is_undelivered = client_message_id.is_some() && name.is_none();
        if !last_is_undelivered {
            prompts.push(Prompt {
                name: name.or(message_id.as_deref()),
                text: entry.provider_prompt_text.as_deref().unwrap_or(text),
            });
        }
    }
    (prompts, last_is_undelivered)
}

fn prompts<'a>(items: impl IntoIterator<Item = &'a Item>) -> Vec<Theirs<'a>> {
    let mut prompts: Vec<Theirs> = vec![];
    for (start, item) in items.into_iter().enumerate() {
        let Item::UserMessage {
            text,
            message_id,
            client_message_id,
            ..
        } = item
        else {
            continue;
        };
        let next = Theirs {
            prompt: Prompt {
                name: message_id.as_deref(),
                text,
            },
            sent_as: client_message_id.as_deref(),
            start,
        };
        // Some providers tell a message twice.
        let again = prompts.last().is_some_and(|last| {
            next.prompt.name.is_some()
                && (&last.prompt, last.sent_as) == (&next.prompt, next.sent_as)
        });
        if !again {
            prompts.push(next);
        }
    }
    prompts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(name: Option<&str>, text: &str, sent_as: Option<&str>) -> Item {
        Item::UserMessage {
            text: text.into(),
            message_id: name.map(Into::into),
            client_message_id: sent_as.map(Into::into),
            images: vec![],
        }
    }

    fn answer() -> Item {
        Item::Reasoning { text: "…".into() }
    }

    /// Two messages from Paseo that the provider calls A and B.
    fn ours() -> History {
        let mut history = History::new("e".into());
        for (id, name, text) in [("a", "A", "first"), ("b", "B", "second, with a file")] {
            let item = message(Some(id), text.split(',').next().unwrap(), Some(id));
            history.append("p", item, Some(id), "now").unwrap();
            assert!(
                history
                    .name_message(id, None, name, text)
                    .unwrap()
                    .is_some()
            );
            history.append("p", answer(), Some(id), "now").unwrap();
        }
        history
    }

    fn theirs() -> Vec<Item> {
        vec![
            message(Some("A"), "first", None),
            message(Some("A"), "first", None),
            message(Some("B"), "second, with a file", None),
            answer(),
        ]
    }

    #[test]
    fn messages_from_elsewhere_come_after_ours() {
        let (ours, mut theirs) = (ours(), theirs());
        assert_eq!(ours.compare(&theirs).unwrap(), Difference::None);
        theirs.extend([message(Some("C"), "third", None), answer()]);
        assert_eq!(ours.compare(&theirs).unwrap(), Difference::More(4));
        assert_eq!(
            History::new("e".into()).compare(&[]).unwrap(),
            Difference::None
        );
    }

    #[test]
    fn another_conversation_changes_nothing() {
        let diverged = |ours: &History, theirs: &[Item]| {
            let difference = ours.compare(theirs).unwrap();
            assert!(
                matches!(difference, Difference::Diverged(_)),
                "{difference:?}"
            );
        };
        let ours = ours();
        diverged(&ours, &theirs()[..2]);
        for other in [
            message(Some("X"), "second, with a file", None),
            message(Some("B"), "second", None),
            message(None, "second, with a file", None),
        ] {
            let mut theirs = theirs();
            theirs[2] = other;
            diverged(&ours, &theirs);
        }
        let mut theirs = theirs();
        theirs.push(message(Some("B"), "another one", None));
        diverged(&ours, &theirs);
    }

    #[test]
    fn a_message_that_never_arrived_only_matters_at_the_end() {
        let (mut ours, mut theirs) = (ours(), theirs());
        ours.append("p", message(Some("c"), "lost", Some("c")), Some("c"), "now")
            .unwrap();
        assert_eq!(ours.compare(&theirs).unwrap(), Difference::None);
        theirs.push(message(Some("D"), "elsewhere", None));
        assert!(matches!(
            ours.compare(&theirs).unwrap(),
            Difference::Diverged(_)
        ));

        ours.append(
            "p",
            message(Some("d"), "elsewhere", Some("d")),
            Some("d"),
            "now",
        )
        .unwrap();
        assert!(
            ours.name_message("d", None, "D", "elsewhere")
                .unwrap()
                .is_some()
        );
        assert_eq!(ours.compare(&theirs).unwrap(), Difference::None);
    }

    #[test]
    fn messages_that_went_together_share_a_name() {
        let together = [
            message(Some("A"), "one", Some("a")),
            message(Some("A"), "two", Some("b")),
        ];
        let mut ours = History::new("e".into());
        for (id, text) in [("a", "one"), ("b", "two")] {
            ours.append("p", message(Some(id), text, Some(id)), Some("t"), "now")
                .unwrap();
            assert!(ours.name_message(id, None, "A", text).unwrap().is_some());
        }
        assert_eq!(ours.compare(&together).unwrap(), Difference::None);
        assert_eq!(
            History::new("e".into()).compare(&together).unwrap(),
            Difference::More(0)
        );
    }
}
