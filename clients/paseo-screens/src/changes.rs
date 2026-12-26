//! The changes of a workspace, in the explorer or in a tab.

use gpui::prelude::*;
use gpui::{
    App, AsyncWindowContext, Context, Entity, EventEmitter, SharedString, Subscription, Window,
};
use paseo_attachments::Part;
use paseo_changes_view::asking::discard_changes;
use paseo_changes_view::{
    Attached, BranchEvent, Panel, PanelEvent, Place, Preferences, Recipient, Reviews, Shows, Told,
};
use paseo_client::files::ReadFile;
use paseo_client::files::folders::{Change, NotChanged};
use paseo_content::diff::Arrangement;
use paseo_ui::content::Choices;
use paseo_ui::file_drag::{DraggedFile, FileSource, Origin};
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::layout::Viewport;
use paseo_ui::leaving;
use paseo_ui::storage::{Storage, storage};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::FileSpot;
use serde_json::{Map, Value, json};

use crate::explorer::Wanted;
use crate::programs::Near;
use crate::repository::{Repository, Watcher, complain, words};
use crate::terminals::copy;

pub(crate) struct ChangesPane {
    place: Watcher,
    repository: Entity<Repository>,
    folders: MakeTree,
    panel: Entity<Panel>,
    shows: Shows,
    preferences: Preferences,
    layout: paseo_changes_view::Layout,
    offers: Vec<FileAction>,
    /// The program that shows files in their folders.
    file_manager: Option<SharedString>,
    /// The changes can open in a pane at the side.
    opens_beside: bool,
    has_chat: bool,
    origin: Option<Origin>,
    /// From where files were last said to be dragged.
    drags: Option<(Origin, paseo_changes::Place)>,
    /// What is written about the changes, and where that belongs.
    reviews: (Entity<Reviews>, Place),
    agents: Vec<Recipient>,
    _subscriptions: [Subscription; 2],
}

/// The folders at a path, to change something there.
pub(crate) type MakeTree =
    std::rc::Rc<dyn Fn(&str, &mut App) -> std::rc::Rc<dyn crate::daemon::Tree>>;

impl EventEmitter<Wanted> for ChangesPane {}

impl ChangesPane {
    pub(crate) fn new(
        place: Watcher,
        layout: paseo_changes_view::Layout,
        repository: Entity<Repository>,
        folders: MakeTree,
        reviews: (Entity<Reviews>, Place),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let preferences = read_preferences(&*storage(cx));
        let shows = shows(place, preferences, window);
        let panel = cx.new(|cx| panel(shows, window, cx));
        let mut pane = Self {
            place,
            _subscriptions: [
                cx.observe(&repository, |pane, _, cx| pane.tell(cx)),
                cx.subscribe_in(&panel, window, Self::hear),
            ],
            repository,
            folders,
            panel,
            shows,
            preferences,
            layout,
            offers: vec![],
            file_manager: None,
            opens_beside: false,
            has_chat: false,
            origin: None,
            drags: None,
            reviews,
            agents: vec![],
        };
        pane.fill(cx);
        pane
    }

    /// The changes are only followed while somebody sees them.
    pub(crate) fn follow(&mut self, is_seen: bool, window: &mut Window, cx: &mut Context<Self>) {
        if is_seen {
            // Another workspace may have changed them.
            self.preferences = read_preferences(&*storage(cx));
            self.arrange(window, cx);
        }
        let ignores_spaces = self.preferences.ignores_spaces;
        self.repository.update(cx, |repository, cx| {
            if is_seen {
                repository.ignore_spaces(ignores_spaces, cx);
            }
            repository.watch(self.place, is_seen, cx);
        });
    }

    pub(crate) fn set_agents(&mut self, agents: &[Recipient], cx: &mut Context<Self>) {
        if self.agents != agents {
            self.agents = agents.to_vec();
            self.tell(cx);
        }
    }

    /// How the user arranged it.
    pub(crate) fn layout(&self) -> &paseo_changes_view::Layout {
        &self.layout
    }

    pub(crate) fn show_file(&self, path: &str, cx: &mut Context<Self>) {
        self.panel.update(cx, |panel, cx| panel.show_file(path, cx));
    }

