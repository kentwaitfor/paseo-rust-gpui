//! Adding a project to a daemon, and what to choose from for that.

use paseo_protocol::{
    DirectorySuggestionsRequest, DirectorySuggestionsResponsePayload,
    DirectorySuggestionsResponsePayloadEntriesItemKind as Kind, GithubRepository,
    ProjectAddRequest, ProjectAddResponsePayloadErrorCode, ProjectCreateDirectoryRequest,
    ProjectGithubCloneProtocol, ProjectGithubCloneRequest, SessionOutboundMessage,
    WorkspaceGithubSearchRepositoriesRequest,
    WorkspaceGithubSearchRepositoriesResponsePayload as Repositories,
    WorkspaceProjectDescriptorPayload,
};

use crate::questions::{Ask, Failure, Question};

/// How many folders or repositories to ask for at once.
const AT_MOST: i64 = 30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewProject {
    /// A folder that is there.
    Folder(String),
    Clone {
        address: String,
        /// For an address without one.
        protocol: Option<ProjectGithubCloneProtocol>,
        into: String,
    },
    Create {
        name: String,
        into: String,
    },
}

/// Why there is no new project.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotAdded {
    #[error("Folder not found")]
    FolderNotFound,
    /// The daemon refused, and may say why.
    #[error("{}", .0.as_deref().unwrap_or("the daemon refused"))]
    Refused(Option<String>),
    #[error(transparent)]
    Failed(#[from] Failure),
}

impl NewProject {
    pub fn question(&self) -> Question {
        let request_id = String::new();
        match self.clone() {
            Self::Folder(path) => ProjectAddRequest {
                r#type: Default::default(),
                cwd: path.trim().into(),
                request_id,
            }
            .into(),
            Self::Clone {
                address,
                protocol,
                into,
            } => ProjectGithubCloneRequest {
                r#type: Default::default(),
                repo: address.trim().into(),
                clone_protocol: protocol,
                target_directory: into.trim().into(),
                request_id,
            }
            .into(),
            Self::Create { name, into } => ProjectCreateDirectoryRequest {
                r#type: Default::default(),
                parent_path: into,
                name: name.trim().into(),
                request_id,
            }
            .into(),
        }
    }

    /// Reads the answer to [`Self::question`].
    pub fn outcome(
        &self,
        answer: &SessionOutboundMessage,
    ) -> Result<WorkspaceProjectDescriptorPayload, NotAdded> {
        /// The payloads name the project and the error in the same way.
        macro_rules! read {
            ($request:ty) => {{
                let broken = || Failure::Broken(<$request>::ANSWER.into());
                let payload = &<$request>::answer(answer).ok_or_else(broken)?.payload;
                (payload.project.clone(), payload.error.clone())
            }};
        }
        let (project, error) = match self {
            Self::Folder(_) => {
                let is_missing = ProjectAddRequest::answer(answer).is_some_and(|answer| {
                    answer.payload.error_code.flatten()
                        == Some(ProjectAddResponsePayloadErrorCode::DirectoryNotFound)
                });
                let read = read!(ProjectAddRequest);
                if is_missing && (read.0.is_none() || is_said(&read.1)) {
                    return Err(NotAdded::FolderNotFound);
                }
                read
            }
            Self::Clone { .. } => read!(ProjectGithubCloneRequest),
            Self::Create { .. } => read!(ProjectCreateDirectoryRequest),
        };
        match project {
            Some(project) if !is_said(&error) => Ok(project),
            _ => Err(NotAdded::Refused(error)),
        }
    }
}

fn is_said(error: &Option<String>) -> bool {
    error.as_ref().is_some_and(|error| !error.is_empty())
}

/// What a search found, and what went wrong with it. There can be both.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Matches<T> {
    pub found: Vec<T>,
    pub problem: Option<String>,
}

/// The question for the folders of the daemon's machine that fit a text.
pub fn find_folders(text: &str) -> DirectorySuggestionsRequest {
    DirectorySuggestionsRequest {
        r#type: Default::default(),
        query: text.to_owned(),
        cwd: None,
        include_files: Some(false),
        include_directories: Some(true),
        match_mode: None,
        limit: Some(AT_MOST),
        request_id: String::new(),
    }
}

/// The answer to [`find_folders`].
pub fn found_folders(answer: &DirectorySuggestionsResponsePayload) -> Matches<String> {
    let entries = answer.entries.iter().flatten();
    let folders = entries.filter(|entry| entry.kind == Kind::Directory);
    Matches {
        found: folders.map(|folder| folder.path.clone()).collect(),
        problem: answer.error.clone(),
    }
}

