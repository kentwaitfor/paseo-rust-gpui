//! What Paseo writes down about a worktree that it made.

use std::num::NonZeroU64;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{Offered, branch_name};

/// The file, seen from the worktree's own Git folder.
pub const NOTE: &str = "paseo/worktree.json";
/// No note is longer. In bytes.
pub const LONGEST_NOTE: usize = 64 * 1024;

/// A note by Paseo's rules. What Paseo does not know is left out, as Paseo does it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    version: u64,
    base_ref_name: Text,
    #[serde(flatten)]
    more: More,
    #[serde(flatten)]
    newer: Newer,
}

/// What a note may also have.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct More {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    base_ref: Option<Text>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    change_request_lookup_target: Option<Target>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    worktree_manager_plugin_id: Option<Text>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    untrusted_source: Option<Source>,
}

/// What only a note of version 2 may have.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Newer {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    first_agent_branch_auto_name: Option<AutoName>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    runtime: Option<Runtime>,
}

/// Where the pull request of the branch is looked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    head_ref: Text,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    head_repository_owner: Option<Text>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    change_request_number: Option<NonZeroU64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    local_branch_name: Option<Text>,
}

/// Somebody else's repository, from which the code comes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    kind: SourceKind,
    forge: Text,
    number: NonZeroU64,
    head_repository: Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SourceKind {
    ChangeRequest,
}

impl Source {
    /// `None` without a number or a name.
    pub fn of_pull_request(forge: &str, number: u64, repository: &str) -> Option<Self> {
        Some(Self {
            kind: SourceKind::ChangeRequest,
            forge: Text::try_from(forge.to_owned()).ok()?,
            number: NonZeroU64::new(number)?,
            head_repository: Text::try_from(repository.to_owned()).ok()?,
        })
    }

    /// The kind of code host.
    pub fn forge(&self) -> &str {
        &self.forge.0
    }

    /// The number of the pull request.
    pub fn number(&self) -> u64 {
        self.number.get()
    }

    pub fn head_repository(&self) -> &str {
        &self.head_repository.0
    }

    /// Why nothing of a project runs before the user allows it. Clients show this text.
    pub fn warning(&self) -> String {
        let request = if self.forge() == "gitlab" { "MR" } else { "PR" };
        let (number, repository) = (self.number, self.head_repository());
        format!(
            "Scripts are blocked for {request} #{number} from {repository}. Run setup to allow them."
        )
    }
}

/// Whether the branch got its name from the first agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum AutoName {
    Pending {
        placeholder_branch_name: Text,
    },
    Attempted {
        placeholder_branch_name: Text,
        attempted_at: Text,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Runtime {
    worktree_port: NonZeroU64,
}

/// A text that is not empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
struct Text(String);

impl TryFrom<String> for Text {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        match text.is_empty() {
            true => Err("expected a text that is not empty"),
            false => Ok(Self(text)),
        }
    }
}

/// A field that is there must have a value.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// This is not a note.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct BadNote(#[from] serde_json::Error);

impl Note {
    /// The note about a worktree with `branch`, which started at `base`. If nobody chose the name of the
    /// branch, it can get a better one later.
    pub fn new(branch: &str, base: &str, can_be_named: bool) -> Self {
        let mut note = Self::again(Some(branch), base, Some(base));
        if can_be_named {
            note.version = 2;
            note.newer.first_agent_branch_auto_name = Some(AutoName::Pending {
                placeholder_branch_name: Text(branch.to_owned()),
            });
        }
        note
    }

    /// The note about a worktree that was made again, with `branch` or with a commit. `known` is the full name
    /// of its base if that is still there.
    pub fn again(branch: Option<&str>, base: &str, known: Option<&str>) -> Self {
        let text = |text: &str| Text(text.to_owned());
        Self {
            version: 1,
            base_ref_name: text(branch_name(base)),
            more: More {
                base_ref: known.map(text),
                change_request_lookup_target: branch.map(Target::of),
                ..More::default()
            },
            newer: Newer::default(),
        }
    }

    /// The note about a worktree with the branch of a pull request. `branch` is its name here.
    pub fn offered(offered: &Offered, branch: &str, base: &str, known: Option<&str>) -> Self {
        let mut note = Self::again(Some(branch), base, known);
        let owner = offered.fork.as_ref().and_then(|fork| fork.owner.clone());
        if let Some(target) = &mut note.more.change_request_lookup_target {
            target.head_ref = Text(offered.head.clone());
            target.head_repository_owner = owner.and_then(|owner| Text::try_from(owner).ok());
            target.change_request_number = NonZeroU64::new(offered.number);
        }
        note
    }

    /// Remembers where the files came from, because the user does not trust them.
    pub fn untrusted(mut self, source: Option<Source>) -> Self {
        self.more.untrusted_source = source;
        self
    }

