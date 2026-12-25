//! What was written but not sent yet, for the next start of the app. In Paseo's shape.

use std::time::Duration;

use paseo_attachments::Item;
use paseo_client::references::Kind;
use serde_json::{Map, Value, json};

const VERSION: u32 = 5;

/// The unsent messages to all agents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drafts(Map<String, Value>);

/// For whom something was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For<'a> {
    Agent(&'a str),
    /// An agent that is not there yet, by the client's name for it.
    New(&'a str),
    /// The first agent of a new workspace. As in Paseo, all daemons share it.
    Workspace,
    /// The same for one that goes on from another chat, which has a name as in [`For::New`].
    Fork(&'a str),
}

impl For<'_> {
    /// Tells it from all others.
    const WORKSPACE: &str = "new-workspace";

    /// Its ID, which is the same for all new workspaces that are no forks.
    pub const fn id(&self) -> &str {
        match self {
            Self::Agent(id) | Self::New(id) | Self::Fork(id) => id,
            Self::Workspace => Self::WORKSPACE,
        }
    }
}

/// A name for an agent that is not there yet, in Paseo's shape. `now` is the time since 1970.
pub fn new_draft(now: Duration) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    const LENGTH: usize = 9;

    let mut random = uuid::Uuid::new_v4().as_u128();
    let mut digit = || {
        let digit = DIGITS[(random % 36) as usize];
        random /= 36;
        char::from(digit)
    };
    let end: String = (0..LENGTH).map(|_| digit()).collect();
    format!("draft_msg_{}_{end}", now.as_millis())
}

fn key(host: &str, whom: For<'_>) -> String {
    match whom {
        For::Agent(agent) => format!("agent:{host}:{agent}"),
        For::New(draft) => format!("draft:{host}:{draft}"),
        For::Workspace => For::WORKSPACE.into(),
        For::Fork(draft) => format!("{}:draft:{draft}", For::WORKSPACE),
    }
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

    /// What was written, and what was added to it. Empty if there is nothing.
    pub fn of(&self, host: &str, whom: For<'_>) -> (&str, Vec<Item>) {
        let draft = self.0.get(&key(host, whom));
        let draft = draft.filter(|draft| draft["lifecycle"] == "active");
        let Some(input) = draft.map(|draft| &draft["input"]) else {
            return ("", vec![]);
        };
        let items = input["attachments"].as_array().into_iter().flatten();
        (
            input["text"].as_str().unwrap_or_default(),
            items.filter_map(read).collect(),
        )
    }

    /// Takes over what there is now. `now` is the time since 1970.
    pub fn edit(&mut self, host: &str, whom: For<'_>, text: &str, items: &[Item], now: Duration) {
        let key = key(host, whom);
        let items: Vec<_> = items.iter().filter_map(write).collect();
        if text.is_empty() && items.is_empty() {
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
            "input": { "text": text, "attachments": items },
            "lifecycle": "active", "updatedAt": now, "version": version + 1,
        });
        self.0.insert(key, draft);
    }
}

fn write(item: &Item) -> Option<Value> {
    match item {
        // Only its bytes would help, and there is no place for them yet.
        Item::Picture(_) => None,
        // As in Paseo, it is gone after a restart.
        Item::Chat(_) => None,
        Item::File(file) => Some(json!({ "kind": "file", "attachment": file })),
        Item::Returned(attachment) => {
            Some(json!({ "kind": "agent_attachment", "attachment": attachment }))
        }
        Item::Reference(found) => {
            let kind = match found.kind {
                Kind::Issue => "forge_issue",
                Kind::ChangeRequest => "forge_change_request",
            };
            Some(json!({ "kind": kind, "item": found }))
        }
    }
}

/// `None` for what only Paseo itself can add.
fn read(kept: &Value) -> Option<Item> {
    let attachment = kept["attachment"].clone();
    match kept["kind"].as_str()? {
        "file" => serde_json::from_value(attachment).ok().map(Item::File),
        "agent_attachment" => {
            let attachment = serde_json::from_value(attachment);
            attachment.ok().map(Item::Returned)
        }
        // The last two are the names of older versions.
        "forge_issue" | "forge_change_request" | "github_issue" | "github_pr" => {
            let found = serde_json::from_value(kept["item"].clone());
            found.ok().map(Item::Reference)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_what_it_wrote() {
        let mut drafts = Drafts::default();
        let now = Duration::from_millis(7);
        drafts.edit("host", For::Agent("a"), "hello", &[], now);
        drafts.edit("host", For::Agent("b"), "gone", &[], now);
        drafts.edit("host", For::Agent("b"), "", &[], now);
        let drafts = Drafts::read(Some(&drafts.write()));
        assert_eq!(drafts.of("host", For::Agent("a")).0, "hello");
        assert_eq!(drafts.of("host", For::Agent("b")).0, "");
        assert_eq!(drafts.of("other", For::Agent("a")).0, "");
        assert_eq!(drafts.of("host", For::New("a")).0, "");
    }

    #[test]
    fn all_daemons_share_the_draft_for_a_new_workspace() {
        let mut drafts = Drafts::default();
        drafts.edit("host", For::Workspace, "hello", &[], Duration::ZERO);
        assert_eq!(drafts.of("other", For::Workspace).0, "hello");
        assert_eq!(drafts.of("host", For::New("new-workspace")).0, "");
        assert_eq!(drafts.of("host", For::Fork("a")).0, "");
        drafts.edit("host", For::Fork("a"), "on", &[], Duration::ZERO);
        assert_eq!(drafts.of("other", For::Fork("a")).0, "on");
        assert_eq!(drafts.of("other", For::Workspace).0, "hello");
    }

    #[test]
    fn files_stay_with_their_message() {
        let file = json!({
            "type": "uploaded_file", "id": "f", "fileName": "a.csv", "mimeType": "text/csv",
            "size": 1, "path": "/there/a.csv",
        });
        let issue = json!({
            "kind": "issue", "forge": "github", "number": 7, "title": "Fix it", "body": null,
            "url": "https://github.com/a/b/issues/7",
        });
        let items = [
            Item::File(serde_json::from_value(file.clone()).unwrap()),
            Item::Returned(serde_json::from_value(file).unwrap()),
            Item::Reference(serde_json::from_value(issue).unwrap()),
        ];
        let mut drafts = Drafts::default();
        drafts.edit("host", For::Agent("a"), "", &items, Duration::ZERO);
        let drafts = Drafts::read(Some(&drafts.write()));
        assert_eq!(drafts.of("host", For::Agent("a")), ("", items.into()));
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
        assert_eq!(
            Drafts::read(Some(&sent.to_string()))
                .of("host", For::Agent("a"))
                .0,
            ""
        );
    }
}
