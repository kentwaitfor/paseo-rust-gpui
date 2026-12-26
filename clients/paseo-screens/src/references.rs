//! The repository of the agent whose chat is to see, and its issues and pull requests.

use gpui::{App, Context, Task};
use paseo_composer_view::Repository;
use paseo_workspaces::{Folder, FolderKey};

use crate::daemon::Hear;
use crate::new_agent::path_of;
use crate::screens::Screens;

/// A folder whose repository somebody looks at.
pub(crate) struct Followed {
    folder: FolderKey,
    remote: Option<String>,
    /// The last one that the daemon told, also while nobody wants to know it.
    forge: Option<String>,
    _remote: Task<()>,
    follows_forge: Option<Task<()>>,
}

impl Followed {
    /// Whether it is hosted there, as far as the daemon told.
    pub(crate) fn is_at(&self, forge: &str) -> bool {
        self.forge.as_deref() == Some(forge)
    }
}

fn trimmed(folder: &FolderKey) -> FolderKey {
    folder.beside(Folder::new(folder.id().as_str().trim()))
}

impl Screens {
    /// What the box for a folder knows of its repository.
    pub(crate) fn repository(&self, folder: Option<&FolderKey>) -> Repository {
        let folder = folder.map(trimmed);
        let known = self.boxes.repository.as_ref();
        let known = known.filter(|known| Some(&known.folder) == folder.as_ref());
        let host = folder.as_ref().map(|folder| folder.host().0.clone());
        Repository {
            host: host.or_else(|| self.told.host.clone()).unwrap_or_default(),
            folder: path_of(folder.as_ref()).into(),
            remote: known.and_then(|known| known.remote.clone()),
            forge: known.and_then(|known| known.forge.clone()),
            is_connected: self.told.is_connected,
        }
    }

    /// Where the agent works whose box is to see.
    fn shown_folder(&self) -> Option<FolderKey> {
        let folder = match self.shown_draft() {
            Some(draft) => self.folder_of_new(draft)?,
            None => self.folder_of(&self.shown_agent()?)?,
        };
        Some(trimmed(&folder))
    }

    /// Follows the repository of the box that is to see, and no other. Where it is hosted only counts
    /// while the box shows something of it.
    pub(crate) fn follow_repository(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.shown_folder() else {
            return;
        };
        if folder.id().as_str().is_empty() {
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
                    _remote: self.daemon.follow_remote(folder.id().as_str(), hear, cx),
                    follows_forge: None,
                    folder,
                }
            });
        let own = self.shown_box();
        let is_wanted = own.is_some_and(|own| own.read(cx).wants_forge(cx));
        if !is_wanted && !self.page_wants_forge() {
            known.follows_forge = None;
        } else if known.follows_forge.is_none() {
            let hear = self.hear_repository(&known.folder, |known, forge| known.forge = forge, cx);
            known.follows_forge = Some(self.daemon.follow_forge(
                known.folder.id().as_str(),
                hear,
                cx,
            ));
        }
        self.boxes.repository = Some(known);
    }

    /// Lets `take` keep what comes for this folder, and shows it in the box.
    fn hear_repository(
        &self,
        folder: &FolderKey,
        take: fn(&mut Followed, Option<String>),
        cx: &Context<Self>,
    ) -> Hear<Option<String>> {
        let (screens, window, folder) = (cx.weak_entity(), self.window, folder.clone());
        Box::new(move |told, cx: &mut App| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    let known = screens.boxes.repository.as_mut();
                    let Some(known) = known.filter(|known| known.folder == folder) else {
                        return;
                    };
                    take(known, told);
                    screens.show_page(window, cx);
                    screens.refresh_shown_box(window, cx);
                })
            });
        })
    }
}
