//! What the answers of Gitea about pull requests mean.

use paseo_core::pull_requests::{Check, Facts, GiteaFacts, Mergeable, PullRequest};
use paseo_core::remotes::{ProjectPath, Repository};
use serde::Deserialize;
use url::Url;

use crate::adapters::host_program::not_null;

/// `tea` can also succeed with an error of the host, which has none of these values.
#[derive(Deserialize)]
pub struct RepositoryView {
    #[expect(dead_code, reason = "an error does not have it")]
    full_name: String,
    pub default_branch: Option<String>,
    parent: Option<Parent>,
}

#[derive(Deserialize)]
struct Parent {
    #[serde(default, deserialize_with = "not_null")]
    full_name: Option<String>,
}

impl RepositoryView {
    pub fn parent(self) -> Option<ProjectPath> {
        ProjectPath::read(&self.parent?.full_name?)
    }
}

/// One pull request as Gitea sends it.
#[derive(Deserialize)]
pub struct Found {
    pub number: u64,
    html_url: String,
    title: String,
    state: String,
    #[serde(default, deserialize_with = "not_null")]
    draft: Option<bool>,
    #[serde(default, deserialize_with = "not_null")]
    merged: Option<bool>,
    mergeable: Option<bool>,
    pub head: Head,
    base: Base,
}

#[derive(Deserialize)]
pub struct Head {
    r#ref: String,
    pub sha: String,
    repo: Option<Holder>,
}

#[derive(Deserialize)]
struct Base {
    r#ref: String,
    repo: Option<Holder>,
}

#[derive(Deserialize)]
struct Holder {
    owner: Option<Owner>,
}

#[derive(Deserialize)]
struct Owner {
    #[serde(default, deserialize_with = "not_null")]
    login: Option<String>,
}

/// The branch of a pull request, with its owner if that is somebody else.
#[derive(Debug, PartialEq, Eq)]
pub struct Named<'a> {
    pub branch: &'a str,
    pub owner: Option<&'a str>,
}

impl<'a> Named<'a> {
    /// Reads the form of `tea`, such as `ann:fix`.
    pub fn read(text: &'a str) -> Self {
        match text.split_once(':') {
            Some((owner, branch)) => Self {
                branch,
                owner: Some(owner),
            },
            None => Self {
                branch: text,
                owner: None,
            },
        }
    }

    /// Two forks can have a branch of the same name, so the owner has to fit, too. `url` is where the pull request is.
    /// Without an `owner`, only a branch in the repository itself counts.
    pub fn is(&self, branch: &str, owner: Option<&str>, url: &str) -> bool {
        self.branch == branch
            && match owner {
                None => self.owner.is_none(),
                Some(owner) => match self.owner {
                    Some(there) => there == owner,
                    None => repository_at(url).is_some_and(|there| there.owner == owner),
                },
            }
    }
}

impl Found {
    pub fn named(&self) -> Named<'_> {
        let there = owner_of(&self.head.repo).filter(|owner| !owner.is_empty());
        Named {
            branch: &self.head.r#ref,
            owner: there.filter(|there| Some(*there) != owner_of(&self.base.repo)),
        }
    }

    pub fn is(&self, branch: &str, owner: Option<&str>) -> bool {
        self.named().is(branch, owner, &self.html_url)
    }

    pub fn is_open(&self) -> bool {
        self.state.eq_ignore_ascii_case("open")
    }

    pub fn repository(&self) -> Option<Repository> {
        repository_at(&self.html_url)
    }

    pub fn pull_request(self, checks: Vec<Check>) -> PullRequest {
        let is_merged = self.merged == Some(true) || self.state.eq_ignore_ascii_case("merged");
        let state = match () {
            () if is_merged => "merged",
            () if self.is_open() => "open",
            () => "closed",
        };
        let can_be_merged = self.mergeable == Some(true);
        let is_unfinished = || !can_be_merged && is_marked(&self.title);
        let is_draft = state == "open" && self.draft.unwrap_or_else(is_unfinished);
        PullRequest {
            number: Some(self.number),
            repository: self.repository().map(Into::into),
            url: self.html_url,
            title: self.title,
            state: state.into(),
            is_merged,
            is_draft,
            base: self.base.r#ref,
            head: self.head.r#ref,
            commit: Some(self.head.sha),
            mergeable: match self.mergeable {
                Some(true) => Mergeable::Yes,
                // Gitea also says it about drafts, without any conflict.
                Some(false) if !is_draft => Mergeable::Conflicts,
                Some(false) | None => Mergeable::Unknown,
            },
            checks,
            said_of_checks: None,
            review: None,
            facts: Some(Facts::Gitea(GiteaFacts {
                can_be_merged,
                is_merged,
            })),
        }
    }
}

