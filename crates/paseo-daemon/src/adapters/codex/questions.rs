//! Questions that Codex asks without waiting for the answer. They stay until the user answers, also
//! after their turn and after a restart.

use std::collections::HashSet;

use indexmap::IndexMap;
use paseo_core::agents::{Answer, Request, RequestKind};
use paseo_core::timeline::{Item, ToolCall, ToolStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::ID;
use crate::providers::ProviderError;

/// Where the questions are in what is saved about a conversation.
pub const QUESTIONS: &str = "asyncQuestions";
/// Paseo's name for the tool, in the conversation and in the request.
const TOOL: &str = "request_user_input_async";

/// One message of Codex with questions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Asked {
    #[serde(rename = "type")]
    kind: Message,
    id: String,
    delivery: Delivery,
    questions: Vec<Question>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Message {
    #[serde(rename = "agentMessage")]
    Agent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Delivery {
    Async,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Question {
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<String>>,
}

/// How a message with questions was settled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Resolution {
    Dismissed(Dismissed),
    Answered(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dismissed {
    Dismissed,
}

impl Resolution {
    pub const NO: Self = Self::Dismissed(Dismissed::Dismissed);
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    item: Asked,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    resolution: Option<Resolution>,
}

/// All that Codex asked like this in a conversation, by the id of the request.
#[derive(Debug, Default)]
pub struct Questions(IndexMap<String, Record>);

impl Asked {
    fn read(item: &Value) -> Option<Self> {
        let mut asked = Self::deserialize(item).ok()?;
        for question in &mut asked.questions {
            question.title = question.title.trim().into();
        }
        asked.is_valid().then_some(asked)
    }

    fn is_valid(&self) -> bool {
        let is_question = |question: &Question| {
            let mut options = question.options.iter().flatten();
            !question.title.is_empty() && options.all(|option| !option.is_empty())
        };
        !self.id.is_empty() && !self.questions.is_empty() && self.questions.iter().all(is_question)
    }

    fn request_id(&self) -> String {
        format!("permission-{}", self.id)
    }
}

impl Record {
    fn request(&self) -> Request {
        let questions = self.item.questions.iter().enumerate();
        let questions = questions.map(|(index, question)| {
            let options = question.options.iter().flatten();
            let options: Vec<_> = options.map(|label| json!({ "label": label })).collect();
            json!({
                "id": index.to_string(),
                "header": format!("Question {}", index + 1),
                "question": question.title,
                "options": options,
                "isOther": true,
            })
        });
        let questions = Value::Array(questions.collect());
        Request {
            id: self.item.request_id(),
            provider: ID.into(),
            name: TOOL.into(),
            mcp: None,
            kind: RequestKind::Question,
            title: Some("Question".into()),
            description: None,
            input: Some(Map::from_iter([("questions".into(), questions)])),
            detail: None,
            suggestions: None,
            actions: None,
            metadata: None,
        }
    }

    fn row(&self) -> Item {
        let questions = self.item.questions.iter().enumerate();
        let parts = questions.map(|(index, question)| {
            let second = match &self.resolution {
                Some(Resolution::Answered(answers)) => {
                    answers.get(index).cloned().unwrap_or_default()
                }
                _ => question.options.clone().unwrap_or_default().join(", "),
            };
            match second.is_empty() {
                true => question.title.clone(),
                false => format!("{}\n{second}", question.title),
            }
        });
        let mut text = parts.collect::<Vec<_>>().join("\n\n");
        if let Some(Resolution::Dismissed(_)) = self.resolution {
            text.push_str("\n\nDismissed");
        }
        Item::from(ToolCall {
            call_id: self.item.id.clone(),
            agent_message: None,
            name: TOOL.into(),
            mcp: None,
            status: ToolStatus::Completed,
            error: None,
            detail: json!({ "type": "plain_text", "icon": "brain", "text": text }),
            metadata: None,
        })
    }

    /// Takes the user's answer apart. The text is what Codex is told, if the user did answer.
    fn resolve(&self, answer: &Answer) -> Result<(Resolution, Option<String>), ProviderError> {
        let Answer::Allow { updated_input, .. } = answer else {
            return Ok((Resolution::NO, None));
        };
        let given = updated_input
            .as_ref()
            .and_then(|input| input.get("answers"));
        let given = given.and_then(Value::as_object);
        let given = given.filter(|given| given.values().all(Value::is_string));
        let given = given.ok_or_else(|| ProviderError("The answers are missing".into()))?;
        let mut answers = vec![];
        let mut parts = vec![];
        for (index, question) in self.item.questions.iter().enumerate() {
            let name = format!("Question {}", index + 1);
            let answer = given.get(&index.to_string()).or_else(|| given.get(&name));
            let answer = answer.and_then(Value::as_str).unwrap_or_default().trim();
            if answer.is_empty() {
                return Err(ProviderError(format!("Answer {name} before submitting")));
            }
            parts.push(format!("{}\n{answer}", question.title));
            answers.push(answer.to_owned());
        }
        let text = format!("Answers to your questions:\n\n{}", parts.join("\n\n"));
        Ok((Resolution::Answered(answers), Some(text)))
    }
}

/// The row for a message of Codex that asks questions like this.
pub fn row(item: &Value) -> Option<Item> {
    let record = Record {
        item: Asked::read(item)?,
        resolution: None,
    };
    Some(record.row())
}

/// The message that a row is about, if it is about one with questions.
pub fn asked_in(row: &Item) -> Option<&str> {
    match row {
        Item::ToolCall(call) if call.name == TOOL => Some(&call.call_id),
        _ => None,
    }
}

impl Questions {
    /// What [`Self::saved`] gave.
    pub fn read(saved: Option<&Value>) -> Self {
        let records = saved.and_then(|saved| Vec::<Record>::deserialize(saved).ok());
        let records = records.filter(|all| all.iter().all(|record| record.item.is_valid()));
        let records = records.into_iter().flatten();
        Self(
            records
                .map(|record| (record.item.request_id(), record))
                .collect(),
        )
    }

    pub fn saved(&self) -> Value {
        json!(self.0.values().collect::<Vec<_>>())
    }

    /// The request for what Codex asks in this message, if it does and the user was not asked yet.
    pub fn receive(&mut self, item: &Value) -> Option<Request> {
        let item = Asked::read(item)?;
        let id = item.request_id();
        if self.0.contains_key(&id) {
            return None;
        }
        let record = Record {
            item,
            resolution: None,
        };
        let request = record.request();
        self.0.insert(id, record);
        Some(request)
    }

    fn open(&self) -> impl Iterator<Item = &Record> {
        let records = self.0.values();
        records.filter(|record| record.resolution.is_none())
    }

    /// What the user has not answered yet.
    pub fn waiting(&self) -> Vec<Request> {
        self.open().map(Record::request).collect()
    }

    /// See [`Record::resolve`]. `None` if nothing waits for this answer.
    pub fn resolve(
        &self,
        request: &str,
        answer: &Answer,
    ) -> Option<Result<(Resolution, Option<String>), ProviderError>> {
        let record = self.0.get(request)?;
        let is_open = record.resolution.is_none();
        is_open.then(|| record.resolve(answer))
    }

    /// The new row for a request that is settled now.
    pub fn settle(&mut self, request: &str, resolution: Resolution) -> Option<Item> {
        let record = self.0.get_mut(request)?;
        record.resolution = Some(resolution);
        Some(record.row())
    }

    /// Forgets all but these messages. Gives the requests that waited for an answer.
    pub fn retain(&mut self, messages: &HashSet<&str>) -> Vec<String> {
        let mut gone = vec![];
        self.0.retain(|request, record| {
            let stays = messages.contains(&*record.item.id);
            if !stays && record.resolution.is_none() {
                gone.push(request.clone());
            }
            stays
        });
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> Value {
        json!({
            "type": "agentMessage",
            "id": "m",
            "text": "",
            "delivery": "async",
            "questions": [{ "title": " Which? ", "options": ["a", "b"] }, { "title": "Why?" }],
        })
    }

    fn answers(answers: Value) -> Answer {
        Answer::Allow {
            selected_action_id: None,
            updated_input: Some(Map::from_iter([("answers".into(), answers)])),
            updated_permissions: None,
        }
    }

    #[test]
    fn a_question_is_asked_once_and_outlives_the_daemon() {
        let mut questions = Questions::default();
        let request = questions.receive(&message()).unwrap();
        assert_eq!(request.id, "permission-m");
        assert!(questions.receive(&message()).is_none());

        let saved = questions.saved();
        let mut again = Questions::read(Some(&saved));
        assert_eq!(again.waiting(), [request]);
        let answer = answers(json!({ "0": " a ", "Question 2": "so" }));
        let (resolution, text) = again.resolve("permission-m", &answer).unwrap().unwrap();
        assert_eq!(
            text.unwrap(),
            "Answers to your questions:\n\nWhich?\na\n\nWhy?\nso"
        );
        again.settle("permission-m", resolution);
        assert_eq!(again.saved()[0]["resolution"], json!(["a", "so"]));
        let again = Questions::read(Some(&again.saved()));
        assert!(again.waiting().is_empty());
        assert!(again.resolve("permission-m", &answer).is_none());
    }

    #[test]
    fn every_question_needs_an_answer_unless_all_are_dismissed() {
        let mut questions = Questions::default();
        questions.receive(&message());
        for wrong in [
            json!({ "0": "a" }),
            json!({ "0": "a", "1": " " }),
            json!({ "0": "a", "1": 1 }),
        ] {
            let resolved = questions.resolve("permission-m", &answers(wrong));
            assert!(resolved.unwrap().is_err());
        }
        let no = Answer::too_late("no");
        let (resolution, text) = questions.resolve("permission-m", &no).unwrap().unwrap();
        assert_eq!(text, None);
        assert_eq!(json!(resolution), "dismissed");
    }

    #[test]
    fn other_messages_are_no_questions() {
        for (name, value) in [
            ("delivery", json!("sync")),
            ("questions", json!([])),
            ("questions", json!([{ "title": " " }])),
            ("questions", json!([{ "title": "a", "options": [""] }])),
            ("id", json!("")),
            ("type", json!("plan")),
        ] {
            let mut item = message();
            item[name] = value;
            assert!(row(&item).is_none(), "{item}");
        }
    }

    #[test]
    fn going_back_forgets_later_questions() {
        let mut questions = Questions::default();
        questions.receive(&message());
        let mut second = message();
        second["id"] = "n".into();
        questions.receive(&second);
        assert_eq!(questions.retain(&HashSet::from(["m"])), ["permission-n"]);
        assert_eq!(questions.waiting().len(), 1);
    }
}