    /// Whether the text of the changes is here too decides what the panel is.
    fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shows = shows(self.place, self.preferences, window);
        if self.shows == shows {
            let preferences = self.preferences;
            self.panel
                .update(cx, |panel, cx| panel.set_preferences(preferences, cx));
            return;
        }
        self.shows = shows;
        self.panel = cx.new(|cx| panel(shows, window, cx));
        self._subscriptions[1] = cx.subscribe_in(&self.panel, window, Self::hear);
        self.offers.clear();
        self.fill(cx);
        cx.notify();
    }

    fn fill(&mut self, cx: &mut Context<Self>) {
        let preferences = self.preferences;
        let layout = self.layout.clone();
        let (reviews, place) = self.reviews.clone();
        self.panel.update(cx, |panel, cx| {
            panel.review(reviews, place, cx);
            panel.set_preferences(preferences, cx);
            panel.set_layout(layout, cx);
        });
        self.tell(cx);
    }

    pub(crate) fn set_near(&mut self, near: &Near, cx: &mut Context<Self>) {
        let opens_beside = near.has_panes && self.place == Watcher::Explorer;
        let is_same = self.file_manager == near.file_manager
            && self.opens_beside == opens_beside
            && self.has_chat == near.has_chat
            && self.origin == near.origin;
        if !is_same {
            self.file_manager.clone_from(&near.file_manager);
            self.has_chat = near.has_chat;
            self.origin.clone_from(&near.origin);
            self.opens_beside = opens_beside;
            self.offers.clear();
            self.tell(cx);
        }
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        let repository = self.repository.read(cx);
        let can = repository.can();
        let told = Told {
            agents: self.agents.clone(),
            ..repository.told()
        };
        let comparison = repository.comparison();
        let mut offers = vec![
            FileAction::Open,
            FileAction::CopyPath,
            FileAction::CopyRelativePath,
            FileAction::Download,
        ];
        if self.opens_beside {
            offers.push(FileAction::OpenToSide);
        }
        if self.has_chat {
            offers.push(FileAction::AddToChat);
        }
        if self.file_manager.is_some() {
            offers.push(FileAction::Reveal);
        }
        if can.duplicate_files {
            offers.push(FileAction::Duplicate);
        }
        if can.discard {
            offers.push(FileAction::Discard);
        }
        let drags = self.origin.clone().zip(repository.place());
        let has_other_offers = self.offers != offers || self.drags != drags;
        self.panel.update(cx, |panel, cx| {
            if has_other_offers {
                let offers = Offers {
                    actions: offers.clone(),
                    file_manager: self.file_manager.clone(),
                    editor: None,
                    drag: drags.clone().map(|(origin, place)| {
                        FileSource::new(move |path| DraggedFile {
                            origin: origin.clone(),
                            path: place.target(path),
                        })
                    }),
                };
                panel.set_offers(offers, cx);
            }
            panel.set_comparison(comparison, cx);
            panel.tell(told, cx);
        });
        self.offers = offers;
        self.drags = drags;
    }

    fn hear(
        &mut self,
        _: &Entity<Panel>,
        event: &PanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PanelEvent::Compared(comparison) => {
                self.repository
                    .update(cx, |repository, cx| repository.compare(*comparison, cx));
            }
            PanelEvent::Preferred(preferences) => {
                self.preferences = *preferences;
                write_preferences(&*storage(cx), *preferences);
                let ignores_spaces = preferences.ignores_spaces;
                self.repository.update(cx, |repository, cx| {
                    repository.ignore_spaces(ignores_spaces, cx);
                });
                self.arrange(window, cx);
            }
            PanelEvent::Arranged(layout) => self.layout = layout.clone(),
            PanelEvent::Refresh => {
                self.repository
                    .update(cx, |repository, cx| repository.refresh(cx));
            }
            PanelEvent::Branch(event) => self.hear_branches(event, window, cx),
            PanelEvent::File {
                action,
                path,
                old_path,
            } => self.act(*action, path, old_path.as_deref(), window, cx),
            PanelEvent::OpenChanges(file) => cx.emit(Wanted::Changes(file.clone())),
            PanelEvent::OpenCommit(sha) => cx.emit(Wanted::Commit(sha.clone())),
            PanelEvent::Feedback(feedback) => cx.emit(Wanted::Feedback(feedback.clone())),
            PanelEvent::Attached(attached) => {
                let part = |own: &Attached| Part::review(own.key.as_str(), own.attachment.clone());
                cx.emit(Wanted::Review(attached.as_ref().map(part)));
            }
        }
    }

    fn hear_branches(&self, event: &BranchEvent, window: &mut Window, cx: &mut Context<Self>) {
        let repository = self.repository.clone();
        match event {
            BranchEvent::List => {
                let branches = repository.update(cx, |own, cx| own.branches(cx));
                cx.spawn(async move |pane, cx| {
                    let told = branches.await;
                    let _ = pane.update(cx, |pane, cx| {
                        pane.panel
                            .update(cx, |panel, cx| panel.tell_branches(told, cx));
                    });
                })
                .detach();
            }
            BranchEvent::FindBases(text) => {
                let bases = repository.update(cx, |own, cx| own.bases(text, cx));
                let text = text.clone();
                cx.spawn(async move |pane, cx| {
                    let told = bases.await;
                    let _ = pane.update(cx, |pane, cx| {
                        pane.panel
                            .update(cx, |panel, cx| panel.tell_bases(&text, told, cx));
                    });
                })
                .detach();
            }
            BranchEvent::SetBase(base) => {
                let setting = repository.update(cx, |own, cx| own.set_base(base, cx));
                cx.spawn_in(window, async move |pane, cx| {
                    let result = setting.await;
                    let _ = pane.update_in(cx, |pane, window, cx| {
                        pane.panel
                            .update(cx, |panel, cx| panel.base_was_set(result, window, cx));
                    });
                })
                .detach();
            }
            BranchEvent::Switch(branch) => {
                repository.update(cx, |own, cx| own.switch(branch, window, cx));
            }
            BranchEvent::ShowRequest => cx.emit(Wanted::Request),
            BranchEvent::OpenRequest(url) => {
                // It is a page of the forge.
                let _ = leaving::open(url, cx);
            }
            BranchEvent::Git(event) => repository.update(cx, |own, cx| own.act(event, cx)),
        }
    }

    fn act(
        &self,
        action: FileAction,
        path: &str,
        old_path: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self.repository.read(cx).place() else {
            return;
        };
        match action {
            FileAction::Open => {
                if let Some(file) = FileSpot::new(&place.target(path), None, None) {
                    cx.emit(Wanted::File(file));
                }
            }
            FileAction::OpenToSide => cx.emit(Wanted::ChangesBeside(path.to_owned())),
            FileAction::AddToChat => cx.emit(Wanted::AddToChat(place.target(path))),
            FileAction::Reveal => cx.emit(Wanted::Reveal(place.full(path))),
            FileAction::CopyPath => copy(&place.full(path), "Path", cx),
            FileAction::CopyRelativePath => {
                let own = place.in_workspace(path);
                copy(own.as_deref().unwrap_or(path), "Relative path", cx);
            }
            FileAction::Download => {
                let file = ReadFile::new(place.root(), path);
                cx.emit(Wanted::Download(file));
            }
            FileAction::Duplicate => {
                let folders = (self.folders)(place.root(), cx);
                let copied = folders.change(Change::Duplicate(path.to_owned()), cx);
                cx.spawn(async move |_, cx| {
                    let result = copied.await;
                    drop(folders);
                    if let Err(not) = result {
                        let why = match not {
                            NotChanged::Refused(why) => why.unwrap_or_default(),
                            NotChanged::Failed(failure) => failure.to_string(),
                        };
                        cx.update(|cx| complain(why, "Failed to duplicate entry", cx));
                    }
                })
                .detach();
            }
            FileAction::Discard => {
                let paths = [Some(path), old_path];
                let paths = paths.into_iter().flatten().map(String::from).collect();
                let repository = self.repository.downgrade();
                let discard = async move |cx: &mut AsyncWindowContext| {
                    // Another workspace may be open by now.
                    let Ok(discard) = repository.update(cx, |own, cx| own.discard(paths, cx))
                    else {
                        return Ok(());
                    };
                    let done = discard.await;
                    done.map_err(|why| words(why, "Failed to discard changes"))
                };
                discard_changes(path, discard, window, cx);
            }
            // They are not offered here.
            _ => {}
        }
    }
}

