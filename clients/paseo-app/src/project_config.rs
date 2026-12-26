//! The projects of a daemon for the settings, and their `paseo.json`.

use std::sync::Arc;

use gpui::{App, SharedString, Task, WeakEntity};
use paseo_client::Failure;
use paseo_client::directory::{Progress, Shown};
use paseo_client::prompts::base64;
use paseo_network::{Client, website_icon};
use paseo_protocol::{
    Number, PaseoConfigRevision, ProjectConfigRpcError, ProjectIconSetRequest, ProjectIconSource,
    ProjectIconSourceAutomatic, ProjectIconSourceUpload, ProjectRenameRequest,
    ReadProjectConfigRequestMessage, ReadProjectConfigResponseMessagePayload as WasRead,
    WriteProjectConfigRequestMessage, WriteProjectConfigResponseMessagePayload as Written,
};
use paseo_screens::Screens;
use paseo_settings::project::{self, File, ReadProblem, Revision, SaveProblem};
use paseo_settings_view::{Project, ProjectStore, Projects};
use paseo_workspaces::{HostId, Told, placed};
use serde_json::{Map, Value};

/// Whether the `paseo.json` there has a setup for new worktrees. `None` if it can't be read.
pub(crate) async fn has_setup(client: &Client, folder: String) -> Result<Option<bool>, Failure> {
    let file = read(client, folder).await?;
    Ok(file.ok().map(|file| project::has_setup(&file.config)))
}

/// Tells the screens what it learns about the setup of worktrees.
pub(crate) struct Overheard {
    pub(crate) store: Remote,
    pub(crate) host: HostId,
    pub(crate) screens: WeakEntity<Screens>,
}

impl Overheard {
    fn tell<E: 'static>(
        &self,
        root: &str,
        file: Task<Result<File, E>>,
        cx: &App,
    ) -> Task<Result<File, E>> {
        let (host, screens, root) = (self.host.clone(), self.screens.clone(), root.to_owned());
        cx.spawn(async move |cx| {
            let file = file.await?;
            let has_setup = project::has_setup(&file.config);
            // Without the screens nobody waits for it.
            let _ = screens.update(cx, |screens, cx| {
                screens.follow_setup(&host, &root, has_setup, cx);
            });
            Ok(file)
        })
    }
}

impl ProjectStore for Overheard {
    fn read(&self, root: &str, cx: &App) -> Task<Result<File, ReadProblem>> {
        self.tell(root, self.store.read(root, cx), cx)
    }

    fn write(
        &self,
        root: &str,
        config: Value,
        known: Option<Revision>,
        cx: &App,
    ) -> Task<Result<File, SaveProblem>> {
        self.tell(root, self.store.write(root, config, known, cx), cx)
    }

    fn rename(&self, id: &str, name: Option<&str>, cx: &App) -> Task<Result<(), String>> {
        self.store.rename(id, name, cx)
    }

    fn set_icon(&self, id: &str, picture: Option<&[u8]>, cx: &App) -> Task<Result<(), String>> {
        self.store.set_icon(id, picture, cx)
    }

    fn load_icon(&self, address: &str, cx: &App) -> Task<Result<Arc<[u8]>, String>> {
        self.store.load_icon(address, cx)
    }
}

/// The files as this daemon reads and writes them.
pub(crate) struct Remote(pub(crate) Client);

impl ProjectStore for Remote {
    fn read(&self, root: &str, cx: &App) -> Task<Result<File, ReadProblem>> {
        let (client, root) = (self.0.clone(), root.to_owned());
        cx.spawn(async move |_| read(&client, root).await.map_err(unanswered)?)
    }

    fn write(
        &self,
        root: &str,
        config: Value,
        known: Option<Revision>,
        cx: &App,
    ) -> Task<Result<File, SaveProblem>> {
        let (client, repo_root) = (self.0.clone(), root.to_owned());
        cx.spawn(async move |_| {
            let asked = WriteProjectConfigRequestMessage {
                r#type: Default::default(),
                request_id: String::new(),
                repo_root,
                config: serde_json::from_value(config).map_err(|_| SaveProblem::Other)?,
                expected_revision: known.map(|known| PaseoConfigRevision {
                    mtime_ms: Number(known.modified_ms),
                    size: Number(known.size),
                }),
            };
            let answer = client.ask(asked).await.map_err(|_| SaveProblem::Other)?;
            match &answer.payload {
                Written::Option(written) => Ok(File {
                    config: serde_json::to_value(&written.config)
                        .map_err(|_| SaveProblem::Other)?,
                    revision: Some(revision(&written.revision)),
                    has_uncommitted_setup: written.has_uncommitted_worktree_setup_changes
                        == Some(true),
                }),
                Written::Option_(refused) => Err(match refused.error {
                    ProjectConfigRpcError::StaleProjectConfig(_) => SaveProblem::Stale,
                    ProjectConfigRpcError::WriteFailed(_) => SaveProblem::Failed,
                    _ => SaveProblem::Other,
                }),
            }
        })
    }

