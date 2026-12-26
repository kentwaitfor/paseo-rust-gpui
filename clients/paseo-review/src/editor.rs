//! Where a comment is written.

use jiff::Timestamp;
use paseo_content::diff::Spot;

use crate::comment::{Comment, CommentId};
use crate::drafts::Drafts;
use crate::key::Key;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub spot: Spot,
    /// The comment that is changed. None if it is a new one.
    pub comment: Option<CommentId>,
    pub text: String,
}

impl Editor {
    pub const fn new(spot: Spot) -> Self {
        Self {
            spot,
            comment: None,
            text: String::new(),
        }
    }

    pub fn of(comment: &Comment) -> Self {
        Self {
            spot: comment.spot.clone(),
            comment: Some(comment.id.clone()),
            text: comment.text.clone(),
        }
    }

    pub fn can_save(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// False if there is nothing to save. Then the editor stays open.
    pub fn save(&self, drafts: &mut Drafts, key: &Key, now: Timestamp) -> bool {
        if self.can_save() {
            let (id, spot) = (self.comment.as_ref(), self.spot.clone());
            drafts.save(key, id, spot, self.text.trim(), now);
        }
        self.can_save()
    }
}
