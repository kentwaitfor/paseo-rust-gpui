//! Which changes comments belong to.

use std::fmt::Write;

use paseo_protocol::ReviewAttachmentMode;

/// The comments of one comparison in one workspace are kept under this.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub(crate) String);

impl Key {
    /// The folder counts only if the workspace has no name.
    pub fn new(
        host: &str,
        workspace: Option<&str>,
        folder: &str,
        mode: ReviewAttachmentMode,
        base: Option<&str>,
        ignores_spaces: bool,
    ) -> Self {
        let workspace = workspace.map(str::trim).filter(|name| !name.is_empty());
        let place = match workspace {
            Some(workspace) => format!("workspace={}", encoded(workspace)),
            None => format!("cwd={}", encoded(without_slashes(folder))),
        };
        let mode = match mode {
            ReviewAttachmentMode::Uncommitted => "uncommitted",
            ReviewAttachmentMode::Base => "base",
            ReviewAttachmentMode::All => "all",
        };
        let (host, base) = (encoded(host), encoded(base.unwrap_or_default()));
        Self(format!(
            "review:server={host}:{place}:mode={mode}:base={base}:ignoreWhitespace={ignores_spaces}"
        ))
    }

    /// One that [`as_str`](Self::as_str) told.
    pub fn known(text: &str) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn without_slashes(folder: &str) -> &str {
    match folder.trim() {
        "/" => "/",
        folder => folder.trim_end_matches('/'),
    }
}

/// As `encodeURIComponent` does in a browser.
fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.trim().bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_everything_that_changes_the_lines() {
        use ReviewAttachmentMode::Base;
        let named = Key::new(
            " local ",
            Some(" workspace-1 "),
            "/repo",
            Base,
            Some(" main "),
            false,
        );
        assert_eq!(
            named.as_str(),
            "review:server=local:workspace=workspace-1:mode=base:base=main:ignoreWhitespace=false"
        );
        let other = Key::new(
            "local",
            Some("workspace-1"),
            "/repo",
            Base,
            Some("main"),
            true,
        );
        assert_ne!(named, other);
        let unnamed = Key::new("local", None, "/repo/", Base, Some("main"), false);
        assert_eq!(
            unnamed.as_str(),
            "review:server=local:cwd=%2Frepo:mode=base:base=main:ignoreWhitespace=false"
        );
        let root = Key::new(
            "ä b",
            Some(" "),
            " / ",
            ReviewAttachmentMode::All,
            None,
            false,
        );
        assert_eq!(
            root.as_str(),
            "review:server=%C3%A4%20b:cwd=%2F:mode=all:base=:ignoreWhitespace=false"
        );
    }
}
