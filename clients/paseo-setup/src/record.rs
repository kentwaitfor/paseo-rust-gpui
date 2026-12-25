//! What the app keeps, in Paseo's name and shape.

use serde::{Deserialize, Serialize};

/// The name under which it is kept.
pub const RECORD: &str = "@paseo:onboarding";

/// When the user was done with the setup. Without a record the user was not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    completed_at: String,
}

impl Record {
    /// `now` is a time as JavaScript writes it.
    pub fn new(now: impl Into<String>) -> Self {
        Self {
            completed_at: now.into(),
        }
    }

    /// `None` if this is no record.
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("a text in an object")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_paseos_shape() {
        let text = r#"{"completedAt":"2026-12-25T10:00:00.000Z"}"#;
        let record = Record::new("2026-12-25T10:00:00.000Z");
        assert_eq!(record.to_text(), text);
        assert_eq!(Record::read(text), Some(record));
        for text in ["", "{", "{}", "[]", "null", r#"{"completedAt":3}"#] {
            assert_eq!(Record::read(text), None, "{text}");
        }
    }
}
