//! Removing a project, after the user agreed to what goes with it.

use std::collections::BTreeMap;

use gpui::{App, AsyncWindowContext, Context, WeakEntity, Window};
use paseo_client::Failure;
use paseo_client::workspaces::Removed;
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{
    Impact, ProjectHome, REMOVE_TITLE, WorkspaceLoss, active_workspaces, question_before_removing,
};

use crate::daemon::Answer;
use crate::screens::Screens;

const DISCONNECTED: &str = "Host is not connected";
const FAILED: &str = "Failed to remove some workspaces";

/// What a daemon does to remove projects.
pub trait RemovesProjects {
    /// Archives its workspaces and forgets it. Without `force` the daemon does nothing if something
    /// would be lost.
    fn remove_project(&self, project: &str, force: bool) -> Answer<Removed>;
}

/// What came of [`Screens::remove_project`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// The project is gone.
    Removed,
    /// The user does not want it.
    Canceled,
    /// The user has read why.
    Failed,
    /// It is being removed already, or the user is just asked about it.
    Busy,
}

/// The projects that are being removed. True while the daemon works on it, false while the user is
/// asked.
pub(crate) type Removals = BTreeMap<ProjectHome, bool>;

/// Why it ends early.
enum Stop {
    /// Also if the window is gone.
    Canceled,
    Failed(String),
}

impl From<Failure> for Stop {
    fn from(why: Failure) -> Self {
        let text = why.to_string();
        Self::Failed(match text.trim().is_empty() {
            true => FAILED.into(),
            false => text,
        })
    }
}

impl Screens {
    /// Removes a project from its daemon: looks for work that is not saved, asks the user, and asks
    /// again if the daemon finds more. The user reads what goes wrong. `name` is for the question.
    /// `then` hears how it ended, unless the window is gone.
    pub fn remove_project(
        &mut self,
        project: &ProjectHome,
        name: &str,
        then: impl FnOnce(Removal, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.removals.contains_key(project) {
            window.defer(cx, move |window, cx| then(Removal::Busy, window, cx));
            return;
        }
        self.removals.insert(project.clone(), false);
        let (project, name) = (project.clone(), name.to_owned());
        cx.spawn_in(window, async move |screens, cx| {
            let flow = Flow {
                screens,
                project,
                name,
            };
            let done = flow.run(cx).await;
            let _ = flow.screens.update_in(cx, |screens, window, cx| {
                screens.removals.remove(&flow.project);
                screens.show(window, cx);
            });
            let removal = match done {
                Ok(()) => Removal::Removed,
                Err(Stop::Canceled) => Removal::Canceled,
                Err(Stop::Failed(why)) => {
                    cx.update(|_, cx| toast::show(Toast::error(why), cx)).ok();
                    Removal::Failed
                }
            };
            let _ = cx.update(|window, cx| then(removal, window, cx));
        })
        .detach();
    }

    fn is_away(&self, project: &ProjectHome) -> bool {
        !self.told.is_connected || self.told.host.as_deref() != Some(&*project.host.0)
    }

    fn ask_about_removal(
        &self,
        project: &ProjectHome,
        name: &str,
        losses: Option<&[WorkspaceLoss]>,
        window: &mut Window,
        cx: &mut App,
    ) -> gpui::Task<bool> {
        let directory = &self.told.directory;
        let impact = Impact::of(&project.id, &directory.workspaces, directory.agents.iter());
        let text = question_before_removing(name, impact, losses);
        question::ask(Question::new(REMOVE_TITLE, text, "Remove"), window, cx)
    }
}

struct Flow {
    screens: WeakEntity<Screens>,
    project: ProjectHome,
    name: String,
}

impl Flow {
    async fn run(&self, cx: &mut AsyncWindowContext) -> Result<(), Stop> {
        let losses = self.find_losses(cx).await?;
        self.ask(losses.as_deref(), cx).await?;
        let force = losses.is_some_and(|all| !all.is_empty());
        let Removed::Blocked(blocked) = self.remove(force, cx).await? else {
            return Ok(());
        };
        // Something changed since the daemon looked.
        let losses = self.with(cx, |screens, _, _| {
            let all = &screens.told.directory.workspaces;
            let losses = blocked.iter().filter_map(|(id, warnings)| {
                let name = all.get(id).map_or(&**id, |own| &*own.name);
                WorkspaceLoss::new(name, warnings)
            });
            losses.collect::<Vec<_>>()
        })?;
        self.ask(Some(&losses), cx).await?;
        match self.remove(true, cx).await? {
            Removed::Done => Ok(()),
            Removed::Blocked(_) => Err(Stop::Failed(FAILED.into())),
        }
    }

    fn with<T>(
        &self,
        cx: &mut AsyncWindowContext,
        act: impl FnOnce(&mut Screens, &mut Window, &mut Context<Screens>) -> T,
    ) -> Result<T, Stop> {
        let done = self.screens.update_in(cx, act);
        done.map_err(|_| Stop::Canceled)
    }

    fn work(&self, is_working: bool, cx: &mut AsyncWindowContext) -> Result<(), Stop> {
        self.with(cx, |screens, window, cx| {
            screens.removals.insert(self.project.clone(), is_working);
            screens.show(window, cx);
        })
    }

    /// `None` if the daemon is too old to look for them.
    async fn find_losses(
        &self,
        cx: &mut AsyncWindowContext,
    ) -> Result<Option<Vec<WorkspaceLoss>>, Stop> {
        let (tells, own, is_away) = self.with(cx, |screens, _, _| {
            let all = &screens.told.directory.workspaces;
            let own = active_workspaces(&self.project.id, all);
            let own = own.map(|(id, name)| (id.to_owned(), name.to_owned()));
            let own: Vec<_> = own.collect();
            let tells = screens.told.workspaces.tells_losses;
            (tells, own, screens.is_away(&self.project))
        })?;
        if !tells {
            return Ok(None);
        }
        if own.is_empty() {
            return Ok(Some(vec![]));
        }
        if is_away {
            return Err(Stop::Failed(DISCONNECTED.into()));
        }
        self.work(true, cx)?;
        let ids = own.iter().map(|(id, _)| id.clone()).collect();
        let found = self
            .with(cx, |screens, _, _| screens.daemon.inspect_archive(ids))?
            .await?;
        let losses = own.iter();
        let losses = losses.filter_map(|(id, name)| WorkspaceLoss::new(name, found.get(id)?));
        Ok(Some(losses.collect()))
    }

    async fn ask(
        &self,
        losses: Option<&[WorkspaceLoss]>,
        cx: &mut AsyncWindowContext,
    ) -> Result<(), Stop> {
        self.work(false, cx)?;
        let agreed = self.with(cx, |screens, window, cx| {
            screens.ask_about_removal(&self.project, &self.name, losses, window, cx)
        })?;
        match agreed.await {
            true => Ok(()),
            false => Err(Stop::Canceled),
        }
    }

    async fn remove(&self, force: bool, cx: &mut AsyncWindowContext) -> Result<Removed, Stop> {
        let answer = self.with(cx, |screens, _, _| {
            // As in Paseo, the user hears this only now.
            if !screens.told.workspaces.removes_projects {
                return Err("Update the host to remove projects.");
            }
            if screens.is_away(&self.project) {
                return Err(DISCONNECTED);
            }
            Ok(screens.daemon.remove_project(&self.project.id, force))
        })?;
        let answer = answer.map_err(|why| Stop::Failed(why.into()))?;
        self.work(true, cx)?;
        Ok(answer.await?)
    }
}