fn owner_of(holder: &Option<Holder>) -> Option<&str> {
    holder.as_ref()?.owner.as_ref()?.login.as_deref()
}

/// Whether a title says that the work goes on. Gitea and Forgejo know these words from the start.
fn is_marked(title: &str) -> bool {
    let starts = |words: &str| {
        let start = title.get(..words.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(words))
    };
    starts("wip:") || starts("[wip]")
}

/// The repository in the address of a pull request.
pub fn repository_at(url: &str) -> Option<Repository> {
    let url = Url::parse(url).ok()?;
    let mut parts = url.path_segments()?.filter(|part| !part.is_empty());
    Some(Repository {
        owner: parts.next()?.to_owned(),
        name: parts.next()?.to_owned(),
    })
}

/// One issue or pull request as the lists of `tea` have it.
#[derive(Deserialize)]
pub struct Listed {
    index: String,
    state: String,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    head: String,
    #[serde(default)]
    labels: String,
    #[serde(default)]
    pub updated: String,
}

impl Listed {
    pub fn head(&self) -> Named<'_> {
        Named::read(&self.head)
    }

    pub fn is(&self, branch: &str, owner: Option<&str>) -> bool {
        self.head().is(branch, owner, &self.url)
    }

    pub fn number(&self) -> Option<u64> {
        self.index.trim().parse().ok()
    }

    /// In Paseo's words.
    pub fn state(&self) -> &'static str {
        match &*self.state.to_lowercase() {
            "open" => "open",
            "merged" => "merged",
            _ => "closed",
        }
    }

    pub fn labels(&self) -> Vec<String> {
        let labels = self.labels.split(',').map(str::trim);
        let labels = labels.filter(|label| !label.is_empty());
        labels.map(str::to_owned).collect()
    }
}

/// One pull request as `tea pr` prints it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewed {
    pub index: u64,
    pub url: String,
    #[serde(default, deserialize_with = "not_null")]
    pub head_sha: Option<String>,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub head: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(more: serde_json::Value) -> Found {
        let mut found = serde_json::json!({
            "number": 7,
            "html_url": "https://git.example.com/team/app/pulls/7",
            "title": "Work",
            "state": "open",
            "mergeable": false,
            "head": {"ref": "fix", "sha": "a", "repo": {"owner": {"login": "ann"}}},
            "base": {"ref": "main", "repo": {"owner": {"login": "team"}}},
        });
        let more = more.as_object().unwrap().clone();
        found.as_object_mut().unwrap().extend(more);
        serde_json::from_value(found).unwrap()
    }

    #[test]
    fn the_owner_of_a_branch_counts() {
        let fork = found(serde_json::json!({}));
        assert!(fork.is("fix", Some("ann")) && !fork.is("fix", Some("team")));
        assert!(!fork.is("fix", None) && !fork.is("main", Some("ann")));
        let own = found(serde_json::json!({ "head": {"ref": "fix", "sha": "a", "repo": null} }));
        assert!(own.is("fix", Some("team")) && own.is("fix", None));
        assert!(!own.is("fix", Some("ann")));
        assert_eq!(Named::read("ann:fix").owner, Some("ann"));
    }

    #[test]
    fn a_draft_has_no_conflicts() {
        let state = |more| {
            let request = found(more).pull_request(vec![]);
            (request.is_draft, request.mergeable)
        };
        let json = |text: &str| serde_json::from_str(text).unwrap();
        assert_eq!(state(json("{}")), (false, Mergeable::Conflicts));
        for title in [
            r#"{"title": "WIP: a"}"#,
            r#"{"title": "[wip] a"}"#,
            r#"{"draft": true}"#,
        ] {
            assert_eq!(state(json(title)), (true, Mergeable::Unknown), "{title}");
        }
        let ready = r#"{"title": "WIP: a", "mergeable": true}"#;
        assert_eq!(state(json(ready)), (false, Mergeable::Yes));
        let plain = r#"{"title": "WIP: a", "draft": false}"#;
        assert_eq!(state(json(plain)), (false, Mergeable::Conflicts));
        let merged = r#"{"draft": true, "merged": true, "state": "closed"}"#;
        assert_eq!(state(json(merged)), (false, Mergeable::Conflicts));
    }
}
