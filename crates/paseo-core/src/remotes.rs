//! The addresses of repositories on other machines.

use percent_encoding::percent_decode_str;
use url::Url;

mod cloning;

pub use cloning::{BadSource, Protocol, Source, is_github_name};

/// How Git reaches a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Ssh,
    Web,
}

/// An address that Git can clone from.
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

impl std::fmt::Display for Repository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

/// Whether this is a host of github.com. Companies can run GitHub on hosts of their own, too.
pub fn is_github(host: &str) -> bool {
    matches!(host, "github.com" | "ssh.github.com")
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
}
