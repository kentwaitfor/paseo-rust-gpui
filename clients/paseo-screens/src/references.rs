//! The repository of the agent whose chat is to see, and its issues and pull requests.

use gpui::{App, Context, Task};
use paseo_composer_view::Repository;
use paseo_workspaces::Subject;

use crate::daemon::Hear;
use crate::screens::Screens;

/// A folder whose repository somebody looks at.
pub(crate) struct Followed {
    folder: String,
    remote: Option<String>,
    /// The last one that the daemon told, also while nobody wants to know it.
    forge: Option<String>,
    _remote: Task<()>,
    follows_forge: Option<Task<()>>,
}

impl Screens {
    /// What the box for a folder knows of its repository.
    pub(crate) fn repository(&self, folder: &str) -> Repository {
        let folder = folder.trim();
        let known = self.boxes.repository.as_ref();
        let known = known.filter(|known| known.folder == folder);
        Repository {
            host: self.told.host.clone().unwrap_or_default(),
            folder: folder.into(),
            remote: known.and_then(|known| known.remote.clone()),
            forge: known.and_then(|known| known.forge.clone()),
            is_connected: self.told.is_connected,
        }
    }

    /// Where the agent works whose box is to see.
    fn shown_folder(&self) -> Option<String> {
        let folder = match self.shown_tab()? {
            Subject::Agent(id) => self.agent(id)?.said.cwd.clone(),
            Subject::Draft(id) => self.folder_of_new(id)?,
            Subject::Terminal(_) | Subject::Subagent(_) => return None,
        };
        Some(folder.trim().into())
    }

    /// Follows the repository of the box that is to see, and no other. Where it is hosted only counts
    /// while the box shows something of it.
    pub(crate) fn follow_repository(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.shown_folder() else {
            return;
        };
        if folder.is_empty() {
            self.boxes.repository = None;
            return;
        }
        let known = self.boxes.repository.take();
        let mut known = known
            .filter(|known| known.folder == folder)
            .unwrap_or_else(|| {
                let hear = self.hear_repository(&folder, |known, remote| known.remote = remote, cx);
                Followed {
                    remote: None,
                    forge: None,
                    _remote: self.daemon.follow_remote(&folder, hear, cx),
                    follows_forge: None,
                    folder,
                }
            });
        let own = self.shown_box();
        if !own.is_some_and(|own| own.read(cx).wants_forge(cx)) {
            known.follows_forge = None;
        } else if known.follows_forge.is_none() {
            let hear = self.hear_repository(&known.folder, |known, forge| known.forge = forge, cx);
            known.follows_forge = Some(self.daemon.follow_forge(&known.folder, hear, cx));
        }
        self.boxes.repository = Some(known);
    }

    /// Lets `take` keep what comes for this folder, and shows it in the box.
    fn hear_repository(
        &self,
        folder: &str,
        take: fn(&mut Followed, Option<String>),
        cx: &Context<Self>,
    ) -> Hear<Option<String>> {
        let (screens, window, folder) = (cx.weak_entity(), self.window, folder.to_owned());
        Box::new(move |told, cx: &mut App| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    let known = screens.boxes.repository.as_mut();
                    let Some(known) = known.filter(|known| known.folder == folder) else {
                        return;
                    };
                    take(known, told);
                    screens.refresh_shown_box(window, cx);
                })
            });
        })
    }
}
