//! What a message has that is sent already.

use paseo_client::chat::Image;
use paseo_protocol::{AgentAttachment, AgentAttachmentText};

use crate::entry::{Entry, Glyph, Kind, Source, There};
use crate::files::file_type;

/// The pictures come first.
pub fn sent(images: &[Image], attachments: &[AgentAttachment]) -> Vec<Entry> {
    let images = images.iter().map(picture);
    let attachments = attachments.iter().enumerate();
    images
        .chain(attachments.map(|(at, one)| other(one, at)))
        .collect()
}

fn picture(image: &Image) -> Entry {
    match image {
        Image::Own(own) => Entry::picture(
            format!("image:{}", own.id),
            Source::Here(own.clone()),
            own.name.as_deref(),
            &own.mime,
        ),
        Image::Uploaded(there) => Entry::picture(
            format!("image:{}", there.id),
            Source::Daemon(There::at(there.path.as_str())),
            Some(&there.file_name),
            &there.mime_type,
        ),
    }
}

/// "MR !3" on GitLab, and "PR #3" everywhere else.
pub(crate) fn change_request(forge: Option<&str>, number: i64) -> String {
    match forge {
        Some("gitlab") => format!("MR !{number}"),
        _ => format!("PR #{number}"),
    }
}

pub(crate) fn other(attachment: &AgentAttachment, at: usize) -> Entry {
    let (key, glyph, title, label) = match attachment {
        AgentAttachment::ForgeChangeRequest(one) => (
            format!("forge_change_request:{}", one.number),
            Glyph::ChangeRequest,
            &one.title,
            change_request(one.forge.as_deref(), one.number),
        ),
        AgentAttachment::GithubPr(one) => (
            format!("github_pr:{}", one.number),
            Glyph::ChangeRequest,
            &one.title,
            change_request(None, one.number),
        ),
        AgentAttachment::ForgeIssue(one) => (
            format!("forge_issue:{}", one.number),
            Glyph::Issue,
            &one.title,
            format!("Issue #{}", one.number),
        ),
        AgentAttachment::GithubIssue(one) => (
            format!("github_issue:{}", one.number),
            Glyph::Issue,
            &one.title,
            format!("Issue #{}", one.number),
        ),
        AgentAttachment::Review(one) => {
            let label = match one.comments.len() {
                1 => "1 comment".into(),
                many => format!("{many} comments"),
            };
            let key = format!("review:{at}");
            return Entry::plain(key, Glyph::Review, "Review", &label);
        }
        AgentAttachment::Text(one) => return text(one, format!("text:{at}")),
        AgentAttachment::UploadedFile(one) => {
            let name = &one.file_name;
            let label = file_type(name).unwrap_or_else(|| "File".into());
            return Entry {
                kind: Kind::of_file(name, &label),
                ..Entry::plain(format!("uploaded_file:{at}"), Glyph::File, name, &label)
            };
        }
    };
    Entry::plain(key, glyph, title, &label)
}

fn text(text: &AgentAttachmentText, key: String) -> Entry {
    if let Some(there) = &text.external_resource {
        let whole = format!("{} {}", there.provider_label, there.identifier);
        return Entry {
            label: there.identifier.trim().into(),
            detail: Some(whole),
            ..Entry::plain(key, Glyph::Issue, &there.title, "")
        };
    }
    let title = text.title.as_ref().and_then(Option::as_deref);
    if let Some(place) = title.and_then(|title| workspace_file(text, title)) {
        let title = title.unwrap_or_default();
        return Entry {
            detail: Some(place),
            kind: Kind::of_file(title, ""),
            ..Entry::plain(
                key,
                Glyph::File,
                title,
                &file_type(title).unwrap_or_default(),
            )
        };
    }
    let label = match text.context_kind.as_deref() {
        Some("chat_history") => "Previous conversation",
        _ => "Text",
    };
    Entry::plain(key, Glyph::File, title.unwrap_or("Text attachment"), label)
}

