//! Whether the commits of a branch come from somebody that the user does not trust. Paseo writes that into the
//! settings of the repository, so that a later worktree for the same commits hears of it.

use std::collections::BTreeSet;

use super::{Config, HEADS, REMOTES, Refs, Source};

/// The setting of a branch or a remote.
const SETTING: &str = "paseoUntrustedSource";
/// Remotes that Paseo adds for a single pull request.
const OF_PULL_REQUEST: &str = "paseo-pr-";

/// The setting cannot be read, so nobody knows whether the commits can be trusted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Invalid untrusted source provenance in git config key {0}")]
pub struct BadSource(String);

/// The key of the setting for a branch.
pub fn branch_key(branch: &str) -> String {
    format!("branch.{branch}.{SETTING}")
}

/// The key of the setting for a remote.
pub fn remote_key(remote: &str) -> String {
    format!("remote.{remote}.{SETTING}")
}

/// Where the commits of `name` come from, if that was written down. `name` is a full name, or a short one as
/// users type it.
pub fn untrusted(config: &Config, refs: &Refs, name: &str) -> Result<Option<Source>, BadSource> {
    let name = name.trim();
    if let Some(branch) = name.strip_prefix(HEADS) {
        return of_branch(config, refs, branch);
    }
    if let Some(rest) = name.strip_prefix(REMOTES) {
        let known = refs.on_remote(name).map(|(remote, _)| remote);
        let gone = || rest.split_once('/').map(|(remote, _)| remote);
        return match known.or_else(gone).filter(|remote| !remote.is_empty()) {
            Some(remote) => of_remote(config, remote),
            None => Ok(None),
        };
    }
    if name.is_empty() || name.starts_with("refs/") {
        return Ok(None);
    }
    if let Some(source) = of_branch(config, refs, name)? {
        return Ok(Some(source));
    }
    let full = format!("{REMOTES}{name}");
    match refs.on_remote(&full).filter(|_| refs.has(&full)) {
        Some((remote, _)) => of_remote(config, remote),
        None => Ok(None),
    }
}

/// Goes from one local branch to the next as far as they follow each other.
fn of_branch(config: &Config, refs: &Refs, branch: &str) -> Result<Option<Source>, BadSource> {
    let mut seen = BTreeSet::new();
    let mut next = Some(branch);
    while let Some(branch) = next.filter(|branch| seen.insert(*branch) && refs.has_local(branch)) {
        if let Some(source) = read(config, branch_key(branch))? {
            return Ok(Some(source));
        }
        match config.of_branch(branch, "remote") {
            Some(".") => {}
            Some(remote) => return of_remote(config, remote),
            None => return Ok(None),
        }
        let merge = config.of_branch(branch, "merge");
        next = merge.and_then(|merge| merge.strip_prefix(HEADS));
    }
    Ok(None)
}

fn of_remote(config: &Config, remote: &str) -> Result<Option<Source>, BadSource> {
    if let Some(source) = read(config, remote_key(remote))? {
        return Ok(Some(source));
    }
    // Before Paseo wrote it down, only the remotes of forks had something to fetch.
    let fetches = config.of_remote(remote, "fetch").is_some();
    let Some(number) = number_in(remote).filter(|_| fetches) else {
        return Ok(None);
    };
    let from = config.of_remote(remote, "url").and_then(repository_in);
    let from = from.unwrap_or_else(|| "unknown repository".into());
    Ok(Source::of_pull_request("github", number, &from))
}

fn read(config: &Config, key: String) -> Result<Option<Source>, BadSource> {
    let Some(text) = config.get(&key) else {
        return Ok(None);
    };
    let read = serde_json::from_str(text).map(Some);
    read.map_err(|_| BadSource(key))
}

/// The number in the name of a remote that Paseo added, which can also have a digest at its end.
fn number_in(remote: &str) -> Option<u64> {
    let rest = remote.strip_prefix(OF_PULL_REQUEST)?;
    let (number, digest) = match rest.split_once('-') {
        Some((number, digest)) => (number, Some(digest)),
        None => (rest, None),
    };
    let is_hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    let is_digest = |text: &str| text.len() == 64 && text.bytes().all(is_hex);
    let is_number = number.bytes().all(|byte| byte.is_ascii_digit());
    if !is_number || digest.is_some_and(|digest| !is_digest(digest)) {
        return None;
    }
    number.parse().ok()
}

