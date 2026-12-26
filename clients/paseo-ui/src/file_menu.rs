//! What a person can do with a file or a folder of a list, after a right click.

use gpui::{App, Context, Entity, Pixels, Point, SharedString, Window, px};

use crate::color::Color;
use crate::file_drag::FileSource;
use crate::icon::Icon;
use crate::menu::{Entry, Item, Menu, Opens};
use crate::names::Name;
use crate::theme::ActiveTheme;
use crate::theme::icon::SM;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileAction {
    NewFile,
    NewFolder,
    /// A folder, and all in it.
    Collapse,
    Open,
    OpenInEditor,
    OpenToSide,
    /// In the tree of all files.
    ShowInTree,
    CopyPath,
    CopyRelativePath,
    /// In the program of the system that shows files.
    Reveal,
    Download,
    AddToChat,
    Rename,
    Duplicate,
    /// Takes back what was changed.
    Discard,
    Delete,
}

/// What the menu is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    /// It is only in the list because it is gone.
    DeletedFile,
    Folder,
}

/// What can be done here at all.
#[derive(Debug, Clone, Default)]
pub struct Offers {
    pub actions: Vec<FileAction>,
    /// The names of the programs, if there are any.
    pub editor: Option<SharedString>,
    pub file_manager: Option<SharedString>,
    /// Files can be dragged from here.
    pub drag: Option<FileSource>,
}

/// Actions of one group have no line between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Create,
    Open,
    Reference,
    Manage,
    Destructive,
}

/// In the order of the menu.
const ALL: [(FileAction, Group, &str, &str, Icon); 16] = {
    use FileAction as A;
    use Group::{Create, Destructive, Manage, Open, Reference};
    [
        (A::NewFile, Create, "new-file", "New file", Icon::FilePlus),
        (
            A::NewFolder,
            Create,
            "new-folder",
            "New folder",
            Icon::FolderPlus,
        ),
        (
            A::Collapse,
            Open,
            "collapse-folder",
            "Collapse folder",
            Icon::FolderMinus,
        ),
        (A::Open, Open, "open-file", "Open file", Icon::FileText),
        (
            A::OpenInEditor,
            Open,
            "open-in-editor",
            "Open in",
            Icon::ExternalLink,
        ),
        (
            A::OpenToSide,
            Open,
            "open-to-side",
            "Open to the side",
            Icon::ArrowRightToLine,
        ),
        (
            A::ShowInTree,
            Open,
            "reveal-in-files",
            "Reveal in Files",
            Icon::FolderTree,
        ),
        (A::CopyPath, Reference, "copy-path", "Copy path", Icon::Copy),
        (
            A::CopyRelativePath,
            Reference,
            "copy-relative-path",
            "Copy relative path",
            Icon::Copy,
        ),
        (
            A::Reveal,
            Reference,
            "reveal",
            "Reveal in",
            Icon::FolderOpen,
        ),
        (
            A::Download,
            Reference,
            "download",
            "Download",
            Icon::Download,
        ),
        (
            A::AddToChat,
            Reference,
            "add-to-chat",
            "Add to chat",
            Icon::MessageSquarePlus,
        ),
        (A::Rename, Manage, "rename", "Rename", Icon::Pencil),
        (
            A::Duplicate,
            Manage,
            "duplicate",
            "Duplicate",
            Icon::CopyPlus,
        ),
        (
            A::Discard,
            Destructive,
            "revert",
            "Discard changes",
            Icon::Undo,
        ),
        (A::Delete, Destructive, "delete", "Delete", Icon::Trash),
    ]
};

impl FileAction {
    /// Whether it makes sense for something of this kind.
    fn fits(self, kind: Kind) -> bool {
        match self {
            Self::Open | Self::OpenToSide | Self::Download | Self::AddToChat => kind == Kind::File,
            Self::OpenInEditor | Self::Collapse => kind == Kind::Folder,
            Self::Duplicate => kind != Kind::DeletedFile,
            Self::NewFile
            | Self::NewFolder
            | Self::ShowInTree
            | Self::CopyPath
            | Self::CopyRelativePath
            | Self::Reveal
            | Self::Rename
            | Self::Discard
            | Self::Delete => true,
        }
    }
}

/// A menu for whatever row is clicked with the right button.
pub fn file_menu(name: Name, cx: &mut Context<Menu<FileAction>>) -> Menu<FileAction> {
    Menu::new(name, Opens::Below, cx)
        .width(px(220.))
        .sheet_on_phones(None)
}

impl Offers {
    /// Opens the menu for a row, unless nothing can be done.
    pub fn open(
        &self,
        menu: &Entity<Menu<FileAction>>,
        (row, kind): (&Name, Kind),
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let entries = self.entries(row, kind, cx.theme().colors.destructive);
        if entries.is_empty() {
            return;
        }
        menu.update(cx, |menu, cx| {
            menu.rename(Name::of(row.as_str(), "context-menu"));
            menu.show(entries, cx);
            menu.open_at(at, window, cx);
        });
    }

    /// The menu for the row that is called `row`. It is empty if nothing can be done. `warning` is
    /// the color of what takes something away.
    fn entries(&self, row: &Name, kind: Kind, warning: Color) -> Vec<Entry<FileAction>> {
        let mut entries = vec![];
        let mut last = None;
        for (action, group, name, label, icon) in ALL {
            if !self.actions.contains(&action) || !action.fits(kind) {
                continue;
            }
            let program = match action {
                FileAction::OpenInEditor => Some(&self.editor),
                FileAction::Reveal => Some(&self.file_manager),
                _ => None,
            };
            let label: SharedString = match program {
                None => label.into(),
                Some(Some(program)) => format!("{label} {program}").into(),
                Some(None) => continue,
            };
            if last.is_some_and(|last| last != group) {
                entries.push(Entry::Separator);
            }
            last = Some(group);
            let item = Item::new(Name::of(row.as_str(), name), label, action);
            entries.push(match group {
                Group::Destructive => item.destructive().colored_icon(icon, SM, warning).into(),
                _ => item.icon_of(icon, SM).into(),
            });
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(kind: Kind, offers: &Offers) -> Vec<Option<FileAction>> {
        let entries = offers
            .entries(&Name::new("row"), kind, Color::hex(0xff0000))
            .into_iter();
        let actions = entries.map(|entry| match entry {
            Entry::Item(item) => item.action().copied(),
            _ => None,
        });
        actions.collect()
    }

    #[test]
    fn only_what_fits_is_offered() {
        use FileAction::{Collapse, CopyPath, Discard, Duplicate, Open, Reveal};
        let mut offers = Offers {
            actions: vec![Discard, Reveal, Collapse, Open, CopyPath, Duplicate],
            ..Offers::default()
        };
        let file = [
            Some(Open),
            None,
            Some(CopyPath),
            None,
            Some(Duplicate),
            None,
            Some(Discard),
        ];
        assert_eq!(shown(Kind::File, &offers), file);
        let deleted = [Some(CopyPath), None, Some(Discard)];
        assert_eq!(shown(Kind::DeletedFile, &offers), deleted);
        offers.file_manager = Some("Finder".into());
        let folder = [
            Some(Collapse),
            None,
            Some(CopyPath),
            Some(Reveal),
            None,
            Some(Duplicate),
            None,
            Some(Discard),
        ];
        assert_eq!(shown(Kind::Folder, &offers), folder);
    }
}
