//! Goes back to an earlier message. Claude Code itself takes the files back, to what it noted when
//! it got the message. For the conversation, Anthropic's SDK copies it up to there, and the agent
//! goes on in the copy.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use paseo_core::agents::{Block, Outcome, Prompt};
use paseo_core::timeline::{Cut, Item};
use serde_json::Value;
use tokio::sync::OwnedMutexGuard;
use uuid::{Uuid, Variant};

use super::replay::{self, Replayed};
use super::transcripts::{is_own, is_true, records};
use super::{Talk, helper, transcripts, unreadable};
use crate::providers::{Extent, ProviderError, Rewound};

/// The user's messages that began a turn, in order. Each has the name of the last thing that
/// Claude said before the next one, if it said anything.
#[derive(Debug, Default)]
pub struct Anchors(IndexMap<String, Option<String>>);

/// How to go back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Way {
    /// Go on in a copy that ends with this message.
    Copy { last: String, cut: Cut },
    /// Nothing is left.
    Anew,
}

impl Anchors {
    pub fn asked(&mut self, message: &str) {
        self.0.entry(message.into()).or_default();
    }

    /// Looks at a message of the SDK, or at a record of a saved conversation.
    pub fn look(&mut self, record: &Value) {
        let of_helper = is_true(&record["isSidechain"]) || record["parent_tool_use_id"].is_string();
        let id = record["uuid"].as_str().map(str::trim);
        let Some(id) = id.filter(|id| !id.is_empty() && !of_helper) else {
            return;
        };
        match record["type"].as_str() {
            Some("user") => {
                let blocks = record["message"]["content"].as_array();
                let mut blocks = blocks.into_iter().flatten();
                if !is_own(record) && !blocks.any(|block| block["type"] == "tool_result") {
                    self.asked(id);
                }
            }
            Some("assistant") => {
                if let Some((_, said)) = self.0.last_mut() {
                    *said = Some(id.into());
                }
            }
            _ => {}
        }
    }

    pub fn names(&self) -> impl DoubleEndedIterator<Item = &String> {
        self.0.keys()
    }

    /// `None` if the message began no turn.
    fn way(&self, message: &str) -> Option<Way> {
        let target = self.0.get_index_of(message)?;
        // Without an answer there is nothing to end the copy with, so such a turn goes too.
        let answered = (0..target).rev().find_map(|at| {
            let (asked, said) = self.0.get_index(at)?;
            Some((at, asked, said.clone()?))
        });
        Some(match answered {
            None => Way::Anew,
            Some((at, asked, last)) => {
                let cut = if at + 1 == target {
                    Cut::AtTarget
                } else {
                    let retained = Some(asked.clone());
                    Cut::After { retained }
                };
                Way::Copy { last, cut }
            }
        })
    }
}

/// What a message that was sent into a running turn follows. Claude Code saves such a message only
/// as a note.
fn before_steered(file: &Path, message: &str) -> std::io::Result<Option<String>> {
    let mut before = None;
    records(file, |record| {
        let note = &record["attachment"];
        let is_it = record["type"] == "attachment"
            && note["type"] == "queued_command"
            && note["source_uuid"] == message;
        if is_it && before.is_none() {
            before = record["parentUuid"].as_str().map(str::to_owned);
        }
    })?;
    Ok(before)
}

/// What follows `/rewind` in a message. The user can type it like one of Claude Code's own
/// commands, but only the terminal has it.
pub fn typed(prompt: &Prompt) -> Option<String> {
    let [Block::Typed(text)] = &*prompt.blocks else {
        return None;
    };
    let text = text.trim().strip_prefix("/rewind")?;
    let is_whole = text.is_empty() || text.starts_with(char::is_whitespace);
    is_whole.then(|| text.trim().into())
}

/// Whether this can be the name of a message.
fn is_name(word: &str) -> bool {
    let id = Uuid::try_parse(word).ok().filter(|_| word.len() == 36);
    id.is_some_and(|id| {
        (1..=8).contains(&id.get_version_num()) && id.get_variant() == Variant::RFC4122
    })
}

/// Says what Claude Code did with the files.
fn told(message: &str, done: &Value) -> String {
    let count = |name: &str| done[name].as_u64();
    let files = done["filesChanged"].as_array().map(Vec::len);
    let files = files.map(|files| format!("{files} file{}", if files == 1 { "" } else { "s" }));
    let lines = ["insertions", "deletions"];
    let lines = lines.map(|name| count(name).map(|count| format!("{count} {name}")));
    let facts: Vec<_> = files
        .into_iter()
        .chain(lines.into_iter().flatten())
        .collect();
    let facts = match facts.is_empty() {
        true => String::new(),
        false => format!(" ({})", facts.join(", ")),
    };
    format!("Rewound tracked files to message {message}{facts}.")
}

