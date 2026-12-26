//! All files of a workspace, in the explorer.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Subscription, Window};
use jiff::Timestamp;
use paseo_client::files::folders::{self, EntryKind, Listed, NotChanged};
use paseo_client::files::{Folder, ReadFile};
use paseo_content::links::full_path;
use paseo_files::{
    Answer, Change, Entry, Folders, Found, Kind, Link, Listing, MOST, Preferences, ROOT, Sort,
    Target,
};
use paseo_files_view::{Files, FilesEvent};
use paseo_protocol::{
    DirectorySuggestionsResponsePayloadEntriesItemKind as FoundKind,
    FileExplorerResponsePayloadDirectoryEntriesItemKind as ListedKind,
};
use paseo_ui::file_drag::{DraggedFile, FileSource};
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::storage::{Storage, change_panels, read_panels, storage};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{FileSpot, WorkspaceKey};
use serde_json::{Value, json};

use crate::daemon::{Can, Daemon, Tree};
use crate::explorer::Wanted;
use crate::programs::Near;
use crate::terminals::copy;

pub(crate) struct FilesPane {
    key: WorkspaceKey,
    /// Where the workspace is.
    folder: String,
    tree: Rc<dyn Tree>,
    view: Entity<Files>,
    offered: Option<(Can, Near)>,
    link: Link,
    _events: Subscription,
}

impl EventEmitter<Wanted> for FilesPane {}

impl FilesPane {
    pub(crate) fn new(
        key: WorkspaceKey,
        folder: &str,
        daemon: &dyn Daemon,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kept = storage(cx);
        let (open, preferences) = (read_open(&*kept, &key), read_preferences(&*kept));
        let view = cx.new(|cx| Files::new(open, preferences, Offers::default(), window, cx));
        let (own, handle) = (cx.weak_entity(), window.window_handle());
        let hear = move |told: folders::Folders, cx: &mut App| {
            let told = shown(&told);
            // The workspace may be gone by now.
            let _ = handle.update(cx, |_, window, cx| {
                own.update(cx, |own, cx| {
                    own.view.update(cx, |view, cx| view.tell(told, window, cx));
                })
            });
        };
        Self {
            _events: cx.subscribe_in(&view, window, Self::hear),
            tree: daemon.folders(folder, Box::new(hear), cx),
            key,
            folder: folder.to_owned(),
            view,
            offered: None,
            link: Link::default(),
        }
    }

    pub(crate) fn follow(
        &mut self,
        (can, near): (Can, &Near),
        is_connected: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link = match (is_connected, self.link) {
            (true, _) => Link::Online,
            // It never was there.
            (false, Link::Connecting) => Link::Connecting,
            (false, _) => Link::Offline,
        };
        let offered = Some((can, near.clone()));
        if self.offered != offered {
            self.offered = offered;
            let offers = offers(can, near);
            self.view.update(cx, |view, cx| view.set_offers(offers, cx));
        }
        // Another workspace may have changed them.
        let preferences = read_preferences(&*storage(cx));
        self.view.update(cx, |view, cx| {
            view.set_preferences(preferences, window, cx);
        });
        if self.link != link {
            self.link = link;
            self.view
                .update(cx, |view, cx| view.tell_link(link, window, cx));
        }
    }

