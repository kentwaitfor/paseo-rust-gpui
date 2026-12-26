//! Reminds the user of the setup of worktrees, over the footer of the sidebar, while a project is
//! open that has none.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity};
use paseo_protocol::CreationSnapshotWorkspaceProjectKind as Kind;
use paseo_ui::shell::ProjectSettingsWanted;
use paseo_ui::sidebar_callout::{About, CalloutEvent, SidebarCallout};
use paseo_ui::storage::{Storage, storage};
use paseo_workspaces::{HostId, ProjectHome};
use web_time::Instant;

use crate::names;
use crate::screens::Screens;

const DISMISSED: &str = "sidebar-callout-dismissals";
const TITLE: &str = "Set up worktree scripts";
const TEXT: &str = "Add setup commands so new worktrees can install dependencies and prepare \
                    themselves automatically.";
const ACTION: &str = "Open project settings";
/// So long an answer is kept after the user left the project.
const KEPT: Duration = Duration::from_secs(5 * 60);

/// Whose `paseo.json` it is, by the host and the folder.
type Root = (HostId, String);

/// The repository of the open workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    home: ProjectHome,
    folder: String,
}

impl Open {
    fn root(&self) -> Root {
        (self.home.host.clone(), self.folder.clone())
    }

    /// What is remembered after the user closed it, in Paseo's words.
    fn key(&self) -> String {
        format!(
            "worktree-setup-missing:{}:{}",
            self.home.host.0, self.home.id
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Awaited,
    /// Whether there is a setup. `None` if the file can't be read.
    Known(Option<bool>),
    /// The daemon did not say it. It is asked again after the next connection.
    Missing,
}

pub(crate) struct SetupNotice {
    pub(crate) view: Entity<SidebarCallout>,
    open: Option<Open>,
    answers: BTreeMap<Root, Answer>,
    /// When the user left each project.
    left: BTreeMap<Root, Instant>,
    dismissed: BTreeSet<String>,
}

/// Something in another shape counts as nothing.
fn read(storage: &dyn Storage) -> BTreeSet<String> {
    let kept = storage.read(DISMISSED);
    let kept = kept.and_then(|text| serde_json::from_str(&text).ok());
    kept.unwrap_or_default()
}

impl SetupNotice {
    pub(crate) fn new(cx: &mut Context<Screens>) -> Self {
        let view = cx.new(|_| SidebarCallout::default());
        cx.subscribe(&view, Screens::hear_setup_notice).detach();
        Self {
            view,
            open: None,
            answers: BTreeMap::new(),
            left: BTreeMap::new(),
            dismissed: read(&*storage(cx)),
        }
    }

    fn go_to(&mut self, open: Option<Open>, now: Instant) {
        if self.open == open {
            return;
        }
        if let Some(before) = std::mem::replace(&mut self.open, open) {
            self.left.insert(before.root(), now);
        }
        if let Some(root) = self.open.as_ref().map(Open::root)
            && let Some(left) = self.left.remove(&root)
            && now.duration_since(left) >= KEPT
        {
            self.answers.remove(&root);
        }
    }

    /// The one to ask for, if nobody knows about it yet.
    fn missing(&self, is_connected: bool) -> Option<Root> {
        let root = self.open.as_ref()?.root();
        let is_unknown = !self.answers.contains_key(&root);
        (is_connected && is_unknown).then_some(root)
    }

    fn about(&self) -> Option<About> {
        let open = self.open.as_ref()?;
        let is_missing = self.answers.get(&open.root()) == Some(&Answer::Known(Some(false)));
        (is_missing && !self.dismissed.contains(&open.key())).then(|| About {
            name: names::setup_notice(&open.home.id),
            title: TITLE.into(),
            text: TEXT.into(),
            action: ACTION.into(),
        })
    }
}

impl Screens {
    fn open_repository(&self) -> Option<Open> {
        let own = self.workspace()?;
        let host = self.selected.as_ref()?.host.clone();
        let id = own.project_id.clone()?;
        let folder = own.project_root_path.as_deref()?.trim();
        let is_git = own.project_kind == Some(Kind::Git);
        (is_git && !id.trim().is_empty() && !folder.is_empty()).then(|| Open {
            home: ProjectHome { host, id },
            folder: folder.into(),
        })
    }

    pub(crate) fn follow_setup_notice(&mut self, cx: &mut Context<Self>) {
        let hosts = &self.hosts;
        self.setup_notice.answers.retain(|(host, _), answer| {
            *answer != Answer::Missing || hosts.told(host).is_connected
        });
        let open = self.open_repository();
        self.setup_notice.go_to(open, Instant::now());
        self.ask_for_setup(cx);
        self.show_setup_notice(cx);
    }

    fn ask_for_setup(&mut self, cx: &mut Context<Self>) {
        let host = self.selected.as_ref().map(|key| &key.host);
        let is_connected = host.is_some_and(|host| self.hosts.told(host).is_connected);
        if let Some((host, folder)) = self.setup_notice.missing(is_connected)
            && let Some(daemon) = self.hosts.daemon(&host)
        {
            let answer = daemon.has_setup(&folder);
            let root = (host, folder);
            self.setup_notice
                .answers
                .insert(root.clone(), Answer::Awaited);
            cx.spawn(async move |screens, cx| {
                let answer = answer.await.map_or(Answer::Missing, Answer::Known);
                let _ = screens.update(cx, |screens, cx| {
                    screens.setup_notice.answers.insert(root, answer);
                    screens.show_setup_notice(cx);
                });
            })
            .detach();
        }
    }

    fn show_setup_notice(&self, cx: &mut Context<Self>) {
        let about = self.setup_notice.about();
        self.setup_notice
            .view
            .update(cx, |view, cx| view.show(about, cx));
    }

    fn hear_setup_notice(
        &mut self,
        _: Entity<SidebarCallout>,
        event: &CalloutEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = &self.setup_notice.open else {
            return;
        };
        match event {
            CalloutEvent::Acted => {
                let home = open.home.clone();
                self.open_project_settings(&home, cx);
            }
            CalloutEvent::Dismissed => {
                let key = open.key();
                // Another window may have written there.
                self.setup_notice.dismissed.extend(read(&*storage(cx)));
                self.setup_notice.dismissed.insert(key);
                let text = serde_json::json!(self.setup_notice.dismissed).to_string();
                storage(cx).write(DISMISSED, &text);
                self.show_setup_notice(cx);
            }
        }
    }

    pub(crate) fn open_project_settings(&self, project: &ProjectHome, cx: &mut Context<Self>) {
        let wanted = ProjectSettingsWanted {
            host: project.host.0.clone(),
            project: project.id.clone(),
        };
        // Without the shell nothing can show them.
        let _ = self.shell.update(cx, |_, cx| cx.emit(wanted));
    }

    /// The settings read or wrote the `paseo.json` in this folder of a host.
    pub fn follow_setup(
        &mut self,
        host: &HostId,
        folder: &str,
        has_setup: bool,
        cx: &mut Context<Self>,
    ) {
        let root = (host.clone(), folder.to_owned());
        let answer = Answer::Known(Some(has_setup));
        self.setup_notice.answers.insert(root, answer);
        self.show_setup_notice(cx);
    }
}
