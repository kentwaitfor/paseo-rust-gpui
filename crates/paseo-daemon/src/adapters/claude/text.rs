//! Puts Claude's messages together. Each block of a message arrives in pieces and then once more
//! as a whole.

use std::collections::{HashMap, HashSet};

use paseo_core::timeline::Item;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Answer,
    Thought,
}

struct Block {
    kind: Kind,
    text: String,
    /// How much of the text was passed on.
    shown: usize,
    /// Whether it arrived as a whole.
    whole: bool,
}

#[derive(Default)]
struct Message {
    /// In the order of their first piece.
    blocks: Vec<(Place, Block)>,
    /// The block that pieces without a place belong to.
    current: Option<Place>,
    unplaced: usize,
    /// The names of the whole blocks that were taken over.
    seen: HashSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Index(u64),
    Unplaced(usize),
}

#[derive(Default)]
pub struct Text {
    messages: HashMap<String, Message>,
    /// Messages that are over. Whatever still comes for them is a repetition.
    over: HashSet<String>,
    /// The message that the turn is at.
    active: Option<String>,
    unnamed: usize,
}

impl Text {
    /// Takes a piece of a message.
    pub fn piece(&mut self, event: &Value) -> Vec<Item> {
        let named = name(&event["message_id"]).or_else(|| name(&event["message"]["id"]));
        let index = event["index"].as_u64();
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => {
                let id = self.id(named);
                self.message(&id);
                vec![]
            }
            "content_block_start" => self.extend(named, index, &event["content_block"]),
            "content_block_delta" => self.extend(named, index, &event["delta"]),
            "content_block_stop" => {
                let id = named.or_else(|| self.active.clone());
                if let Some(message) = id.and_then(|id| self.messages.get_mut(&id)) {
                    message.current = None;
                }
                vec![]
            }
            "message_stop" => match named.or_else(|| self.active.clone()) {
                Some(id) => self.finish(&id),
                None => vec![],
            },
            _ => vec![],
        }
    }

    /// Takes one or more whole blocks.
    pub fn whole(&mut self, message: &Value) -> Vec<Item> {
        let named = name(&message["message_id"]).or_else(|| name(&message["message"]["id"]));
        let id = self.id(named.or_else(|| name(&message["uuid"])));
        if self.over.contains(&id) {
            return vec![];
        }
        let narration = message["narration_block_indexes"].as_array();
        let narrated = |index: usize| {
            let mut places = narration.into_iter().flatten().filter_map(Value::as_u64);
            places.any(|place| usize::try_from(place) == Ok(index))
        };
        let state = self.message(&id);
        if let Some(snapshot) = name(&message["uuid"])
            && !state.seen.insert(snapshot)
        {
            return vec![];
        }
        let content = &message["message"]["content"];
        let blocks: Vec<_> = match content.as_str() {
            Some(text) => vec![(Kind::Answer, text, false)],
            None => {
                let blocks = content.as_array().into_iter().flatten().enumerate();
                let read = |(index, block)| {
                    let (kind, text) = read(block)?;
                    Some((kind, text, kind == Kind::Thought && narrated(index)))
                };
                blocks.filter_map(read).collect()
            }
        };
        for (kind, text, narrated) in blocks.into_iter().filter(|(_, text, _)| !text.is_empty()) {
            state.settle(kind, text, narrated);
        }
        state.news(&id, false)
    }

    /// Ends the message that the turn was at.
    pub fn end_turn(&mut self) -> Vec<Item> {
        match self.active.clone() {
            Some(id) => self.finish(&id),
            None => vec![],
        }
    }

    fn extend(&mut self, named: Option<String>, index: Option<u64>, piece: &Value) -> Vec<Item> {
        let Some((kind, text)) = read(piece).filter(|(_, text)| !text.is_empty()) else {
            return vec![];
        };
        let id = self.id(named);
        let message = self.message(&id);
        let place = message.place(index, kind);
        message.current = Some(place);
        message.block(place, kind).text.push_str(text);
        message.news(&id, false)
    }

    /// The message's name, or the one that pieces without a name belong to.
    fn id(&mut self, named: Option<String>) -> String {
        if let Some(id) = named.or_else(|| self.active.clone()) {
            return id;
        }
        self.unnamed += 1;
        format!("synthetic-message-{}", self.unnamed)
    }

    fn message(&mut self, id: &str) -> &mut Message {
        self.active = Some(id.into());
        self.messages.entry(id.into()).or_default()
    }

    fn finish(&mut self, id: &str) -> Vec<Item> {
        if self.active.as_deref() == Some(id) {
            self.active = None;
        }
        let Some(mut message) = self.messages.remove(id) else {
            return vec![];
        };
        self.over.insert(id.into());
        message.news(id, true)
    }
}

impl Message {
    fn place(&mut self, index: Option<u64>, kind: Kind) -> Place {
        if let Some(index) = index {
            return Place::Index(index);
        }
        if let Some(current) = self.current
            && self
                .blocks
                .iter()
                .any(|(place, block)| *place == current && block.kind == kind)
        {
            return current;
        }
        self.unplaced += 1;
        Place::Unplaced(self.unplaced)
    }

    fn block(&mut self, place: Place, kind: Kind) -> &mut Block {
        let known = self.blocks.iter().position(|(known, _)| *known == place);
        let at = known.unwrap_or_else(|| {
            let block = Block {
                kind,
                text: String::new(),
                shown: 0,
                whole: false,
            };
            self.blocks.push((place, block));
            self.blocks.len() - 1
        });
        &mut self.blocks[at].1
    }

