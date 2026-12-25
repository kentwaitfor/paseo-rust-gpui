//! Names for the same repository on different machines.

use super::{Checkout, Folder, last_part};
use crate::remotes::{Address, is_github};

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
    let Some(place) = Address::read(remote).filter(|_| folder.real_path == root) else {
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
    let Address {
        host, port, path, ..
    } = Address::read(address)?;
    let path = if is_github(&host) {
        path.to_lowercase()
    } else {
        path
    };
    let port = port.map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("remote:{host}{port}/{path}"))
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
            ours: None,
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
