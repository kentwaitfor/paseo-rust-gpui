//! Turns OpenCode's messages, and the words that arrive meanwhile, into rows of a conversation.
//! Both say the same, and either can be ahead of the other, so this remembers what was shown.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use indexmap::IndexMap;
use paseo_core::timeline::Item;
use serde_json::json;

use super::bridge::Tools;
use super::details;
use super::history::is_settled;
use super::wire::{Assistant, Kind, Message, Part, Progress, ToolUse};

/// The user's own name for a message, in what Paseo adds to it.
pub const CLIENT_ID: &str = "paseoClientMessageId";
/// The form that the answer to a message must have. Paseo's plugin gives the model a tool for it,
/// which checks the answer and keeps it with the call.
pub const FORM: &str = "paseoOutputSchema";
const FORM_TOOL: &str = "paseo_structured_output";
const FORMED: &str = "paseoStructuredOutput";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Voice {
    Text,
    Reasoning,
}

/// A piece of an answer. OpenCode counts texts and thoughts apart from each other.
#[derive(Debug, Clone, Copy)]
pub struct Place<'a> {
    pub message: &'a str,
    pub voice: Voice,
    pub number: usize,
}

/// Something new to show.
#[derive(Debug, PartialEq)]
pub enum Step {
    Row(Item),
    /// A picture comes after its tool call.
    Picture(Picture),
}

#[derive(Debug, PartialEq)]
pub struct Picture {
    pub uri: String,
    pub mime: String,
    pub call: String,
    pub index: usize,
}

#[derive(Default)]
pub struct Timeline {
    /// Answers that can still change.
    answers: IndexMap<String, Shown>,
    settled: HashSet<String>,
    /// The user's messages.
    users: HashMap<String, Asked>,
    /// The newest of them.
    last_user: String,
    /// Whether it is over.
    compactions: HashMap<String, bool>,
    /// The tools that the daemon brought.
    tools: Option<Arc<Tools>>,
}

/// What a message of the user asks for.
#[derive(Debug, Default)]
struct Asked {
    /// The answer must have a form, so what is said besides it does not count.
    form: bool,
    /// An answer in this form is there.
    formed: bool,
}

/// What was shown of an answer.
#[derive(Debug, Default)]
struct Shown {
    said: HashMap<(Voice, usize), String>,
    /// Pieces that arrive in parts, if their beginning arrived too.
    heard: IndexMap<(Voice, usize), String>,
    /// Whether it was among the messages, and not only heard.
    read: bool,
    tools: HashMap<usize, ToolUse>,
    pictures: HashSet<(usize, usize)>,
}

impl Timeline {
    pub fn with(tools: Arc<Tools>) -> Self {
        Self {
            tools: Some(tools),
            ..Self::default()
        }
    }

    /// The connection is a new one. The rest of what was being said only comes with the messages.
    pub fn stop_hearing(&mut self) {
        for answer in self.answers.values_mut() {
            answer.heard.clear();
        }
    }

    pub fn begins(&mut self, place: Place) {
        if !self.settled.contains(place.message) {
            let answer = self.answers.entry(place.message.into()).or_default();
            let heard = &mut answer.heard;
            heard.insert((place.voice, place.number), String::new());
        }
    }

    pub fn hears(&mut self, place: Place, words: &str) -> Option<Item> {
        let answer = self.answers.get_mut(place.message)?;
        let heard = answer.heard.get_mut(&(place.voice, place.number))?;
        heard.push_str(words);
        let text = heard.clone();
        answer.say(place, &text)
    }

    /// Whether the words that arrive for this piece can be shown at once.
    pub fn follows(&self, place: Place) -> bool {
        let answer = self.answers.get(place.message);
        answer.is_some_and(|answer| {
            answer.read && answer.heard.contains_key(&(place.voice, place.number))
        })
    }

    /// Keeps words for [`Self::catch_up`].
    pub fn holds(&mut self, place: Place, words: &str) {
        let answer = self.answers.get_mut(place.message);
        let heard = answer.and_then(|answer| answer.heard.get_mut(&(place.voice, place.number)));
        if let Some(heard) = heard {
            heard.push_str(words);
        }
    }

