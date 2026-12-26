//! Where a branch or a file is on the website of its host.

use std::num::NonZeroU32;

use paseo_client::checkouts::{CheckoutStatus, Git};

use crate::paths::{self, trim};
use crate::remote::{Remote, plain_host};

/// Something of the repository on the website of its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The kind of host, such as "github".
    pub forge: String,
    pub address: String,
}

/// A file that is open, and what of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// From the folder of the workspace, or all of it.
    pub path: String,
    pub first_line: Option<NonZeroU32>,
    pub last_line: Option<NonZeroU32>,
}

impl Place {
    /// All of its path. `None` if nobody can tell where it is.
    pub fn whole(&self, workspace: &str) -> Option<String> {
        Some(paths::resolve(&self.path, workspace)?.whole)
    }
}

/// How a kind of host writes its addresses.
struct Site {
    forge: &'static str,
    /// The public ones, the website first. The others are for SSH.
    hosts: &'static [&'static str],
    branch: &'static str,
    file: &'static str,
    /// Between the first line and the last.
    to_line: &'static str,
}

const fn like_gitea(forge: &'static str, hosts: &'static [&'static str]) -> Site {
    Site {
        forge,
        hosts,
        branch: "/src/branch/",
        file: "/src/branch/",
        to_line: "-L",
    }
}

const SITES: [Site; 5] = [
    Site {
        forge: "github",
        hosts: &["github.com", "ssh.github.com"],
        branch: "/tree/",
        file: "/blob/",
        to_line: "-L",
    },
    Site {
        forge: "gitlab",
        hosts: &["gitlab.com"],
        branch: "/-/tree/",
        file: "/-/blob/",
        to_line: "-",
    },
    like_gitea("gitea", &["gitea.com"]),
    like_gitea("forgejo", &[]),
    like_gitea("codeberg", &["codeberg.org"]),
];

/// The page of the open file, or else of the branch. `forge` is what the daemon says about the kind of
/// host. A file outside the repository counts as none.
pub fn page(
    status: &CheckoutStatus,
    forge: Option<&str>,
    workspace: &str,
    file: Option<&Place>,
) -> Option<Page> {
    let git = status.git.as_ref()?;
    let remote = Remote::read(git.remote_url.as_deref()?)?;
    let has_public = |site: &&Site| site.hosts.contains(&&*remote.host);
    let site = match forge {
        Some(forge) => SITES.iter().find(|site| site.forge == forge),
        None => SITES.iter().find(has_public),
    }?;
    let repository = origin(status, site, &remote)?;
    let branch = trim(git.branch.as_deref()?);
    if branch.is_empty() || branch == "HEAD" {
        return None;
    }
    let branch = escape(branch);
    let path = file.and_then(|file| path_in_root(git, workspace, &file.path));
    let address = match file.zip(path) {
        Some((file, path)) => {
            let path = paths::inside(trim(&path))?;
            let lines = lines(site, file);
            format!("{repository}{}{branch}/{}{lines}", site.file, escape(&path))
        }
        None => format!("{repository}{}{branch}", site.branch),
    };
    let forge = site.forge.into();
    Some(Page { forge, address })
}

/// The first page of the repository.
fn origin(status: &CheckoutStatus, site: &Site, remote: &Remote) -> Option<String> {
    let mut parts = remote.path.split('/').filter(|part| !part.is_empty());
    if parts.clone().next().is_none() || parts.any(|part| part == "..") {
        return None;
    }
    let is_public = site.hosts.contains(&&*remote.host);
    let host = match &status.forge_web {
        // The daemon knows the names that the user gave to hosts for SSH.
        Some(web) => web.host.clone(),
        None if is_public => site.hosts[0].into(),
        None => plain_host(&remote.host),
    };
    // The website is where Git gets the repository from, but SSH says nothing about it.
    let (scheme, port) = match remote.web {
        Some(web) if !is_public => (web.scheme, web.port),
        _ => ("https", None),
    };
    let port = port.map_or_else(String::new, |port| format!(":{port}"));
    Some(format!("{scheme}://{host}{port}/{}", remote.path))
}

fn lines(site: &Site, file: &Place) -> String {
    let Some(first) = file.first_line else {
        return String::new();
    };
    match file.last_line {
        Some(last) if last > first => format!("#L{first}{}{last}", site.to_line),
        _ => format!("#L{first}"),
    }
}

/// `path` from the root of the repository. `None` if it is outside.
fn path_in_root(git: &Git, workspace: &str, path: &str) -> Option<String> {
    let workspace = trim(workspace);
    let root = Some(trim(&git.root)).filter(|root| !root.is_empty());
    let file = paths::resolve(path, workspace);
    let folder = match &git.path_in_root {
        Some(folder) => folder
            .as_ref()
            .and_then(|folder| paths::normal(trim(folder), true)),
        // Older daemons don't tell.
        None => {
            let folder = root.and_then(|root| paths::resolve(workspace, root)?.inside);
            Some(folder.unwrap_or_default())
        }
    };
    let inside = file.as_ref().and_then(|file| file.inside.as_ref());
    if let Some((folder, inside)) = folder.zip(inside) {
        return Some(match &*folder {
            "" => inside.clone(),
            folder => format!("{folder}/{inside}"),
        });
    }
    let whole = file.as_ref().map_or(path, |file| &file.whole);
    paths::resolve(whole, root?)?.inside
}

/// As JavaScript writes parts of an address.
fn escape(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()/".contains(&byte) {
            escaped.push(byte.into());
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    escaped
}
