//! Issues and change requests of the repository that a folder belongs to.

use paseo_protocol::{
    AgentAttachment, ChangeRequestCheckoutSource, ForgeChangeRequestAttachment,
    ForgeIssueAttachment, ForgeSearchKind, ForgeSearchRequest, ForgeSearchResponse,
    GitHubIssueAttachment, GitHubPrAttachment, GitHubSearchRequest, GitHubSearchResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chat::Time;
use crate::hello::ServerInfo;

const AT_MOST: i64 = 20;
/// What is at a host that did not say which one it is.
const GITHUB: &str = "github";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Issue,
    /// A pull request, or a merge request on GitLab. Older daemons call both "pr".
    #[serde(alias = "pr")]
    ChangeRequest,
}

/// Tells an issue or change request from the others of its repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Reference {
    pub kind: Kind,
    pub number: i64,
}

impl Reference {
    /// What an attachment points at.
    pub fn of(attachment: &AgentAttachment) -> Option<Self> {
        let (kind, number) = match attachment {
            AgentAttachment::ForgeIssue(one) => (Kind::Issue, one.number),
            AgentAttachment::GithubIssue(one) => (Kind::Issue, one.number),
            AgentAttachment::ForgeChangeRequest(one) => (Kind::ChangeRequest, one.number),
            AgentAttachment::GithubPr(one) => (Kind::ChangeRequest, one.number),
            _ => return None,
        };
        Some(Self { kind, number })
    }
}

/// An issue or change request that a search found.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub kind: Kind,
    /// Where the repository is hosted, such as "gitlab". `None` stands for GitHub.
    pub forge: Option<String>,
    pub number: i64,
    pub title: String,
    pub url: String,
    #[serde(deserialize_with = "Option::deserialize")]
    body: Option<String>,
    project_path: Option<String>,
    base_ref_name: Option<String>,
    head_ref_name: Option<String>,
    /// Such as "open" or "merged". Each host has its own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    updated_at: Option<String>,
}

impl Found {
    /// The branch with the changes. Without it, nobody can work on them.
    pub fn branch(&self) -> Option<&str> {
        self.head_ref_name
            .as_deref()
            .filter(|name| !name.is_empty())
    }

    /// The text below the title.
    pub fn body(&self) -> Option<&str> {
        self.body.as_deref().filter(|body| !body.is_empty())
    }

    pub fn last_change(&self) -> Option<Time> {
        Time::parse(self.updated_at.as_deref()?)
    }

    /// What the daemon needs to work on a change request.
    pub fn checkout(&self) -> ChangeRequestCheckoutSource {
        let path = self.project_path.clone();
        ChangeRequestCheckoutSource {
            kind: Default::default(),
            forge: Some(self.forge.clone().unwrap_or_else(|| GITHUB.into())),
            number: self.number,
            project_path: path.filter(|path| !path.is_empty()),
        }
    }

    pub const fn reference(&self) -> Reference {
        Reference {
            kind: self.kind,
            number: self.number,
        }
    }

    /// What goes with a message.
    pub fn attachment(self) -> AgentAttachment {
        let text = |text: Option<String>| text.filter(|text| !text.is_empty());
        let (body, project_path) = (text(self.body).map(Some), text(self.project_path));
        let forge = Some(self.forge.unwrap_or_else(|| GITHUB.into()));
        match self.kind {
            Kind::Issue => AgentAttachment::ForgeIssue(Box::new(ForgeIssueAttachment {
                r#type: Default::default(),
                mime_type: Default::default(),
                forge,
                number: self.number,
                title: self.title,
                url: self.url,
                body,
                project_path,
            })),
            Kind::ChangeRequest => {
                AgentAttachment::ForgeChangeRequest(Box::new(ForgeChangeRequestAttachment {
                    r#type: Default::default(),
                    mime_type: Default::default(),
                    forge,
                    number: self.number,
                    title: self.title,
                    url: self.url,
                    body,
                    project_path,
                    base_ref_name: text(self.base_ref_name).map(Some),
                    head_ref_name: text(self.head_ref_name).map(Some),
                }))
            }
        }
    }
}

/// Which of the two searches a daemon has.
#[derive(Debug, Clone, PartialEq)]
pub enum Search {
    Any(Box<ForgeSearchRequest>),
    /// Daemons before 0.2 only know GitHub.
    GitHub(Box<GitHubSearchRequest>),
}

