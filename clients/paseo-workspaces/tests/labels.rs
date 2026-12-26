//! Goes through random stories of labels, which has to give the same as the original app.
//!
//! `clients/compare/record-labels.mjs` made them.

use paseo_client::labels::Labels;
use paseo_protocol::{WorkspaceLabelListResponsePayload, WorkspaceLabelUpdatePayload};
use paseo_workspaces::{Access, Assignment, Catalog, Choice, Choosing, Label, NewLabel};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    steps: Vec<Stepped>,
}

#[derive(Deserialize)]
struct Stepped {
    step: Vec<Value>,
    /// Whether a change came in its turn, or what the daemon was asked for or answered.
    result: Value,
    shown: Value,
}

/// What the daemon has, and a menu for the labels of one workspace.
struct Menu {
    labels: Labels,
    access: Access,
    assigned: Vec<String>,
    choosing: Choosing,
    /// What the daemon has not answered yet.
    asked: Vec<Assignment>,
}

impl Default for Menu {
    fn default() -> Self {
        Self {
            labels: Labels::default(),
            access: Access::Online { has_failed: false },
            assigned: vec![],
            choosing: Choosing::default(),
            asked: vec![],
        }
    }
}

impl Menu {
    fn catalog(&self) -> Catalog {
        Catalog::new(self.labels.all(), self.access)
    }

    fn choices(&self) -> Vec<Choice> {
        let catalog = self.catalog();
        let assigned = catalog.named(&self.assigned);
        self.choosing.choices(&catalog, &assigned)
    }

    fn step(&mut self, step: &[Value]) -> Value {
        let value = step[1].clone();
        match step[0].as_str().unwrap() {
            "list" => {
                let said: WorkspaceLabelListResponsePayload = read(value);
                self.labels.take(&said);
            }
            "update" => {
                let said: WorkspaceLabelUpdatePayload = read(value);
                return json!(self.labels.hear(&said));
            }
            "assigned" => self.assigned = read(value),
            "status" => {
                self.access = match value.as_str().unwrap() {
                    "online" => Access::Online { has_failed: false },
                    "offline" => Access::Offline,
                    _ => Access::Unsupported,
                }
            }
            "toggle" => {
                let mut choices = self.choices().into_iter();
                let choice = choices.find(|own| own.label.name.as_str() == value);
                let asked = self.choosing.toggle(&choice.unwrap());
                self.asked.extend(asked.clone());
                return asked.map_or(Value::Null, |asked| input(&asked));
            }
            "answer" => {
                let at = value.as_u64().unwrap();
                let asked = self.asked.remove(usize::try_from(at).unwrap());
                let why = step[2].as_str().map(str::to_owned);
                self.choosing.settle(&asked.label, why.map_or(Ok(()), Err));
                return input(&asked);
            }
            other => panic!("{other} is not known"),
        }
        Value::Null
    }

    fn shown(&self) -> Value {
        let choices = self.choices();
        let row = |choice: &Choice| {
            let mut row = written(&choice.label);
            row["assigned"] = choice.is_assigned.into();
            row
        };
        let last = self.labels.question().sync;
        let named = self.catalog().named(&self.assigned);
        json!({
            "labels": self.labels.all(),
            "cursor": last,
            "named": named.iter().map(written).collect::<Vec<_>>(),
            "choices": choices.iter().map(row).collect::<Vec<_>>(),
            "error": self.choosing.problem(),
        })
    }
}

fn read<T: serde::de::DeserializeOwned>(said: Value) -> T {
    serde_json::from_value(said).unwrap()
}

fn written(label: &Label) -> Value {
    json!(paseo_protocol::WorkspaceLabelDefinition::from(label))
}

fn input(asked: &Assignment) -> Value {
    json!({ "label": written(&asked.label), "assigned": asked.is_assigned })
}

#[test]
fn stories_give_the_labels_of_the_original() {
    for (story, line) in include_str!("original-labels.jsonl").lines().enumerate() {
        let Story { steps } = serde_json::from_str(line).unwrap();
        let mut menu = Menu::default();
        for (
            at,
            Stepped {
                step,
                result,
                shown,
            },
        ) in steps.into_iter().enumerate()
        {
            let place = format!("story {story}, step {at}: {}", json!(step));
            assert_eq!(menu.step(&step), result, "{place}");
            let mut shown = shown;
            // The original names also those that it does not show now.
            let pending: Vec<String> = read(shown["pending"].take());
            shown.as_object_mut().unwrap().remove("pending");
            assert_eq!(menu.shown(), shown, "{place}");
            for choice in menu.choices() {
                let key = paseo_client::labels::key(choice.label.name.as_str());
                assert_eq!(choice.is_pending, pending.contains(&key), "{place}");
            }
        }
    }
}

#[test]
fn a_new_label_needs_a_name_and_waits_for_the_daemon() {
    let mut new = NewLabel::default();
    assert!(!new.has_name() && new.submit().is_none());
    new.name = "  \u{a0} ".into();
    assert!(!new.has_name() && new.submit().is_none());

    new.name = " Needs   review ".into();
    let asked = new.submit().unwrap();
    assert_eq!(asked.label.name.as_str(), "Needs review");
    assert!(asked.is_assigned && asked.is_new && new.is_pending());
    assert_eq!(new.submit(), None);

    let is_made = new.settle(&asked.label, Err("disk full".into()));
    assert!(!is_made && !new.is_pending());
    assert_eq!(new.problem(), Some("disk full"));
    assert_eq!(new.name, " Needs   review ");

    let again = new.submit().unwrap();
    assert_eq!(new.problem(), None);
    assert!(new.settle(&again.label, Ok(())));
}

#[test]
fn an_answer_for_another_label_does_not_end_a_new_one() {
    let mut old = NewLabel::default();
    old.name = "Old".into();
    let before = old.submit().unwrap();
    let mut new = NewLabel::default();
    new.name = "New".into();
    new.submit();
    assert!(!new.settle(&before.label, Err("disk full".into())));
    assert!(new.is_pending());
    assert_eq!(new.problem(), None);
}
