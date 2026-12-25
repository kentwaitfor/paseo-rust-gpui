//! Issues and pull requests that a user can search for.

use std::cmp::Reverse;

use crate::remotes::ProjectPath;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Issue,
    PullRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// The repository, if the host says it.
    pub project: Option<ProjectPath>,
    pub state: String,
    pub body: Option<String>,
    pub labels: Vec<String>,
    /// Only a pull request has them.
    pub branches: Option<Branches>,
    pub updated_at: String,
    /// The same in milliseconds, or 0 if it is no time.
    pub updated: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branches {
    pub base: String,
    pub head: String,
}

impl Ticket {
    pub fn kind(&self) -> Kind {
        match self.branches {
            Some(_) => Kind::PullRequest,
            None => Kind::Issue,
        }
    }
}

/// Puts those with the number `first` before the others, and then the newest ones. Issues come before pull requests of
/// the same time.
pub fn sorted(issues: Vec<Ticket>, pull_requests: Vec<Ticket>, first: Option<u64>) -> Vec<Ticket> {
    let mut all = issues;
    all.extend(pull_requests);
    all.sort_by_key(|ticket| (Some(ticket.number) != first, Reverse(ticket.updated)));
    all
}

/// The number that somebody searches for, if it is one.
pub fn number(asked: &str) -> Option<u64> {
    let asked = asked.trim();
    let is_number = asked.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| asked.parse().ok()).flatten()
}

/// What to search for. Whoever pastes the address of a ticket means its number, whatever repository it is in.
/// `host` is the company's own GitHub, if there is one.
pub fn query<'a>(asked: &'a str, host: Option<&str>) -> &'a str {
    let address = asked.trim();
    let on = |host| number_at(address, host);
    on("github.com").or_else(|| on(host?)).unwrap_or(asked)
}

/// The number in the address of an issue or a pull request.
fn number_at<'a>(address: &'a str, host: &str) -> Option<&'a str> {
    let rest = after(address, "https://").or_else(|| after(address, "http://"))?;
    let rest = after(rest, host)?.strip_prefix('/')?;
    let mut parts = rest.splitn(4, '/');
    let is_name = |part: &str| !part.is_empty() && !part.contains(char::is_whitespace);
    for _ in ["owner", "name"] {
        parts.next().filter(|part| is_name(part))?;
    }
    let kind = parts.next()?;
    if !["pull", "issues"]
        .iter()
        .any(|one| kind.eq_ignore_ascii_case(one))
    {
        return None;
    }
    let last = parts.next()?;
    let end = last.find(|c: char| !c.is_ascii_digit());
    let (number, rest) = last.split_at(end.unwrap_or(last.len()));
    let is_end = rest.is_empty() || rest.starts_with(['/', '?', '#']) && rest.lines().count() == 1;
    (!number.is_empty() && is_end).then_some(number)
}

/// What comes after `start`, whose case does not matter.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (found, rest) = text.split_at_checked(start.len())?;
    found.eq_ignore_ascii_case(start).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_stands_for_its_number() {
        let found = |asked| query(asked, Some("git.example.com"));
        assert_eq!(found(" https://github.com/o/n/pull/12 "), "12");
        assert_eq!(found("HTTP://GitHub.com/o/n/Issues/7/files?a#b"), "7");
        assert_eq!(found("https://git.example.com/o/n/pull/3#c"), "3");
        for other in [
            " fix it ",
            "https://github.com/o/n/pull/12a",
            "https://github.com/o/n/pull/",
            "https://github.com/o/n/pulls/12",
            "https://github.com/o /n/pull/12",
            "https://github.com/pull/12",
            "https://example.com/o/n/pull/12",
        ] {
            assert_eq!(found(other), other);
        }
        let own = "https://git.example.com/o/n/pull/3";
        assert_eq!(query(own, None), own);
    }
}