fn panel(shows: Shows, window: &mut Window, cx: &mut Context<Panel>) -> Panel {
    Panel::new(shows, Choices::of(cx), Offers::default(), window, cx)
}

fn shows(place: Watcher, preferences: Preferences, window: &Window) -> Shows {
    if matches!(place, Watcher::Tab(_)) {
        return Shows::Changes;
    }
    let size = window.viewport_size();
    let is_compact = Viewport::new(size.width.into(), size.height.into()).is_compact();
    match is_compact || cfg!(target_os = "ios") || preferences.is_inline {
        true => Shows::Both,
        false => Shows::Tree,
    }
}

const PREFERENCES: &str = "@paseo:changes-preferences";
/// Where older versions of Paseo kept only this.
const WRAPS: &str = "diff-wrap-lines";
const NAMES: [&str; 7] = [
    "layout",
    "desktopTreeVisible",
    "viewMode",
    "wrapLines",
    "hideWhitespace",
    "inlineDiff",
    "commitsCollapsed",
];

/// As Paseo keeps them. It takes nothing of a text that has anything wrong in it.
fn kept_preferences(storage: &dyn Storage) -> Option<Map<String, Value>> {
    let kept: Map<String, Value> = serde_json::from_str(&storage.read(PREFERENCES)?).ok()?;
    let is_right = |(name, value): (&String, &Value)| match name.as_str() {
        "layout" => ["unified", "split"].contains(&value.as_str().unwrap_or_default()),
        "viewMode" => ["flat", "tree"].contains(&value.as_str().unwrap_or_default()),
        name => NAMES.contains(&name) && value.is_boolean(),
    };
    kept.iter().all(is_right).then_some(kept)
}

