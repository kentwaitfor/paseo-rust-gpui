//! What the menu of a tab offers.

use gpui::SharedString;
use paseo_content::links::{full_path, relative_path};
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item};
use paseo_ui::names::Name;
use paseo_ui::theme::icon;
use paseo_workspaces::{Closing, Subject, Tab};

use crate::names;
use crate::tabs::{NearFiles, TabsEvent};

/// Where the tab is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    /// Beside the others.
    Row,
    /// Below the others, on a phone.
    List,
}

pub(crate) struct TabMenu<'a> {
    pub surface: Surface,
    /// All in the row or the list.
    pub tabs: &'a [Tab],
    /// Of the workspace.
    pub folder: Option<&'a str>,
    pub near: &'a NearFiles,
}

impl TabMenu<'_> {
    pub(crate) fn name(&self, subject: &Subject) -> Name {
        match self.surface {
            Surface::Row => names::tab_menu(subject),
            Surface::List => names::listed_tab_menu(subject),
        }
    }

    fn item(&self, subject: &Subject, item: &str) -> Name {
        Name::of(self.name(subject).as_str(), item)
    }

    pub(crate) fn entries(&self, subject: &Subject) -> Vec<Entry<TabsEvent>> {
        let item = |name: &str, label: &'static str, icon: Icon, event: TabsEvent| {
            Item::new(self.item(subject, name), label, event).icon_of(icon, icon::MD)
        };
        let row = self.tabs.iter().map(|tab| &tab.subject);
        let close = |name: &str, label: &'static str, icon: Icon, closing: Closing| {
            let has_any = !closing.of(row.clone(), subject).is_empty();
            let event = TabsEvent::Close(closing, subject.clone());
            Entry::from(item(name, label, icon, event).disabled(!has_any))
        };
        let copy = |name: &str, label: &'static str, id: &str| {
            let start: String = id.chars().take(7).collect();
            let event = TabsEvent::CopyId(subject.clone());
            item(name, label, Icon::Copy, event).hint(start).into()
        };
        let rename = || {
            let event = TabsEvent::Rename(subject.clone());
            item("rename", "Rename", Icon::Pencil, event).into()
        };
        let mut entries = match subject {
            Subject::Draft(_) => vec![],
            Subject::Agent(id) => {
                let resume = TabsEvent::CopyResumeCommand(id.clone());
                let label = "Copy resume command";
                vec![
                    item("copy-resume-command", label, Icon::Copy, resume).into(),
                    copy("copy-agent-id", "Copy agent id", id),
                    rename(),
                ]
            }
            Subject::Terminal(id) => {
                vec![copy("copy-terminal-id", "Copy terminal id", id), rename()]
            }
            Subject::Subagent(_) | Subject::Browser(_) => vec![],
            Subject::File(path) => self.entries_of_file(subject, path),
            Subject::Changes(_)
            | Subject::Commit(_)
            | Subject::Setup(_)
            | Subject::View(_)
            | Subject::New(_) => vec![],
        };
        if !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        let (before, after) = match self.surface {
            Surface::Row => (
                ("close-left", "Close to the left"),
                ("close-right", "Close to the right"),
            ),
            Surface::List => (
                ("close-above", "Close tabs above"),
                ("close-below", "Close tabs below"),
            ),
        };
        entries.extend([
            close(before.0, before.1, Icon::ArrowLeftToLine, Closing::Left),
            close(after.0, after.1, Icon::ArrowRightToLine, Closing::Right),
            close(
                "close-others",
                "Close other tabs",
                Icon::CopyX,
                Closing::Others,
            ),
        ]);
        if let Subject::Agent(id) = subject {
            let event = TabsEvent::Reload(id.clone());
            let reload = item("reload-agent", "Reload agent", Icon::RotateCw, event);
            let why = "Reload agent to update skills, MCPs or login status.";
            entries.push(reload.tooltip(why).into());
        }
        entries.push(close("close", "Close", Icon::X, Closing::Itself));
        entries
    }

    fn entries_of_file(&self, subject: &Subject, path: &str) -> Vec<Entry<TabsEvent>> {
        let folder = self.folder.unwrap_or_default();
        let item = |name: &str, label: SharedString, icon: Icon, event: TabsEvent| {
            let name = self.item(subject, name);
            Entry::from(Item::new(name, label, event).icon_of(icon, icon::SM))
        };
        let (whole, relative) = (full_path(path, folder), relative_path(path, folder));
        let in_tree = relative.clone().map(|path| {
            let event = TabsEvent::ShowInFiles(path);
            item(
                "reveal-in-files",
                "Reveal in Files".into(),
                Icon::FolderTree,
                event,
            )
        });
        let reveal = self.near.file_manager.as_ref().map(|program| {
            let label = format!("Reveal in {program}").into();
            let event = TabsEvent::Reveal(whole.clone());
            item("reveal-in-file-manager", label, Icon::FolderOpen, event)
        });
        let by_default = self.near.opens_by_default.then(|| {
            let event = TabsEvent::OpenByDefault(whole.clone());
            let label = "Open in default app".into();
            item("open-in-default-app", label, Icon::AppWindow, event)
        });
        let download = TabsEvent::Download(path.to_owned());
        let download = item("download", "Download".into(), Icon::Download, download);
        let copy = TabsEvent::CopyPath(whole.clone());
        let copy = item("copy-path", "Copy path".into(), Icon::Copy, copy);
        let copy_relative = relative.map(|path| {
            let event = TabsEvent::CopyRelativePath(path);
            item(
                "copy-relative-path",
                "Copy relative path".into(),
                Icon::Copy,
                event,
            )
        });
        let before = [in_tree, reveal, by_default].into_iter().flatten();
        before
            .chain([download, copy])
            .chain(copy_relative)
            .collect()
    }
}
