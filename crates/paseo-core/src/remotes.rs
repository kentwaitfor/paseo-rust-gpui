//! The addresses of repositories on other machines.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use url::Url;

mod cloning;

pub use cloning::{BadSource, Protocol, Source, is_github_name};

/// What `encodeURIComponent` changes in JavaScript.
const UNPLAIN: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// How Git reaches a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transport {
    Ssh,
    Web,
}

/// An address that Git can clone from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    pub transport: Transport,
    /// In lower case.
    pub host: String,
    /// Only if it is not the usual one.
    pub port: Option<u16>,
    /// Without `.git`, and without slashes around it.
    pub path: String,
}

/// A repository as GitHub names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub owner: String,
    pub name: String,
}

impl Repository {
    /// `None` if the path has more or fewer than two parts.
    pub fn read(path: &str) -> Option<Self> {
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let [owner, name] = parts[..] else {
            return None;
        };
        Some(Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    /// Upper and lower case mean the same.
    pub fn is(&self, other: &Self) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }

    /// As two parts of an address.
    pub fn encoded(&self) -> String {
        let part = |text| utf8_percent_encode(text, UNPLAIN);
        format!("{}/{}", part(&self.owner), part(&self.name))
    }
}

impl std::fmt::Display for Repository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// The path of a repository on any code host. On some, it has more than two parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectPath(String);

impl ProjectPath {
    /// `None` if it names nothing.
    pub fn read(path: &str) -> Option<Self> {
        let has_parts = path.split('/').any(|part| !part.is_empty());
        has_parts.then(|| Self(path.to_owned()))
    }

    /// The first part.
    pub fn owner(&self) -> &str {
        self.parts().next().unwrap_or_default()
    }

    /// The last part.
    pub fn name(&self) -> &str {
        self.parts().next_back().unwrap_or_default()
    }

    /// As one part of an address.
    pub fn encoded(&self) -> String {
        utf8_percent_encode(&self.0, UNPLAIN).to_string()
    }

    fn parts(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.0.split('/').filter(|part| !part.is_empty())
    }
}

impl From<Repository> for ProjectPath {
    fn from(repository: Repository) -> Self {
        Self(repository.to_string())
    }
}

impl std::fmt::Display for ProjectPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The kinds of code hosts that the daemon knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostKind {
    GitHub,
    GitLab,
    Gitea,
    /// A copy of Gitea that has gone its own way since.
    Forgejo,
    /// A Forgejo that everybody can use.
    Codeberg,
}

impl HostKind {
    /// The kind of a host that everybody can use. Companies can run others of their own.
    pub fn of(host: &str) -> Option<Self> {
        match host {
            "github.com" | "ssh.github.com" => Some(Self::GitHub),
            "gitlab.com" => Some(Self::GitLab),
            "gitea.com" => Some(Self::Gitea),
            "codeberg.org" => Some(Self::Codeberg),
            _ => None,
        }
    }

    /// Paseo's name for it.
    pub fn id(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Gitea => "gitea",
            Self::Forgejo => "forgejo",
            Self::Codeberg => "codeberg",
        }
    }

    pub const ALL: [Self; 5] = [
        Self::GitHub,
        Self::GitLab,
        Self::Gitea,
        Self::Forgejo,
        Self::Codeberg,
    ];

    /// The kind that Paseo calls so.
    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Its name for people.
    pub fn label(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Gitea => "Gitea",
            Self::Forgejo => "Forgejo",
            Self::Codeberg => "Codeberg",
        }
    }
}

/// Whether this is a host of github.com. Companies can run GitHub on hosts of their own, too.
pub fn is_github(host: &str) -> bool {
    HostKind::of(host) == Some(HostKind::GitHub)
}

