//! Projects that come from another machine.

use paseo_core::remotes::{Protocol, Source};
use paseo_protocol::{
    GithubRepository, GithubRepositoryVisibility as Visibility, ProjectGithubCloneProtocol,
    ProjectGithubCloneRequest, ProjectGithubCloneResponse, ProjectGithubCloneResponsePayload,
    SessionOutboundMessage as Answer, WorkspaceGithubSearchRepositoriesRequest,
    WorkspaceGithubSearchRepositoriesResponse,
    WorkspaceGithubSearchRepositoriesResponsePayload as Payload,
    WorkspaceGithubSearchRepositoriesResponsePayloadError as Failed,
    WorkspaceGithubSearchRepositoriesResponsePayloadSuccess as Success,
    WorkspaceGithubSearchRepositoriesResponsePayloadUnauthenticated as SignedOut,
    WorkspaceGithubSearchRepositoriesResponsePayloadUnavailable as Unavailable,
};

use crate::adapters::github::Hosted;
use crate::code_hosts::Failure;
use crate::connections::Daemon;
use crate::connections::outbox::Outbox;

pub async fn clone(daemon: &Daemon, request: ProjectGithubCloneRequest, outbox: &Outbox) -> Answer {
    let protocol = request.clone_protocol.map(|protocol| match protocol {
        ProjectGithubCloneProtocol::Https => Protocol::Https,
        ProjectGithubCloneProtocol::Ssh => Protocol::Ssh,
    });
    let source = Source::read(&request.repo, protocol);
    let (shown, checkout_path, project, error) = match source {
        Err(error) => (
            request.repo.trim().to_owned(),
            None,
            None,
            Some(error.to_string()),
        ),
        Ok(source) => {
            let parent = daemon.workspaces.absolute(request.target_directory.trim());
            let (root, cloned) = daemon.workspaces.clone_project(&source, &parent).await;
            let (project, error) = match cloned {
                Ok(project) => (Some(outbox.describe(daemon, &project).await), None),
                Err(error) => (None, Some(error.to_string())),
            };
            (source.shown, Some(root), project, error)
        }
    };
    if error.is_some() {
        // The reason can have an address with a password in it, so it only goes to the client.
        tracing::error!("a repository was not cloned");
    }
    Answer::ProjectGithubCloneResponse(Box::new(ProjectGithubCloneResponse {
        r#type: Default::default(),
        payload: ProjectGithubCloneResponsePayload {
            request_id: request.request_id,
            repo: shown,
            checkout_path,
            project,
            error,
        },
    }))
}

pub async fn search(daemon: &Daemon, request: WorkspaceGithubSearchRepositoriesRequest) -> Answer {
    let home = daemon.workspaces.absolute("~");
    let hosts = &daemon.code_hosts;
    let found = hosts.repositories(&home, &request.query, request.limit);
    let request_id = request.request_id;
    let payload = match found.await {
        Ok(found) => Payload::Success(Box::new(Success {
            status: Default::default(),
            request_id,
            repositories: found.into_iter().map(describe).collect(),
            available: Default::default(),
            error: (),
        })),
        Err(failure) => {
            tracing::warn!(error = %failure, "no repositories were found");
            not_found(failure, request_id)
        }
    };
    Answer::WorkspaceGithubSearchRepositoriesResponse(Box::new(
        WorkspaceGithubSearchRepositoriesResponse {
            r#type: Default::default(),
            payload,
        },
    ))
}

fn not_found(failure: Failure, request_id: String) -> Payload {
    match failure {
        Failure::NotInstalled(_) => Payload::Unavailable(Box::new(Unavailable {
            status: Default::default(),
            request_id,
            repositories: vec![],
            reason: Default::default(),
            available: Default::default(),
            error: failure.to_string(),
        })),
        Failure::SignedOut { .. } => Payload::Unauthenticated(Box::new(SignedOut {
            status: Default::default(),
            request_id,
            repositories: vec![],
            available: Default::default(),
            error: "GitHub CLI is not authenticated. Run gh auth login on the host.".into(),
        })),
        failure => Payload::Error(Box::new(Failed {
            status: Default::default(),
            request_id,
            repositories: vec![],
            available: Default::default(),
            error: match &failure {
                Failure::Refused { said, .. } if !said.trim().is_empty() => said.trim().to_owned(),
                _ => failure.to_string(),
            },
        })),
    }
}

fn describe(one: Hosted) -> GithubRepository {
    GithubRepository {
        id: one.id,
        name: one.name,
        name_with_owner: one.full_name,
        description: one.description,
        visibility: match one.is_private {
            true => Visibility::Private,
            false => Visibility::Public,
        },
        updated_at: one.updated_at,
        clone_url: one.address,
    }
}