    /// The same with a source that was saved with a workspace.
    pub fn from_untrusted(mut self, source: &Value) -> Result<Self, BadNote> {
        self.more.untrusted_source = Some(Source::deserialize(source)?);
        Ok(self)
    }

    pub fn read(text: &str) -> Result<Self, BadNote> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct First {
            version: u64,
            base_ref_name: Text,
        }
        // Of a field that is there twice, the last one counts.
        let all: Value = serde_json::from_str(text)?;
        let first = First::deserialize(&all)?;
        Ok(Self {
            version: first.version,
            base_ref_name: first.base_ref_name,
            more: More::deserialize(&all)?,
            newer: match first.version {
                1 => Newer::default(),
                2 => Newer::deserialize(&all)?,
                _ => return Err(serde_json::Error::custom("expected version 1 or 2").into()),
            },
        })
    }

    /// What the worktree is compared with. Old notes only have the name of a branch.
    pub fn base(&self) -> &str {
        &self.more.base_ref.as_ref().unwrap_or(&self.base_ref_name).0
    }

    pub fn with_base(mut self, base: &str) -> Self {
        self.base_ref_name = Text(branch_name(base).to_owned());
        self.more.base_ref = Some(Text(base.to_owned()));
        self
    }

    /// The port that is kept for the programs of the worktree.
    pub fn port(&self) -> Option<NonZeroU64> {
        self.newer.runtime.as_ref().map(|kept| kept.worktree_port)
    }

    pub fn with_port(mut self, worktree_port: NonZeroU64) -> Self {
        self.version = 2;
        self.newer.runtime = Some(Runtime { worktree_port });
        self
    }

    /// The name of the branch, if it can get a better one from the first agent.
    pub fn placeholder(&self) -> Option<&str> {
        match self.newer.first_agent_branch_auto_name.as_ref()? {
            AutoName::Pending {
                placeholder_branch_name: name,
            } => Some(&name.0),
            AutoName::Attempted { .. } => None,
        }
    }

    /// The note once somebody looks for a better name, because that happens only once. `None` if that was so
    /// before.
    pub fn attempted(mut self, at: &str) -> Option<Self> {
        let placeholder = Text(self.placeholder()?.to_owned());
        self.newer.first_agent_branch_auto_name = Some(AutoName::Attempted {
            placeholder_branch_name: placeholder,
            attempted_at: Text(at.to_owned()),
        });
        Some(self)
    }

    /// Whose files these are, if the user does not trust them.
    pub fn untrusted_source(&self) -> Option<&Source> {
        self.more.untrusted_source.as_ref()
    }

    /// The note after the user allowed the code to run. `None` if that was so before.
    pub fn trusted(mut self) -> Option<Self> {
        self.more.untrusted_source.take().map(|_| self)
    }

    /// The note with the branch that the worktree was made for. Paseo did not always write that down.
    /// `None` if the note says it, or if there is no branch.
    pub fn with_branch(mut self, branch: &str) -> Option<Self> {
        let target = &mut self.more.change_request_lookup_target;
        if target.is_some() || branch.is_empty() {
            return None;
        }
        *target = Some(Target::of(branch));
        Some(self)
    }

    /// The note after the branch got another name. `None` if it says nothing about this branch.
    pub fn renamed(mut self, before: &str, now: &str) -> Option<Self> {
        let target = self.more.change_request_lookup_target.as_mut()?;
        if !target.is_of(before) {
            return None;
        }
        let is_own = target.head_repository_owner.is_none();
        if target.head_ref.0 == before && is_own && target.change_request_number.is_none() {
            target.head_ref = Text(now.to_owned());
        }
        target.local_branch_name = Some(Text(now.to_owned()));
        Some(self)
    }
}

impl Target {
    /// A branch of the repository itself.
    fn of(branch: &str) -> Self {
        let branch = Text(branch.to_owned());
        Self {
            head_ref: branch.clone(),
            head_repository_owner: None,
            change_request_number: None,
            local_branch_name: Some(branch),
        }
    }

    fn is_of(&self, branch: &str) -> bool {
        if let Some(local) = &self.local_branch_name {
            return local.0 == branch;
        }
        // Older notes do not have the name of the branch here.
        let Some(owner) = &self.head_repository_owner else {
            return self.head_ref.0 == branch;
        };
        let is_from = |owner: &str| {
            let rest = branch.strip_prefix(owner);
            rest.and_then(|rest| rest.strip_prefix('/')) == Some(&self.head_ref.0)
        };
        let usual = owner.0.trim().to_lowercase();
        let is_usual =
            |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        is_from(&owner.0) || (!usual.is_empty() && usual.bytes().all(is_usual) && is_from(&usual))
    }
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = serde_json::to_string_pretty(self).map_err(|_| std::fmt::Error)?;
        writeln!(f, "{text}")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_base_can_change_and_the_rest_stays() {
        let note = Note::new("side", "refs/remotes/up/main", true);
        assert_eq!(note.base(), "refs/remotes/up/main");
        let other = Note::read(&note.to_string()).unwrap();
        assert_eq!(other, note);
        let other = other.with_base("refs/heads/next");
        assert_eq!(other.base(), "refs/heads/next");
        assert_eq!(other.base_ref_name.0, "next");
        assert_eq!(other.newer, note.newer);
    }

