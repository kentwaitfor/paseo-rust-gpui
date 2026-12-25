//! Links to issues and change requests in what the user writes.

use paseo_client::references::{Kind, Reference};
use url::Url;

use crate::remote::{Remote, plain_host, unescape};

/// The largest whole number that JavaScript can tell from the next one.
const LARGEST: i64 = (1 << 53) - 1;

/// How a kind of host writes the addresses of issues and change requests.
struct Host {
    /// The public ones. A repository there can only have the paths below.
    known: &'static [&'static str],
    change_requests: &'static str,
    issues: &'static str,
}

const HOSTS: [Host; 4] = [
    Host {
        known: &["github.com", "ssh.github.com"],
        change_requests: "/pull/",
        issues: "/issues/",
    },
    Host {
        known: &["gitlab.com"],
        change_requests: "/-/merge_requests/",
        issues: "/-/issues/",
    },
    Host {
        known: &["gitea.com"],
        change_requests: "/pulls/",
        issues: "/issues/",
    },
    Host {
        known: &["codeberg.org"],
        change_requests: "/pulls/",
        issues: "/issues/",
    },
];

/// What the links in a text point at in this repository, each once and in the order of the text.
pub fn references(text: &str, remote: Option<&str>) -> Vec<Reference> {
    let Some(remote) = remote.and_then(Remote::read) else {
        return vec![];
    };
    let mut all = vec![];
    for address in addresses(text) {
        if let Some(one) = reference(address, &remote)
            && !all.contains(&one)
        {
            all.push(one);
        }
    }
    all
}

/// Every address in a text, without the mark that ends its sentence.
fn addresses(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            let start = rest.find("://")?;
            let (before, after) = (&rest[..start], &rest[start + 3..]);
            let end = after.find(ends_address).unwrap_or(after.len());
            let scheme = ["https", "http"].into_iter().find(|scheme| {
                let at = before.len().checked_sub(scheme.len());
                let found = at.and_then(|at| before.get(at..));
                found.is_some_and(|found| found.eq_ignore_ascii_case(scheme))
            });
            let Some(scheme) = scheme.filter(|_| end > 0) else {
                rest = after;
                continue;
            };
            let address = &rest[start - scheme.len()..start + 3 + end];
            rest = &after[end..];
            return Some(address.trim_end_matches(['.', ',', ';', ':', '!']));
        }
    })
}

fn ends_address(letter: char) -> bool {
    letter.is_whitespace() || "\u{feff}<>\"'`)]".contains(letter)
}

fn reference(address: &str, remote: &Remote) -> Option<Reference> {
    let address = Url::parse(address).ok()?;
    let host = plain_host(address.host_str()?);
    let known = HOSTS.iter().find(|one| one.known.contains(&&*remote.host));
    let is_same = host == remote.host || known.is_some_and(|one| one.known.contains(&&*host));
    if !is_same {
        return None;
    }
    let path = unescape(address.path())?;
    let path = without(&path, "/")?;
    let path = without(path, &remote.path)?;
    let hosts = known.map_or(&HOSTS[..], std::slice::from_ref);
    hosts.iter().find_map(|host| {
        let change_request = (host.change_requests, Kind::ChangeRequest);
        let kinds = [change_request, (host.issues, Kind::Issue)];
        kinds.into_iter().find_map(|(part, kind)| {
            let number = number(without(path, part)?)?;
            Some(Reference { kind, number })
        })
    })
}

/// The rest of a path that starts like this, with small letters or capitals.
fn without<'a>(path: &'a str, start: &str) -> Option<&'a str> {
    let (first, rest) = path.split_at_checked(start.len())?;
    (first.to_lowercase() == start.to_lowercase()).then_some(rest)
}

