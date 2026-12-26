//! What a provider gets of a message: the words that the user typed, pictures, and texts that
//! the user attached.

use std::fmt::Write;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub mime: String,
    /// The bytes in base64.
    pub data: Arc<str>,
    /// Where the bytes are on this machine.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Typed(String),
    Picture(Picture),
    /// In the form that clients send.
    Attached(Value),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prompt {
    pub blocks: Vec<Block>,
    /// The JSON Schema that the answer must fit, if the provider can see to that.
    pub form: Option<Value>,
    /// The ids of the user's messages in it.
    pub ids: Vec<String>,
    /// Its message has no id, and is shown under the name that the provider gives it.
    pub needs_name: bool,
}

impl From<&str> for Prompt {
    fn from(text: &str) -> Self {
        Self {
            blocks: vec![Block::Typed(text.into())],
            ..Self::default()
        }
    }
}

impl Prompt {
    /// An earlier chat comes before the words about it, and everything else after them.
    pub fn new(text: &str, pictures: Vec<Picture>, attached: Vec<Value>) -> Self {
        if pictures.is_empty() && attached.is_empty() {
            return text.trim().into();
        }
        let is_chat = |one: &Value| one["type"] == "text" && one["contextKind"] == "chat_history";
        let (chats, others): (Vec<_>, Vec<_>) = attached.into_iter().partition(is_chat);
        let typed = Some(text.trim()).filter(|text| !text.is_empty());
        let mut blocks: Vec<_> = chats.into_iter().map(Block::Attached).collect();
        blocks.extend(typed.map(|text| Block::Typed(text.into())));
        blocks.extend(pictures.into_iter().map(Block::Picture));
        blocks.extend(others.into_iter().map(Block::Attached));
        Self {
            blocks,
            ..Self::default()
        }
    }

