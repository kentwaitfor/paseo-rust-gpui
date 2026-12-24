//! Commands that go on after the tool that started them is over.

use std::collections::HashMap;

use paseo_core::agents::Work;
use serde_json::Value;

use super::wire::{Kind, Message, Part, Progress, Shell};

const RUNNING: &str = "running";

#[derive(Debug, Default)]
pub struct Background {
    /// The ids of the commands, with what the agent said that they are for.
    known: HashMap<String, Option<String>>,
    /// `None` until OpenCode was asked.
    shown: Option<Vec<Work>>,
}

impl Background {
    /// Notes the commands that the agent left running. `true` if there are any.
    pub fn read(&mut self, messages: &[Message]) -> bool {
        let answers = messages.iter().filter_map(|message| match &message.kind {
            Kind::Assistant(answer) => Some(answer),
            _ => None,
        });
        let mut found = false;
        for part in answers.flat_map(|answer| &answer.content) {
            let Part::Tool(tool) = part else { continue };
            if tool.name != "shell" || tool.state.status != Progress::Completed {
                continue;
            }
            let about = tool.state.metadata.as_ref();
            let about = |name: &str| about.and_then(|about| about.get(name)?.as_str());
            if let (Some(RUNNING), Some(id)) = (about("status"), about("shellID")) {
                let purpose = tool.state.input.get("description").and_then(Value::as_str);
                let purpose = purpose.map(str::trim).filter(|text| !text.is_empty());
                self.known.insert(id.into(), purpose.map(str::to_owned));
                found = true;
            }
        }
        found
    }

    /// Whether something may end without a word.
    pub fn goes_on(&self) -> bool {
        self.shown.as_ref().is_some_and(|all| !all.is_empty())
    }

    /// Takes over which commands the server has. Returns everything that goes on if that is news.
    pub fn compare(&mut self, shells: Vec<Shell>, session: &str) -> Option<Vec<Work>> {
        let own = |shell: &Shell| {
            let owner = shell.metadata.get("sessionID").and_then(Value::as_str);
            shell.status == RUNNING && owner == Some(session)
        };
        let shells: Vec<_> = shells.into_iter().filter(own).collect();
        self.known
            .retain(|id, _| shells.iter().any(|shell| shell.id == *id));
        let work = shells.into_iter().filter_map(|shell| {
            let description = self.known.get(&shell.id)?.clone();
            Some(Work {
                id: shell.id,
                kind: "shell".into(),
                description,
                command: Some(shell.command).filter(|command| !command.is_empty()),
                can_stop: true,
            })
        });
        let work: Vec<_> = work.collect();
        let news = self.shown.as_ref() != Some(&work);
        self.shown = Some(work.clone());
        news.then_some(work)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_commands_that_the_agent_left_running_count() {
        let tool = |id: &str, status: &str| {
            json!({ "type": "tool", "id": id, "name": "shell", "state": {
                "status": "completed", "input": { "description": " Serve " },
                "metadata": { "status": status, "shellID": id },
            } })
        };
        let messages: Vec<Message> = serde_json::from_value(json!([{
            "id": "a", "type": "assistant", "content": [tool("1", "running"), tool("2", "exited")],
        }]))
        .unwrap();
        let shell = |id: &str, session: &str| {
            json!({ "id": id, "status": "running", "command": "serve",
                    "metadata": { "sessionID": session } })
        };
        let shells = |all: Value| serde_json::from_value::<Vec<Shell>>(all).unwrap();
        let mut background = Background::default();
        assert_eq!(background.compare(vec![], "s"), Some(vec![]));
        assert!(background.read(&messages));
        let all = json!([shell("1", "s"), shell("2", "s"), shell("3", "other")]);
        let work = background.compare(shells(all.clone()), "s").unwrap();
        assert_eq!(work.len(), 1);
        assert_eq!(work[0].description.as_deref(), Some("Serve"));
        assert_eq!(background.compare(shells(all), "s"), None);
        assert!(background.goes_on());
        assert_eq!(background.compare(vec![], "s"), Some(vec![]));
        assert!(!background.goes_on());
    }
}
