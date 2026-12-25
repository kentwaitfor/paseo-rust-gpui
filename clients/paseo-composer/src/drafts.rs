//! What was written but not sent yet, for the next start of the app. In Paseo's shape.

use std::time::Duration;

use serde_json::{Map, Value, json};

const VERSION: u32 = 5;

/// The unsent messages to all agents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drafts(Map<String, Value>);

fn key(host: &str, agent: &str) -> String {
    format!("agent:{host}:{agent}")
}

impl Drafts {
    /// The name to keep them under.
    pub const NAME: &str = "paseo-drafts";

    pub fn read(kept: Option<&str>) -> Self {
        let kept = kept.and_then(|kept| serde_json::from_str::<Value>(kept).ok());
        let mut kept = kept.unwrap_or_default();
        // An older or newer Paseo may mean something else by the same names.
        if kept["version"] != VERSION {
            return Self::default();
        }
        match kept.pointer_mut("/state/drafts").map(Value::take) {
            Some(Value::Object(drafts)) => Self(drafts),
            _ => Self::default(),
        }
    }

    pub fn write(&self) -> String {
        let state = json!({ "drafts": self.0, "createModalDraft": null });
        json!({ "state": state, "version": VERSION }).to_string()
    }

    /// What was written to an agent. Empty if there is nothing.
    pub fn text(&self, host: &str, agent: &str) -> &str {
        let draft = self.0.get(&key(host, agent));
        let draft = draft.filter(|draft| draft["lifecycle"] == "active");
        let text = draft.and_then(|draft| draft["input"]["text"].as_str());
        text.unwrap_or_default()
    }

    /// Takes over what is written now. `now` is the time since 1970.
    pub fn edit(&mut self, host: &str, agent: &str, text: &str, now: Duration) {
        let key = key(host, agent);
        if text.is_empty() {
            self.0.remove(&key);
            return;
        }
        let version = self
            .0
            .get(&key)
            .and_then(|draft| draft["version"].as_u64())
            .unwrap_or(0);
        let now = u64::try_from(now.as_millis()).unwrap_or(u64::MAX);
        let draft = json!({
            "input": { "text": text, "attachments": [] },
            "lifecycle": "active", "updatedAt": now, "version": version + 1,
        });
        self.0.insert(key, draft);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_what_it_wrote() {
        let mut drafts = Drafts::default();
        let now = Duration::from_millis(7);
        drafts.edit("host", "a", "hello", now);
        drafts.edit("host", "b", "gone", now);
        drafts.edit("host", "b", "", now);
        let drafts = Drafts::read(Some(&drafts.write()));
        assert_eq!(drafts.text("host", "a"), "hello");
        assert_eq!(drafts.text("host", "b"), "");
        assert_eq!(drafts.text("other", "a"), "");
    }

    #[test]
    fn it_starts_anew_where_it_does_not_understand() {
        for kept in [
            None,
            Some(""),
            Some("7"),
            Some(r#"{"version":4,"state":{}}"#),
        ] {
            assert_eq!(Drafts::read(kept), Drafts::default());
        }
        let sent = json!({
            "version": 5,
            "state": { "drafts": { "agent:host:a": {
                "input": { "text": "old", "attachments": [] }, "lifecycle": "sent",
            } } },
        });
        assert_eq!(Drafts::read(Some(&sent.to_string())).text("host", "a"), "");
    }
}