    /// The rows for words that were kept, as far as their answers were read meanwhile.
    pub fn catch_up(&mut self) -> Vec<Item> {
        let mut rows = vec![];
        for (message, answer) in self.answers.iter_mut().filter(|(_, answer)| answer.read) {
            for ((voice, number), text) in answer.heard.clone() {
                let place = Place {
                    message,
                    voice,
                    number,
                };
                rows.extend(answer.say(place, &text));
            }
        }
        rows
    }

    /// Whether an answer that was read can still change.
    pub fn is_open(&self) -> bool {
        self.answers.values().any(|answer| answer.read)
    }

    /// Whether the newest message of the user has an answer in the form that it asked for.
    pub fn has_formed(&self) -> bool {
        let asked = self.users.get(&self.last_user);
        asked.is_some_and(|asked| asked.formed)
    }

    /// The rows for what is new in these messages.
    pub fn read(&mut self, messages: &[Message]) -> Vec<Step> {
        let mut steps = vec![];
        for message in messages {
            self.read_one(message, &mut steps);
        }
        steps
    }

    pub fn read_one(&mut self, message: &Message, steps: &mut Vec<Step>) {
        match &message.kind {
            Kind::User { text, metadata } => {
                self.last_user.clone_from(&message.id);
                if !self.users.contains_key(&message.id) {
                    let asked = Asked {
                        form: metadata.contains_key(FORM),
                        formed: false,
                    };
                    self.users.insert(message.id.clone(), asked);
                    let client = metadata.get(CLIENT_ID).and_then(|id| id.as_str());
                    steps.push(Step::Row(Item::UserMessage {
                        text: text.clone(),
                        message_id: Some(message.id.clone()),
                        client_message_id: client.map(str::to_owned),
                        images: vec![],
                    }));
                }
            }
            Kind::Assistant(answer) if !self.settled.contains(&message.id) => {
                let shown = self.answers.entry(message.id.clone()).or_default();
                shown.read = true;
                let mut nothing = Asked::default();
                let asked = self.users.get_mut(&self.last_user);
                let asked = asked.unwrap_or(&mut nothing);
                shown.read(&message.id, answer, self.tools.as_deref(), asked, steps);
                if is_settled(message) {
                    self.answers.shift_remove(&message.id);
                    self.settled.insert(message.id.clone());
                }
            }
            Kind::Compaction { status } => {
                let over = status != "running";
                if self.compactions.insert(message.id.clone(), over) != Some(over) {
                    let status = if over { "completed" } else { "loading" };
                    let row = json!({ "type": "compaction", "status": status });
                    let row = row.as_object().cloned().unwrap_or_default();
                    steps.push(Step::Row(Item::Other(row)));
                }
            }
            _ => {}
        }
    }
}

impl Shown {
    fn read(
        &mut self,
        message: &str,
        answer: &Assistant,
        tools: Option<&Tools>,
        asked: &mut Asked,
        steps: &mut Vec<Step>,
    ) {
        let (mut texts, mut thoughts) = (0, 0);
        for (at, part) in answer.content.iter().enumerate() {
            let (voice, count, text) = match part {
                Part::Text { text } => (Voice::Text, &mut texts, text),
                Part::Reasoning { text } => (Voice::Reasoning, &mut thoughts, text),
                Part::Tool(tool) if tool.name == FORM_TOOL => {
                    let kept = tool.state.metadata.as_ref();
                    let answer = kept.and_then(|kept| kept.get(FORMED));
                    let is_over = tool.state.status == Progress::Completed;
                    if let Some(answer) = answer
                        && is_over
                        && !std::mem::replace(&mut asked.formed, true)
                        && asked.form
                    {
                        steps.push(Step::Row(Item::AssistantMessage {
                            text: answer.to_string(),
                            message_id: Some(message.into()),
                        }));
                    }
                    continue;
                }
                Part::Tool(tool) => {
                    self.read_tool(at, tool, tools, steps);
                    continue;
                }
                Part::Other => continue,
            };
            let number = *count;
            *count += 1;
            if asked.form && voice == Voice::Text {
                continue;
            }
            let place = Place {
                message,
                voice,
                number,
            };
            steps.extend(self.say(place, text).map(Step::Row));
        }
    }

