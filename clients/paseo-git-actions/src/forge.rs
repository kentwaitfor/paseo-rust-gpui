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

    /// What it calls a change request, in full.
    pub const fn change_request(&self) -> &'static str {
        match self {
            Self::GitLab => "merge request",
            _ => "pull request",
        }
    }

    /// What it writes before the number of a change request.
    pub const fn sign(&self) -> char {
        match self {
            Self::GitLab => '!',
            _ => '#',
        }
    }

    /// What is missing before Paseo can work with it. `remote` is the address of the repository.
    pub fn setup(&self, sign_in: SignIn, remote: Option<&str>) -> Option<String> {
        let name = self.name();
        let (program, command) = match self {
            Self::GitHub => ("gh", "gh auth login"),
            Self::GitLab => ("glab", "glab auth login"),
            Self::Gitea | Self::Forgejo | Self::Codeberg => ("tea", "tea login add"),
            Self::Other(_) => {
                return (sign_in != SignIn::NothingToDo)
                    .then(|| format!("Set up {name} on this host to use its features."));
            }
        };
        match sign_in {
            SignIn::NothingToDo => None,
            SignIn::ProgramMissing => {
                Some(format!("Install the {program} CLI to use {name} features."))
            }
            SignIn::Missing => {
                let host = remote.and_then(host).filter(|_| *self == Self::GitLab);
                let at = host.map_or_else(String::new, |host| format!(" --hostname {host}"));
                Some(format!("Run {command}{at} to use {name} features."))
            }
        }
    }
}

/// Whether somebody is signed in at the host of a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignIn {
    /// Somebody is, or there is no host, or nobody knows.
    #[default]
    NothingToDo,
    /// The program that does it isn't installed.
    ProgramMissing,
    Missing,
}

/// The computer that a remote is on, for `git@host:path` and for addresses with a scheme.
fn host(remote: &str) -> Option<String> {
    let remote = remote.trim();
    let host = match remote.split_once("://") {
        Some((_, rest)) => {
            let place = rest.split(['/', '?', '#']).next()?;
            let place = place.rsplit('@').next()?;
            match place.find(']') {
                Some(end) if place.starts_with('[') => &place[..=end],
                _ => place.split(':').next()?,
            }
        }
        None => remote.split_once('@')?.1.split_once(':')?.0,
    };
    (!host.is_empty()).then(|| host.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_is_missing() {
        let remote = Some("git@Git.Example.com:a/b.git");
        let says = |forge: Forge, sign_in| forge.setup(sign_in, remote).unwrap_or_default();
        assert_eq!(says(Forge::GitHub, SignIn::NothingToDo), "");
        assert_eq!(
            says(Forge::GitHub, SignIn::Missing),
            "Run gh auth login to use GitHub features."
        );
        assert_eq!(
            says(Forge::GitLab, SignIn::Missing),
            "Run glab auth login --hostname git.example.com to use GitLab features."
        );
        assert_eq!(
            says(Forge::Codeberg, SignIn::ProgramMissing),
            "Install the tea CLI to use Codeberg features."
        );
        assert_eq!(
            says(Forge::Other("sr.ht".into()), SignIn::Missing),
            "Set up sr.ht on this host to use its features."
        );
    }

    #[test]
    fn a_remote_is_on_a_computer() {
        let is = |remote: &str| host(remote).unwrap_or_default();
        assert_eq!(is("ssh://git@host.example:22/a/b"), "host.example");
        assert_eq!(is("https://user:word@host.example/a"), "host.example");
        assert_eq!(is("https://[::1]:80/a"), "[::1]");
        assert_eq!(is("../elsewhere"), "");
    }
}
