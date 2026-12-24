//! Notes about messages that went to a provider, so that a client can safely ask again after a
//! crash or a lost connection.

use std::cmp::Ordering;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::adapters::files;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The provider may have the message, or may not.
    Pending,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub fingerprint: String,
    pub agent_id: String,
    pub state: State,
}

pub struct Receipts {
    folder: PathBuf,
}

impl Receipts {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn find(&self, agent: &str, message: &str) -> io::Result<Option<Receipt>> {
        let text = files::read_optional(&self.path(agent, message))?;
        let receipt = text.map(|text| serde_json::from_str(&text)).transpose()?;
        Ok(receipt)
    }

    pub fn save(
        &self,
        agent: &str,
        message: &str,
        fingerprint: &str,
        state: State,
    ) -> io::Result<()> {
        files::private_folder(&self.folder)?;
        let receipt = Receipt {
            fingerprint: fingerprint.into(),
            agent_id: agent.into(),
            state,
        };
        let text = serde_json::to_string_pretty(&receipt)?;
        files::write_private(&self.path(agent, message), &text)
    }

    fn path(&self, agent: &str, message: &str) -> PathBuf {
        let name = digest(&json!(["send", agent, message]));
        self.folder.join(format!("{name}.json"))
    }
}

/// The same hash that Paseo makes from the same value, whatever the order of its fields.
pub fn digest(value: &Value) -> String {
    let hash = Sha256::digest(sorted(value).to_string());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Array(items) => items.iter().map(sorted).collect(),
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by(|(a, _), (b, _)| by_language(a, b));
            let field = |(name, value): (&String, &Value)| (name.clone(), sorted(value));
            Value::Object(fields.into_iter().map(field).collect())
        }
        other => other.clone(),
    }
}

/// The order of JavaScript's `localeCompare` for names of plain letters and digits: case only
/// counts between names that are otherwise equal, and then the small letter comes first.
fn by_language(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    /// Both values are from files that Paseo 0.22.4 saved.
    #[test]
    fn hashes_are_the_ones_that_paseo_makes() {
        let request = json!({ "prompt": "Before restart", "activeTurnBehavior": "interrupt" });
        assert_eq!(
            digest(&request),
            "f1853584782c074b6e80bb94d52d5f2338825ff006e0bb82bbf6c993a41de096"
        );
        let key = json!([
            "send",
            "7b6369c5-69b7-4004-9867-8280cf31caa9",
            "693325d2-529c-474c-92b8-02296678d946"
        ]);
        assert_eq!(
            digest(&key),
            "b2ad8381dbc341421db0444d9e7a3fbdd8ed2a36e00270d07e1a8efcd79ad191"
        );
        let names = json!({ "modeId": 0, "model": 0, "Model": 0, "cwd": 0 });
        assert_eq!(
            sorted(&names).to_string(),
            r#"{"cwd":0,"modeId":0,"model":0,"Model":0}"#
        );
    }

    #[test]
    fn a_receipt_reads_back() {
        let folder = TestFolder::new();
        let receipts = Receipts::new(folder.0.join("receipts"));
        assert_eq!(receipts.find("a", "m").unwrap(), None);
        for state in [State::Pending, State::Completed] {
            receipts.save("a", "m", "f", state).unwrap();
            assert_eq!(receipts.find("a", "m").unwrap().unwrap().state, state);
        }
    }
}
