/// What GitHub knows about merging a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubFacts {
    /// GitHub's word for whether it can be merged now, such as `CLEAN` or `BLOCKED`.
    pub merge_state: Option<String>,
    /// It is merged as soon as it may be.
    pub auto_merge: Option<AutoMerge>,
    pub can_enable_auto_merge: bool,
    pub can_disable_auto_merge: bool,
    pub can_merge_as_admin: bool,
    pub can_update_branch: bool,
    pub rules: MergeRules,
    pub has_merge_queue: bool,
    pub is_in_merge_queue: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoMerge {
    pub enabled_at: Option<String>,
    pub method: Option<String>,
    pub enabled_by: Option<String>,
}

/// The ways to merge that a repository allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRules {
    pub auto_merge: bool,
    pub merge_commit: bool,
    pub squash: bool,
    pub rebase: bool,
    /// What the user chose last.
    pub usual_method: Option<String>,
}
