//! What goes with a message that is not sent yet.

use std::rc::Rc;
use std::sync::Arc;

use paseo_client::chat::Picture;
use paseo_client::references::{Found, Kind as Referred, Reference};
use paseo_protocol::{
    AgentAttachment, AgentAttachmentText, ReviewAttachment, UploadedFileAttachment,
    UploadedFileAttachmentRole,
};

use crate::element::Element;
use crate::entry::{Entry, Glyph, Kind, Lead, Source, There};
use crate::sent::{change_request, other};
use crate::workspace_file::WorkspaceFile;

/// Something that the user added to a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// It goes to the daemon together with the message.
    Picture(Picture),
    /// The daemon has it already.
    File(UploadedFileAttachment),
    /// The agent has it already.
    WorkspaceFile(WorkspaceFile),
    /// It came back with a message that waited. The daemon has it, too.
    Returned(AgentAttachment),
    /// An issue or change request.
    Reference(Found),
    /// What was said in the chat that this one forks.
    Chat(AgentAttachmentText),
    /// It belongs to the whole workspace, so no message has it for itself before it is sent.
    Part(Part),
}

/// Something from beside the chats, such as a comment on a pull request. All chats of the workspace
/// offer it, until one of them sends it.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The same part always has the same one.
    pub key: String,
    pub title: String,
    /// What it is, such as "Comment".
    pub label: String,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Text(String),
    /// The comments on changes, and the name under which they are kept.
    Review(ReviewAttachment, String),
    /// An element of a web page.
    Element(Box<Element>),
}

impl Part {
    /// It is another part once a comment is another one.
    pub fn review(kept_as: &str, review: ReviewAttachment) -> Self {
        let comments = review.comments.iter().map(|comment| {
            let (path, line) = (&comment.file_path, comment.line_number);
            format!("{path:?} {:?} {line} {:?}", comment.side, comment.body)
        });
        let comments: Vec<_> = comments.collect();
        let shown = other(&AgentAttachment::Review(Box::new(review.clone())), 0);
        Self {
            key: format!("review:{kept_as}:{}", comments.join(",")),
            title: shown.title,
            label: shown.label,
            body: Body::Review(review, kept_as.into()),
        }
    }

    pub fn element(element: Element) -> Self {
        Self {
            key: element.key(),
            title: element.tag.clone(),
            label: "Element".into(),
            body: Body::Element(Box::new(element)),
        }
    }

    /// How an element of a web page looks. It goes along as a picture of its own.
    fn picture(&self) -> Option<Picture> {
        let Body::Element(element) = &self.body else {
            return None;
        };
        let name = format!("element-{}.png", element.tag);
        let bytes = element.picture.clone()?;
        Some(new_picture(name, "image/png".into(), bytes))
    }

    fn attachment(self) -> AgentAttachment {
        let mut title = self.title;
        let text = match self.body {
            Body::Text(text) => text,
            Body::Element(element) => {
                title = format!("Browser element · {title}");
                element.for_agent()
            }
            Body::Review(review, _) => return AgentAttachment::Review(Box::new(review)),
        };
        AgentAttachment::Text(Box::new(AgentAttachmentText {
            r#type: Default::default(),
            mime_type: Default::default(),
            context_kind: None,
            title: Some(Some(title)),
            text,
            external_resource: None,
        }))
    }

    fn entry(&self) -> Entry {
        if let Body::Review(..) = self.body {
            return Entry {
                opens: true,
                open_label: "Open review attachment".into(),
                remove_label: Some("Remove review attachment".into()),
                ..Entry::plain(self.key.clone(), Glyph::Review, &self.title, &self.label)
            };
        }
        let (glyph, name) = match self.body {
            Body::Element(_) => (Glyph::Page, "browser element"),
            Body::Text(_) | Body::Review(..) => (Glyph::File, "context"),
        };
        Entry {
            open_label: format!("Open {name} attachment"),
            remove_label: Some(format!("Remove {name} attachment")),
            ..Entry::plain(self.key.clone(), glyph, &self.title, &self.label)
        }
    }
}

fn new_picture(name: String, mime: String, bytes: Arc<[u8]>) -> Picture {
    Picture {
        id: format!("att_{}", uuid::Uuid::new_v4().simple()),
        name: Some(name),
        mime,
        bytes,
    }
}

