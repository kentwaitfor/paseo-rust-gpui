//! How comments are kept, which is Paseo's form.

use std::collections::BTreeMap;

use jiff::Timestamp;
use paseo_content::diff::{Side, Spot};
use serde::{Deserialize, Serialize};

use crate::comment::{Comment, CommentId};
use crate::drafts::Drafts;
use crate::key::Key;

/// Paseo keeps them under this name.
pub const NAME: &str = "@paseo:review-draft-store";
const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    state: State,
    #[serde(default)]
    version: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct State {
    drafts: BTreeMap<String, Vec<KeptComment>>,
    /// Paseo wrote this in version 1 and forgets it.
    #[serde(default, skip_serializing)]
    #[expect(dead_code, reason = "only to know what is allowed there")]
    active_modes_by_scope: BTreeMap<String, OldMode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum OldMode {
    Uncommitted,
    Base,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeptComment {
    id: String,
    file_path: String,
    side: KeptSide,
    line_number: u64,
    body: String,
    created_at: String,
    updated_at: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum KeptSide {
    Old,
    New,
}

impl KeptComment {
    fn new(comment: &Comment) -> Self {
        Self {
            id: comment.id.0.clone(),
            file_path: comment.spot.path.clone(),
            side: match comment.spot.side {
                Side::Old => KeptSide::Old,
                Side::New => KeptSide::New,
            },
            line_number: comment.spot.number,
            body: comment.text.clone(),
            created_at: format!("{:.3}", comment.created),
            updated_at: format!("{:.3}", comment.updated),
        }
    }

    fn read(self) -> Option<Comment> {
        Some(Comment {
            id: CommentId(self.id),
            spot: Spot {
                path: self.file_path,
                side: match self.side {
                    KeptSide::Old => Side::Old,
                    KeptSide::New => Side::New,
                },
                number: (self.line_number > 0).then_some(self.line_number)?,
            },
            text: self.body,
            created: self.created_at.parse::<Timestamp>().ok()?,
            updated: self.updated_at.parse::<Timestamp>().ok()?,
        })
    }
}

impl Drafts {
    /// There are none if any part of the text is not as it should be.
    pub fn read(text: &str) -> Self {
        let read = || {
            let kept: Envelope = serde_json::from_str(text).ok()?;
            let drafts = kept.state.drafts.into_iter().map(|(key, comments)| {
                let comments = comments.into_iter().map(KeptComment::read);
                Some((Key(key), comments.collect::<Option<_>>()?))
            });
            drafts.collect::<Option<_>>().map(Self)
        };
        read().unwrap_or_default()
    }

    /// The text to keep.
    pub fn write(&self) -> String {
        let drafts = self.0.iter().map(|(key, comments)| {
            let comments = comments.iter().map(KeptComment::new);
            (key.0.clone(), comments.collect())
        });
        let kept = Envelope {
            state: State {
                drafts: drafts.collect(),
                active_modes_by_scope: BTreeMap::new(),
            },
            version: VERSION,
        };
        serde_json::to_string(&kept).expect("texts and numbers can be written")
    }
}
