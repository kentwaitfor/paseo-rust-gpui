//! Questions of an agent, and the answers while the user makes them.

use paseo_protocol::{AgentPermissionResponse, AgentPermissionResponseAllow};
use serde_json::{Map, Value};

use crate::approval::deny;
use crate::json::trim;

/// At least one question.
#[derive(Debug, Clone, PartialEq)]
pub struct Questions {
    all: Vec<Question>,
    /// What the agent said. The answers go back in it.
    input: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    /// A word or two, for the row of all questions.
    pub header: String,
    pub choices: Vec<Choice>,
    pub takes_many: bool,
    /// The user can write an answer of their own.
    pub takes_text: bool,
    allows_nothing: bool,
    placeholder: Option<String>,
    dismiss: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub about: Option<String>,
    pub preview: Option<String>,
}

fn text(all: &Map<String, Value>, key: &str) -> Option<String> {
    all.get(key)?.as_str().map(String::from)
}

impl Question {
    fn read(value: &Value) -> Option<Self> {
        let all = value.as_object()?;
        let is = |key: &str| all.get(key) == Some(&Value::Bool(true));
        let choices = all.get("options")?.as_array()?.iter().map(Choice::read);
        let choices: Vec<_> = choices.collect::<Option<_>>()?;
        Some(Self {
            text: text(all, "question")?,
            header: text(all, "header")?,
            takes_many: is("multiSelect"),
            takes_text: choices.is_empty() || is("allowOther") || is("isOther"),
            allows_nothing: is("allowEmpty"),
            placeholder: text(all, "placeholder"),
            dismiss: text(all, "dismissLabel"),
            choices,
        })
    }

    #[must_use]
    pub fn placeholder(&self) -> &str {
        let usual = if self.choices.is_empty() {
            "Type your answer..."
        } else {
            "Other..."
        };
        self.placeholder.as_deref().unwrap_or(usual)
    }
}

impl Choice {
    fn read(value: &Value) -> Option<Self> {
        let all = value.as_object()?;
        let some = |key| text(all, key).filter(|text| !text.is_empty());
        Some(Self {
            label: text(all, "label")?,
            about: some("description"),
            preview: some("preview"),
        })
    }
}

impl Questions {
    /// `None` if one of them breaks the form, or if there are none.
    pub(crate) fn read(input: &Map<String, Value>) -> Option<Self> {
        let all = input.get("questions")?.as_array()?.iter();
        let all: Vec<_> = all.map(Question::read).collect::<Option<_>>()?;
        (!all.is_empty()).then(|| Self {
            all,
            input: input.clone(),
        })
    }

    #[must_use]
    pub fn all(&self) -> &[Question] {
        &self.all
    }

    #[must_use]
    pub fn dismiss_label(&self) -> &str {
        let mut own = self.all.iter().filter_map(|one| one.dismiss.as_deref());
        own.find(|label| !label.is_empty()).unwrap_or("Dismiss")
    }
}

/// What the user chose and wrote for one question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Given {
    /// In the order in which they were chosen.
    chosen: Vec<usize>,
    text: String,
}

/// The answers to all questions, of which one shows at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Answers {
    questions: Questions,
    given: Vec<Given>,
    at: usize,
}

impl Answers {
    #[must_use]
    pub fn new(questions: Questions) -> Self {
        Self {
            given: vec![Given::default(); questions.all.len()],
            questions,
            at: 0,
        }
    }

    #[must_use]
    pub fn questions(&self) -> &Questions {
        &self.questions
    }

    /// The number of the question that shows.
    #[must_use]
    pub fn at(&self) -> usize {
        self.at
    }

    #[must_use]
    pub fn question(&self) -> &Question {
        &self.questions.all[self.at]
    }

    #[must_use]
    pub fn is_chosen(&self, choice: usize) -> bool {
        self.given[self.at].chosen.contains(&choice)
    }