    /// One prompt for messages that waited together.
    pub fn joined<'a>(prompts: impl IntoIterator<Item = &'a Self>) -> Self {
        let prompts: Vec<_> = prompts.into_iter().collect();
        let texts = prompts.iter().map(|prompt| match &*prompt.blocks {
            [Block::Typed(text)] => Some(&**text),
            _ => None,
        });
        let form = prompts.iter().rev().find_map(|prompt| prompt.form.clone());
        let joined = match texts.collect::<Option<Vec<_>>>() {
            Some(texts) => (&*texts.join("\n\n")).into(),
            None => Self {
                blocks: prompts
                    .iter()
                    .flat_map(|prompt| prompt.blocks.clone())
                    .collect(),
                ..Self::default()
            },
        };
        Self { form, ..joined }
    }

    /// What the user typed, which is what the conversation shows.
    pub fn typed(&self) -> String {
        let typed = self.blocks.iter().filter_map(|block| match block {
            Block::Typed(text) => Some(&**text),
            _ => None,
        });
        typed.collect::<Vec<_>>().join("\n")
    }

    /// Everything but the pictures.
    pub fn text(&self) -> String {
        let texts = self.blocks.iter().filter_map(|block| match block {
            Block::Typed(text) => Some(text.clone()),
            Block::Attached(attached) => Some(written(attached)),
            Block::Picture(_) => None,
        });
        texts.collect::<Vec<_>>().join("\n\n")
    }

    /// The form that Paseo uses to tell two messages apart.
    pub fn plain(&self) -> Value {
        if let [Block::Typed(text)] = &*self.blocks {
            return text.clone().into();
        }
        let plain = self.blocks.iter().map(|block| match block {
            Block::Typed(text) => json!({ "type": "text", "text": text }),
            Block::Picture(Picture { mime, data, .. }) => {
                json!({ "type": "image", "data": &**data, "mimeType": mime })
            }
            Block::Attached(attached) => attached.clone(),
        });
        plain.collect()
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Attached {
    #[serde(alias = "github_pr")]
    ForgeChangeRequest {
        #[serde(flatten)]
        about: Issue,
        base_ref_name: Option<String>,
        head_ref_name: Option<String>,
    },
    #[serde(alias = "github_issue")]
    ForgeIssue(Issue),
    Text {
        text: String,
    },
    Review {
        cwd: String,
        mode: String,
        base_ref: Option<String>,
        comments: Vec<Comment>,
    },
    UploadedFile {
        file_name: String,
        mime_type: String,
        size: u64,
        path: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    forge: Option<String>,
    number: u64,
    title: String,
    url: String,
    body: Option<String>,
    project_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comment {
    file_path: String,
    side: String,
    line_number: u64,
    body: String,
    context: Context,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Context {
    hunk_header: String,
    target_line: Line,
    lines: Vec<Line>,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    old_line_number: Option<u64>,
    new_line_number: Option<u64>,
    r#type: Side,
    content: String,
}

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Add,
    Remove,
    Context,
}

/// An attachment as every provider reads it.
pub fn written(attached: &Value) -> String {
    // Whoever takes attachments from a client has checked them.
    let Ok(attached) = Attached::deserialize(attached) else {
        return String::new();
    };
    match attached {
        Attached::ForgeChangeRequest {
            about,
            base_ref_name,
            head_ref_name,
        } => {
            let (short, mark) = match about.forge() {
                "gitlab" => ("MR", '!'),
                _ => ("PR", '#'),
            };
            about.written(
                short,
                mark,
                &[("Base", base_ref_name), ("Head", head_ref_name)],
            )
        }
        Attached::ForgeIssue(about) => about.written("Issue", '#', &[]),
        Attached::Text { text } => text,
        Attached::Review {
            cwd,
            mode,
            base_ref,
            comments,
        } => {
            let mut text = format!("Paseo review attachment ({mode})\nCWD: {cwd}");
            if let Some(base) = base_ref.filter(|base| !base.is_empty()) {
                let _ = write!(text, "\nBase: {base}");
            }
            for (index, comment) in comments.iter().enumerate() {
                let _ = write!(text, "\n\nComment {}: {}", index + 1, comment.written());
            }
            text
        }
        Attached::UploadedFile {
            file_name,
            mime_type,
            size,
            path,
        } => format!(
            "Uploaded file: {file_name}\nPath: {path}\nMIME: {mime_type}\nSize: {size} bytes"
        ),
    }
}

impl Issue {
    fn forge(&self) -> &str {
        self.forge.as_deref().unwrap_or("github")
    }

    fn written(&self, short: &str, mark: char, more: &[(&str, Option<String>)]) -> String {
        let forge = match self.forge() {
            "github" => "GitHub",
            "gitlab" => "GitLab",
            "gitea" => "Gitea",
            "forgejo" => "Forgejo",
            "codeberg" => "Codeberg",
            other => other,
        };
        let Self {
            number, title, url, ..
        } = self;
        let mut text = format!("{forge} {short} {mark}{number}: {title}\n{url}");
        let project = ("Project", self.project_path.clone());
        for (name, value) in std::iter::once(&project).chain(more) {
            if let Some(value) = value.as_ref().filter(|value| !value.is_empty()) {
                let _ = write!(text, "\n{name}: {value}");
            }
        }
        if let Some(body) = self.body.as_ref().filter(|body| !body.is_empty()) {
            let _ = write!(text, "\n\n{body}");
        }
        text
    }
}

impl Comment {
    fn written(&self) -> String {
        let Self {
            file_path,
            side,
            line_number,
            body,
            context,
        } = self;
        let header = &context.hunk_header;
        let mut text = format!("{file_path}:{side}:{line_number}\n{body}\n{header}");
        for line in &context.lines {
            let target = if *line == context.target_line {
                "> "
            } else {
                "  "
            };
            let number = |number: Option<u64>| number.map_or("-".into(), |one| one.to_string());
            let (old, new) = (number(line.old_line_number), number(line.new_line_number));
            let mark = match line.r#type {
                Side::Add => '+',
                Side::Remove => '-',
                Side::Context => ' ',
            };
            let _ = write!(text, "\n{target}{old:>2} {new:>2} {mark}{}", line.content);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Picture {
        Picture {
            mime: "image/png".into(),
            data: "AA==".into(),
            path: "/top/a.png".into(),
        }
    }

    #[test]
    fn a_chat_comes_before_the_words_about_it() {
        let chat = json!({ "type": "text", "mimeType": "text/plain", "text": "old",
            "contextKind": "chat_history" });
        let note = json!({ "type": "text", "mimeType": "text/plain", "text": "note" });
        let prompt = Prompt::new(" hi ", vec![picture()], vec![note.clone(), chat.clone()]);
        assert_eq!(
            prompt.plain(),
            json!([chat, { "type": "text", "text": "hi" },
                { "type": "image", "data": "AA==", "mimeType": "image/png" }, note])
        );
        assert_eq!(
            (&*prompt.typed(), &*prompt.text()),
            ("hi", "old\n\nhi\n\nnote")
        );
        assert_eq!(Prompt::new(" hi ", vec![], vec![]).plain(), "hi");
        assert_eq!(Prompt::new("", vec![picture()], vec![]).typed(), "");
    }

    #[test]
    fn messages_that_waited_go_together() {
        let first = Prompt::new("one", vec![picture()], vec![]);
        assert_eq!(Prompt::joined([&first]), first);
        let both = Prompt::joined([&first, &"two".into()]);
        let typed = |text: &str| Block::Typed(text.into());
        let expected = [typed("one"), Block::Picture(picture()), typed("two")];
        assert_eq!(both.blocks, expected);
        assert_eq!(
            Prompt::joined([&"one".into(), &"two".into()]),
            "one\n\ntwo".into()
        );
    }

    #[test]
    fn attachments_read_as_in_paseo() {
        let merge = json!({ "type": "forge_change_request", "forge": "gitlab", "number": 7,
            "title": "Fix", "url": "https://x/7", "body": "Why", "baseRefName": "main",
            "projectPath": "a/b", "headRefName": null });
        assert_eq!(
            written(&merge),
            "GitLab MR !7: Fix\nhttps://x/7\nProject: a/b\nBase: main\n\nWhy"
        );
        let issue = json!({ "type": "github_issue", "number": 3, "title": "Bug", "url": "u" });
        assert_eq!(written(&issue), "GitHub Issue #3: Bug\nu");
        let file = json!({ "type": "uploaded_file", "id": "1", "fileName": "a.txt",
            "mimeType": "text/plain", "size": 4, "path": "/top/a.txt" });
        let expected = "Uploaded file: a.txt\nPath: /top/a.txt\nMIME: text/plain\nSize: 4 bytes";
        assert_eq!(written(&file), expected);

        let line = |old: Value, new: Value, kind: &str| json!({ "oldLineNumber": old, "newLineNumber": new, "type": kind, "content": "x" });
        let added = line(Value::Null, json!(12), "add");
        let review = json!({ "type": "review", "cwd": "/top", "mode": "base", "baseRef": "main",
            "comments": [{ "filePath": "a.rs", "side": "new", "lineNumber": 12, "body": "No",
                "context": { "hunkHeader": "@@", "targetLine": added,
                    "lines": [line(json!(1), json!(1), "context"), added] } }] });
        assert_eq!(
            written(&review),
            "Paseo review attachment (base)\nCWD: /top\nBase: main\n\n\
             Comment 1: a.rs:new:12\nNo\n@@\n   1  1  x\n>  - 12 +x"
        );
    }
}
