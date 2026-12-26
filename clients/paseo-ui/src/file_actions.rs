//! What a person can do with a file that is open or that a text leads to. For the rows of a list,
//! there is [`file_menu`](crate::file_menu).

use gpui::SharedString;

use crate::icon::Icon;
use crate::menu::{Entry, Item};
use crate::names::Name;
use crate::theme::icon::SM;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpenFileAction {
    /// In the tree of all files.
    ShowInTree,
    /// In the program of the system that shows files.
    Reveal,
    OpenInDefaultApp,
    Download,
    CopyPath,
    CopyRelativePath,
}

/// What can be done with this file here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenFileOffers {
    pub shows_in_tree: bool,
    /// The name of the program, if it can be reached.
    pub file_manager: Option<SharedString>,
    pub opens_in_default_app: bool,
    pub downloads: bool,
    /// It is in the workspace.
    pub has_relative_path: bool,
}

impl OpenFileOffers {
    /// For the menu that is called `menu`. The path can always be copied.
    pub fn entries(&self, menu: &Name) -> Vec<Entry<OpenFileAction>> {
        self.entries_among(menu, |action| action)
    }

    /// The same for a menu that has other actions, too.
    pub fn entries_among<B>(
        &self,
        menu: &Name,
        choose: impl Fn(OpenFileAction) -> B,
    ) -> Vec<Entry<B>> {
        use OpenFileAction as A;
        let item = |action, name, label: SharedString, icon| {
            Item::new(Name::of(menu.as_str(), name), label, choose(action)).icon_of(icon, SM)
        };
        let reveal = self.file_manager.as_ref().map(|program| {
            let label = format!("Reveal in {program}").into();
            item(A::Reveal, "reveal-in-file-manager", label, Icon::FolderOpen)
        });
        let known = [
            self.shows_in_tree.then(|| {
                let label = "Reveal in Files".into();
                item(A::ShowInTree, "reveal-in-files", label, Icon::FolderTree)
            }),
            reveal,
            self.opens_in_default_app.then(|| {
                let label = "Open in default app".into();
                item(
                    A::OpenInDefaultApp,
                    "open-in-default-app",
                    label,
                    Icon::AppWindow,
                )
            }),
            self.downloads
                .then(|| item(A::Download, "download", "Download".into(), Icon::Download)),
            Some(item(
                A::CopyPath,
                "copy-path",
                "Copy path".into(),
                Icon::Copy,
            )),
            self.has_relative_path.then(|| {
                let label = "Copy relative path".into();
                item(A::CopyRelativePath, "copy-relative-path", label, Icon::Copy)
            }),
        ];
        known.into_iter().flatten().map(Entry::from).collect()
    }
}
