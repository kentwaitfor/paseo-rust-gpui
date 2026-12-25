//! What the files are compared with.

use paseo_client::Question;
use paseo_protocol::{
    CheckoutDiffGetRequestCompare, CheckoutDiffGetRequestCompareMode, DiffEndpoint,
    DiffEndpointRev, DiffEndpointWorktree, DiffErrorCode, DiffSubscribeRequest,
    SubscribeCheckoutDiffRequest,
};

use crate::changes::Problem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Comparison {
    /// What is not in a commit yet.
    Uncommitted,
    /// The commits since the branch left its base.
    Base,
    /// Both.
    #[default]
    All,
}

/// One question to the daemon. What it answered is kept under this.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Compared {
    pub(crate) folder: String,
    pub(crate) comparison: Comparison,
    /// None where it does not count, too.
    base: Option<String>,
    ignores_spaces: bool,
}

/// How the daemon tells of changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// In frames of bytes.
    Frames,
    /// Whole, in messages. Daemons before 0.15.0 only do this.
    Messages,
}

impl Compared {
    pub(crate) fn new(
        folder: &str,
        comparison: Comparison,
        base: Option<&str>,
        ignores_spaces: bool,
    ) -> Self {
        let base = base.map(str::trim).filter(|base| !base.is_empty());
        Self {
            folder: folder.to_owned(),
            comparison,
            base: base
                .filter(|_| comparison != Comparison::Uncommitted)
                .map(String::from),
            ignores_spaces,
        }
    }

    /// Why nobody has to ask.
    pub(crate) fn problem(&self, can_do_all: bool) -> Option<Problem> {
        let (code, message) = if self.comparison == Comparison::All && !can_do_all {
            (
                DiffErrorCode::UNKNOWN,
                "Update the host to view All changes",
            )
        } else if self.comparison != Comparison::Uncommitted && self.base.is_none() {
            (
                DiffErrorCode::INVALIDCOMPARE,
                "Comparison base is unavailable. Select Uncommitted to view pending changes.",
            )
        } else {
            return None;
        };
        Some(Problem::new(code, message))
    }

    pub(crate) fn question(&self, way: Way) -> Question {
        match way {
            Way::Frames => self.in_frames().into(),
            Way::Messages => self.in_messages().into(),
        }
    }

    fn in_frames(&self) -> DiffSubscribeRequest {
        let revision = |name: &str| {
            DiffEndpoint::Rev(Box::new(DiffEndpointRev {
                kind: Default::default(),
                rev: name.to_owned(),
            }))
        };
        DiffSubscribeRequest {
            r#type: Default::default(),
            request_id: String::new(),
            cwd: self.folder.clone(),
            base: revision(self.base.as_deref().unwrap_or("HEAD")),
            head: if self.comparison == Comparison::Base {
                revision("HEAD")
            } else {
                DiffEndpoint::Worktree(Box::new(DiffEndpointWorktree {
                    kind: Default::default(),
                }))
            },
            merge_base: Some(self.comparison != Comparison::Uncommitted),
            ignore_whitespace: Some(self.ignores_spaces),
            highlight: None,
        }
    }

    fn in_messages(&self) -> SubscribeCheckoutDiffRequest {
        SubscribeCheckoutDiffRequest {
            r#type: Default::default(),
            subscription_id: None,
            cwd: self.folder.clone(),
            compare: CheckoutDiffGetRequestCompare {
                mode: match self.comparison {
                    Comparison::Uncommitted => CheckoutDiffGetRequestCompareMode::Uncommitted,
                    Comparison::Base => CheckoutDiffGetRequestCompareMode::Base,
                    Comparison::All => CheckoutDiffGetRequestCompareMode::All,
                },
                base_ref: self.base.clone(),
                ignore_whitespace: Some(self.ignores_spaces),
            },
            request_id: String::new(),
        }
    }
}
