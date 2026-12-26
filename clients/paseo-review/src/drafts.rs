//! All comments that were not sent yet.

use std::collections::BTreeMap;

use jiff::Timestamp;
use paseo_content::diff::Spot;

use crate::comment::{Comment, CommentId};
use crate::key::Key;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drafts(pub(crate) BTreeMap<Key, Vec<Comment>>);

impl Drafts {
    /// In the order in which they were written.
    pub fn comments(&self, key: &Key) -> &[Comment] {
        self.0.get(key).map_or(&[], Vec::as_slice)
    }

    fn position(&self, key: &Key, id: &CommentId) -> Option<usize> {
        self.comments(key)
            .iter()
            .position(|comment| comment.id == *id)
    }

    pub fn add(&mut self, key: &Key, spot: Spot, text: &str, now: Timestamp) -> &Comment {
        let comments = self.0.entry(key.clone()).or_default();
        let time = now.as_millisecond();
        let mut ids = (0..).map(|count| CommentId(format!("msg_{time}_{count}")));
        let is_free = |id: &CommentId| comments.iter().all(|comment| comment.id != *id);
        let id = ids
            .find(is_free)
            .expect("there are more numbers than comments");
        comments.push(Comment {
            id,
            spot,
            text: text.to_owned(),
            created: now,
            updated: now,
        });
        comments.last().expect("it was added")
    }

    /// Changes the text of a comment. If it is gone, because an agent got it in the meantime, this writes a new one.
    pub fn save(
        &mut self,
        key: &Key,
        id: Option<&CommentId>,
        spot: Spot,
        text: &str,
        now: Timestamp,
    ) {
        match id.and_then(|id| self.position(key, id)) {
            Some(at) => {
                let comments = self.0.get_mut(key).expect("it has a comment");
                text.clone_into(&mut comments[at].text);
                comments[at].updated = now;
            }
            None => {
                self.add(key, spot, text, now);
            }
        }
    }

    /// Tells whether there was such a comment.
    pub fn delete(&mut self, key: &Key, id: &CommentId) -> bool {
        let at = self.position(key, id);
        if let (Some(at), Some(comments)) = (at, self.0.get_mut(key)) {
            comments.remove(at);
        }
        at.is_some()
    }

    /// Tells whether there was something.
    pub fn clear(&mut self, key: &Key) -> bool {
        self.0.remove(key).is_some()
    }

    /// Takes away what an agent got. What was changed since then stays.
    pub fn clear_sent(&mut self, key: &Key, sent: &[Comment]) -> bool {
        let Some(comments) = self.0.get_mut(key) else {
            return false;
        };
        let before = comments.len();
        comments.retain(|comment| {
            !sent.iter().any(|sent| {
                (&sent.id, sent.updated, &sent.text)
                    == (&comment.id, comment.updated, &comment.text)
            })
        });
        comments.len() < before
    }
}
