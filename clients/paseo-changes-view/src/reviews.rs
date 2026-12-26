//! What a person writes about changes, in all workspaces.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{Context, SharedString};
use jiff::Timestamp;
use paseo_content::diff::Spot;
use paseo_protocol::ReviewAttachment;
use paseo_review::{Comment, CommentId, Drafts, Editor, Key, NAME, PROMPT, Phase, sent_of};
use paseo_ui::icon::Icon;
use paseo_ui::storage::Storage;
use paseo_ui::toast::{self, Toast};

use crate::panel::Shows;

/// The app has one, which all panels share.
pub struct Reviews {
    drafts: Drafts,
    storage: Rc<dyn Storage>,
    /// They stay while their panel is not there.
    editors: HashMap<(Key, Shows), Editor>,
    phases: HashMap<Key, Phase>,
}

/// The workspace whose changes a panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub host: String,
    pub workspace: Option<String>,
    pub folder: String,
}

/// An agent with a tab in the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    pub agent: String,
    /// What its tab says.
    pub label: SharedString,
    pub icon: Icon,
}

/// Comments for an agent. [`Reviews::was_sent`] has to be called with it, whatever became of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Feedback {
    pub to: Recipient,
    pub attachment: ReviewAttachment,
    key: Key,
    comments: Vec<Comment>,
}

impl Feedback {
    /// The message that the attachment goes with.
    pub const TEXT: &str = PROMPT;
}

/// Comments that go with the next message in the workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Attached {
    /// For [`Reviews::clear`], once the message was sent.
    pub key: Key,
    pub attachment: ReviewAttachment,
}

impl Reviews {
    pub fn new(storage: Rc<dyn Storage>) -> Self {
        let drafts = storage.read(NAME).map(|text| Drafts::read(&text));
        Self {
            drafts: drafts.unwrap_or_default(),
            storage,
            editors: HashMap::new(),
            phases: HashMap::new(),
        }
    }

    pub(crate) fn comments(&self, key: &Key) -> &[Comment] {
        self.drafts.comments(key)
    }

    pub(crate) fn editor(&self, key: &Key, shows: Shows) -> Option<&Editor> {
        self.editors.get(&(key.clone(), shows))
    }

    pub(crate) fn phase(&self, key: &Key) -> Phase {
        self.phases.get(key).cloned().unwrap_or_default()
    }

    fn keep(&self, cx: &mut Context<Self>) {
        self.storage.write(NAME, &self.drafts.write());
        cx.notify();
    }

    pub(crate) fn start(&mut self, key: &Key, shows: Shows, spot: Spot, cx: &mut Context<Self>) {
        self.edit((key.clone(), shows), Editor::new(spot), cx);
    }

    pub(crate) fn change(
        &mut self,
        key: &Key,
        shows: Shows,
        id: &CommentId,
        cx: &mut Context<Self>,
    ) {
        let mut comments = self.drafts.comments(key).iter();
        if let Some(comment) = comments.find(|comment| comment.id == *id) {
            let editor = Editor::of(comment);
            self.edit((key.clone(), shows), editor, cx);
        }
    }

    fn edit(&mut self, owner: (Key, Shows), editor: Editor, cx: &mut Context<Self>) {
        self.editors.insert(owner, editor);
        cx.notify();
    }

    pub(crate) fn write(&mut self, key: &Key, shows: Shows, text: &str, cx: &mut Context<Self>) {
        if let Some(editor) = self.editors.get_mut(&(key.clone(), shows)) {
            text.clone_into(&mut editor.text);
            cx.notify();
        }
    }

    pub(crate) fn cancel(&mut self, key: &Key, shows: Shows, cx: &mut Context<Self>) {
        if self.editors.remove(&(key.clone(), shows)).is_some() {
            cx.notify();
        }
    }

    pub(crate) fn save(&mut self, key: &Key, shows: Shows, cx: &mut Context<Self>) {
        let owner = (key.clone(), shows);
        let Some(editor) = self.editors.get(&owner) else {
            return;
        };
        if editor.save(&mut self.drafts, key, Timestamp::now()) {
            self.editors.remove(&owner);
            self.keep(cx);
        }
    }

    pub(crate) fn delete(
        &mut self,
        key: &Key,
        shows: Shows,
        id: &CommentId,
        cx: &mut Context<Self>,
    ) {
        let editor = self.editor(key, shows);
        if editor.is_some_and(|editor| editor.comment.as_ref() == Some(id)) {
            self.cancel(key, shows, cx);
        }
        if self.drafts.delete(key, id) {
            self.keep(cx);
        }
    }

    pub(crate) fn send(
        &mut self,
        key: Key,
        to: Recipient,
        attachment: ReviewAttachment,
        cx: &mut Context<Self>,
    ) -> Feedback {
        let count = attachment.comments.len();
        self.phases.insert(key.clone(), Phase::Sending(count));
        cx.notify();
        Feedback {
            to,
            comments: sent_of(self.drafts.comments(&key), &attachment),
            attachment,
            key,
        }
    }

    /// An agent got the comments, or did not, for this reason if it is known.
    pub fn was_sent(
        &mut self,
        feedback: Feedback,
        result: Result<(), Option<String>>,
        cx: &mut Context<Self>,
    ) {
        let Feedback {
            to, key, comments, ..
        } = feedback;
        match result {
            Ok(()) => {
                self.phases.remove(&key);
                if self.drafts.clear_sent(&key, &comments) {
                    self.keep(cx);
                }
                let sent = format!("Feedback sent to {}", to.label);
                toast::show(Toast::success(sent), cx);
            }
            Err(message) => {
                self.phases.insert(key, Phase::failed(message));
            }
        }
        cx.notify();
    }

    /// All comments under this name went with a message.
    pub fn clear(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.drafts.clear(&Key::known(name)) {
            self.keep(cx);
        }
    }
}
