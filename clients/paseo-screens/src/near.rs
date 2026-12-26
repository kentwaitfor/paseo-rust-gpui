//! What only works if the daemon is on this machine.

use std::path::PathBuf;

use gpui::{App, AppContext, Context};
use paseo_ui::shell::WindowWanted;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::WorkspaceKey;

use crate::screens::Screens;

const FAILED: &str = "Couldn't open folder";

impl Screens {
    /// Lets the user open a project in another window. The app hears that as [`WindowWanted`] from
    /// the shell.
    pub fn offer_windows(&self, has_windows: bool, cx: &mut Context<Self>) {
        self.list
            .update(cx, |list, cx| list.offer_windows(has_windows, cx));
    }

    pub(crate) fn open_window(&self, folder: &str, cx: &mut Context<Self>) {
        // Without the shell nobody can hear it.
        let _ = self
            .shell
            .update(cx, |_, cx| cx.emit(WindowWanted(folder.trim().into())));
    }

    pub(crate) fn open_folder_of(&self, key: &WorkspaceKey, cx: &Context<Self>) {
        let own = self.list.read(cx).workspace(key);
        if let Some(folder) = own.and_then(|own| own.near_folder.clone()) {
            Self::open_folder(&folder, cx);
        }
    }

    /// The system does not tell whether it could, so this looks first. A file would start the
    /// program for it.
    pub(crate) fn open_folder(folder: &str, cx: &Context<Self>) {
        let fail = |cx: &mut App| {
            toast::show_in_sidebar(Toast::error(FAILED), cx);
        };
        Self::open_with_system(folder, fail, cx);
    }

    /// Opens a folder outside of the open workspace, which nothing here can show.
    pub(crate) fn open_outer_folder(&self, folder: &str, cx: &mut Context<Self>) {
        let text = format!("{folder} is outside this workspace");
        let fail = move |cx: &mut App| {
            toast::show(Toast::new(text), cx);
        };
        let own = (self.selected.as_ref()).and_then(|key| self.list.read(cx).workspace(key));
        if own.is_some_and(|own| own.near_folder.is_some()) {
            Self::open_with_system(folder, fail, cx);
        } else {
            fail(cx);
        }
    }

    fn open_with_system(folder: &str, fail: impl FnOnce(&mut App) + 'static, cx: &Context<Self>) {
        let folder = PathBuf::from(folder);
        cx.spawn(async move |_, cx| {
            let looked = folder.clone();
            let look = async move { looked.is_absolute() && looked.is_dir() };
            let is_there = cx.background_spawn(look).await;
            cx.update(|cx| match is_there {
                true => cx.open_with_system(&folder),
                false => fail(cx),
            });
        })
        .detach();
    }
}
