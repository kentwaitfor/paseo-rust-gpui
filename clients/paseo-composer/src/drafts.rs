//! What was written but not sent yet, for the next start of the app. In Paseo's shape.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use paseo_attachments::{Item, WorkspaceFile};
use paseo_client::chat::Picture;
use paseo_client::references::Kind;
use serde_json::{Map, Value, json};

const VERSION: u32 = 5;

/// So long it is known that a message was sent or deleted. By then every window has heard of it.
const REMEMBERED: Duration = Duration::from_secs(5 * 60);

/// The unsent messages to all agents.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drafts {
    all: Map<String, Value>,
    /// Their pictures by ID. The bytes have a place of their own.
    pictures: BTreeMap<String, Picture>,
}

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

    /// The name of its draft, which tells it from those of all daemons.
    pub fn key(self, host: &str) -> String {
        match self {
            Self::Agent(agent) => format!("agent:{host}:{agent}"),
            Self::New(draft) => format!("draft:{host}:{draft}"),
            Self::Workspace => Self::WORKSPACE.into(),
            Self::Fork(draft) => format!("{}:draft:{draft}", Self::WORKSPACE),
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

impl Drafts {
    /// The name to keep them under.
    pub const NAME: &str = "paseo-drafts";

    /// `bytes` finds those of a picture by its ID.
    pub fn read(kept: Option<&str>, bytes: impl Fn(&str) -> Option<Vec<u8>>) -> Self {
        let kept = kept.and_then(|kept| serde_json::from_str::<Value>(kept).ok());
        let mut kept = kept.unwrap_or_default();
        // An older or newer Paseo may mean something else by the same names.
        if kept["version"] != VERSION {
            return Self::default();
        }
        let Some(Value::Object(all)) = kept.pointer_mut("/state/drafts").map(Value::take) else {
            return Self::default();
        };
        let pictures = all.values().flat_map(pictures_of);
        let pictures = pictures.filter_map(|kept| {
            let text = |name| kept[name].as_str().map(str::to_owned);
            let id = text("id")?;
            let picture = Picture {
                name: text("fileName"),
                mime: text("mimeType")?,
                bytes: bytes(&id)?.into(),
                id: id.clone(),
            };
            Some((id, picture))
        });
        let pictures = pictures.collect();
        Self { all, pictures }
    }

    /// What there is after another window wrote `there`: the newest of each message. One that was
    /// sent or deleted counts too, so that it does not come back. `now` is the time since 1970.
    #[must_use]
    pub fn join(&self, there: Self, now: Duration) -> Self {
        let mut joined = self.clone();
        for (key, draft) in there.all {
            let is_newer = joined
                .all
                .get(&key)
                .is_none_or(|own| age(&draft) > age(own));
            if is_newer {
                joined.all.insert(key, draft);
            }
        }
        joined.pictures.extend(there.pictures);
        let over = milliseconds(now.saturating_sub(REMEMBERED));
        joined
            .all
            .retain(|_, draft| draft["lifecycle"] == "active" || age(draft).0 > over);
        joined.forget_pictures();
        joined
    }

    /// The keys of the drafts that are not as they were `before`.
    pub fn changed<'a>(&'a self, before: &'a Self) -> impl Iterator<Item = &'a String> {
        let all = self.all.iter();
        let changed = all.filter(|(key, draft)| before.all.get(*key) != Some(draft));
        changed.map(|(key, _)| key)
    }

    /// The bytes of a picture that goes with a message.
    pub fn picture(&self, id: &str) -> Option<&Arc<[u8]>> {
        self.pictures.get(id).map(|picture| &picture.bytes)
    }

    pub fn write(&self) -> String {
        let state = json!({ "drafts": self.all, "createModalDraft": null });
        json!({ "state": state, "version": VERSION }).to_string()
    }

    /// The bytes of each picture that goes with a message, by its ID.
    pub fn pictures(&self) -> impl Iterator<Item = (&str, &Arc<[u8]>)> {
        let pictures = self.pictures.iter();
        pictures.map(|(id, picture)| (&**id, &picture.bytes))
    }

    /// What was written, and what was added to it. Empty if there is nothing.
    pub fn of(&self, host: &str, whom: For<'_>) -> (&str, Vec<Item>) {
        self.at(&whom.key(host))
    }

    /// The same for the draft with this [`For::key`].
    pub fn at(&self, key: &str) -> (&str, Vec<Item>) {
        let draft = self.all.get(key);
        let draft = draft.filter(|draft| draft["lifecycle"] == "active");
        let Some(input) = draft.map(|draft| &draft["input"]) else {
            return ("", vec![]);
        };
        let items = input["attachments"].as_array().into_iter().flatten();
        (
            input["text"].as_str().unwrap_or_default(),
            items.filter_map(|kept| self.item(kept)).collect(),
        )
    }

    /// Takes over what there is now. `now` is the time since 1970.
    pub fn edit(&mut self, host: &str, whom: For<'_>, text: &str, items: &[Item], now: Duration) {
        let key = whom.key(host);
        let now = milliseconds(now);
        let kept: Vec<_> = items.iter().filter_map(|item| write(item, now)).collect();
        let is_empty = text.is_empty() && kept.is_empty();
        if is_empty && !self.all.contains_key(&key) {
            return;
        }
        for item in items {
            if let Item::Picture(picture) = item {
                self.pictures.insert(picture.id.clone(), picture.clone());
            }
        }
        let version = self
            .all
            .get(&key)
            .and_then(|draft| draft["version"].as_u64())
            .unwrap_or(0);
        let draft = json!({
            "input": { "text": text, "attachments": kept },
            "lifecycle": if is_empty { "abandoned" } else { "active" },
            "updatedAt": now, "version": version + 1,
        });
        self.all.insert(key, draft);
        self.forget_pictures();
    }

    /// Those that no message has any more.
    fn forget_pictures(&mut self) {
        let kept = self.all.values().flat_map(pictures_of);
        let kept: BTreeSet<_> = kept.filter_map(|picture| picture["id"].as_str()).collect();
        self.pictures.retain(|id, _| kept.contains(&**id));
    }

    /// `None` for what only Paseo itself can add, and for a picture whose bytes are gone.
    fn item(&self, kept: &Value) -> Option<Item> {
        if kept["kind"] == "image" {
            let picture = self.pictures.get(kept["metadata"]["id"].as_str()?);
            return picture.cloned().map(Item::Picture);
        }
        read(kept)
    }
}

fn milliseconds(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// When it was changed last, and how often before.
fn age(draft: &Value) -> (u64, u64) {
    let number = |name| draft[name].as_u64().unwrap_or(0);
    (number("updatedAt"), number("version"))
}

/// What a message says about its pictures.
fn pictures_of(draft: &Value) -> impl Iterator<Item = &Value> {
    let items = draft["input"]["attachments"].as_array();
    let pictures = items.into_iter().flatten();
    let pictures = pictures.filter(|item| item["kind"] == "image");
    pictures.map(|item| &item["metadata"])
}

/// `now` is in milliseconds since 1970.
fn write(item: &Item, now: u64) -> Option<Value> {
    match item {
        Item::Picture(picture) => Some(json!({ "kind": "image", "metadata": {
            "id": picture.id, "storageKey": picture.id, "mimeType": picture.mime,
            "fileName": picture.name, "byteSize": picture.bytes.len(), "createdAt": now,
        } })),
        // As in Paseo, it is gone after a restart.
        Item::Chat(_) | Item::Part(_) => None,
        Item::File(file) => Some(json!({ "kind": "file", "attachment": file })),
        Item::WorkspaceFile(file) => Some(json!({
            "kind": "workspace_file", "path": file.path(), "selection": { "kind": "whole_file" },
        })),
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

/// All but the pictures, which need their bytes.
fn read(kept: &Value) -> Option<Item> {
    let attachment = kept["attachment"].clone();
    match kept["kind"].as_str()? {
        "file" => serde_json::from_value(attachment).ok().map(Item::File),
        // Paseo can keep some lines of a file as well, but nothing there adds them.
        "workspace_file" if kept["selection"]["kind"] == "whole_file" => {
            WorkspaceFile::new(kept["path"].as_str()?).map(Item::WorkspaceFile)
        }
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
        let drafts = Drafts::read(Some(&drafts.write()), |_| None);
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
            Item::WorkspaceFile(WorkspaceFile::new("src/app.ts").unwrap()),
        ];
        let mut drafts = Drafts::default();
        drafts.edit("host", For::Agent("a"), "", &items, Duration::ZERO);
        let drafts = Drafts::read(Some(&drafts.write()), |_| None);
        assert_eq!(drafts.of("host", For::Agent("a")), ("", items.into()));
    }

    #[test]
    fn pictures_stay_with_their_message() {
        let picture = |id: &str| {
            Item::Picture(Picture {
                id: id.into(),
                name: Some("a.png".into()),
                mime: "image/png".into(),
                bytes: Arc::from(id.as_bytes()),
            })
        };
        let ids = |drafts: &Drafts| {
            let ids = drafts.pictures().map(|(id, _)| id.to_owned());
            ids.collect::<Vec<_>>()
        };
        let mut drafts = Drafts::default();
        let both = [picture("one"), picture("two")];
        drafts.edit("host", For::Agent("a"), "", &both, Duration::ZERO);
        drafts.edit("host", For::Agent("b"), "", &both[1..], Duration::ZERO);
        assert_eq!(drafts.of("host", For::Agent("a")).1, both);

        let text = drafts.write();
        let found = Drafts::read(Some(&text), |id| Some(id.into()));
        assert_eq!(found, drafts);
        // Without its bytes, there is no picture.
        let found = Drafts::read(Some(&text), |id| (id == "two").then(|| id.into()));
        assert_eq!(found.of("host", For::Agent("a")).1, both[1..]);

        drafts.edit("host", For::Agent("a"), "sent", &[], Duration::ZERO);
        assert_eq!(ids(&drafts), ["two"]);
        drafts.edit("host", For::Agent("b"), "", &[], Duration::ZERO);
        assert_eq!(ids(&drafts), [""; 0]);
    }

    #[test]
    fn the_newest_of_each_message_wins() {
        let at = Duration::from_secs;
        let (a, b, c) = (For::Agent("a"), For::Agent("b"), For::Agent("c"));
        let mut one = Drafts::default();
        one.edit("host", a, "both", &[], at(1000));
        one.edit("host", b, "sent soon", &[], at(1000));
        let mut other = Drafts::read(Some(&one.write()), |_| None);

        one.edit("host", a, "older", &[], at(1001));
        one.edit("host", b, "", &[], at(1001));
        other.edit("host", a, "newer", &[], at(1002));
        other.edit("host", c, "only here", &[], at(1002));
        for joined in [
            one.join(other.clone(), at(1003)),
            other.join(one.clone(), at(1003)),
        ] {
            assert_eq!(joined.of("host", a).0, "newer");
            assert_eq!(joined.of("host", b).0, "");
            assert_eq!(joined.of("host", c).0, "only here");
            assert!(joined.write().contains("agent:host:b"));
            // Later nobody asks for it any more.
            let later = joined.join(Drafts::default(), at(1001) + REMEMBERED);
            assert!(!later.write().contains("agent:host:b"));
            assert_eq!(later.of("host", a).0, "newer");
        }
    }

    #[test]
    fn it_starts_anew_where_it_does_not_understand() {
        for kept in [
            None,
            Some(""),
            Some("7"),
            Some(r#"{"version":4,"state":{}}"#),
        ] {
            assert_eq!(Drafts::read(kept, |_| None), Drafts::default());
        }
        let sent = json!({
            "version": 5,
            "state": { "drafts": { "agent:host:a": {
                "input": { "text": "old", "attachments": [] }, "lifecycle": "sent",
            } } },
        });
        assert_eq!(
            Drafts::read(Some(&sent.to_string()), |_| None)
                .of("host", For::Agent("a"))
                .0,
            ""
        );
    }
}
