//! The user's own instructions for an agent. Claude Code records them with the first message
//! of a conversation and goes on with its record, so a receipt remembers what is in there.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

const RECEIPT: &str = "claudePromptSnapshot";

pub struct Instructions {
    /// Empty if there are none.
    text: String,
    receipt: Option<Receipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    session_id: String,
    #[serde(flatten)]
    has: Has,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
enum Has {
    #[serde(rename_all = "camelCase")]
    These { append_hash: String },
    /// Its record is out of date, so Claude Code must not use it any more.
    Others { detached: bool },
}

impl Instructions {
    /// `parts` are the ones of the agent and the ones for all agents. Each can be empty. `saved`
    /// is what is saved about an earlier conversation.
    pub fn new(parts: [&str; 2], saved: &Map<String, Value>) -> Self {
        let parts = parts.map(str::trim).into_iter();
        let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
        let receipt = saved.get(RECEIPT);
        Self {
            text: parts.join("\n\n"),
            receipt: receipt.and_then(|receipt| Receipt::deserialize(receipt).ok()),
        }
    }

    /// The system prompt to start Claude Code with, for a new conversation or an earlier one.
    pub fn system_prompt(&mut self, session: Option<&str>) -> Value {
        let mut prompt = json!({
            "type": "preset",
            "preset": "claude_code",
            "append": self.text,
        });
        if let Some(session) = session {
            let these = self.receipt_for(session);
            if self.receipt.as_ref() != Some(&these) {
                prompt["snapshot"] = false.into();
                self.receipt = Some(Receipt {
                    has: Has::Others { detached: true },
                    ..these
                });
            }
        }
        prompt
    }

    /// Claude Code began this conversation with the present instructions.
    pub fn recorded(&mut self, session: &str) {
        self.receipt = Some(self.receipt_for(session));
    }

    /// The conversation goes on in a copy, which has Claude Code's record too.
    pub fn copied(&mut self, from: &str, to: &str) {
        if let Some(receipt) = &mut self.receipt
            && receipt.session_id == from
        {
            receipt.session_id = to.into();
        }
    }

    /// The conversation begins anew.
    pub fn forget(&mut self) {
        self.receipt = None;
    }

    /// Notes in a conversation's saved details which instructions it has.
    pub fn note(&self, session: &str, saved: &mut Map<String, Value>) {
        let own = self.receipt.as_ref();
        if let Some(own) = own.filter(|receipt| receipt.session_id == session) {
            saved.insert(RECEIPT.into(), json!(own));
        }
    }

    fn receipt_for(&self, session: &str) -> Receipt {
        let hash = Sha256::digest(&self.text);
        Receipt {
            session_id: session.into(),
            has: Has::These {
                append_hash: hash.iter().map(|byte| format!("{byte:02x}")).collect(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(instructions: &Instructions, session: &str) -> Map<String, Value> {
        let mut saved = Map::new();
        instructions.note(session, &mut saved);
        saved
    }

    #[test]
    fn a_conversation_keeps_its_record_while_the_instructions_stay_the_same() {
        let mut first = Instructions::new(["", " be brief\n"], &Map::new());
        let prompt = json!({ "type": "preset", "preset": "claude_code", "append": "be brief" });
        assert_eq!(first.system_prompt(None), prompt);
        assert_eq!(saved(&first, "s"), Map::new());
        first.recorded("s");
        let known = saved(&first, "s");
        // This is what Paseo saves.
        let hash = "b0d336336bae9756708102764ccc977778d8c408df38d7050d69f9e4d22c9a43";
        assert_eq!(known[RECEIPT]["sessionId"], "s");
        assert_eq!(known[RECEIPT]["appendHash"], hash);
        let mut later = Instructions::new(["", "be brief"], &known);
        assert_eq!(later.system_prompt(Some("s")), prompt);
        assert_eq!(saved(&later, "s"), known);
    }

    #[test]
    fn a_conversation_with_other_instructions_never_uses_its_record_again() {
        let mut first = Instructions::new(["", "be brief"], &Map::new());
        first.recorded("s");
        let known = saved(&first, "s");
        let mut changed = Instructions::new(["", ""], &known);
        let prompt = json!({ "type": "preset", "preset": "claude_code", "append": "",
            "snapshot": false });
        assert_eq!(changed.system_prompt(Some("s")), prompt);
        let detached = saved(&changed, "s");
        assert_eq!(
            detached[RECEIPT],
            json!({ "sessionId": "s", "detached": true })
        );
        let mut back = Instructions::new(["", "be brief"], &detached);
        assert_eq!(back.system_prompt(Some("s"))["snapshot"], false);
        // Nothing is known about a conversation from outside Paseo.
        let mut unknown = Instructions::new(["", "be brief"], &known);
        assert_eq!(unknown.system_prompt(Some("other"))["snapshot"], false);
    }
}