pub(crate) fn read_preferences(storage: &dyn Storage) -> Preferences {
    let Some(kept) = kept_preferences(storage) else {
        return Preferences {
            wraps: storage.read(WRAPS).as_deref() == Some("true"),
            ..Preferences::default()
        };
    };
    let is_on = |name: &str| kept.get(name) == Some(&Value::Bool(true));
    let is_split = kept.get("layout").is_some_and(|layout| layout == "split");
    Preferences {
        arrangement: match is_split {
            true => Arrangement::Split,
            false => Arrangement::Unified,
        },
        ignores_spaces: is_on("hideWhitespace"),
        wraps: is_on("wrapLines"),
        is_inline: is_on("inlineDiff"),
    }
}

pub(crate) fn write_preferences(storage: &dyn Storage, preferences: Preferences) {
    let mut kept = kept_preferences(storage).unwrap_or_default();
    let had_tree = kept.remove("viewMode").is_some_and(|mode| mode == "tree");
    kept.entry("desktopTreeVisible").or_insert(had_tree.into());
    kept.entry("commitsCollapsed").or_insert(true.into());
    let layout = match preferences.arrangement {
        Arrangement::Unified => "unified",
        Arrangement::Split => "split",
    };
    kept.insert("layout".into(), layout.into());
    kept.insert("wrapLines".into(), preferences.wraps.into());
    kept.insert("hideWhitespace".into(), preferences.ignores_spaces.into());
    kept.insert("inlineDiff".into(), preferences.is_inline.into());
    storage.write(PREFERENCES, &json!(kept).to_string());
}

impl Render for ChangesPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .size_full()
            .text_color(cx.theme().colors.foreground)
            .child(self.panel.clone())
    }
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    #[test]
    fn preferences_are_kept_as_paseo_does() {
        let storage = Memory::default();
        assert_eq!(read_preferences(&storage), Preferences::default());
        storage.write(WRAPS, "true");
        assert!(read_preferences(&storage).wraps);
        let own = Preferences {
            arrangement: Arrangement::Split,
            ignores_spaces: true,
            wraps: false,
            is_inline: true,
        };
        storage.write(
            PREFERENCES,
            r#"{"viewMode":"tree","commitsCollapsed":false}"#,
        );
        write_preferences(&storage, own);
        assert_eq!(read_preferences(&storage), own);
        let kept: Value = serde_json::from_str(&storage.read(PREFERENCES).unwrap()).unwrap();
        let expected = json!({
            "layout": "split", "desktopTreeVisible": true, "wrapLines": false,
            "hideWhitespace": true, "inlineDiff": true, "commitsCollapsed": false,
        });
        assert_eq!(kept, expected);
    }

    #[test]
    fn a_text_with_anything_wrong_in_it_does_not_count() {
        let storage = Memory::default();
        for text in [
            r#"{"wrapLines":true,"other":1}"#,
            r#"{"wrapLines":true,"layout":"none"}"#,
            "[]",
        ] {
            storage.write(PREFERENCES, text);
            assert!(!read_preferences(&storage).wraps, "{text}");
        }
    }
}