    /// Goes to a file or folder of the workspace.
    pub(crate) fn reveal(&self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| {
            view.reveal(target, window, cx);
        });
    }

    fn hear(
        &mut self,
        view: &Entity<Files>,
        event: &FilesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FilesEvent::List { request, folder } => {
                let (request, listed) = (*request, self.tree.list(folder, cx));
                let view = view.downgrade();
                cx.spawn_in(window, async move |_, cx| {
                    let answer = match listed.await {
                        Listed::Folder(folder) => Answer::Listed(listing(&folder)),
                        Listed::Failed(_) => Answer::Failed,
                        Listed::Outdated => Answer::Outdated,
                    };
                    let _ = view.update_in(cx, |view, window, cx| {
                        view.listed(request, &answer, window, cx);
                    });
                })
                .detach();
            }
            FilesEvent::ForgetAllBut(folders) => self.tree.forget_all_but(folders.clone()),
            FilesEvent::Change(change) => {
                let changed = self.tree.change(wanted(change), cx);
                let (view, change) = (view.downgrade(), change.clone());
                cx.spawn_in(window, async move |_, cx| {
                    let result = changed.await.map_err(|not| match not {
                        NotChanged::Refused(why) => why,
                        NotChanged::Failed(failure) => Some(failure.to_string()),
                    });
                    let _ = view.update_in(cx, |view, window, cx| {
                        let result = result.as_ref().map(String::as_str).map_err(Clone::clone);
                        view.changed(&change, result, window, cx);
                    });
                })
                .detach();
            }
            FilesEvent::Search(text) => {
                let most = u32::try_from(MOST).unwrap_or(u32::MAX);
                let found = self.tree.search(text, most, cx);
                let (view, text) = (view.downgrade(), text.clone());
                cx.spawn(async move |_, cx| {
                    let found = found.await;
                    let found = found.map(|found| found.iter().map(found_as).collect());
                    let _ = view.update(cx, |view, cx| view.found(&text, found, cx));
                })
                .detach();
            }
            FilesEvent::Open(path) => {
                if let Some(file) = FileSpot::new(path, None, None) {
                    cx.emit(Wanted::File(file));
                }
            }
            FilesEvent::Wanted { action, path, .. } => match action {
                FileAction::CopyPath => copy(&full_path(path, &self.folder), "Path", cx),
                FileAction::CopyRelativePath => copy(path, "Relative path", cx),
                FileAction::Download => {
                    let file = ReadFile::new(self.folder.clone(), path.clone());
                    cx.emit(Wanted::Download(file));
                }
                FileAction::OpenToSide => {
                    if let Some(file) = FileSpot::new(path, None, None) {
                        cx.emit(Wanted::FileBeside(file));
                    }
                }
                FileAction::AddToChat => cx.emit(Wanted::AddToChat(path.clone())),
                FileAction::Reveal => {
                    cx.emit(Wanted::Reveal(full_path(path, &self.folder)));
                }
                FileAction::OpenInEditor => {
                    cx.emit(Wanted::EditFolder(full_path(path, &self.folder)));
                }
                // The others are still to come, and are not offered.
                _ => {}
            },
            FilesEvent::Complain(why) => {
                toast::show(Toast::error(why.clone()), cx);
            }
            FilesEvent::Opened(open) => keep_open(&*storage(cx), &self.key, open),
            FilesEvent::Preferred(preferences) => keep_preferences(&*storage(cx), *preferences),
        }
    }
}

impl Render for FilesPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.view.clone()
    }
}

fn offers(can: Can, near: &Near) -> Offers {
    let mut actions = vec![
        FileAction::Open,
        FileAction::CopyPath,
        FileAction::CopyRelativePath,
        FileAction::Download,
        // Only with the programs for them.
        FileAction::OpenInEditor,
        FileAction::Reveal,
    ];
    if near.has_panes {
        actions.push(FileAction::OpenToSide);
    }
    if near.has_chat {
        actions.push(FileAction::AddToChat);
    }
    if can.change_files {
        actions.extend([
            FileAction::NewFile,
            FileAction::NewFolder,
            FileAction::Rename,
            FileAction::Delete,
        ]);
    }
    if can.duplicate_files {
        actions.push(FileAction::Duplicate);
    }
    Offers {
        actions,
        editor: near.editor.clone(),
        file_manager: near.file_manager.clone(),
        drag: near.origin.clone().map(|origin| {
            FileSource::new(move |path| DraggedFile {
                origin: origin.clone(),
                path: path.into(),
            })
        }),
    }
}

fn shown(told: &folders::Folders) -> Folders {
    let known = told.iter();
    Folders {
        known: known
            .map(|folder| (folder.path.clone(), listing(folder)))
            .collect(),
        loading: told.loading().map(String::from),
        problem: told.problem().map(ToString::to_string),
    }
}