    /// What the user wrote for the question that shows.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.given[self.at].text
    }

    #[must_use]
    pub fn is_last(&self) -> bool {
        self.at + 1 == self.given.len()
    }

    pub fn go_to(&mut self, question: usize) {
        self.at = question.min(self.given.len() - 1);
    }

    /// Chooses it, or takes that back. Where only one answer counts, it replaces a text, and the
    /// field has to be emptied too.
    pub fn choose(&mut self, choice: usize) {
        let takes_many = self.question().takes_many;
        let given = &mut self.given[self.at];
        let had = given.chosen.contains(&choice);
        if takes_many {
            given.chosen.retain(|own| *own != choice);
        } else {
            given.chosen.clear();
            given.text.clear();
        }
        if !had {
            given.chosen.push(choice);
        }
    }

    /// Where only one answer counts, a text replaces what was chosen.
    pub fn write(&mut self, text: String) {
        let takes_many = self.question().takes_many;
        let given = &mut self.given[self.at];
        if !takes_many && !text.is_empty() {
            given.chosen.clear();
        }
        given.text = text;
    }

    #[must_use]
    pub fn is_answered(&self, question: usize) -> bool {
        let (asked, given) = (&self.questions.all[question], &self.given[question]);
        let has_text = asked.takes_text && !trim(&given.text).is_empty();
        !given.chosen.is_empty() || has_text || (asked.takes_text && asked.allows_nothing)
    }

    /// Whether the button at the end does something: it goes to the next question, or sends all.
    #[must_use]
    pub fn can_go_on(&self) -> bool {
        if self.is_last() {
            (0..self.given.len()).all(|at| self.is_answered(at))
        } else {
            self.is_answered(self.at)
        }
    }

    fn answers(&self) -> Map<String, Value> {
        let mut answers = Map::new();
        for (asked, given) in self.questions.all.iter().zip(&self.given) {
            let mut all: Vec<_> = given
                .chosen
                .iter()
                .map(|at| asked.choices[*at].label.as_str())
                .collect();
            let text = trim(&given.text);
            if asked.takes_text && !text.is_empty() {
                if !asked.takes_many {
                    all.clear();
                }
                all.push(text);
            } else if all.is_empty() && !(asked.allows_nothing && asked.choices.is_empty()) {
                continue;
            }
            // Headers can repeat, and the text of the question keeps the answers apart.
            let answer = Value::String(all.join(", "));
            answers.insert(asked.header.clone(), answer.clone());
            answers.insert(asked.text.clone(), answer);
        }
        answers
    }

    #[must_use]
    pub fn submit(&self) -> AgentPermissionResponse {
        let mut input = self.questions.input.clone();
        input.insert("answers".into(), Value::Object(self.answers()));
        AgentPermissionResponse::Allow(Box::new(AgentPermissionResponseAllow {
            behavior: Default::default(),
            selected_action_id: None,
            updated_input: Some(input.into_iter().collect()),
            updated_permissions: None,
        }))
    }

    /// Questions that need no answer count as answered then.
    #[must_use]
    pub fn dismiss(&self) -> AgentPermissionResponse {
        let mut all = self.questions.all.iter();
        if all.all(|one| one.allows_nothing && one.choices.is_empty()) {
            self.submit()
        } else {
            deny(None, "Dismissed by user")
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn open(questions: Value) -> Answers {
        let input = json!({ "questions": questions, "more": 1 });
        let input = serde_json::from_value(input).unwrap();
        Answers::new(Questions::read(&input).unwrap())
    }

    fn asked(header: &str, more: &Value) -> Value {
        let options = json!([{ "label": "A" }, { "label": "B", "description": "" }]);
        let question = format!("Which {header}?");
        let mut asked = json!({ "header": header, "question": question, "options": options });
        let more = more.as_object().unwrap().clone();
        asked.as_object_mut().unwrap().extend(more);
        asked
    }

    fn said(response: &AgentPermissionResponse) -> Value {
        serde_json::to_value(response).unwrap()
    }

    #[test]
    fn a_broken_question_breaks_all() {
        let read = |questions: Value| {
            let input = json!({ "questions": questions });
            Questions::read(&serde_json::from_value(input).unwrap())
        };
        assert_eq!(read(json!([])), None);
        assert_eq!(read(json!("no list")), None);
        let good = asked("one", &json!({}));
        assert!(read(json!([good])).is_some());
        let bad = asked("two", &json!({ "options": [{ "name": "A" }] }));
        assert_eq!(read(json!([good, bad])), None);
    }

    #[test]
    fn one_answer_replaces_the_other() {
        let mut answers = open(json!([asked("one", &json!({ "allowOther": true }))]));
        assert!(!answers.can_go_on());
        answers.choose(0);
        answers.choose(1);
        assert!(!answers.is_chosen(0) && answers.is_chosen(1));
        answers.write("mine".into());
        assert!(!answers.is_chosen(1));
        answers.choose(0);
        assert_eq!(answers.text(), "");
        answers.choose(0);
        assert!(!answers.is_chosen(0) && !answers.can_go_on());
        answers.write(" mine ".into());
        assert_eq!(
            said(&answers.submit())["updatedInput"]["answers"],
            json!({ "one": "mine", "Which one?": "mine" })
        );
    }

    #[test]
    fn several_answers_keep_the_order_of_the_choice() {
        let more = json!({ "multiSelect": true, "isOther": true });
        let mut answers = open(json!([asked("one", &more)]));
        answers.choose(1);
        answers.choose(0);
        answers.write("mine".into());
        let input = &said(&answers.submit())["updatedInput"];
        assert_eq!(input["answers"]["one"], "B, A, mine");
        assert_eq!(input["more"], 1);
    }

    #[test]
    fn all_have_to_be_answered_before_the_end() {
        let mut answers = open(json!([
            asked("one", &json!({})),
            asked("two", &json!({ "dismissLabel": "Not now" })),
        ]));
        assert_eq!(answers.questions().dismiss_label(), "Not now");
        answers.go_to(7);
        answers.choose(0);
        assert!(answers.is_last() && !answers.can_go_on());
        answers.go_to(0);
        assert!(!answers.can_go_on());
        answers.choose(0);
        assert!(answers.can_go_on());
        assert_eq!(
            said(&answers.dismiss()),
            json!({ "behavior": "deny", "message": "Dismissed by user" })
        );
    }

    #[test]
    fn what_needs_no_answer_is_never_refused() {
        let more = json!({ "options": [], "allowEmpty": true });
        let answers = open(json!([asked("one", &more)]));
        assert_eq!(answers.question().placeholder(), "Type your answer...");
        assert!(answers.can_go_on());
        let said = said(&answers.dismiss());
        assert_eq!(said["behavior"], "allow");
        assert_eq!(said["updatedInput"]["answers"]["one"], "");
    }
}
