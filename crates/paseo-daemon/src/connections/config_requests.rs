//! Answers to requests that read and save the `paseo.json` of a project.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use paseo_core::project_config::{check, setup};
use paseo_protocol::{
    PaseoConfigRaw, PaseoConfigRevision, ProjectConfigRpcError as Wrong,
    ProjectConfigRpcErrorInvalidProjectConfig, ProjectConfigRpcErrorProjectNotFound,
    ProjectConfigRpcErrorStaleProjectConfig, ProjectConfigRpcErrorWriteFailed,
    ReadProjectConfigRequestMessage, ReadProjectConfigResponseMessage,
    ReadProjectConfigResponseMessagePayload as Read,
    ReadProjectConfigResponseMessagePayloadOption as ReadWell,
    ReadProjectConfigResponseMessagePayloadOption2 as ReadBadly, SessionOutboundMessage as Answer,
    WriteProjectConfigRequestMessage, WriteProjectConfigResponseMessage,
    WriteProjectConfigResponseMessagePayload as Written,
    WriteProjectConfigResponseMessagePayloadOption as WrittenWell,
    WriteProjectConfigResponseMessagePayloadOption2 as WrittenBadly,
};
use serde_json::Value;

use super::Daemon;
use crate::adapters::git;
use crate::adapters::project_files::Revision;
use crate::project_configs::{Edited, NotSaved};
use crate::workspaces::resolved;

/// How often the files of open workspaces are looked at. As for a file that a client follows, that
/// costs next to nothing, and it works for links and for folders that come back.
const LOOK: Duration = Duration::from_millis(500);

/// The folder of a project that is not archived, for whatever path a client has for it.
async fn root_of(daemon: &Daemon, asked: &str) -> Option<String> {
    let asked = resolved(Path::new(asked));
    let is_known = async |root: &str| {
        let projects = daemon.workspaces.projects().await;
        projects
            .iter()
            .any(|project| resolved(Path::new(&project.root_path)) == root)
    };
    if is_known(&asked).await {
        return Some(asked);
    }
    let real = daemon.scripts.configs.real_root(&asked).await?;
    is_known(&real).await.then_some(real)
}

pub async fn read(daemon: &Daemon, request: ReadProjectConfigRequestMessage) -> Answer {
    let root = root_of(daemon, &request.repo_root).await;
    let read = match &root {
        None => Err(not_found()),
        Some(root) => {
            let read = daemon.scripts.configs.to_edit(root).await;
            let read = read.map_err(|_| invalid());
            read.and_then(|edited| edited.map(in_protocol).transpose())
        }
    };
    let request_id = request.request_id;
    let repo_root = root.unwrap_or(request.repo_root);
    let payload = match read {
        Ok(found) => {
            let config = found.as_ref().map(|(config, _)| config);
            let changed = has_new_setup(&repo_root, config).await;
            let (config, revision) = found.unzip();
            Read::Option(Box::new(ReadWell {
                request_id,
                repo_root,
                ok: Default::default(),
                config,
                revision,
                has_uncommitted_worktree_setup_changes: changed,
            }))
        }
        Err(error) => Read::Option_(Box::new(ReadBadly {
            request_id,
            repo_root,
            ok: Default::default(),
            error,
        })),
    };
    Answer::ReadProjectConfigResponse(Box::new(ReadProjectConfigResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

pub async fn write(daemon: &Daemon, request: WriteProjectConfigRequestMessage) -> Answer {
    let root = root_of(daemon, &request.repo_root).await;
    let written = match &root {
        None => Err(not_found()),
        Some(root) => save(daemon, root, &request).await,
    };
    let request_id = request.request_id;
    let repo_root = root.unwrap_or(request.repo_root);
    let payload = match written {
        Ok((config, revision)) => Written::Option(Box::new(WrittenWell {
            has_uncommitted_worktree_setup_changes: has_new_setup(&repo_root, Some(&config)).await,
            request_id,
            repo_root,
            ok: Default::default(),
            config,
            revision,
        })),
        Err(error) => Written::Option_(Box::new(WrittenBadly {
            request_id,
            repo_root,
            ok: Default::default(),
            error,
        })),
    };
    Answer::WriteProjectConfigResponse(Box::new(WriteProjectConfigResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

async fn save(
    daemon: &Daemon,
    root: &str,
    request: &WriteProjectConfigRequestMessage,
) -> Result<(PaseoConfigRaw, PaseoConfigRevision), Wrong> {
    let config = serde_json::to_value(&request.config);
    let config = config.map_err(|_| invalid())?;
    let knows = request.expected_revision.as_ref().map(|known| Revision {
        modified: known.mtime_ms.0,
        size: known.size.0 as u64,
    });
    let saved = daemon.scripts.configs.save(root, config, knows).await;
    let saved = saved.map_err(|error| match error {
        NotSaved::Invalid => invalid(),
        NotSaved::Failed => failed(),
        NotSaved::Stale(now) => {
            Wrong::StaleProjectConfig(Box::new(ProjectConfigRpcErrorStaleProjectConfig {
                code: Default::default(),
                current_revision: now.map(revision),
            }))
        }
    })?;
    in_protocol(saved)
}

fn not_found() -> Wrong {
    Wrong::ProjectNotFound(Box::new(ProjectConfigRpcErrorProjectNotFound {
        code: Default::default(),
    }))
}

fn invalid() -> Wrong {
    Wrong::InvalidProjectConfig(Box::new(ProjectConfigRpcErrorInvalidProjectConfig {
        code: Default::default(),
    }))
}

fn failed() -> Wrong {
    Wrong::WriteFailed(Box::new(ProjectConfigRpcErrorWriteFailed {
        code: Default::default(),
    }))
}

fn revision(revision: Revision) -> PaseoConfigRevision {
    PaseoConfigRevision {
        mtime_ms: revision.modified.into(),
        size: (revision.size as f64).into(),
    }
}

fn in_protocol((config, version): Edited) -> Result<(PaseoConfigRaw, PaseoConfigRevision), Wrong> {
    let config = serde_json::from_value(config);
    let config = config.map_err(|_| invalid())?;
    Ok((config, revision(version)))
}

/// Whether the commands for new worktrees are others than in the last commit, so that a new worktree
/// would not have them. `None` if nobody can tell.
async fn has_new_setup(root: &str, config: Option<&PaseoConfigRaw>) -> Option<bool> {
    let now = config.map(serde_json::to_value).transpose().ok()?;
    let now = setup(&now.unwrap_or_default());
    let committed = match git::committed(root, "paseo.json").await {
        Ok(committed) => committed,
        Err(error) => {
            tracing::debug!(%error, root, "cannot read the committed paseo.json");
            return None;
        }
    };
    let Some(text) = committed else {
        return Some(!now.is_empty());
    };
    let committed: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    Some(now != setup(&check(committed).to_edit?))
}

/// Tells clients when the `paseo.json` of an open workspace changes.
pub async fn follow_projects(daemon: Arc<Daemon>) {
    loop {
        tokio::time::sleep(LOOK).await;
        if daemon.sessions.all().is_empty() {
            continue;
        }
        let folders = daemon.workspaces.places().await.folders();
        let folders = folders.iter().map(String::as_str);
        daemon.scripts.configs.follow(folders).await;
    }
}
