//! What an agent did, counted.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::Arc;

use paseo_client::chat::{Content, Row, ToolCall, starts_turn};
use paseo_protocol::AgentPermissionRequestPayloadDetail as Detail;

use crate::paseo_tools;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    pub thoughts: usize,
    pub edited_files: usize,
    pub commands: usize,
    pub read_files: usize,
    pub searches: usize,
    pub other_tools: usize,
    /// What it did with Paseo's own tools, such as "Created agent", and how often.
    pub paseo_actions: Vec<(Cow<'static, str>, usize)>,
}

impl Work {
    pub(crate) fn of<'a>(calls: impl IntoIterator<Item = &'a Arc<Row>>) -> Self {
        let mut work = Self::default();
        let mut edited = HashSet::new();
        let mut read = HashSet::new();
        for row in calls {
            let call = match &row.content {
                Content::Thought(_) => {
                    work.thoughts += 1;
                    continue;
                }
                Content::ToolCall(call) if !starts_turn(row) => call,
                _ => continue,
            };
            if let Some(action) = paseo_tools::action(&call.name, call.mcp.as_ref()) {
                let mut known = work.paseo_actions.iter_mut();
                match known.find(|(known, _)| *known == action) {
                    Some((_, count)) => *count += 1,
                    None => work.paseo_actions.push((action, 1)),
                }
                continue;
            }
            match &call.detail {
                Detail::Edit(detail) => _ = edited.insert(&*detail.file_path),
                Detail::Write(detail) => _ = edited.insert(&*detail.file_path),
                Detail::Read(detail) => _ = read.insert(&*detail.file_path),
                Detail::Shell(_) => work.commands += 1,
                Detail::Search(_) => work.searches += 1,
                _ if is_search(call) => work.searches += 1,
                _ => work.other_tools += 1,
            }
        }
        work.edited_files = edited.len();
        work.read_files = read.len();
        work
    }

    /// Whether there is more than thoughts.
    pub(crate) fn has_actions(&self) -> bool {
        let thoughts_only = Self {
            thoughts: self.thoughts,
            ..Self::default()
        };
        *self != thoughts_only
    }

    /// A sentence such as "Edited 2 files and ran 3 commands". Empty if there is nothing.
    pub fn sentence(&self) -> String {
        let counted = [
            (self.edited_files, "edited", "file"),
            (self.commands, "ran", "command"),
            (self.read_files, "read", "file"),
            (self.searches, "searched", "time"),
            (self.other_tools, "used", "other tool"),
        ];
        let counted =
            counted
                .into_iter()
                .filter(|(count, ..)| *count > 0)
                .map(|(count, did, what)| {
                    let plural = if count == 1 { "" } else { "s" };
                    format!("{did} {count} {what}{plural}")
                });
        let actions = self.paseo_actions.iter().map(|(action, count)| {
            let action = action.to_lowercase();
            if *count == 1 {
                action
            } else {
                format!("{action} ×{count}")
            }
        });
        let parts: Vec<_> = counted.chain(actions).collect();
        let sentence = match &*parts {
            // They count only if there is nothing else.
            [] if self.thoughts > 0 => "Thought".into(),
            [] => String::new(),
            [only] => only.clone(),
            [one, other] => format!("{one} and {other}"),
            [most @ .., last] => format!("{}, and {last}", most.join(", ")),
        };
        capitalized(&sentence)
    }
}

/// Some tools search without saying so in their details.
fn is_search(call: &ToolCall) -> bool {
    let name = call.name.trim().to_lowercase();
    ["web_search", "llm_context"].iter().any(|search| {
        name.strip_suffix(search)
            .is_some_and(|before| before.is_empty() || before.ends_with(['_', '.', ':', '/']))
    })
}

pub(crate) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(chars).collect()
}