fn number(path: &str) -> Option<i64> {
    let number = path.split('/').next()?;
    let is_number = number.bytes().all(|digit| digit.is_ascii_digit());
    let number = number.parse().ok().filter(|_| is_number)?;
    (1..=LARGEST).contains(&number).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn issue(number: i64) -> Reference {
        let kind = Kind::Issue;
        Reference { kind, number }
    }

    const fn change(number: i64) -> Reference {
        let kind = Kind::ChangeRequest;
        Reference { kind, number }
    }

    /// These are from Paseo's own test, as are those of the next three.
    #[test]
    fn a_link_is_read_as_its_host_writes_it() {
        for (remote, text, expected) in [
            (
                "git@github.com:getpaseo/paseo.git",
                "https://github.com/getpaseo/paseo/pull/994/files?diff=split#discussion_r123",
                change(994),
            ),
            (
                "https://github.com/getpaseo/paseo.git",
                "https://github.com/getpaseo/paseo/issues/456",
                issue(456),
            ),
            (
                "git@gitlab.com:group/subgroup/project.git",
                "https://gitlab.com/group/subgroup/project/-/merge_requests/73/diffs",
                change(73),
            ),
            (
                "https://gitlab.com/group/project.git",
                "https://gitlab.com/group/project/-/issues/19#note_1",
                issue(19),
            ),
            (
                "ssh://git@git.example.com/acme/project.git",
                "https://git.example.com/acme/project/pulls/31/files",
                change(31),
            ),
            (
                "git@forgejo.example.com:acme/project.git",
                "https://forgejo.example.com/acme/project/issues/27",
                issue(27),
            ),
            (
                "git@codeberg.org:acme/project.git",
                "https://codeberg.org/acme/project/pulls/8",
                change(8),
            ),
            (
                "ssh://git@ssh.github.com/getpaseo/paseo.git",
                "https://github.com/getpaseo/paseo/pull/994",
                change(994),
            ),
        ] {
            assert_eq!(references(text, Some(remote)), [expected], "{text}");
        }
    }

    #[test]
    fn links_to_something_else_do_not_count() {
        let project = "git@gitlab.com:group/project.git";
        for (remote, text) in [
            (
                project,
                "https://other.example/group/project/-/merge_requests/1",
            ),
            (project, "https://gitlab.com/group/other/-/merge_requests/1"),
            (
                project,
                "https://gitlab.com/group/project/-/merge_requests/1oops",
            ),
            (project, "https://gitlab.com/group/project/pull/31"),
            (
                "git@github.com:getpaseo/paseo.git",
                "https://github.com/getpaseo/paseo/pulls/31",
            ),
            (project, "https://gitlab.com/group/project/-/issues/0"),
            (project, "ftp://gitlab.com/group/project/-/issues/1"),
            (project, "https://"),
        ] {
            assert_eq!(references(text, Some(remote)), [], "{text}");
        }
    }

    #[test]
    fn each_counts_once_in_the_order_of_the_text() {
        let text = "[MR](https://gitlab.com/group/project/-/merge_requests/12/diffs).\n\
            https://gitlab.com/group/project/-/issues/34#note_1,\n\
            https://gitlab.com/group/project/-/merge_requests/12\n\
            https://gitlab.com/group/other/-/issues/99";
        let remote = Some("git@gitlab.com:group/project.git");
        assert_eq!(references(text, remote), [change(12), issue(34)]);
        assert_eq!(references("", remote), []);
        assert_eq!(references(text, None), []);
    }

    #[test]
    fn an_address_ends_where_its_sentence_does() {
        let text = "a://b seeHTTP://a.b/1!, <https://c.d/2> https://é/3";
        let all: Vec<_> = addresses(text).collect();
        assert_eq!(all, ["HTTP://a.b/1", "https://c.d/2", "https://é/3"]);
    }

    #[test]
    fn capitals_do_not_matter_in_a_path() {
        let text = "https://GitHub.com/Acme/Paseo/Pull/5";
        assert_eq!(
            references(text, Some("git@github.com:acme/paseo")),
            [change(5)]
        );
    }
}
