/// Where a repository is hosted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Forge {
    #[default]
    GitHub,
    GitLab,
    Gitea,
    Forgejo,
    Codeberg,
    /// A newer daemon can know more of them.
    Other(String),
}

impl Forge {
    /// Older daemons only know GitHub, and don't tell.
    pub fn new(id: Option<&str>) -> Self {
        match id {
            None | Some("" | "github") => Self::GitHub,
            Some("gitlab") => Self::GitLab,
            Some("gitea") => Self::Gitea,
            Some("forgejo") => Self::Forgejo,
            Some("codeberg") => Self::Codeberg,
            Some(other) => Self::Other(other.into()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Gitea => "Gitea",
            Self::Forgejo => "Forgejo",
            Self::Codeberg => "Codeberg",
            Self::Other(id) => id,
        }
    }

    /// What it calls a change request, in short.
    pub const fn noun(&self) -> &'static str {
        match self {
            Self::GitLab => "MR",
            _ => "PR",
        }
    }
}