/// Where a file of the workspace is, and which of its lines were meant. It is sent as a text like
/// any other, so only one that looks exactly like it counts.
fn workspace_file(text: &AgentAttachmentText, title: &str) -> Option<String> {
    if text
        .context_kind
        .as_ref()
        .is_some_and(|kind| !kind.is_empty())
    {
        return None;
    }
    let said = text.text.strip_prefix("Workspace file: ")?;
    let (path, lines) = match said.split_once('\n') {
        Some((path, lines)) => (path, Some(lines.strip_prefix("Lines: ")?)),
        None => (said, None),
    };
    if path.is_empty() || path.rsplit('/').next() != Some(title) {
        return None;
    }
    let Some(lines) = lines else {
        return Some(path.into());
    };
    let (first, last) = lines.split_once('-')?;
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|one| one.is_ascii_digit());
    (is_number(first) && is_number(last)).then(|| format!("{path} · {first}-{last}"))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(attachment: Value) -> Entry {
        let attachment = serde_json::from_value(attachment).expect("an attachment");
        let mut entries = sent(&[], &[attachment]);
        entries.remove(0)
    }

    fn looks(attachment: Value) -> [String; 3] {
        let entry = read(attachment);
        let kind = match entry.kind {
            Kind::Picture => "a picture".into(),
            Kind::File(kind) => format!("a {kind}"),
            Kind::Other(name) => name,
        };
        [entry.title, entry.label, kind]
    }

    fn text(title: Option<&str>, text: &str) -> Value {
        json!({ "type": "text", "mimeType": "text/plain", "title": title, "text": text })
    }

    #[test]
    fn each_kind_says_what_it_is() {
        let forge = |kind: &str, forge: &str| {
            json!({
                "type": kind, "mimeType": format!("application/paseo-{}", kind.replace('_', "-")),
                "forge": forge, "number": 3, "title": "Fix it", "url": "https://example.com",
            })
        };
        assert_eq!(
            looks(forge("forge_change_request", "gitlab")),
            ["Fix it", "MR !3", "Fix it"]
        );
        assert_eq!(
            looks(forge("forge_change_request", "gitea")),
            ["Fix it", "PR #3", "Fix it"]
        );
        assert_eq!(
            looks(forge("forge_issue", "gitlab")),
            ["Fix it", "Issue #3", "Fix it"]
        );
        let file = |name: &str| {
            json!({
                "type": "uploaded_file", "id": "f", "fileName": name, "mimeType": "text/plain",
                "size": 1, "path": "/there",
            })
        };
        assert_eq!(looks(file("a.csv")), ["a.csv", "CSV", "a CSV"]);
        assert_eq!(looks(file("Makefile")), ["Makefile", "File", "a File"]);
        assert_eq!(
            looks(text(None, "hi")),
            ["Text attachment", "Text", "Text attachment"]
        );
        let mut before = text(Some("Yesterday"), "hi");
        before["contextKind"] = json!("chat_history");
        assert_eq!(
            looks(before),
            ["Yesterday", "Previous conversation", "Yesterday"]
        );
    }

    #[test]
    fn a_file_of_the_workspace_says_where_it_is() {
        let whole = read(text(Some("app.ts"), "Workspace file: src/app.ts"));
        assert_eq!((&*whole.label, whole.below()), ("TS", "src/app.ts"));
        assert_eq!(whole.kind, Kind::File("TS".into()));
        let part = read(text(
            Some("app.ts"),
            "Workspace file: src/app.ts\nLines: 12-24",
        ));
        assert_eq!(part.below(), "src/app.ts · 12-24");
        for other in [
            "Workspace file: src/app.ts\nLines: 12-24\nmore",
            "Workspace file: src/app.ts\nmore",
            "Workspace file: src/main.ts",
            "A file: src/app.ts",
        ] {
            assert_eq!(read(text(Some("app.ts"), other)).below(), "Text", "{other}");
        }
    }
}