impl Talk {
    /// Only called with the lane held.
    pub(super) async fn go_back(
        &self,
        message: &str,
        extent: Extent,
    ) -> Result<Rewound, ProviderError> {
        if extent != Extent::Conversation {
            let helper = self.helper_between_turns().await?;
            let done = helper.rewind_files(message).await?;
            if done["canRewind"] != true {
                return Err(refused(message, &done));
            }
        }
        if extent == Extent::Files {
            return Ok(Rewound::default());
        }
        let (session, way) = {
            let state = self.state.lock().await;
            let conversation = &state.conversation;
            let session = conversation.session().map(str::to_owned);
            (session, conversation.anchors.way(message))
        };
        let file = match &session {
            Some(session) => self.saved_file(session).await?,
            None => None,
        };
        let way = match (way, &file) {
            (Some(way), _) => Some(way),
            (None, Some(file)) => {
                let (file, message) = (file.clone(), message.to_owned());
                let last = in_files(move || before_steered(&file, &message)).await?;
                let cut = Cut::AtTarget;
                last.map(|last| Way::Copy { last, cut })
            }
            (None, None) => None,
        };
        let way = way.ok_or_else(|| {
            ProviderError(format!(
                "Claude rewind target {message} is not in the tracked conversation"
            ))
        })?;
        let Way::Copy { last, cut } = way else {
            let id = Uuid::new_v4().to_string();
            return Ok(self.go_on_in(id, None, Cut::After { retained: None }).await);
        };
        let (Some(session), Some(file)) = (session, file) else {
            return Err(ProviderError(
                "Claude session is not ready for rewind".into(),
            ));
        };
        let id = helper::fork(&file, &session, &last).await?;
        // The copy is there, so nothing may fail from here on.
        let cwd = self.cwd.clone();
        let copy = file.with_file_name(format!("{id}.jsonl"));
        let copy = in_files(move || replay::read(&copy, &cwd)).await;
        let copy = copy.unwrap_or_else(|error| {
            tracing::warn!(%error, "the rewound Claude conversation cannot be read");
            Replayed::default()
        });
        Ok(self.go_on_in(id, Some(copy), cut).await)
    }

    /// Goes on in another conversation, which is a new one if there is no `copy`.
    async fn go_on_in(&self, id: String, copy: Option<Replayed>, cut: Cut) -> Rewound {
        let mut state = self.state.lock().await;
        let ended = self.drop_helper(&mut state).await;
        state.conversation.go_on_in(&id, copy);
        let saved = Some(state.conversation.saved(&id));
        drop(state);
        if let Some(helper) = ended {
            helper.close().await;
        }
        let cut = Some(cut);
        Rewound { cut, saved }
    }

    async fn saved_file(&self, session: &str) -> Result<Option<PathBuf>, ProviderError> {
        let folder = super::setup::folder(&self.launch).unwrap_or_default();
        let (cwd, session) = (self.cwd.clone(), session.to_owned());
        in_files(move || transcripts::find(&folder, &cwd, &session)).await
    }

    /// The names of the user's messages that Claude Code saved.
    pub(super) async fn saved_messages(&self) -> Result<Vec<String>, ProviderError> {
        let session = self
            .state
            .lock()
            .await
            .conversation
            .session()
            .map(str::to_owned);
        let file = match session {
            Some(session) => self.saved_file(&session).await?,
            None => None,
        };
        let Some(file) = file else {
            return Ok(vec![]);
        };
        let cwd = self.cwd.clone();
        let read = in_files(move || replay::read(&file, &cwd)).await?;
        Ok(read.messages())
    }

    /// Runs a turn for `/rewind`, which takes only files back. Claude hears nothing of it.
    pub(super) async fn begin_rewind(
        self: Arc<Self>,
        turn: &str,
        words: String,
        lane: OwnedMutexGuard<()>,
    ) {
        {
            let mut state = self.state.lock().await;
            state.stop_waits = false;
            let events = state.conversation.begin(turn);
            self.publish(events).await;
        }
        let turn = turn.to_owned();
        tokio::spawn(async move {
            let done = self.rewind_as_typed(&words).await;
            let mut state = self.state.lock().await;
            let (said, outcome) = match done {
                Ok(text) => {
                    let message_id = None;
                    let said = Item::AssistantMessage { text, message_id };
                    let (usage, metrics) = (None, vec![]);
                    (Some(said), Outcome::Completed { usage, metrics })
                }
                Err(ProviderError(error)) => {
                    let (code, details) = (None, None);
                    let failed = Outcome::Failed {
                        error,
                        code,
                        details,
                    };
                    (None, failed)
                }
            };
            let events = state.conversation.finish(&turn, said, outcome);
            self.publish(events).await;
            self.sent(state, lane).await;
        });
    }

