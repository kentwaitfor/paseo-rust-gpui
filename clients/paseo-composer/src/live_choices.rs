//! What the user chooses for an agent that is there already also counts for the next new one.

use paseo_client::directory::Choice;
use paseo_protocol::AgentSnapshotPayload;

use crate::last_used::{Choices, LastUsed};
use crate::switching::running_model;

impl LastUsed {
    /// `agent` is as the user wants it before this choice.
    pub fn choose_for(&mut self, agent: &AgentSnapshotPayload, choice: &Choice) {
        let last = self.change(&agent.provider);
        match choice {
            Choice::Thinking(level) => {
                if let Some(model) = running_model(agent) {
                    last.model = Some(model.into());
                    last.think(model, level);
                }
            }
            Choice::Several(all) => last.follow_profile(all),
            one => last.follow(one),
        }
    }
}

impl Choices {
    fn follow(&mut self, choice: &Choice) {
        match choice {
            Choice::Model(id) => self.model = Some(id.clone()),
            Choice::Mode(id) if !id.is_empty() => self.mode = Some(id.clone()),
            Choice::Option(key, value) => self.choose(key, value),
            Choice::Mode(_) | Choice::Thinking(_) | Choice::Several(_) => {}
        }
    }

    /// A profile that names no mode forgets the one before. A level of thinking belongs to a model.
    fn follow_profile(&mut self, all: &[Choice]) {
        self.mode = None;
        let model = all.iter().find_map(|one| match one {
            Choice::Model(id) => Some(id),
            _ => None,
        });
        for one in all {
            match (one, model) {
                (Choice::Thinking(level), Some(model)) => self.think(model, level),
                (one, _) => self.follow(one),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn agent() -> AgentSnapshotPayload {
        serde_json::from_value(json!({
            "id": "a", "provider": "mock", "cwd": "/", "model": "small", "createdAt": "", "updatedAt": "",
            "lastUserMessageAt": null, "status": "idle",
            "capabilities": {
                "supportsStreaming": true, "supportsSessionPersistence": true,
                "supportsDynamicModes": true, "supportsMcpServers": true,
                "supportsReasoningStream": true, "supportsToolInvocations": true,
            },
            "currentModeId": null, "availableModes": [], "pendingPermissions": [],
            "persistence": null, "title": null, "labels": {},
        }))
        .unwrap()
    }

    fn after(choice: &Choice) -> Value {
        let kept = json!({
            "provider": "other",
            "providerPreferences": { "mock": {
                "model": "old", "mode": "ask", "thinkingByModel": { "old": "low" },
                "options": { "fast": true },
            } },
        });
        let mut last = LastUsed::read(Some(&kept.to_string()));
        last.choose_for(&agent(), choice);
        let written: Value = serde_json::from_str(&last.write()).unwrap();
        assert_eq!(written["provider"], "mock");
        written["providerPreferences"]["mock"].clone()
    }

    #[test]
    fn one_choice_leaves_the_others() {
        let after = |choice, key: &str| after(&choice)[key].clone();
        assert_eq!(after(Choice::Model("large".into()), "model"), "large");
        assert_eq!(after(Choice::Model("large".into()), "mode"), "ask");
        assert_eq!(after(Choice::Mode("do".into()), "mode"), "do");
        assert_eq!(after(Choice::Mode(String::new()), "mode"), "ask");
        let option = Choice::Option("fast".into(), Value::Null);
        assert_eq!(after(option, "options"), json!({}));
    }

    #[test]
    fn a_level_of_thinking_goes_with_the_model_of_the_agent() {
        let after = after(&Choice::Thinking("high".into()));
        assert_eq!(after["model"], "small");
        let levels = json!({ "old": "low", "small": "high" });
        assert_eq!(after["thinkingByModel"], levels);
    }

    #[test]
    fn a_profile_says_all_at_once() {
        let thinks = Choice::Thinking("high".into());
        let all = vec![Choice::Model("large".into()), thinks.clone()];
        let whole = after(&Choice::Several(all));
        assert_eq!(whole["model"], "large");
        assert_eq!(whole["mode"], Value::Null);
        let levels = json!({ "old": "low", "large": "high" });
        assert_eq!(whole["thinkingByModel"], levels);
        let without_model = after(&Choice::Several(vec![thinks]));
        assert_eq!(without_model["thinkingByModel"], json!({ "old": "low" }));
    }
}
