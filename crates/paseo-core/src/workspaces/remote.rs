//! Names for the same repository on different machines.

use percent_encoding::percent_decode_str;
use url::Url;

use super::{Checkout, Folder, last_part};

const GITHUB: [&str; 2] = ["github.com", "ssh.github.com"];

/// A key from the address of `origin`, or from the host and path if there is none.
/// `real_path` is the project's folder with every link followed.
pub fn project_key(real_path: &str, checkout: &Checkout, server_id: &str) -> String {
    let Checkout::Git {
        root,
        remote,
        main_root,
        ..
    } = checkout
    else {
        return format!("host:{server_id}:{real_path}");
    };
    let below = real_path
        .strip_prefix(root.as_str())
        .and_then(|rest| rest.strip_prefix('/'));
    match (remote.as_deref().and_then(remote_key), below) {
        (Some(key), Some(below)) => format!("{key}#subdir:{below}"),
        (Some(key), None) => key,
        (None, Some(below)) => match main_root {
            Some(main) => format!("host:{server_id}:{main}/{below}"),
            None => format!("host:{server_id}:{real_path}"),
        },
        (None, None) => format!("host:{server_id}:{real_path}"),
    }
}

/// The owner and name of a repository at an address, or else the folder's name.
pub(super) fn project_name(folder: &Folder) -> String {
    let own = || last_part(folder.path);
    let Checkout::Git {
        root,
        remote: Some(remote),
        ..
    } = folder.checkout
    else {
        return own();
    };
    let Some(place) = place(remote).filter(|_| folder.real_path == root) else {
        return own();
    };
    let mut parts: Vec<_> = place
        .path
        .rsplit('/')
        .filter(|part| !part.is_empty())
        .take(2)
        .collect();
    parts.reverse();
    parts.join("/")
}

/// `remote:host/path` for an address Git can clone from.
fn remote_key(address: &str) -> Option<String> {
    let Place { host, port, path } = place(address)?;
    let path = if GITHUB.contains(&host.as_str()) {
        path.to_lowercase()
    } else {
        path
    };
    let port = port.map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("remote:{host}{port}/{path}"))
}

struct Place {
    host: String,
    port: Option<u16>,
    path: String,
}

fn place(address: &str) -> Option<Place> {
    let address = address.trim();
    let (host, port, path) = if address.contains("://") {
        let url = Url::parse(address).ok()?;
        if !matches!(url.scheme(), "https" | "http" | "ssh") {
            return None;
        }
        let port = url
            .port()
            .filter(|port| (url.scheme(), *port) != ("ssh", 22));
        let path = percent_decode_str(url.path())
            .decode_utf8()
            .ok()?
            .into_owned();
        (url.host_str()?.to_owned(), port, path)
    } else {
        // The short form, such as `git@github.com:owner/name.git`.
        let (user, rest) = address.split_once('@')?;
        let (host, path) = rest.split_once(':')?;
        if user.is_empty() {
            return None;
        }
        (host.to_owned(), None, path.to_owned())
    };
    let host = host.trim().trim_end_matches('.').to_lowercase();
    let path = path.trim().trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if path.is_empty() || !(host.starts_with('[') || is_host(&host)) {
        return None;
    }
    let path = path.into();
    Some(Place { host, port, path })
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
    fn every_address_of_a_repository_gives_the_same_key() {
        for address in [
            "git@github.com:Owner/Name.git",
            "https://github.com/owner/name",
            "https://user@GitHub.com:443/owner/name.git/",
            "ssh://git@github.com:22/owner/name.git",
        ] {
            assert_eq!(
                remote_key(address).as_deref(),
                Some("remote:github.com/owner/name"),
                "{address}"
            );
        }
        assert_eq!(
            remote_key("https://git.example.com:8443/Team/My%20App.git").as_deref(),
            Some("remote:git.example.com:8443/Team/My App")
        );
        for address in [
            "",
            "/srv/repo.git",
            "file:///srv/repo.git",
            "https://github.com/",
        ] {
            assert_eq!(remote_key(address), None, "{address}");
        }
    }

    #[test]
    fn a_folder_inside_a_repository_has_its_own_key() {
        let checkout = |remote: Option<&str>, main_root: Option<&str>| Checkout::Git {
            root: "/code/repo".into(),
            branch: None,
            remote: remote.map(Into::into),
            main_root: main_root.map(Into::into),
        };
        let key = |path, checkout| project_key(path, &checkout, "srv");
        let github = Some("git@github.com:o/n");
        assert_eq!(
            key("/code/repo", checkout(github, None)),
            "remote:github.com/o/n"
        );
        assert_eq!(
            key("/code/repo/app", checkout(github, None)),
            "remote:github.com/o/n#subdir:app"
        );
        assert_eq!(
            key("/code/repo/app", checkout(None, Some("/main"))),
            "host:srv:/main/app"
        );
        assert_eq!(
            key("/code/repo", checkout(None, Some("/main"))),
            "host:srv:/code/repo"
        );
        assert_eq!(key("/plain", Checkout::None), "host:srv:/plain");
    }
}
