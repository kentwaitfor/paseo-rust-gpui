//! What only works if the daemon is on this machine.

use std::path::PathBuf;

use gpui::{AppContext, Context};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::WorkspaceKey;

use crate::screens::Screens;

const FAILED: &str = "Couldn't open folder";

impl Screens {
    pub(crate) fn open_folder_of(&self, key: &WorkspaceKey, cx: &Context<Self>) {
        let own = self.list.read(cx).workspace(key);
        if let Some(folder) = own.and_then(|own| own.near_folder.clone()) {
            Self::open_folder(&folder, cx);
        }
    }

    /// The system does not tell whether it could, so this looks first. A file would start the
    /// program for it.
    pub(crate) fn open_folder(folder: &str, cx: &Context<Self>) {
        let folder = PathBuf::from(folder);
        cx.spawn(async move |_, cx| {
            let looked = folder.clone();
            let look = async move { looked.is_absolute() && looked.is_dir() };
            let is_there = cx.background_spawn(look).await;
            cx.update(|cx| match is_there {
                true => cx.open_with_system(&folder),
                false => {
                    toast::show_in_sidebar(Toast::error(FAILED), cx);
                }
            });
        })
        .detach();
    }
}