impl Address {
    /// `None` for a folder and for anything else that is not on another machine.
    pub fn read(address: &str) -> Option<Self> {
        let address = address.trim();
        let (transport, host, port, path) = if address.contains("://") {
            let url = Url::parse(address).ok()?;
            let transport = match url.scheme() {
                "https" | "http" => Transport::Web,
                "ssh" => Transport::Ssh,
                _ => return None,
            };
            let port = url.port();
            let port = port.filter(|port| (url.scheme(), *port) != ("ssh", 22));
            let path = percent_decode_str(url.path());
            let path = path.decode_utf8().ok()?.into_owned();
            (transport, url.host_str()?.to_owned(), port, path)
        } else {
            // The short form, such as `git@github.com:owner/name.git`.
            let (user, rest) = address.split_once('@')?;
            let (host, path) = rest.split_once(':')?;
            if user.is_empty() {
                return None;
            }
            (Transport::Ssh, host.to_owned(), None, path.to_owned())
        };
        let host = plain_host(&host);
        let path = path.trim().trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        if path.is_empty() || !(host.starts_with('[') || is_host(&host)) {
            return None;
        }
        Some(Self {
            transport,
            host,
            port,
            path: path.to_owned(),
        })
    }

    /// `None` if the path is not that of a repository on GitHub.
    pub fn repository(&self) -> Option<Repository> {
        Repository::read(&self.path)
    }
}

/// The form in which hosts are compared.
pub fn plain_host(host: &str) -> String {
    host.trim().trim_end_matches('.').to_lowercase()
}

/// One part of the path of an address without its escapes. `None` if they are wrong, or if it names no thing of its own.
pub fn plain_part(part: &str) -> Option<String> {
    let mut escapes = part.split('%').skip(1);
    let is_escape = |rest: &str| {
        let digits = rest.as_bytes().get(..2);
        digits.is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    };
    if !escapes.all(is_escape) {
        return None;
    }
    let part = percent_decode_str(part).decode_utf8().ok()?;
    let is_name = !matches!(&*part, "" | "." | "..") && !part.contains(['/', '\\']);
    is_name.then(|| part.into_owned())
}

fn is_host(host: &str) -> bool {
    let edge = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    host.starts_with(edge)
        && host.ends_with(edge)
        && host
            .chars()
            .all(|c| edge(c) || matches!(c, '.' | '_' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_an_address_is_read_without_its_escapes() {
        assert_eq!(plain_part("a%20b%C3%A9").as_deref(), Some("a b\u{e9}"));
        for wrong in [
            "", ".", "%2e%2E", "a%2Fb", "a%5Cb", "a%", "a%2", "a%zz", "%ff",
        ] {
            assert_eq!(plain_part(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn reads_how_git_gets_there() {
        let read = |address| Address::read(address).map(|it| (it.transport, it.host, it.port));
        let host = |transport, port| Some((transport, "git.example.com".to_owned(), port));
        assert_eq!(
            read("git@Git.example.com:o/n.git"),
            host(Transport::Ssh, None)
        );
        assert_eq!(
            read("ssh://git@git.example.com:22/o/n"),
            host(Transport::Ssh, None)
        );
        assert_eq!(
            read("https://git.example.com:60443/o/n"),
            host(Transport::Web, Some(60443))
        );
        assert_eq!(read("git://git.example.com/o/n"), None);
        assert_eq!(read("/srv/n.git"), None);
    }

    #[test]
    fn only_two_parts_name_a_repository() {
        let named = |path| Repository::read(path).map(|it| it.to_string());
        assert_eq!(named("/o/n/").as_deref(), Some("o/n"));
        assert_eq!(named("group/below/n"), None);
        let same = Repository::read("O/N").unwrap();
        assert!(same.is(&Repository::read("o/n").unwrap()));
    }

    #[test]
    fn a_path_can_have_more_parts() {
        let path = ProjectPath::read("group/below/n").unwrap();
        assert_eq!((path.owner(), path.name()), ("group", "n"));
        assert_eq!(path.to_string(), "group/below/n");
        assert_eq!(path.encoded(), "group%2Fbelow%2Fn");
        assert_eq!(ProjectPath::read("/"), None);
    }
}
