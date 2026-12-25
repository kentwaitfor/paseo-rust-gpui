//! What Paseo writes down about a worktree that it made.

use serde_json::{Value, json};

use super::branch_name;

/// The file, seen from the worktree's own Git folder.
pub const NOTE: &str = "paseo/worktree.json";

#[derive(Debug, Clone, PartialEq)]
pub struct Note(Value);

impl Note {
    /// The note about a worktree with `branch`, which started at `base`. If nobody chose the name of the
    /// branch, it can get a better one later.
    pub fn new(branch: &str, base: &str, can_be_named: bool) -> Self {
        let Self(mut note) = Self::again(Some(branch), base, Some(base));
        if can_be_named {
            note["version"] = 2.into();
            note["firstAgentBranchAutoName"] =
                json!({ "status": "pending", "placeholderBranchName": branch });
        }
        Self(note)
    }

    /// The note about a worktree that was made again, with `branch` or with a commit. `known` is the full name
    /// of its base if that is still there.
    pub fn again(branch: Option<&str>, base: &str, known: Option<&str>) -> Self {
        let mut note = json!({ "version": 1, "baseRefName": branch_name(base) });
        if let Some(known) = known {
            note["baseRef"] = known.into();
        }
        if let Some(branch) = branch {
            note["changeRequestLookupTarget"] =
                json!({ "headRef": branch, "localBranchName": branch });
        }
        Self(note)
    }

    /// Remembers where the files came from, because the user does not trust them.
    pub fn from_untrusted(mut self, source: &Value) -> Self {
        self.0["untrustedSource"] = source.clone();
        self
    }

    /// `None` if this is not such a note.
    pub fn read(text: &str) -> Option<Self> {
        let note = Self(serde_json::from_str(text).ok()?);
        let is_known = matches!(note.0["version"].as_u64(), Some(1 | 2));
        let has_base = note.text("baseRefName").is_some();
        (is_known && has_base).then_some(note)
    }

    /// What the worktree is compared with. Old notes only have the name of a branch.
    pub fn base(&self) -> Option<&str> {
        self.text("baseRef").or_else(|| self.text("baseRefName"))
    }

    pub fn with_base(mut self, base: &str) -> Self {
        self.0["baseRefName"] = branch_name(base).into();
        self.0["baseRef"] = base.into();
        self
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.0[name].as_str().filter(|text| !text.is_empty())
    }
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "{:#}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_can_change_and_the_rest_stays() {
        let note = Note::new("side", "refs/remotes/up/main", true);
        assert_eq!(note.base(), Some("refs/remotes/up/main"));
        let other = Note::read(&note.to_string()).unwrap();
        let other = other.with_base("refs/heads/next");
        assert_eq!(other.base(), Some("refs/heads/next"));
        assert_eq!(other.0["baseRefName"], "next");
        assert_eq!(
            other.0["firstAgentBranchAutoName"],
            note.0["firstAgentBranchAutoName"]
        );
    }

    #[test]
    fn an_old_note_has_a_name_and_other_files_are_no_notes() {
        let old = Note::read(r#"{"version":1,"baseRefName":"main"}"#).unwrap();
        assert_eq!(old.base(), Some("main"));
        for text in [
            "",
            "[]",
            r#"{"version":3,"baseRefName":"main"}"#,
            r#"{"version":1}"#,
        ] {
            assert_eq!(Note::read(text), None);
        }
    }
}