/// Such as "issue #7".
fn call(found: &Found) -> String {
    match (found.kind, found.forge.as_deref()) {
        (Referred::Issue, _) => format!("issue #{}", found.number),
        (Referred::ChangeRequest, forge) => change_request(forge, found.number),
    }
}

/// A file on its way to the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    id: u64,
    name: String,
}

/// Tells an upload from the others of its message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload(std::ops::Range<u64>);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Basket {
    items: Vec<Item>,
    pending: Vec<Pending>,
    next: u64,
    /// Those of the workspace.
    parts: Rc<[Part]>,
    /// The parts that go with the message that is on its way.
    going: Vec<String>,
    /// The parts that the user does not want to send from here, until something is sent.
    hidden: Vec<String>,
}

impl Item {
    /// A picture that the user has here. Each one is another one, also if they look the same.
    pub fn picture(name: impl Into<String>, mime: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self::Picture(new_picture(name.into(), mime.into(), bytes.into()))
    }

    fn key(&self, at: usize) -> String {
        match self {
            Self::Picture(picture) => format!("image:{}", picture.id),
            Self::File(file) => format!("file:{}", file.id),
            Self::WorkspaceFile(file) => file.key(),
            // The daemon does not give all of them an ID.
            Self::Returned(_) => format!("restored:{at}"),
            Self::Reference(found) => match found.kind {
                Referred::Issue => format!("issue:{}", found.number),
                Referred::ChangeRequest => format!("change_request:{}", found.number),
            },
            Self::Chat(_) => "chat_history".into(),
            Self::Part(part) => part.key.clone(),
        }
    }

    /// The issue or change request that it is.
    pub fn reference(&self) -> Option<Reference> {
        match self {
            Self::Reference(found) => Some(found.reference()),
            Self::Returned(attachment) => Reference::of(attachment),
            Self::Picture(_)
            | Self::File(_)
            | Self::WorkspaceFile(_)
            | Self::Chat(_)
            | Self::Part(_) => None,
        }
    }

    fn entry(&self, at: usize) -> Entry {
        let (entry, remove) = match self {
            Self::Picture(own) => {
                let (source, name) = (Source::Here(own.clone()), own.name.as_deref());
                let entry = Entry::picture(self.key(at), source, name, &own.mime);
                (entry, "Remove image attachment")
            }
            Self::Returned(AgentAttachment::UploadedFile(file))
                if file.role == Some(UploadedFileAttachmentRole::Image) =>
            {
                let source = Source::Daemon(There::at(file.path.as_str()));
                let name = Some(file.file_name.as_str());
                let entry = Entry::picture(self.key(at), source, name, &file.mime_type);
                (entry, "Remove image attachment")
            }
            Self::File(file) => {
                let entry = other(&AgentAttachment::UploadedFile(Box::new(file.clone())), at);
                (entry, "Remove file attachment")
            }
            Self::WorkspaceFile(file) => {
                let entry = other(&AgentAttachment::Text(Box::new(file.attachment())), at);
                (entry, "Remove file attachment")
            }
            Self::Part(part) => return part.entry(),
            Self::Returned(attachment) => (other(attachment, at), "Remove attachment"),
            Self::Reference(found) => {
                let name = call(found);
                return Entry {
                    key: self.key(at),
                    opens: true,
                    open_label: format!("Open {name}"),
                    remove_label: Some(format!("Remove {name}")),
                    ..other(&found.clone().attachment(), at)
                };
            }
            Self::Chat(chat) => {
                let entry = other(&AgentAttachment::Text(Box::new(chat.clone())), at);
                (entry, "Remove chat history attachment")
            }
        };
        Entry {
            key: self.key(at),
            remove_label: Some(remove.into()),
            ..entry
        }
    }
}

impl Pending {
    fn entry(&self) -> Entry {
        Entry {
            lead: Lead::Loading,
            detail: None,
            kind: Kind::of_file(&self.name, ""),
            ..Entry::plain(format!("pending:{}", self.id), Glyph::File, &self.name, "")
        }
    }
}

impl Basket {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn has_items(&self) -> bool {
        !self.items.is_empty()
    }

    /// Whether something goes with the message, whoever added it.
    pub fn has_any(&self) -> bool {
        self.has_items() || self.waiting_parts().next().is_some()
    }

    /// Takes over which parts the workspace has.
    pub fn show_parts(&mut self, parts: Rc<[Part]>) {
        self.parts = parts;
        let parts = &self.parts;
        self.hidden
            .retain(|key| parts.iter().any(|part| part.key == *key));
    }

