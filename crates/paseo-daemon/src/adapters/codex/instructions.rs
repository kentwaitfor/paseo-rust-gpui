//! The user's own instructions for every agent, and how a conversation learns that they changed.
//! A new conversation gets them when it begins. A later change is added to the conversation, and
//! a receipt remembers which instructions it has.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::UNKNOWN_METHOD;
use super::server::Server;
use super::setup::Version;
use crate::adapters::child::Refusal;
use crate::providers::ProviderError;

/// The version that can add something to a conversation.
const CHANGES_SINCE: Version = Version(0, 121, 0);
const TOO_OLD: &str = "Update Codex to 0.121.0 or newer to apply agent instruction updates.";
const RECEIPT: &str = "paseoInstructionReceipt";
const EXPLANATION: &str = "This is the complete current set of Paseo-supplied instructions. It \
    supersedes all earlier Paseo-supplied instructions in the conversation, including earlier \
    snapshots. An empty instruction string means there are no current Paseo-supplied \
    instructions. Provider and collaboration instructions remain in effect.";

pub struct Instructions {
    /// Empty if there are none.
    text: String,
    /// The ones in the user's Codex settings. Codex would drop them for those of a conversation.
    configured: Option<String>,
}

impl Instructions {
    /// `parts` are the ones of the agent and the ones for all agents. Each can be empty.
    pub async fn read(parts: [&str; 2], server: &Server, cwd: &str) -> Self {
        let text = joined(parts);
        let configured = if text.is_empty() {
            None
        } else {
            configured(server, cwd).await
        };
        Self { text, configured }
    }

    /// Adds them to what a conversation is started or loaded with.
    pub fn add_to(&self, params: &mut Value) {
        if self.text.is_empty() {
            return;
        }
        let configured = self.configured.as_deref().unwrap_or_default();
        params["developerInstructions"] = joined([configured, &self.text]).into();
    }

    /// Tells a conversation that it has these from now on, unless its saved receipt says that it
    /// does already.
    pub async fn renew(
        &self,
        server: &Server,
        version: Option<Version>,
        thread: &str,
        saved: &Map<String, Value>,
    ) -> Result<(), ProviderError> {
        if saved
            .get(RECEIPT)
            .and_then(|saved| Receipt::deserialize(saved).ok())
            == Some(self.receipt(thread))
        {
            return Ok(());
        }
        if version.is_none_or(|version| version < CHANGES_SINCE) {
            return Err(ProviderError(TOO_OLD.into()));
        }
        let snapshot = self.snapshot();
        let text = format!(
            "{EXPLANATION}\n\n<paseo_instruction_snapshot>{snapshot}</paseo_instruction_snapshot>"
        );
        let content = json!([{ "type": "input_text", "text": text }]);
        let item = json!({ "type": "message", "role": "developer", "content": content });
        let params = json!({ "threadId": thread, "items": [item] });
        match server.ask("thread/inject_items", params).await {
            Ok(_) => Ok(()),
            Err(Refusal::Refused {
                code: UNKNOWN_METHOD,
                ..
            }) => Err(ProviderError(TOO_OLD.into())),
            Err(error) => Err(error.into()),
        }
    }

    /// Notes in a conversation's saved details that it has these.
    pub fn note(&self, thread: &str, saved: &mut Value) {
        let Receipt { thread_id, digest } = self.receipt(thread);
        saved[RECEIPT] = json!({ "threadId": thread_id, "digest": digest });
    }

    fn snapshot(&self) -> Value {
        json!({ "version": 1, "instructions": self.text })
    }

    fn receipt(&self, thread: &str) -> Receipt {
        let hash = Sha256::digest(self.snapshot().to_string());
        Receipt {
            thread_id: thread.into(),
            digest: hash.iter().map(|byte| format!("{byte:02x}")).collect(),
        }
    }
}

fn joined(parts: [&str; 2]) -> String {
    let parts = parts.map(str::trim).into_iter();
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    parts.join("\n\n")
}

/// Which instructions a conversation has.
#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    thread_id: String,
    digest: String,
}

async fn configured(server: &Server, cwd: &str) -> Option<String> {
    match server.ask("config/read", json!({ "cwd": cwd })).await {
        Ok(read) => {
            let configured = read["config"]["developer_instructions"].as_str();
            configured.map(str::to_owned)
        }
        Err(error) => {
            tracing::debug!(%error, "Codex's own instructions cannot be read");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instructions(text: &str, configured: Option<&str>) -> Instructions {
        Instructions {
            text: text.into(),
            configured: configured.map(str::to_owned),
        }
    }

    #[test]
    fn they_come_after_the_ones_in_the_users_codex_settings() {
        let mut params = json!({});
        instructions("", Some("be kind")).add_to(&mut params);
        assert_eq!(params, json!({}));
        instructions("be brief", Some(" be kind\n")).add_to(&mut params);
        assert_eq!(params["developerInstructions"], "be kind\n\nbe brief");
        instructions("be brief", None).add_to(&mut params);
        assert_eq!(params["developerInstructions"], "be brief");
    }

    #[test]
    fn a_receipt_is_the_same_as_paseos() {
        let mut saved = json!({});
        instructions("be \"brief\"", None).note("thread", &mut saved);
        let digest = "db412a9ed12456a805fb6101569eaa28d0666406f541605c7d0fca628209ec2d";
        let receipt = json!({ "threadId": "thread", "digest": digest });
        assert_eq!(saved, json!({ "paseoInstructionReceipt": receipt }));
    }
}
