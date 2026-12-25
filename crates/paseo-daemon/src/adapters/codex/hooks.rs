//! The user's own checks on what Codex is asked. One of them can refuse a message.

use serde_json::Value;

/// What a hook that gave no reason is quoted with, as in Paseo.
const REFUSED: &str = "Prompt rejected by a UserPromptSubmit hook.";

/// What became of the message that began a turn.
#[derive(Debug, Default, PartialEq)]
pub enum Admission {
    #[default]
    Unknown,
    /// Codex works on it. A hook can only refuse a later message now.
    Admitted,
    /// With the first reason that a hook gave.
    Refused(Option<String>),
}

impl Admission {
    /// Codex began or ended an item of the turn.
    pub fn saw(&mut self, item: &Value) {
        // These can come before a message that is refused.
        let before = ["contextCompaction", "hookPrompt"];
        if !before.contains(&item["type"].as_str().unwrap_or_default()) {
            *self = Self::Admitted;
        }
    }

    /// The text for the user if this run of a hook refused a message.
    pub fn hook(&mut self, run: &Value) -> Option<String> {
        let entries = run["entries"].as_array()?;
        let stops = ["blocked", "stopped"].contains(&run["status"].as_str()?);
        if run["eventName"] != "userPromptSubmit" || !stops {
            return None;
        }
        let reasons = ["feedback", "stop", "error"];
        let reasons = entries
            .iter()
            .filter(|entry| reasons.contains(&entry["kind"].as_str().unwrap_or_default()))
            .filter_map(|entry| entry["text"].as_str())
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let reasons = reasons.collect::<Vec<_>>().join("\n\n");
        let reason = (!reasons.is_empty()).then_some(reasons);
        if let Self::Unknown | Self::Refused(None) = self {
            *self = Self::Refused(reason.clone());
        }
        Some(reason.unwrap_or_else(|| REFUSED.into()))
    }

    /// Why the turn did nothing, if its message was refused.
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::Refused(reason) => Some(reason.as_deref().unwrap_or(REFUSED)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn run(status: &str, entries: Value) -> Value {
        json!({ "eventName": "userPromptSubmit", "status": status, "entries": entries })
    }

    #[test]
    fn the_first_reason_counts_for_the_turn() {
        let mut admission = Admission::default();
        admission.saw(&json!({ "type": "contextCompaction" }));
        let silent = run("stopped", json!([{ "kind": "warning", "text": "Careful" }]));
        assert_eq!(admission.hook(&silent).unwrap(), REFUSED);
        assert_eq!(admission.refusal(), Some(REFUSED));
        let entries = json!([
            { "kind": "feedback", "text": " No secrets " },
            { "kind": "context", "text": "x" },
            { "kind": "stop", "text": "Stop" },
        ]);
        let spoken = run("blocked", entries);
        assert_eq!(admission.hook(&spoken).unwrap(), "No secrets\n\nStop");
        admission.hook(&run(
            "blocked",
            json!([{ "kind": "error", "text": "Later" }]),
        ));
        assert_eq!(admission.refusal(), Some("No secrets\n\nStop"));
    }

    #[test]
    fn work_that_began_is_not_refused_any_more() {
        let mut admission = Admission::default();
        let refusal = run("blocked", json!([]));
        admission.hook(&refusal);
        admission.saw(&json!({ "type": "userMessage" }));
        assert_eq!(admission.refusal(), None);
        assert!(admission.hook(&refusal).is_some());
        assert_eq!(admission.refusal(), None);
    }

    #[test]
    fn other_hooks_refuse_nothing() {
        let mut admission = Admission::default();
        assert!(admission.hook(&run("completed", json!([]))).is_none());
        let mut other = run("blocked", json!([]));
        other["eventName"] = "preToolUse".into();
        assert!(admission.hook(&other).is_none());
        assert_eq!(admission, Admission::Unknown);
    }
}