    /// The part of the workspace with this key.
    pub fn part(&self, key: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.key == key)
    }

    /// Other chats still offer it.
    pub fn hide_part(&mut self, key: &str) {
        self.hidden.push(key.into());
    }

    fn waiting_parts(&self) -> impl Iterator<Item = &Part> {
        let waits =
            |part: &&Part| !self.going.contains(&part.key) && !self.hidden.contains(&part.key);
        self.parts.iter().filter(waits)
    }

    /// The parts that go with a message now. They are not offered until [`Basket::arrived`].
    pub fn take_parts(&mut self) -> Vec<Item> {
        let parts: Vec<_> = self.waiting_parts().cloned().collect();
        self.going.extend(parts.iter().map(|part| part.key.clone()));
        parts.into_iter().map(Item::Part).collect()
    }

    /// What came of the message. The parts of one that failed are offered again.
    pub fn arrived(&mut self, is_sent: bool) {
        self.hidden.clear();
        let going = std::mem::take(&mut self.going);
        if is_sent && !going.is_empty() {
            let stays = |part: &&Part| !going.contains(&part.key);
            self.parts = self.parts.iter().filter(stays).cloned().collect();
        }
    }

    pub fn is_uploading(&self) -> bool {
        !self.pending.is_empty()
    }

    /// What was said in another chat stays behind all others, and a file of the workspace is there
    /// only once.
    pub fn add(&mut self, items: impl IntoIterator<Item = Item>) {
        for item in items {
            if !matches!(item, Item::WorkspaceFile(_)) || !self.items.contains(&item) {
                self.items.push(item);
            }
        }
        self.items.sort_by_key(|item| matches!(item, Item::Chat(_)));
    }

    /// Takes away the one with this key.
    pub fn remove(&mut self, key: &str) -> Option<Item> {
        let at = self.find(key)?;
        Some(self.items.remove(at))
    }

    fn find(&self, key: &str) -> Option<usize> {
        let mut all = self.items.iter().enumerate();
        all.find_map(|(at, item)| (item.key(at) == key).then_some(at))
    }

    pub fn remove_reference(&mut self, reference: Reference) {
        self.items
            .retain(|item| item.reference() != Some(reference));
    }

    /// The web page of the one with this key.
    pub fn address(&self, key: &str) -> Option<&str> {
        match self.items.get(self.find(key)?)? {
            Item::Reference(found) => Some(&found.url),
            _ => None,
        }
    }

    /// Puts others in their place. What is on its way still comes.
    pub fn replace(&mut self, items: Vec<Item>) -> Vec<Item> {
        std::mem::replace(&mut self.items, items)
    }

    /// Shows files that are on their way to the daemon, by their names.
    pub fn uploads(&mut self, names: impl IntoIterator<Item = String>) -> Upload {
        let first = self.next;
        for name in names {
            self.pending.push(Pending {
                id: self.next,
                name,
            });
            self.next += 1;
        }
        Upload(first..self.next)
    }

    /// The daemon has them, or did not take them.
    pub fn uploaded(&mut self, upload: &Upload) {
        self.pending.retain(|file| !upload.0.contains(&file.id));
    }

    /// The pictures come first, as in a message that is sent, and what is on its way comes last.
    pub fn entries(&self) -> Vec<Entry> {
        let items = self.items.iter().enumerate();
        let entries = items.map(|(at, item)| item.entry(at));
        let (mut all, others): (Vec<_>, Vec<_>) =
            entries.partition(|entry| entry.kind == Kind::Picture);
        all.extend(others);
        all.extend(self.waiting_parts().map(Part::entry));
        all.extend(self.pending.iter().map(Pending::entry));
        all
    }
}

