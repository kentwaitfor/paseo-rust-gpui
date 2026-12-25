use super::Mergeable;

/// What GitLab knows about merging a merge request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLabFacts {
    /// GitLab's word for whether it can be merged now. Older ones do not have it.
    pub detailed_merge_state: Option<String>,
    /// The same in older words.
    pub merge_state: Option<String>,
    pub has_conflicts: bool,
    pub are_discussions_resolved: bool,
    pub approvals_required: u64,
    pub approvals_given: u64,
    /// The newest pipeline.
    pub pipeline: PipelineFacts,
    /// It is merged as soon as its pipeline has succeeded.
    pub will_be_merged: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineFacts {
    pub id: Option<u64>,
    /// GitLab's word for how it stands.
    pub state: Option<String>,
    pub url: Option<String>,
}

impl GitLabFacts {
    pub fn is_ready(&self) -> bool {
        match &self.detailed_merge_state {
            Some(state) => state == "mergeable",
            None => self.merge_state.as_deref() == Some("can_be_merged") && !self.has_conflicts,
        }
    }

    pub fn mergeable(&self) -> Mergeable {
        match self.has_conflicts {
            true => Mergeable::Conflicts,
            false if self.is_ready() => Mergeable::Yes,
            false => Mergeable::Unknown,
        }
    }
}
