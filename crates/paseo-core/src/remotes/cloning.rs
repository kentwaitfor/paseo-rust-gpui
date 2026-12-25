//! What a user names to get a copy of a repository.

use super::Address;

/// How to reach a repository on GitHub that was only named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Https,
    Ssh,
}

/// A repository that can be cloned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// For Git.
    pub address: String,
    /// For the user.
    pub shown: String,
    /// For the new folder. It can be `.` or `..` if the user named it so on GitHub.
    pub folder: String,
}

/// The texts are Paseo's, because clients show them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BadSource {
    #[error("Repository is required")]
    Empty,
    #[error("Repository name contains invalid characters")]
    BadFolder,
    #[error("Repository must use owner/repo format or a git remote URL")]
    BadForm,
    #[error("Repository contains invalid characters")]
    BadName,
    #[error("Clone protocol is required for owner/repo repository names")]
    NoProtocol,
}

impl Source {
    /// Reads an address on any host, or `owner/name` for GitHub.
    pub fn read(asked: &str, protocol: Option<Protocol>) -> Result<Self, BadSource> {
        let asked = asked.trim();
        if asked.is_empty() {
            return Err(BadSource::Empty);
        }
        if let Some(address) = Address::read(asked) {
            let folder = address.path.rsplit('/').next().unwrap_or_default();
            // Other hosts allow names that GitHub does not, so it only has to be one for a folder.
            if !is_folder_name(folder) {
                return Err(BadSource::BadFolder);
            }
            return Ok(Self {
                address: asked.to_owned(),
                folder: folder.to_owned(),
                shown: address.path,
            });
        }
        let parts: Vec<&str> = asked.split('/').collect();
        let [owner, name] = parts[..] else {
            return Err(BadSource::BadForm);
        };
        if owner.is_empty() || name.is_empty() {
            return Err(BadSource::BadForm);
        }
        let name = name.strip_suffix(".git").unwrap_or(name);
        if !is_github_name(owner) || !is_github_name(name) {
            return Err(BadSource::BadName);
        }
        let start = match protocol.ok_or(BadSource::NoProtocol)? {
            Protocol::Https => "https://github.com/",
            Protocol::Ssh => "git@github.com:",
        };
        Ok(Self {
            address: format!("{start}{owner}/{name}.git"),
            shown: format!("{owner}/{name}"),
            folder: name.to_owned(),
        })
    }
}

fn is_folder_name(name: &str) -> bool {
    let is_bad = |c: char| matches!(c, '/' | '\\') || c.is_control();
    !matches!(name, "" | "." | "..") && !name.contains(is_bad)
}

/// Whether GitHub allows these characters in names.
pub fn is_github_name(name: &str) -> bool {
    let is_fine = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    !name.is_empty() && name.bytes().all(is_fine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_stays_as_it_is() {
        let read = |asked| Source::read(asked, None);
        let source = read(" https://git.example.com/group/below/weird+name.git ").unwrap();
        assert_eq!(
            source.address,
            "https://git.example.com/group/below/weird+name.git"
        );
        assert_eq!(source.shown, "group/below/weird+name");
        assert_eq!(source.folder, "weird+name");
        for bad in ["git@example.com:team/..", "git@example.com:team/a\\b"] {
            assert_eq!(read(bad), Err(BadSource::BadFolder));
        }
    }

    #[test]
    fn a_short_name_is_one_on_github() {
        let read = |asked, protocol| Source::read(asked, protocol).map(|it| it.address);
        let https = Some(Protocol::Https);
        let address = |text: &str| Ok(text.to_owned());
        assert_eq!(
            read("o/n.git", https),
            address("https://github.com/o/n.git")
        );
        let ssh = read("o/n", Some(Protocol::Ssh));
        assert_eq!(ssh, address("git@github.com:o/n.git"));
        assert_eq!(read("o/n", None), Err(BadSource::NoProtocol));
        assert_eq!(read("o/n+", https), Err(BadSource::BadName));
        assert_eq!(read("o/.git", https), Err(BadSource::BadName));
        assert_eq!(read(" ", https), Err(BadSource::Empty));
        for bad in ["name", "a/b/c", "/n", "git://example.com/o/n"] {
            assert_eq!(read(bad, https), Err(BadSource::BadForm));
        }
    }
}