    /// Shows what is new in `text`, which is the whole piece so far.
    fn say(&mut self, place: Place, text: &str) -> Option<Item> {
        let Place {
            message,
            voice,
            number,
        } = place;
        let said = self.said.get(&(voice, number)).map_or("", String::as_str);
        // The words that arrive can be ahead of the messages.
        if text.len() <= said.len() {
            return None;
        }
        let Some(new) = text.strip_prefix(said) else {
            tracing::warn!(message, "OpenCode changed something that it had said");
            return None;
        };
        let begins = said.is_empty();
        let item = match voice {
            Voice::Reasoning => Item::Reasoning { text: new.into() },
            Voice::Text => {
                // The pieces of a message are shown as one text.
                let apart = begins && (0..number).any(|at| self.said.contains_key(&(voice, at)));
                let gap = if apart { "\n\n" } else { "" };
                Item::AssistantMessage {
                    text: format!("{gap}{new}"),
                    message_id: Some(message.into()),
                }
            }
        };
        self.said.insert((voice, number), text.into());
        Some(item)
    }

    fn read_tool(
        &mut self,
        at: usize,
        tool: &ToolUse,
        tools: Option<&Tools>,
        steps: &mut Vec<Step>,
    ) {
        if self.tools.get(&at) == Some(tool) {
            return;
        }
        self.tools.insert(at, tool.clone());
        let result = details::Result::of(tool);
        let call = details::shown(tool, &result, tools);
        steps.extend(call.map(|call| Step::Row(call.into())));
        for (index, (uri, mime)) in result.pictures.iter().enumerate() {
            if self.pictures.insert((at, index)) {
                steps.push(Step::Picture(Picture {
                    uri: (*uri).into(),
                    mime: (*mime).into(),
                    call: tool.id.clone(),
                    index,
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn answer(content: Value, completed: Option<u64>) -> Vec<Message> {
        let message = json!([{
            "id": "a", "type": "assistant", "content": content,
            "time": { "created": 1, "completed": completed },
        }]);
        serde_json::from_value(message).unwrap()
    }

    fn text(number: usize) -> Place<'static> {
        Place {
            message: "a",
            voice: Voice::Text,
            number,
        }
    }

    fn says(text: &str) -> Item {
        Item::AssistantMessage {
            text: text.into(),
            message_id: Some("a".into()),
        }
    }

    #[test]
    fn words_and_messages_never_say_something_twice() {
        let mut timeline = Timeline::default();
        assert_eq!(timeline.hears(text(0), "lost"), None);
        timeline.begins(text(0));
        assert_eq!(timeline.hears(text(0), "He"), Some(says("He")));
        // The message is ahead of the words.
        let now = answer(json!([{ "type": "text", "text": "Hello" }]), None);
        assert_eq!(timeline.read(&now), [Step::Row(says("llo"))]);
        assert_eq!(timeline.hears(text(0), "ll"), None);
        assert_eq!(timeline.hears(text(0), "o you"), Some(says(" you")));
        // And now behind them.
        assert_eq!(timeline.read(&now), []);
        let changed = answer(json!([{ "type": "text", "text": "Something else" }]), None);
        assert_eq!(timeline.read(&changed), []);
    }

    #[test]
    fn after_a_new_connection_only_the_messages_tell_the_rest() {
        let mut timeline = Timeline::default();
        timeline.begins(text(0));
        timeline.hears(text(0), "He");
        timeline.stop_hearing();
        assert_eq!(timeline.hears(text(0), "o"), None);
        let now = answer(json!([{ "type": "text", "text": "Hello" }]), Some(2));
        assert_eq!(timeline.read(&now), [Step::Row(says("llo"))]);
        timeline.begins(text(0));
        assert_eq!(timeline.hears(text(0), "Hello again"), None);
        assert_eq!(timeline.read(&now), []);
    }

    #[test]
    fn texts_and_thoughts_are_counted_apart() {
        let mut timeline = Timeline::default();
        let content = json!([
            { "type": "reasoning", "text": "Hm" },
            { "type": "text", "text": "One" },
            { "type": "text", "text": "Two" },
        ]);
        let thought = Item::Reasoning { text: "Hm".into() };
        let rows = [thought, says("One"), says("\n\nTwo")].map(Step::Row);
        assert_eq!(timeline.read(&answer(content, None)), rows);
        timeline.begins(text(2));
        assert_eq!(timeline.hears(text(2), "3"), Some(says("\n\n3")));
        assert_eq!(timeline.hears(text(2), "4"), Some(says("4")));
    }

    #[test]
    fn a_tool_is_shown_when_it_changes_and_its_pictures_follow_once() {
        let tool = |status: &str, title: &str| {
            json!([{ "type": "tool", "id": "c", "name": "read", "state": {
                "status": status, "input": { "path": "a.png" }, "metadata": { "title": title },
                "content": [{ "type": "file", "uri": "data:image/png;base64,AA", "mime": "image/png" }],
            } }])
        };
        let mut timeline = Timeline::default();
        let first = timeline.read(&answer(tool("running", "x"), None));
        assert!(
            matches!(&first[..], [Step::Row(Item::ToolCall(call)), Step::Picture(picture)]
            if call.call_id == "c" && picture.index == 0 && picture.mime == "image/png")
        );
        assert_eq!(timeline.read(&answer(tool("running", "x"), None)), []);
        let last = timeline.read(&answer(tool("completed", "y"), Some(2)));
        assert!(matches!(&last[..], [Step::Row(Item::ToolCall(_))]));
        assert_eq!(timeline.read(&answer(tool("completed", "z"), Some(2))), []);
    }

    #[test]
    fn an_answer_in_a_form_replaces_what_is_said_and_is_shown_once() {
        let tool = |status: &str| {
            json!({ "type": "tool", "id": "c", "name": FORM_TOOL, "state": {
                "status": status, "input": {}, "metadata": { FORMED: { "name": "x" } },
            } })
        };
        let says_it = |status: &str| {
            answer(
                json!([{ "type": "text", "text": "Hm" }, tool(status)]),
                None,
            )
        };
        let user = json!([{ "id": "u", "type": "user", "metadata": { FORM: true } }]);
        let user: Vec<Message> = serde_json::from_value(user).unwrap();
        let mut timeline = Timeline::default();
        timeline.read(&user);
        assert_eq!(timeline.read(&says_it("running")), []);
        assert!(!timeline.has_formed());
        let rows = timeline.read(&says_it("completed"));
        assert_eq!(rows, [Step::Row(says("{\"name\":\"x\"}"))]);
        assert!(timeline.has_formed());
        assert_eq!(timeline.read(&says_it("completed")), []);
    }

    #[test]
    fn the_users_messages_and_compactions_are_rows_too() {
        let messages: Vec<Message> = serde_json::from_value(json!([
            { "id": "u", "type": "user", "text": "Hi", "metadata": { CLIENT_ID: "mine" } },
            { "id": "k", "type": "compaction", "status": "running" },
            { "id": "k", "type": "compaction", "status": "completed" },
            { "id": "k", "type": "compaction", "status": "completed" },
            { "id": "i", "type": "idle", "outcome": "succeeded" },
        ]))
        .unwrap();
        let mut timeline = Timeline::default();
        let rows = timeline.read(&messages);
        assert!(
            matches!(&rows[0], Step::Row(Item::UserMessage { text, message_id, client_message_id, .. })
            if text == "Hi" && message_id.as_deref() == Some("u") && client_message_id.as_deref() == Some("mine"))
        );
        let statuses = rows[1..].iter().map(|step| match step {
            Step::Row(Item::Other(row)) => row["status"].as_str().unwrap(),
            _ => panic!("not a compaction"),
        });
        assert_eq!(statuses.collect::<Vec<_>>(), ["loading", "completed"]);
        assert_eq!(timeline.read(&messages[..1]), []);
    }
}