/// Asks for those that fit a text, or a number, in the repository of this folder. Without a kind,
/// it asks for both.
pub fn search(folder: &str, text: &str, kind: Option<Kind>, server: Option<&ServerInfo>) -> Search {
    let knows_all = knows_all(server);
    let kinds = kind.map(|kind| vec![wire(kind, knows_all)]);
    let (cwd, query) = (folder.to_owned(), text.trim().to_owned());
    if knows_all {
        Search::Any(Box::new(ForgeSearchRequest {
            r#type: Default::default(),
            cwd,
            query,
            limit: Some(AT_MOST),
            kinds,
            request_id: String::new(),
        }))
    } else {
        Search::GitHub(Box::new(GitHubSearchRequest {
            r#type: Default::default(),
            cwd,
            query,
            limit: Some(AT_MOST),
            kinds,
            request_id: String::new(),
        }))
    }
}

const fn wire(kind: Kind, knows_all: bool) -> ForgeSearchKind {
    match (kind, knows_all) {
        (Kind::Issue, true) => ForgeSearchKind::Issue,
        (Kind::Issue, false) => ForgeSearchKind::GithubIssue,
        (Kind::ChangeRequest, true) => ForgeSearchKind::ChangeRequest,
        (Kind::ChangeRequest, false) => ForgeSearchKind::GithubPr,
    }
}

fn knows_all(server: Option<&ServerInfo>) -> bool {
    server.is_some_and(|server| server.can("forgeSearch"))
}

/// The items that can be read. As in Paseo, nothing is said of an error that is beside them.
pub fn found(answer: &ForgeSearchResponse) -> Vec<Found> {
    read(&answer.payload.items)
}

/// As [`found`], from a daemon before 0.2.
pub fn found_on_github(answer: &GitHubSearchResponse) -> Vec<Found> {
    read(&answer.payload.items)
}

fn read(items: &[Value]) -> Vec<Found> {
    let items = items.iter().map(Found::deserialize);
    items.filter_map(Result::ok).collect()
}

/// Turns an attachment into what this daemon can read.
pub fn readable(attachment: AgentAttachment, server: Option<&ServerInfo>) -> AgentAttachment {
    if knows_all(server) {
        return attachment;
    }
    match attachment {
        AgentAttachment::ForgeIssue(one) => {
            AgentAttachment::GithubIssue(Box::new(GitHubIssueAttachment {
                r#type: Default::default(),
                mime_type: Default::default(),
                number: one.number,
                title: one.title,
                url: one.url,
                body: one.body,
            }))
        }
        AgentAttachment::ForgeChangeRequest(one) => {
            AgentAttachment::GithubPr(Box::new(GitHubPrAttachment {
                r#type: Default::default(),
                mime_type: Default::default(),
                number: one.number,
                title: one.title,
                url: one.url,
                body: one.body,
                base_ref_name: one.base_ref_name,
                head_ref_name: one.head_ref_name,
            }))
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(kind: &str) -> Value {
        json!({
            "kind": kind, "number": 7, "title": "Fix it", "url": "https://example.com/7",
            "state": "open", "body": "", "labels": [], "baseRefName": "main", "headRefName": null,
        })
    }

    #[test]
    fn an_item_that_cannot_be_read_is_left_out() {
        let mut broken = item("issue");
        broken.as_object_mut().unwrap().remove("body");
        let found = read(&[item("issue"), broken, item("pr"), item("epic")]);
        let kinds: Vec<_> = found.iter().map(|one| one.kind).collect();
        assert_eq!(kinds, [Kind::Issue, Kind::ChangeRequest]);
    }

    #[test]
    fn empty_fields_do_not_go_with_a_message() {
        let found = read(&[item("change_request")]).remove(0);
        let reference = found.reference();
        let attachment = found.attachment();
        assert_eq!(Reference::of(&attachment), Some(reference));
        assert_eq!(
            serde_json::to_value(&attachment).unwrap(),
            json!({
                "type": "forge_change_request",
                "mimeType": "application/paseo-forge-change-request", "forge": "github",
                "number": 7, "title": "Fix it", "url": "https://example.com/7",
                "baseRefName": "main",
            })
        );
    }

    #[test]
    fn an_old_daemon_gets_what_it_knows() {
        let attachment = read(&[item("issue")]).remove(0).attachment();
        let old = readable(attachment.clone(), None);
        assert_eq!(Reference::of(&old), Reference::of(&attachment));
        assert_eq!(
            serde_json::to_value(&old).unwrap(),
            json!({
                "type": "github_issue", "mimeType": "application/github-issue",
                "number": 7, "title": "Fix it", "url": "https://example.com/7",
            })
        );
        assert!(
            matches!(search("/a", " 7 ", None, None), Search::GitHub(asked) if asked.query == "7")
        );
    }
}
