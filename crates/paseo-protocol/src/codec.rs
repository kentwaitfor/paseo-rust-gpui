//! Reading and writing whole messages.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::check::{Issue, SchemaRoot, check};
use crate::text;

/// A message that was read, and how many list items were skipped to read it.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded<T> {
    pub message: T,
    /// Where items of a kind this version does not know were removed, as JSON pointers.
    pub skipped: Vec<String>,
}

#[derive(Debug)]
pub enum DecodeError {
    /// Not JSON at all.
    Syntax(serde_json::Error),
    /// JSON that breaks the protocol's rules.
    Invalid {
        issues: Vec<Issue>,
        /// Every problem is a kind or value this version does not know, so the sender is probably
        /// newer. The reader should drop this message and carry on.
        unknown_variant: bool,
    },
    /// The checks passed but the Rust type refused the value. This is a bug in the generator.
    Mismatch(serde_json::Error),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Syntax(error) => write!(f, "message is not valid JSON: {error}"),
            DecodeError::Invalid { issues, .. } => {
                write!(f, "message breaks the protocol")?;
                for issue in issues.iter().take(3) {
                    write!(f, "; {issue}")?;
                }
                Ok(())
            }
            DecodeError::Mismatch(error) => {
                write!(f, "message passed its checks but not its type: {error}")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// Reads one message with the original's rules.
pub fn decode<T: SchemaRoot + DeserializeOwned>(json: &str) -> Result<Decoded<T>, DecodeError> {
    let value: Value = serde_json::from_str(&text::from_wire(json)).map_err(DecodeError::Syntax)?;
    let checked = check(T::ROOT, value)?;
    let message = serde_json::from_value(checked.value).map_err(DecodeError::Mismatch)?;
    Ok(Decoded {
        message,
        skipped: checked.skipped,
    })
}

/// Writes one message as JSON text.
pub fn encode<T: Serialize>(message: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(message).map(text::to_wire)
}