/// The question for the repositories that the daemon's account at GitHub can see.
pub fn find_repositories(text: &str) -> WorkspaceGithubSearchRepositoriesRequest {
    WorkspaceGithubSearchRepositoriesRequest {
        r#type: Default::default(),
        query: text.to_owned(),
        limit: Some(AT_MOST),
        request_id: String::new(),
    }
}

/// The answer to [`find_repositories`]. With a problem it has no repositories.
pub fn found_repositories(answer: &Repositories) -> Matches<GithubRepository> {
    let refused = |error: &str, is_available: bool| {
        let nothing = "GitHub search is unavailable";
        let said = if error.is_empty() && !is_available {
            nothing
        } else {
            error
        };
        (!said.is_empty()).then(|| said.to_owned())
    };
    let (found, problem) = match answer {
        Repositories::Success(answer) => (&answer.repositories, None),
        Repositories::Unavailable(answer) => (&answer.repositories, refused(&answer.error, false)),
        Repositories::Unauthenticated(answer) => {
            (&answer.repositories, refused(&answer.error, false))
        }
        Repositories::Error(answer) => (&answer.repositories, refused(&answer.error, true)),
    };
    Matches {
        found: match problem {
            Some(_) => Vec::new(),
            None => found.clone(),
        },
        problem,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn answered(kind: &str, payload: Value) -> SessionOutboundMessage {
        serde_json::from_value(json!({ "type": kind, "payload": payload })).unwrap()
    }

    fn project() -> Value {
        json!({
            "projectId": "p", "projectDisplayName": "alpha", "projectRootPath": "/src/alpha",
            "projectKind": "directory",
        })
    }

    #[test]
    fn a_folder_that_is_not_there_is_told_apart() {
        let new = NewProject::Folder("/src/alpha".into());
        let answer = |project: Value, error: Value, code: Value| {
            let payload = json!({
                "requestId": "r", "project": project, "error": error, "errorCode": code,
            });
            let added = new.outcome(&answered("project.add.response", payload));
            added.map(|project| project.project_id)
        };
        assert_eq!(answer(project(), Value::Null, Value::Null), Ok("p".into()));
        assert_eq!(
            answer(Value::Null, json!("No such"), json!("directory_not_found")),
            Err(NotAdded::FolderNotFound)
        );
        assert_eq!(
            answer(project(), json!("Broken"), Value::Null),
            Err(NotAdded::Refused(Some("Broken".into())))
        );
        assert_eq!(
            answer(Value::Null, Value::Null, Value::Null),
            Err(NotAdded::Refused(None))
        );
    }

    #[test]
    fn an_answer_to_something_else_breaks_the_protocol() {
        let payload = json!({ "requestId": "r", "project": project(), "error": null });
        let answer = answered("project.add.response", payload);
        let new = NewProject::Create {
            name: "alpha".into(),
            into: "/src".into(),
        };
        let wanted = Failure::Broken("project.create_directory.response".into());
        assert_eq!(new.outcome(&answer), Err(NotAdded::Failed(wanted)));
    }

    #[test]
    fn a_search_finds_folders_only() {
        let answer = serde_json::from_value(json!({
            "requestId": "r", "directories": [], "error": "Some are missing",
            "entries": [
                { "path": "/src/alpha", "kind": "directory" },
                { "path": "/src/notes.md", "kind": "file" },
            ],
        }));
        let found = found_folders(&answer.unwrap());
        assert_eq!(found.found, ["/src/alpha"]);
        assert_eq!(found.problem.as_deref(), Some("Some are missing"));
    }

    #[test]
    fn github_can_be_missing() {
        let problem = |answer: Value| {
            let answer: Repositories = serde_json::from_value(answer).unwrap();
            found_repositories(&answer).problem
        };
        let missing = |error: &str| {
            json!({
                "status": "unavailable", "requestId": "r", "repositories": [],
                "reason": "gh_missing", "available": false, "error": error,
            })
        };
        assert_eq!(problem(missing("No gh")).as_deref(), Some("No gh"));
        assert_eq!(
            problem(missing("")).as_deref(),
            Some("GitHub search is unavailable")
        );
        assert_eq!(
            problem(json!({
                "status": "success", "requestId": "r", "repositories": [],
                "available": true, "error": null,
            })),
            None
        );
    }
}