    fn rename(&self, id: &str, name: Option<&str>, cx: &App) -> Task<Result<(), String>> {
        let client = self.0.clone();
        let asked = ProjectRenameRequest {
            r#type: Default::default(),
            project_id: id.into(),
            custom_name: name.map(str::to_owned),
            request_id: String::new(),
        };
        cx.spawn(async move |_| {
            let answer = client.ask(asked).await.map_err(crate::daemon::why)?;
            if answer.payload.accepted {
                Ok(())
            } else {
                let why = answer.payload.error.clone();
                Err(why.unwrap_or_else(|| "renameProject rejected".into()))
            }
        })
    }

    fn set_icon(&self, id: &str, picture: Option<&[u8]>, cx: &App) -> Task<Result<(), String>> {
        let client = self.0.clone();
        let source = match picture {
            None => ProjectIconSource::Automatic(Box::new(ProjectIconSourceAutomatic {
                r#type: Default::default(),
            })),
            Some(bytes) => ProjectIconSource::Upload(Box::new(ProjectIconSourceUpload {
                r#type: Default::default(),
                data: base64(bytes),
            })),
        };
        let asked = ProjectIconSetRequest {
            r#type: Default::default(),
            project_id: id.into(),
            source,
            request_id: String::new(),
        };
        cx.spawn(async move |_| {
            let answer = client.ask(asked).await.map_err(crate::daemon::why)?;
            if answer.payload.accepted {
                Ok(())
            } else {
                let why = answer.payload.error.clone();
                Err(why.unwrap_or_else(|| "setProjectIcon rejected".into()))
            }
        })
    }

    fn load_icon(&self, address: &str, cx: &App) -> Task<Result<Arc<[u8]>, String>> {
        let address = address.to_owned();
        cx.spawn(async move |_| website_icon(&address).await.map(Into::into))
    }
}

const fn revision(told: &PaseoConfigRevision) -> Revision {
    Revision {
        modified_ms: told.mtime_ms.0,
        size: told.size.0,
    }
}

fn unanswered(failure: Failure) -> ReadProblem {
    ReadProblem::Unanswered(crate::daemon::why(failure))
}

async fn read(client: &Client, repo_root: String) -> Result<Result<File, ReadProblem>, Failure> {
    let asked = ReadProjectConfigRequestMessage {
        r#type: Default::default(),
        request_id: String::new(),
        repo_root,
    };
    let answer = client.ask(asked).await?;
    Ok(match &answer.payload {
        WasRead::Option(read) => {
            let config = read.config.as_ref().map(serde_json::to_value).transpose();
            config.map_err(|_| ReadProblem::Failed).map(|config| File {
                config: config.unwrap_or_else(|| Value::Object(Map::new())),
                revision: read.revision.as_ref().map(revision),
                has_uncommitted_setup: read.has_uncommitted_worktree_setup_changes == Some(true),
            })
        }
        WasRead::Option_(refused) => Err(match refused.error {
            ProjectConfigRpcError::ProjectNotFound(_) => ReadProblem::UnknownProject,
            ProjectConfigRpcError::InvalidProjectConfig(_) => ReadProblem::Invalid,
            _ => ReadProblem::Failed,
        }),
    })
}

/// The projects of a daemon, whose host has this name.
pub(crate) fn projects(id: &str, host: &str, shown: &Shown) -> Projects {
    let told = Told::from(&shown.workspaces);
    let all = placed(&HostId(id.into()), &told).into_iter();
    let all = all.map(|project| Project {
        id: project.id.into(),
        key: project.key.0.into(),
        name: project.name.into(),
        own_name: project.own_name.map(Into::into),
        root: project.root.into(),
        has_own_icon: project.has_own_icon,
    });
    let problem: Option<SharedString> = match &shown.workspaces_progress {
        Progress::Failed(failure) => {
            let why = crate::daemon::why(failure.clone());
            Some(format!("Couldn't load projects from host {host}: {why}").into())
        }
        Progress::Waiting | Progress::Loading | Progress::Ready => None,
    };
    Projects {
        host: id.to_owned().into(),
        takes_icons: false,
        all: all.collect(),
        is_loading: matches!(
            shown.workspaces_progress,
            Progress::Waiting | Progress::Loading
        ),
        problem,
    }
}