    async fn rewind_as_typed(&self, words: &str) -> Result<String, ProviderError> {
        if let Some(message) = words.split_whitespace().next() {
            if !is_name(message) {
                let why = "Invalid message UUID. Usage: /rewind <user_message_uuid> or /rewind";
                return Err(ProviderError(why.into()));
            }
            let done = self.rewind_afresh(message).await?;
            if done["canRewind"] != true {
                return Err(refused(message, &done));
            }
            return Ok(told(message, &done));
        }
        let messages = self.state.lock().await.conversation.newest_messages();
        if messages.is_empty() {
            let why = "No prior user message available to rewind. Use /rewind <user_message_uuid>.";
            return Err(ProviderError(why.into()));
        }
        let mut why = "No rewind checkpoints are currently available for this session.".to_owned();
        for message in messages {
            match self.rewind_afresh(&message).await {
                Ok(done) if done["canRewind"] == true => return Ok(told(&message, &done)),
                Ok(done) => {
                    if let Some(error) = done["error"].as_str().filter(|why| !why.is_empty()) {
                        why = error.into();
                    }
                }
                Err(ProviderError(error)) => why = error,
            }
        }
        Err(ProviderError(why))
    }

    /// Claude Code only takes files back once it is started again, or at least Paseo thinks so.
    async fn rewind_afresh(&self, message: &str) -> Result<Value, ProviderError> {
        {
            let mut state = self.state.lock().await;
            state.outdated = state.helper.is_some();
        }
        self.renew().await;
        let done = self.helper().await?.rewind_files(message).await;
        if done.is_err() {
            let mut state = self.state.lock().await;
            state.outdated = state.helper.is_some();
        }
        done
    }
}

fn refused(message: &str, done: &Value) -> ProviderError {
    let why = done["error"].as_str().map(str::to_owned);
    ProviderError(why.unwrap_or_else(|| format!("No file checkpoint found for message {message}")))
}

/// Reads files where that keeps nobody waiting.
async fn in_files<T: Send + 'static>(
    read: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T, ProviderError> {
    let read = tokio::task::spawn_blocking(read).await;
    let read = read.map_err(|error| ProviderError(error.to_string()))?;
    read.map_err(unreadable)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn anchors(all: &[(&str, &str)]) -> Anchors {
        let mut anchors = Anchors::default();
        for (kind, id) in all {
            anchors.look(&json!({ "type": kind, "uuid": id }));
        }
        anchors
    }

    fn copy(last: &str, cut: Cut) -> Option<Way> {
        let last = last.into();
        Some(Way::Copy { last, cut })
    }

    #[test]
    fn a_copy_ends_with_claudes_last_words_before_the_message() {
        let anchors = anchors(&[
            ("user", "one"),
            ("assistant", "a"),
            ("assistant", "b"),
            ("user", "two"),
            ("user", "three"),
        ]);
        assert_eq!(anchors.way("one"), Some(Way::Anew));
        assert_eq!(anchors.way("two"), copy("b", Cut::AtTarget));
        let retained = Some("one".into());
        assert_eq!(anchors.way("three"), copy("b", Cut::After { retained }));
        assert_eq!(anchors.way("b"), None);
    }

    #[test]
    fn helpers_results_and_claude_codes_own_messages_begin_no_turn() {
        let mut anchors = anchors(&[("user", "one"), ("assistant", "a")]);
        let result = json!([{ "type": "tool_result" }]);
        for other in [
            json!({ "type": "assistant", "uuid": "b", "parent_tool_use_id": "call" }),
            json!({ "type": "assistant", "uuid": "b", "isSidechain": true }),
            json!({ "type": "user", "uuid": "b", "isMeta": true }),
            json!({ "type": "user", "uuid": "b", "message": { "content": result } }),
        ] {
            anchors.look(&other);
        }
        assert_eq!(anchors.names().collect::<Vec<_>>(), ["one"]);
        anchors.asked("two");
        assert_eq!(anchors.way("two"), copy("a", Cut::AtTarget));
    }

    #[test]
    fn a_rewind_is_typed_alone() {
        let prompt = |text: &str| Prompt {
            blocks: vec![Block::Typed(text.into())],
            ..Prompt::default()
        };
        assert_eq!(typed(&prompt(" /rewind ")).as_deref(), Some(""));
        assert_eq!(typed(&prompt("/rewind  a b")).as_deref(), Some("a b"));
        assert_eq!(typed(&prompt("/rewinds")), None);
        assert_eq!(typed(&prompt("please /rewind")), None);
    }

    #[test]
    fn only_a_whole_id_is_a_name() {
        assert!(is_name("52abae1e-4be9-4255-9135-b1e15c01aa8f"));
        assert!(is_name("52ABAE1E-4BE9-4255-9135-B1E15C01AA8F"));
        assert!(!is_name("52abae1e4be942559135b1e15c01aa8f"));
        assert!(!is_name("00000000-0000-0000-0000-000000000000"));
    }

    #[test]
    fn the_user_hears_what_changed() {
        assert_eq!(
            told("one", &json!({})),
            "Rewound tracked files to message one."
        );
        let done = json!({ "filesChanged": ["a"], "insertions": 0, "deletions": 2 });
        let text = "Rewound tracked files to message one (1 file, 0 insertions, 2 deletions).";
        assert_eq!(told("one", &done), text);
    }
}