fn listing(folder: &Folder) -> Listing {
    let entries = folder.entries.iter().map(|entry| Entry {
        name: entry.name.clone(),
        path: entry.path.clone(),
        kind: match entry.kind {
            ListedKind::File => Kind::File,
            ListedKind::Directory => Kind::Folder,
        },
        size: entry.size.0 as u64,
        modified: entry
            .modified_at
            .parse()
            .map_or(0, Timestamp::as_millisecond),
    });
    entries.collect()
}

fn found_as(found: &folders::Found) -> Found {
    Found {
        path: found.path.clone(),
        kind: match found.kind {
            FoundKind::File => Kind::File,
            FoundKind::Directory => Kind::Folder,
        },
    }
}

fn wanted(change: &Change) -> folders::Change {
    match change.clone() {
        Change::Create { folder, name, kind } => folders::Change::Create {
            folder,
            name,
            kind: match kind {
                Kind::File => EntryKind::File,
                Kind::Folder => EntryKind::Folder,
            },
        },
        Change::Rename { path, name, .. } => folders::Change::Rename { path, name },
        Change::Duplicate(path) => folders::Change::Duplicate(path),
        Change::Delete(path) => folders::Change::Delete(path),
    }
}

const SORT: &str = "explorerSortOption";
const HIDDEN: &str = "explorerShowHiddenFiles";
const OPEN: &str = "expandedPathsByWorkspace";

fn read_preferences(storage: &dyn Storage) -> Preferences {
    let sort = read_panels(storage, SORT);
    Preferences {
        sort: match sort.as_ref().and_then(Value::as_str) {
            Some("modified") => Sort::Modified,
            Some("size") => Sort::Size,
            _ => Sort::Name,
        },
        shows_hidden: read_panels(storage, HIDDEN)
            .and_then(|kept| kept.as_bool())
            .unwrap_or(true),
    }
}

fn keep_preferences(storage: &dyn Storage, preferences: Preferences) {
    let sort = match preferences.sort {
        Sort::Name => "name",
        Sort::Modified => "modified",
        Sort::Size => "size",
    };
    change_panels(storage, SORT, |kept| *kept = sort.into());
    let shows_hidden = preferences.shows_hidden;
    change_panels(storage, HIDDEN, |kept| *kept = shows_hidden.into());
}

fn read_open(storage: &dyn Storage, key: &WorkspaceKey) -> BTreeSet<String> {
    let kept = read_panels(storage, OPEN);
    let open = kept.as_ref().and_then(|all| all.get(key.to_string()));
    match open.and_then(Value::as_array) {
        Some(open) => open
            .iter()
            .filter_map(|path| Some(path.as_str()?.to_owned()))
            .collect(),
        None => BTreeSet::from([ROOT.to_owned()]),
    }
}

fn keep_open(storage: &dyn Storage, key: &WorkspaceKey, open: &BTreeSet<String>) {
    change_panels(storage, OPEN, |all| {
        if !all.is_object() {
            *all = json!({});
        }
        all[key.to_string()] = json!(open);
    });
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;
    use paseo_workspaces::HostId;

    use super::*;

    #[test]
    fn each_workspace_has_open_folders_of_its_own() {
        let storage = Memory::default();
        let key = |id: &str| WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        };
        let root = BTreeSet::from([ROOT.to_owned()]);
        assert_eq!(read_open(&storage, &key("one")), root);
        let open = BTreeSet::from([ROOT.to_owned(), "src".to_owned()]);
        keep_open(&storage, &key("one"), &open);
        keep_preferences(
            &storage,
            Preferences {
                sort: Sort::Size,
                shows_hidden: false,
            },
        );
        assert_eq!(read_open(&storage, &key("one")), open);
        assert_eq!(read_open(&storage, &key("two")), root);
        assert_eq!(read_preferences(&storage).sort, Sort::Size);
        assert!(!read_preferences(&storage).shows_hidden);
    }
}