/// The pictures that still have to go to the daemon, and all that it has.
pub fn split(items: Vec<Item>) -> (Vec<Picture>, Vec<AgentAttachment>) {
    let (mut pictures, mut others) = (vec![], vec![]);
    for item in items {
        match item {
            Item::Picture(picture) => pictures.push(picture),
            Item::File(file) => others.push(AgentAttachment::UploadedFile(Box::new(file))),
            Item::WorkspaceFile(file) => {
                others.push(AgentAttachment::Text(Box::new(file.attachment())));
            }
            Item::Returned(attachment) => others.push(attachment),
            Item::Reference(found) => others.push(found.attachment()),
            Item::Chat(chat) => others.push(AgentAttachment::Text(Box::new(chat))),
            Item::Part(part) => {
                pictures.extend(part.picture());
                others.push(part.attachment());
            }
        }
    }
    (pictures, others)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn picture(id: &str) -> Item {
        Item::Picture(Picture {
            id: id.into(),
            name: Some(format!("{id}.png")),
            mime: "image/png".into(),
            bytes: Arc::from([]),
        })
    }

    fn uploaded(name: &str, more: &Value) -> Value {
        let mut file = json!({
            "type": "uploaded_file", "id": name, "fileName": name, "mimeType": "text/csv",
            "size": 1, "path": format!("/there/{name}"),
        });
        let fields = file.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        file
    }

    fn file(name: &str) -> Item {
        Item::File(serde_json::from_value(uploaded(name, &json!({}))).unwrap())
    }

    fn returned(attachment: Value) -> Item {
        Item::Returned(serde_json::from_value(attachment).unwrap())
    }

    fn titles(basket: &Basket) -> Vec<String> {
        let entries = basket.entries().into_iter();
        entries.map(|entry| entry.title).collect()
    }

    #[test]
    fn pictures_come_first_and_uploads_last() {
        let mut basket = Basket::new(vec![file("a.csv"), picture("b")]);
        let upload = basket.uploads(["c.csv".into(), "d.csv".into()]);
        let later = basket.uploads(["e.csv".into()]);
        assert_eq!(
            titles(&basket),
            ["b.png", "a.csv", "c.csv", "d.csv", "e.csv"]
        );
        let entries = basket.entries();
        assert_eq!(entries[2].lead, Lead::Loading);
        assert_eq!(entries[2].remove_label, None);
        basket.uploaded(&upload);
        basket.add([file("c.csv")]);
        assert_eq!(titles(&basket), ["b.png", "a.csv", "c.csv", "e.csv"]);
        assert!(basket.is_uploading());
        basket.uploaded(&later);
        assert!(!basket.is_uploading());
    }

    #[test]
    fn what_was_said_in_another_chat_comes_last() {
        let chat = json!({
            "type": "text", "mimeType": "text/plain", "text": "hi", "title": "Fix it",
            "contextKind": "chat_history",
        });
        let mut basket = Basket::new(vec![Item::Chat(serde_json::from_value(chat).unwrap())]);
        basket.add([file("a.csv")]);
        let entry = basket.entries().remove(1);
        assert_eq!(
            (&*entry.title, &*entry.label),
            ("Fix it", "Previous conversation")
        );
        let label = entry.remove_label.as_deref();
        assert_eq!(label, Some("Remove chat history attachment"));
        basket.remove(&entry.key);
        assert_eq!(titles(&basket), ["a.csv"]);
    }

    #[test]
    fn the_parts_of_a_workspace_go_with_one_message() {
        let part = |key: &str| Part {
            key: key.into(),
            title: format!("From {key}"),
            label: "Comment".into(),
            body: Body::Text("Fix it".into()),
        };
        let mut basket = Basket::new(vec![file("a.csv")]);
        basket.show_parts(Rc::from([part("one"), part("two")]));
        assert_eq!(titles(&basket), ["a.csv", "From one", "From two"]);
        assert_eq!(basket.items().len(), 1, "they are not kept with the text");

        let (_, sent) = split(basket.take_parts());
        assert_eq!(sent.len(), 2);
        assert_eq!(titles(&basket), ["a.csv"], "they are on their way");
        basket.arrived(false);
        assert_eq!(titles(&basket).len(), 3, "they come back");

        basket.take_parts();
        basket.show_parts(Rc::from([part("one"), part("two"), part("three")]));
        basket.arrived(true);
        assert_eq!(titles(&basket), ["a.csv", "From three"]);
    }

    #[test]
    fn an_element_of_a_page_brings_its_picture_along() {
        let element = Element {
            tag: "button".into(),
            picture: Some(Arc::from([1])),
            ..Element::default()
        };
        let mut basket = Basket::default();
        basket.show_parts(Rc::from([Part::element(element.clone())]));
        let entry = basket.entries().remove(0);
        assert_eq!((&*entry.title, &*entry.label), ("button", "Element"));
        assert_eq!(entry.open_label, "Open browser element attachment");
        let remove = entry.remove_label.as_deref();
        assert_eq!(remove, Some("Remove browser element attachment"));
        let (pictures, others) = split(basket.take_parts());
        assert_eq!(pictures[0].name.as_deref(), Some("element-button.png"));
        let [AgentAttachment::Text(text)] = &others[..] else {
            panic!("it is a text");
        };
        assert_eq!(text.title, Some(Some("Browser element · button".into())));
        assert_eq!(text.text, element.for_agent());
    }

    #[test]
    fn comments_on_changes_can_stay_away_from_one_chat() {
        let review = |text: &str| {
            let line = json!({
                "oldLineNumber": null, "newLineNumber": 2, "type": "add", "content": "a",
            });
            let comment = json!({
                "filePath": "a.rs", "side": "new", "lineNumber": 2, "body": text,
                "context": { "hunkHeader": "@@", "targetLine": line, "lines": [line] },
            });
            let review = json!({
                "type": "review", "mimeType": "application/paseo-review", "cwd": "/repo",
                "mode": "uncommitted", "comments": [comment],
            });
            Part::review("one", serde_json::from_value(review).unwrap())
        };
        let mut basket = Basket::default();
        basket.show_parts(Rc::from([review("Why?")]));
        let entry = basket.entries().remove(0);
        assert_eq!((&*entry.title, &*entry.label), ("Review", "1 comment"));
        basket.hide_part(&entry.key);
        basket.show_parts(Rc::from([review("Why?")]));
        assert!(!basket.has_any() && basket.take_parts().is_empty());
        basket.show_parts(Rc::from([review("Why not?")]));
        assert!(basket.has_any(), "it is another comment");
        let (_, sent) = split(basket.take_parts());
        assert!(matches!(&sent[..], [AgentAttachment::Review(_)]));
        basket.arrived(true);
        assert!(!basket.has_any());
    }

    #[test]
    fn each_can_be_removed_by_its_key() {
        let text = json!({ "type": "text", "mimeType": "text/plain", "text": "hi" });
        let items = [
            returned(text.clone()),
            file("a.csv"),
            returned(text),
            picture("b"),
        ];
        let mut basket = Basket::new(items.into());
        let labels = basket.entries().into_iter().map(|entry| entry.remove_label);
        let labels: Vec<_> = labels.flatten().collect();
        assert_eq!(
            labels,
            [
                "Remove image attachment",
                "Remove attachment",
                "Remove file attachment",
                "Remove attachment",
            ]
        );
        while let Some(entry) = basket.entries().first() {
            let before = basket.items().len();
            basket.remove(&entry.key);
            assert_eq!(basket.items().len(), before - 1);
        }
    }

    #[test]
    fn a_picture_that_comes_back_is_still_a_picture() {
        let shot = uploaded(
            "a.png",
            &json!({ "role": "image", "mimeType": "image/png" }),
        );
        let mut basket = Basket::new(vec![returned(shot)]);
        let entry = basket.entries().remove(0);
        assert_eq!(entry.kind, Kind::Picture);
        let source = Source::Daemon(There::at("/there/a.png"));
        assert_eq!(entry.lead, Lead::Picture(source));
        // The daemon has it, so it does not go there again.
        let (pictures, others) = split(basket.replace(vec![]));
        assert_eq!((pictures.len(), others.len()), (0, 1));
    }

    #[test]
    fn an_issue_goes_as_an_attachment_and_leads_to_its_page() {
        let found = json!({
            "kind": "issue", "number": 7, "title": "Fix it", "body": "Now",
            "url": "https://github.com/a/b/issues/7",
        });
        let found: Found = serde_json::from_value(found).unwrap();
        let reference = found.reference();
        let mut basket = Basket::new(vec![Item::Reference(found)]);
        let entry = basket.entries().remove(0);
        assert_eq!((&*entry.title, &*entry.label), ("Fix it", "Issue #7"));
        assert_eq!(entry.open_label, "Open issue #7");
        assert_eq!(entry.remove_label.as_deref(), Some("Remove issue #7"));
        let address = basket.address(&entry.key);
        assert_eq!(address, Some("https://github.com/a/b/issues/7"));
        let mut without = basket.clone();
        without.remove_reference(reference);
        assert!(!without.has_items());
        let (_, others) = split(basket.replace(vec![]));
        assert!(matches!(&others[..], [AgentAttachment::ForgeIssue(one)] if one.number == 7));
    }
}
