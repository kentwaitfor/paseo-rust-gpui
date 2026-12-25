//! Where a repository comes from.

use url::Url;

/// The address of a remote, without what does not tell it from others.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Remote {
    pub(crate) host: String,
    /// Such as "group/project".
    pub(crate) path: String,
    /// `None` for SSH.
    pub(crate) web: Option<Web>,
}

/// How Git gets it over the web.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Web {
    pub(crate) scheme: &'static str,
    /// `None` for the usual one.
    pub(crate) port: Option<u16>,
}

impl Remote {
    /// Reads `git@host:path`, and addresses with a scheme.
    pub(crate) fn read(remote: &str) -> Option<Self> {
        let remote = remote.trim();
        if !remote.contains("://") {
            let (user, rest) = remote.split_once('@')?;
            let (host, path) = rest.split_once(':')?;
            let host = plain_host(host);
            let is_whole = !user.is_empty() && !path.contains('\n') && is_host(&host);
            let path = plain_path(path).filter(|_| is_whole)?;
            let web = None;
            return Some(Self { host, path, web });
        }
        let address = Url::parse(remote).ok()?;
        let port = address.port();
        let web = match address.scheme() {
            "http" => Some(Web {
                scheme: "http",
                port,
            }),
            "https" => Some(Web {
                scheme: "https",
                port,
            }),
            "ssh" => None,
            _ => return None,
        };
        let host = plain_host(address.host_str()?);
        let path = plain_path(&unescape(address.path())?)?;
        (host.starts_with('[') || is_host(&host)).then_some(Self { host, path, web })
    }
}

pub(crate) fn plain_host(host: &str) -> String {
    host.trim().trim_end_matches('.').to_lowercase()
}

fn is_host(host: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let bytes = host.as_bytes();
    let ends = bytes.first().zip(bytes.last());
    ends.is_some_and(|(first, last)| is_letter(*first) && is_letter(*last))
        && bytes
            .iter()
            .all(|byte| is_letter(*byte) || b"._-".contains(byte))
}

fn plain_path(path: &str) -> Option<String> {
    let path = path.trim().trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (!path.is_empty()).then(|| path.to_owned())
}

/// Replaces `%20` and the like. `None` if there is an error in it.
pub(crate) fn unescape(text: &str) -> Option<String> {
    let mut parts = text.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (digits, rest) = part.split_at_checked(2)?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        bytes.push(u8::from_str_radix(digits, 16).ok()?);
        bytes.extend_from_slice(rest.as_bytes());
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_to_write_a_remote_is_the_same_one() {
        for remote in [
            "git@Git.Example.com:acme/project.git",
            "ssh://git@git.example.com:22/acme/project.git",
            "https://user:word@git.example.com./acme/project/",
            "http://git.example.com:3000/acme%2Fproject",
        ] {
            let read = Remote::read(remote).expect(remote);
            assert_eq!(
                (&*read.host, &*read.path),
                ("git.example.com", "acme/project"),
                "{remote}"
            );
        }
        for other in [
            "",
            "../project",
            "file:///acme/project",
            "https://a.b/",
            "a@-b:c",
            "@a:b",
        ] {
            assert_eq!(Remote::read(other), None, "{other}");
        }
    }

    #[test]
    fn a_path_with_an_error_is_no_path() {
        assert_eq!(unescape("a%20b%C3%A4").as_deref(), Some("a bä"));
        for wrong in ["a%", "a%2", "%zz", "%+1", "%ff"] {
            assert_eq!(unescape(wrong), None, "{wrong}");
        }
    }
}