    /// Takes over a whole block. They come in order, so it belongs to the first block of its kind
    /// that is not whole yet.
    fn settle(&mut self, kind: Kind, text: &str, narrated: bool) {
        let mut blocks = self.blocks.iter();
        let known = blocks.find(|(_, block)| block.kind == kind && !block.whole);
        let place = match known {
            Some((place, _)) => *place,
            None => {
                self.unplaced += 1;
                Place::Unplaced(self.unplaced)
            }
        };
        if self.current == Some(place) {
            self.current = None;
        }
        let block = self.block(place, kind);
        block.whole = true;
        if narrated {
            block.kind = Kind::Answer;
        }
        // What was shown cannot be taken back.
        if block.shown == 0 || text.starts_with(&block.text) {
            block.text = text.into();
        }
    }

    /// What was not passed on yet. A thought waits until it is whole, because only then Claude
    /// says whether it is meant for the user.
    fn news(&mut self, id: &str, over: bool) -> Vec<Item> {
        let mut items = vec![];
        for (_, block) in &mut self.blocks {
            if block.kind == Kind::Thought && !block.whole && !over {
                continue;
            }
            let text = &block.text[block.shown..];
            if text.is_empty() || (block.kind == Kind::Answer && is_noise(text)) {
                continue;
            }
            let text = text.to_owned();
            block.shown = block.text.len();
            items.push(match block.kind {
                Kind::Thought => Item::Reasoning { text },
                Kind::Answer => Item::AssistantMessage {
                    text,
                    message_id: Some(id.into()),
                },
            });
        }
        items
    }
}

fn name(value: &Value) -> Option<String> {
    let name = value.as_str()?.trim();
    (!name.is_empty()).then(|| name.into())
}

fn read(block: &Value) -> Option<(Kind, &str)> {
    match block["type"].as_str()? {
        "text" | "text_delta" => Some((Kind::Answer, block["text"].as_str()?)),
        "thinking" | "thinking_delta" => Some((Kind::Thought, block["thinking"].as_str()?)),
        _ => None,
    }
}

/// Whether this stands in the place of a turn that somebody stopped.
pub fn is_interrupted(text: &str) -> bool {
    let inside = text.trim().strip_prefix("[Request interrupted by user");
    let inside = inside.and_then(|rest| rest.strip_suffix(']'));
    inside.is_some_and(|rest| !rest.contains(']'))
}

/// What Claude Code writes into a conversation for itself.
pub fn is_noise(text: &str) -> bool {
    let text = text.trim();
    let printed =
        text.starts_with("<local-command-stdout>") && text.ends_with("</local-command-stdout>");
    is_interrupted(text) || printed || text == "No response requested."
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn delta(index: u64, kind: &str, field: &str, text: &str) -> Value {
        json!({ "type": "content_block_delta", "index": index,
                "delta": { "type": kind, field: text } })
    }

    fn whole(uuid: &str, block: &Value) -> Value {
        json!({ "uuid": uuid, "message": { "id": "m", "content": [block] } })
    }

    fn answer(text: &str) -> Item {
        Item::AssistantMessage {
            text: text.into(),
            message_id: Some("m".into()),
        }
    }

    #[test]
    fn text_is_shown_at_once_and_only_once() {
        let mut text = Text::default();
        text.piece(&json!({ "type": "message_start", "message": { "id": "m" } }));
        assert_eq!(
            text.piece(&delta(0, "text_delta", "text", "Hel")),
            [answer("Hel")]
        );
        let block = json!({ "type": "text", "text": "Hello" });
        assert_eq!(text.whole(&whole("u1", &block)), [answer("lo")]);
        assert_eq!(text.whole(&whole("u1", &block)), []);
        assert_eq!(text.piece(&json!({ "type": "message_stop" })), []);
        assert_eq!(text.whole(&whole("u2", &block)), []);
    }

    #[test]
    fn a_thought_waits_until_it_is_whole() {
        let mut text = Text::default();
        text.piece(&json!({ "type": "message_start", "message": { "id": "m" } }));
        assert_eq!(
            text.piece(&delta(0, "thinking_delta", "thinking", "Hm")),
            []
        );
        let block = json!({ "type": "thinking", "thinking": "Hmm" });
        let mut said = whole("u1", &block);
        said["narration_block_indexes"] = json!([0]);
        assert_eq!(text.whole(&said), [answer("Hmm")]);
        text.piece(&delta(1, "thinking_delta", "thinking", "cut off"));
        let cut_off = Item::Reasoning {
            text: "cut off".into(),
        };
        assert_eq!(text.end_turn(), [cut_off]);
    }

    #[test]
    fn a_message_without_a_name_gets_one() {
        let mut text = Text::default();
        let message = json!({ "message": { "content": "Hi" } });
        let named = Item::AssistantMessage {
            text: "Hi".into(),
            message_id: Some("synthetic-message-1".into()),
        };
        assert_eq!(text.whole(&message), [named]);
    }

    #[test]
    fn claude_codes_own_marks_are_noise() {
        assert!(is_noise("[Request interrupted by user for tool use]"));
        assert!(is_noise(" No response requested. "));
        assert!(is_noise("<local-command-stdout>x</local-command-stdout>"));
        assert!(!is_noise("[Request interrupted by user] and more]"));
    }
}