/// The last two parts of an address, or the only one.
pub fn repository_in(address: &str) -> Option<String> {
    let address = address.trim();
    let address = address.strip_suffix(".git").unwrap_or(address);
    let mut parts = address.rsplit(['/', ':']).filter(|part| !part.is_empty());
    let name = parts.next()?;
    Some(match parts.next() {
        Some(owner) => format!("{owner}/{name}"),
        None => name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORK: &str =
        r#"{"kind":"change_request","forge":"github","number":7,"headRepository":"ann/app"}"#;

    fn refs() -> Refs {
        let names = [
            "refs/heads/one",
            "refs/heads/two",
            "refs/heads/loop",
            "refs/heads/new",
            "refs/remotes/paseo-pr-7/fix",
            "refs/remotes/origin/main",
        ];
        let lines: Vec<String> = names
            .iter()
            .map(|name| format!("{name}\0\0\0\0\0"))
            .collect();
        Refs::read(&lines.join("\n"), "origin\npaseo-pr-7\nup")
    }

    fn find(settings: &[(&str, &str)], name: &str) -> Result<Option<Source>, BadSource> {
        let settings = settings.iter();
        let printed: String = settings
            .map(|(key, value)| format!("{key}\n{value}\0"))
            .collect();
        untrusted(&Config::read(&printed), &refs(), name)
    }

    #[test]
    fn follows_branches_and_remotes_to_where_commits_come_from() {
        let fork = Source::of_pull_request("github", 7, "ann/app");
        let settings = [
            ("branch.one.paseoUntrustedSource", FORK),
            ("branch.two.remote", "."),
            ("branch.two.merge", "refs/heads/one"),
            ("branch.loop.remote", "."),
            ("branch.loop.merge", "refs/heads/loop"),
            ("branch.new.remote", "paseo-pr-7"),
            ("branch.gone.paseoUntrustedSource", FORK),
            ("remote.paseo-pr-7.paseoUntrustedSource", FORK),
        ];
        for name in [
            "one",
            "refs/heads/two",
            "new",
            "refs/remotes/paseo-pr-7/fix",
            "paseo-pr-7/fix",
        ] {
            assert_eq!(find(&settings, name), Ok(fork.clone()), "{name}");
        }
        for name in [
            "",
            "loop",
            "gone",
            "origin/main",
            "paseo-pr-7/other",
            "refs/tags/one",
        ] {
            assert_eq!(find(&settings, name), Ok(None), "{name}");
        }
    }

    #[test]
    fn knows_the_remotes_of_older_versions() {
        let fork = Source::of_pull_request("github", 7, "ann/app");
        let name = "refs/remotes/paseo-pr-7/fix";
        let url = ("remote.paseo-pr-7.url", "git@github.com:ann/app.git");
        let fetch = ("remote.paseo-pr-7.fetch", "+refs/heads/fix:refs/x");
        assert_eq!(find(&[url, fetch], name), Ok(fork));
        // One in the same repository, which Paseo only pushes to.
        assert_eq!(find(&[url], name), Ok(None));
        let unknown = Source::of_pull_request("github", 7, "unknown repository");
        assert_eq!(find(&[fetch], name), Ok(unknown));

        let digest = "0a".repeat(32);
        assert_eq!(number_in(&format!("paseo-pr-12-{digest}")), Some(12));
        for other in ["paseo-pr-", "paseo-pr-12-ab", "paseo-pr-1a", "origin"] {
            assert_eq!(number_in(other), None, "{other}");
        }
    }

    #[test]
    fn what_cannot_be_read_is_an_error() {
        for text in ["no", "{}", r#"{"kind":"other"}"#] {
            let found = find(&[("branch.one.paseoUntrustedSource", text)], "one");
            let error = found.unwrap_err().to_string();
            let key = "branch.one.paseoUntrustedSource";
            assert!(error.ends_with(key), "{error}");
        }
    }
}
