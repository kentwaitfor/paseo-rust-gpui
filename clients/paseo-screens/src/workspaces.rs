//! What the user does with a workspace of the list.

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Window};
use paseo_client::directory::Progress;
use paseo_ui::rename::Rename;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{Action, Activities, Host, HostId, Workspace, WorkspaceKey};
use paseo_workspaces_view::names;

use crate::daemon::{Answer, Told};
use crate::screens::Screens;

/// What a daemon does with its workspaces. What comes of it is in the directory.
pub trait ChangesWorkspaces {
    /// Says which title it has then.
    fn rename_workspace(&self, workspace: &str, title: String) -> Answer<Option<String>>;
    fn pin_workspace(&self, workspace: &str, is_pinned: bool) -> Answer<()>;
    fn mark_workspace_read(&self, workspace: &str) -> Answer<()>;
    fn mark_workspace_unread(&self, workspace: &str) -> Answer<()>;
}

impl Told {
    /// What the list and the switcher need of it. `id` is its own.
    pub(crate) fn as_host<'a>(&'a self, id: &'a HostId, activities: &'a Activities) -> Host<'a> {
        let directory = &self.directory;
        let has_told = directory.workspaces_progress == Progress::Ready
            || directory.workspaces.iter().next().is_some();
        Host {
            id,
            told: has_told.then(|| (&directory.workspaces).into()),
            activities,
            is_connected: self.is_connected,
            has_times: self.has_times,
            adds_workspaces: self.adds_workspaces,
            adds_loose_workspaces: self.adds_loose_workspaces,
            can: self.workspaces,
        }
    }
}

impl Screens {
    pub(crate) fn act_on(
        &mut self,
        key: &WorkspaceKey,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::CopyPath => self.copy_path(key, cx),
            Action::CopyBranch => {
                if let Some(branch) = self.known(key).and_then(|own| own.branch) {
                    cx.write_to_clipboard(ClipboardItem::new_string(branch));
                    toast::show_in_sidebar(Toast::copied(Some("Branch name copied")), cx);
                }
            }
            Action::Rename => self.ask_for_title(key, window, cx),
            Action::Pin | Action::Unpin => self.pin(key, action == Action::Pin, cx),
            Action::MarkRead => {
                let done = self.daemon.mark_workspace_read(&key.id);
                Self::say_if_refused(done, cx);
            }
            Action::MarkUnread => self.mark_unread(key, window, cx),
        }
    }

    /// What the daemon told of it. The list may not show it now.
    pub(crate) fn known(&self, key: &WorkspaceKey) -> Option<Workspace> {
        let id = self.host()?;
        Workspace::find(&self.told.as_host(&id, &self.activities), key)
    }

    pub(crate) fn toggle_pin(&mut self, key: &WorkspaceKey, cx: &Context<Self>) -> bool {
        let is_pinned = self.known(key).and_then(|own| own.is_pinned());
        if let Some(is_pinned) = is_pinned {
            self.pin(key, !is_pinned, cx);
        }
        is_pinned.is_some()
    }

    fn copy_path(&self, key: &WorkspaceKey, cx: &mut Context<Self>) {
        let toast = match self.known(key).and_then(|own| own.folder) {
            Some(folder) => {
                cx.write_to_clipboard(ClipboardItem::new_string(folder));
                // As the original says it: "Copied Path copied".
                Toast::copied(Some("Path copied"))
            }
            None => Toast::error(format!(
                "Workspace directory is missing for workspace {}",
                key.id
            )),
        };
        toast::show_in_sidebar(toast, cx);
    }

    fn say_if_refused(done: Answer<()>, cx: &Context<Self>) {
        cx.spawn(async move |_, cx| {
            if let Err(why) = done.await {
                cx.update(|cx| toast::show_in_sidebar(Toast::error(why.to_string()), cx));
            }
        })
        .detach();
    }

    /// One after the other, or two presses could end the wrong way round.
    fn pin(&mut self, key: &WorkspaceKey, is_pinned: bool, cx: &Context<Self>) {
        if !self.pinning.insert(key.clone()) {
            return;
        }
        let (done, key) = (self.daemon.pin_workspace(&key.id, is_pinned), key.clone());
        cx.spawn(async move |screens, cx| {
            let done = done.await;
            let _ = screens.update(cx, |screens, cx| {
                screens.pinning.remove(&key);
                if let Err(why) = done {
                    toast::show_in_sidebar(Toast::error(why.to_string()), cx);
                }
            });
        })
        .detach();
    }

    /// The user does not look at it any more then, until they do something in it. Otherwise they
    /// would have seen it at once.
    fn mark_unread(&mut self, key: &WorkspaceKey, window: &Window, cx: &Context<Self>) {
        let is_open = self.selected.as_ref() == Some(key);
        if is_open {
            self.attention.look_away();
        }
        let done = self.daemon.mark_workspace_unread(&key.id);
        cx.spawn_in(window, async move |screens, cx| {
            if let Err(why) = done.await {
                let _ = screens.update(cx, |screens, cx| {
                    if is_open {
                        screens.attention.undo_look_away();
                    }
                    toast::show_in_sidebar(Toast::error(why.to_string()), cx);
                });
            }
        })
        .detach();
    }

    /// In a sheet, where there is no room in the list.
    fn ask_for_title(&self, key: &WorkspaceKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.known(key) else {
            return;
        };
        let now = own.own_title().to_owned();
        let (daemon, id) = (self.daemon.clone(), key.id.clone());
        let save = move |title: String, cx: &mut gpui::App| {
            let saved = daemon.rename_workspace(&id, title);
            cx.spawn(async move |_| saved.await.map(drop).map_err(|why| why.to_string()))
        };
        let name = names::rename_sheet(key);
        let sheet = cx.new(|cx| {
            let save = Box::new(save);
            Rename::new(
                name.clone(),
                "Rename workspace",
                now,
                usize::MAX,
                save,
                window,
                cx,
            )
        });
        // Without the shell there is no list to choose this from.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_sheet(name, sheet, window, cx));
    }

    /// The user wrote a title in the list.
    pub(crate) fn rename(&self, key: &WorkspaceKey, title: String, cx: &Context<Self>) {
        let (saved, key) = (self.daemon.rename_workspace(&key.id, title), key.clone());
        cx.spawn(async move |screens, cx| {
            let saved = saved.await;
            let _ = screens.update(cx, |screens, cx| {
                let title = match saved {
                    Ok(title) => Some(title),
                    Err(why) => {
                        toast::show_in_sidebar(Toast::error(why.to_string()), cx);
                        None
                    }
                };
                screens
                    .list
                    .update(cx, |list, cx| list.renamed(&key, title, cx));
            });
        })
        .detach();
    }
}
