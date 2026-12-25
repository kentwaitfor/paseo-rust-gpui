/// What Gitea knows about merging a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GiteaFacts {
    pub can_be_merged: bool,
    pub is_merged: bool,
}
