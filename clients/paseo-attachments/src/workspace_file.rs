//! A file of the workspace that goes with a message. The agent can read it there, so only its path
//! is sent.

use paseo_protocol::AgentAttachmentText;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceFile {
    path: String,
}

impl WorkspaceFile {
    /// `path` is in the workspace, or a whole one if the file is elsewhere. `None` if it is empty.
    pub fn new(path: &str) -> Option<Self> {
        if path.trim().is_empty() {
            return None;
        }
        let path = path.trim();
        let path = path.strip_prefix("./").unwrap_or(path);
        Some(Self { path: path.into() })
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub(crate) fn key(&self) -> String {
        format!("workspace-file:{}", self.path)
    }

    /// The daemon has no kind of its own for it, so it is a text like any other.
    pub(crate) fn attachment(&self) -> AgentAttachmentText {
        let name = self.path.rsplit('/').next().unwrap_or(&self.path);
        AgentAttachmentText {
            r#type: Default::default(),
            mime_type: Default::default(),
            context_kind: None,
            title: Some(Some(name.into())),
            text: format!("Workspace file: {}", self.path),
            external_resource: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use paseo_protocol::AgentAttachment;
    use serde_json::json;

    use super::*;
    use crate::{Basket, Item, split};

    fn file(path: &str) -> Item {
        Item::WorkspaceFile(WorkspaceFile::new(path).unwrap())
    }

    #[test]
    fn only_its_path_is_sent() {
        let (_, sent) = split(vec![file(" ./src/app.ts ")]);
        let text = json!({
            "type": "text", "mimeType": "text/plain", "title": "app.ts",
            "text": "Workspace file: src/app.ts",
        });
        let text: AgentAttachment = serde_json::from_value(text).unwrap();
        assert_eq!(sent, [text]);
        assert_eq!(WorkspaceFile::new("  "), None);
    }

    #[test]
    fn it_looks_like_the_one_that_is_sent() {
        let mut basket = Basket::new(vec![file("src/app.ts")]);
        let entry = basket.entries().remove(0);
        assert_eq!((&*entry.title, &*entry.label), ("app.ts", "TS"));
        assert_eq!(entry.detail.as_deref(), Some("src/app.ts"));
        let label = entry.remove_label.as_deref();
        assert_eq!(label, Some("Remove file attachment"));
        assert!(!entry.opens);
        assert!(basket.remove(&entry.key).is_some());
    }

    #[test]
    fn a_message_has_each_file_once() {
        let mut basket = Basket::new(vec![file("src/app.ts")]);
        basket.add([file("./src/app.ts"), file("app.ts"), file("app.ts")]);
        assert_eq!(basket.items(), [file("src/app.ts"), file("app.ts")]);
    }
}