    #[test]
    fn a_note_is_written_as_paseo_does_it() {
        let text = r#"{
  "version": 2,
  "baseRefName": "main",
  "baseRef": "refs/heads/main",
  "changeRequestLookupTarget": {
    "headRef": "a",
    "localBranchName": "a"
  },
  "untrustedSource": {
    "kind": "change_request",
    "forge": "github",
    "number": 4,
    "headRepository": "some/one"
  },
  "firstAgentBranchAutoName": {
    "status": "attempted",
    "placeholderBranchName": "a",
    "attemptedAt": "2026-01-02T00:00:00.000Z"
  },
  "runtime": {
    "worktreePort": 4000
  }
}
"#;
        assert_eq!(Note::read(text).unwrap().to_string(), text);
    }

    #[test]
    fn a_port_and_the_users_trust_are_noted() {
        let source =
            r#"{"kind":"change_request","forge":"github","number":4,"headRepository":"a/b"}"#;
        let text = format!(r#"{{"version":1,"baseRefName":"main","untrustedSource":{source}}}"#);
        let port = NonZeroU64::new(4000).unwrap();
        let note = Note::read(&text).unwrap();
        assert_eq!(note.port(), None);
        let note = Note::read(&note.with_port(port).to_string()).unwrap();
        assert_eq!((note.version, note.port()), (2, Some(port)));
        let note = note.trusted().unwrap();
        assert_eq!(note.trusted(), None);
    }

    #[test]
    fn older_notes_have_less_and_ignore_what_is_new() {
        let old = r#"{"version":1,"baseRefName":"main","runtime":{"worktreePort":0},"x":1}"#;
        let old = Note::read(old).unwrap();
        assert_eq!(old.base(), "main");
        assert_eq!(old.newer, Newer::default());
    }

    #[test]
    fn damaged_notes_are_no_notes() {
        for text in [
            "",
            "{",
            "[]",
            r#"{"version":3,"baseRefName":"main"}"#,
            r#"{"version":1}"#,
            r#"{"version":1,"baseRefName":""}"#,
            r#"{"version":1,"baseRefName":"main","baseRef":null}"#,
            r#"{"version":1,"baseRefName":"main","changeRequestLookupTarget":{}}"#,
            r#"{"version":2,"baseRefName":"main","runtime":{"worktreePort":0}}"#,
        ] {
            assert!(Note::read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_new_name_of_the_branch_is_noted() {
        let note = |target: &str| {
            let start = r#"{"version":1,"baseRefName":"main","changeRequestLookupTarget":"#;
            Note::read(&format!("{start}{target}}}")).unwrap()
        };
        let own = Note::new("a", "main", false).renamed("a", "b");
        assert_eq!(own, Some(Note::new("b", "main", false)));
        assert_eq!(Note::new("a", "main", false).renamed("c", "b"), None);
        let other = r#"{"headRef":"a","headRepositoryOwner":"Some-One"}"#;
        assert_eq!(note(other).renamed("a", "b"), None);
        for before in ["Some-One/a", "some-one/a"] {
            let expected =
                r#"{"headRef":"a","headRepositoryOwner":"Some-One","localBranchName":"b"}"#;
            assert_eq!(note(other).renamed(before, "b"), Some(note(expected)));
        }
    }

    #[test]
    fn an_older_note_gets_its_branch_once() {
        let old = r#"{"version":1,"baseRefName":"main","baseRef":"main"}"#;
        let old = Note::read(old).unwrap();
        assert_eq!(old.clone().with_branch(""), None);
        let now = old.with_branch("a").unwrap();
        assert_eq!(now, Note::new("a", "main", false));
        assert_eq!(now.with_branch("b"), None);
    }

    #[test]
    fn a_better_name_is_looked_for_only_once() {
        assert_eq!(Note::new("a", "main", false).placeholder(), None);
        let note = Note::new("a", "main", true);
        assert_eq!(note.placeholder(), Some("a"));
        let note = note.attempted("now").unwrap();
        assert_eq!(note.placeholder(), None);
        let expected = json!({
            "status": "attempted", "placeholderBranchName": "a", "attemptedAt": "now",
        });
        let written: Value = serde_json::from_str(&note.to_string()).unwrap();
        assert_eq!(written["firstAgentBranchAutoName"], expected);
        assert_eq!(note.attempted("later"), None);
    }
}
