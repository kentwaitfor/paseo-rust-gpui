//! The repositories of the agents whose chats are to see, and their issues and pull requests.

use std::collections::BTreeMap;

use gpui::{App, Context, Entity, Task};
use paseo_composer_view::{MessageBox, Repository};
use paseo_workspaces::{Folder, FolderKey};

use crate::daemon::Hear;
use crate::new_agent::path_of;
use crate::new_workspace::Page;
use crate::screens::Screens;

/// A folder whose repository somebody looks at.
pub(crate) struct Followed {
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
        let known = folder.as_ref();
        let known = known.and_then(|folder| self.boxes.repositories.get(folder));
        let host = folder.as_ref().map(|folder| folder.host().clone());
        let host = host.or_else(|| self.host());
        let own = host.as_ref().and_then(|host| self.hosts.at(host));
        Repository {
            is_connected: own.is_some_and(|own| own.told.is_connected),
            host: host.map(|host| host.0).unwrap_or_default(),
            folder: path_of(folder.as_ref()).into(),
            remote: known.and_then(|known| known.remote.clone()),
            forge: known.and_then(|known| known.forge.clone()),
        }
    }

    /// The boxes that are to see with the folders that they are for, as far as these are known.
    fn seen_folders(&self) -> Vec<(FolderKey, Option<Entity<MessageBox>>)> {
        let agents = self.seen_agents().into_iter().map(|agent| {
            let own = self.boxes.of(&agent).filter(|_| self.has_box(&agent));
            (self.folder_of(&agent), own.cloned())
        });
        let drafts = self.seen_drafts().into_iter().map(|draft| {
            let launcher = self.page.as_ref().and_then(Page::terminal_box);
            let own = launcher.or_else(|| self.new_agents.box_of(&draft)).cloned();
            (self.folder_of_new(&draft), own)
        });
        let all = agents.chain(drafts);
        all.filter_map(|(folder, own)| Some((trimmed(&folder?), own)))
            .collect()
    }

    /// Follows the repositories of the boxes that are to see, and no others. Where one is hosted only
    /// counts while a box shows something of it.
    pub(crate) fn follow_repositories(&mut self, cx: &mut Context<Self>) {
        let seen = self.seen_folders();
        if seen.is_empty() {
            return;
        }
        let mut wanted = BTreeMap::<_, bool>::new();
        for (folder, own) in seen {
            if !folder.id().as_str().is_empty() {
                let wants = own.is_some_and(|own| own.read(cx).wants_forge(cx));
                *wanted.entry(folder).or_default() |= wants || self.page_wants_forge();
            }
        }
        let mut known = std::mem::take(&mut self.boxes.repositories);
        known.retain(|folder, _| wanted.contains_key(folder));
        for (folder, wants_forge) in wanted {
            let Some((daemon, id)) = self.hosts.daemon_of(&folder) else {
                continue;
            };
            let id = id.as_str();
            let own = known.entry(folder.clone()).or_insert_with(|| {
                let hear = self.hear_repository(&folder, |known, remote| known.remote = remote, cx);
                Followed {
                    remote: None,
                    forge: None,
                    _remote: daemon.follow_remote(id, hear, cx),
                    follows_forge: None,
                }
            });
            if !wants_forge {
                own.follows_forge = None;
            } else if own.follows_forge.is_none() {
                let hear = self.hear_repository(&folder, |known, forge| known.forge = forge, cx);
                own.follows_forge = Some(daemon.follow_forge(id, hear, cx));
            }
        }
        self.boxes.repositories = known;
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
                    let known = screens.boxes.repositories.get_mut(&folder);
                    let Some(known) = known else {
                        return;
                    };
                    take(known, told);
                    screens.show_page(window, cx);
                    screens.refresh_boxes(window, cx);
                })
            });
        })
    }
}
