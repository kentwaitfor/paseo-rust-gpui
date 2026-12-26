//! Why a command failed. Programs read the code, which is one of Paseo's.

use serde_json::{Map, Value, json};

use super::options::Format;
use super::pretty;
use crate::adapters::lock_file::LockError;
use crate::terminal_worker::{NotConfirmed, ReapError};

/// For everything that has no code of its own.
const UNKNOWN: &str = "UNKNOWN_ERROR";

#[derive(Debug)]
pub struct Failure {
    pub code: String,
    pub message: String,
    /// A text, or something for programs only. `null` if there are none.
    pub details: Box<Value>,
    /// What else programs can read.
    pub more: Box<Map<String, Value>>,
}

impl Failure {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            details: Box::default(),
            more: Box::default(),
        }
    }

    pub fn unknown(error: impl ToString) -> Self {
        Self::new(UNKNOWN, error.to_string())
    }

    pub fn with_details(mut self, details: impl Into<Value>) -> Self {
        *self.details = details.into();
        self
    }

    pub fn show(&self, format: Format, color: bool) -> String {
        match format {
            Format::Json => {
                let mut error = (*self.more).clone();
                error.insert("code".into(), json!(self.code));
                error.insert("message".into(), json!(self.message));
                if !self.details.is_null() {
                    error.insert("details".into(), (*self.details).clone());
                }
                pretty(&json!({ "error": error }))
            }
            Format::Text => {
                let start = match color {
                    true => "\u{1b}[31mError: \u{1b}[39m",
                    false => "Error: ",
                };
                let details = self.details.as_str();
                let details = details.map(|text| format!("\n{text}"));
                format!("{start}{}{}", self.message, details.unwrap_or_default())
            }
        }
    }
}

impl From<LockError> for Failure {
    fn from(error: LockError) -> Self {
        match error {
            LockError::Unreadable(_) => Self::new("DAEMON_STATE_READ_FAILED", error.to_string()),
            error => Self::unknown(error),
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::unknown(error)
    }
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Self {
        Self::unknown(format!("{error:#}"))
    }
}

impl From<ReapError> for Failure {
    fn from(error: ReapError) -> Self {
        let text = error.to_string();
        let ReapError::NotConfirmed(NotConfirmed {
            unresolved,
            unreadable,
        }) = error
        else {
            return Self::unknown(text);
        };
        let unreadable = unreadable.iter();
        let unreadable = unreadable.map(|one| json!({ "path": one.path, "error": one.error }));
        let more = [
            ("unresolved".into(), json!(unresolved)),
            ("unreadableRecords".into(), unreadable.collect()),
        ];
        Self {
            more: Box::new(more.into_iter().collect()),
            ..Self::new("TERMINAL_CLEANUP_NOT_CONFIRMED", text)
        }
    }
}
