//! The tree of all files, and what a search found.

use std::collections::BTreeSet;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FontWeight, Pixels, Point, Role,
    ScrollHandle, SharedString, Stateful, Subscription, Task, Window, div, px,
};
use paseo_files::{
    Answer, Change, Folders, Found, Kind, Link, Matches, Preferences, ROOT, Request, Row, Search,
    Target, Tree, Wish,
};
use paseo_ui::button::Place;
use paseo_ui::control::{Control, Ring};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::file_menu::{self, FileAction, Offers, file_menu};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::loader::{SpinnerSize, spinner, spinner_of};
use paseo_ui::menu::{AsksForMenu, Menu, MenuEvent};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::question::{self, Question};
use paseo_ui::search_field::{Changed, SearchField};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::toolbar::{End, busy, controls, lead, toolbar, toolbar_button, toolbar_button_in};
use paseo_ui::tree;

use crate::names;
use crate::naming::{HIGHER, Naming, Said};
use crate::scroll::{Heights, rows, scroll_to};

/// What the owner has to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    /// Ask the daemon, and answer with [`Files::listed`].
    List {
        request: Request,
        folder: String,
    },
    /// Forget all folders but these. Listings that are still on their way are [`Answer::Outdated`].
    ForgetAllBut(Vec<String>),
    /// Do it, list the folder that it is in again, and answer with [`Files::changed`].
    Change(Change),
    /// Ask the daemon for at most [`paseo_files::MOST`] files and folders, and answer with
    /// [`Files::found`].
    Search(String),
    Open(String),
    /// What else a person wants with a file or a folder.
    Wanted {
        action: FileAction,
        path: String,
        kind: Kind,
    },
    /// Say that something went wrong.
    Complain(String),
    /// Keep which folders are open.
    Opened(BTreeSet<String>),
    /// Keep them, and set them in the other workspaces.
    Preferred(Preferences),
}

/// How long a person has to stop writing before something is searched.
const PAUSE: Duration = Duration::from_millis(100);

pub struct Files {
    tree: Tree,
    /// The rows of the tree as it is now.
    rows: Vec<Row>,
    search: Search,
    field: Entity<SearchField>,
    offers: Offers,
    menu: Entity<Menu<FileAction>>,
    /// What the menu is about.
    menu_on: (String, Kind),
    naming: Option<Naming>,
    tree_scroll: ScrollHandle,
    found_scroll: ScrollHandle,
    asks: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<FilesEvent> for Files {}

impl Files {
    /// `open` are the folders that were open before. `offers` is what a person can do with a file
    /// here.
    pub fn new(
        open: impl IntoIterator<Item = String>,
        preferences: Preferences,
        offers: Offers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let menu = cx.new(|cx| file_menu(names::TREE, cx));
        let clear = (names::SEARCH_CLEAR, "Clear search");
        let field = cx.new(|cx| SearchField::new(names::SEARCH, "Search files", clear, window, cx));
        Self {
            tree: Tree::new(open, preferences),
            rows: vec![],
            search: Search::default(),
            offers,
            _subscriptions: [
                cx.subscribe_in(&menu, window, Self::act),
                cx.subscribe(&field, Self::hear_text),
            ],
            field,
            menu,
            menu_on: (ROOT.into(), Kind::Folder),
            naming: None,
            tree_scroll: ScrollHandle::new(),
            found_scroll: ScrollHandle::new(),
            asks: None,
        }
    }

    /// What the daemon told so far. It can be called at every change.
    pub fn tell(&mut self, folders: Folders, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.tell(folders);
        self.follow(window, cx);
    }

    pub fn tell_link(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.tell_link(link);
        if let Some(text) = self.search.tell_link(link) {
            cx.emit(FilesEvent::Search(text));
        }
        self.follow(window, cx);
    }

    /// The answer to [`FilesEvent::List`]. The folders have to be told before.
    pub fn listed(
        &mut self,
        request: Request,
        answer: &Answer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tree.listed(request, answer);
        self.follow(window, cx);
    }

    /// The answer to [`FilesEvent::Change`]: where the thing is now, or why it failed if the daemon
    /// said so.
    pub fn changed(
        &mut self,
        change: &Change,
        result: Result<&str, Option<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tree.changed(change, result);
        self.follow(window, cx);
    }

    /// The answer to [`FilesEvent::Search`] with this text.
    pub fn found(&mut self, text: &str, found: Result<Vec<Found>, String>, cx: &mut Context<Self>) {
        self.search.tell(text, found);
        cx.notify();
    }

    /// Goes to a file or folder in the tree.
    pub fn reveal(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.reveal(target);
        self.follow(window, cx);
    }

    pub fn set_preferences(
        &mut self,
        preferences: Preferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tree.preferences() != preferences {
            self.tree.set_preferences(preferences);
            self.follow(window, cx);
        }
    }

    pub fn set_offers(&mut self, offers: Offers, cx: &mut Context<Self>) {
        self.offers = offers;
        cx.notify();
    }

    /// Does what the tree wants after something happened to it.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for wish in self.tree.take_wishes() {
            cx.emit(match wish {
                Wish::List { request, folder } => FilesEvent::List { request, folder },
                Wish::ForgetAllBut(folders) => FilesEvent::ForgetAllBut(folders),
                Wish::Change(change) => FilesEvent::Change(change),
                Wish::Open(path) => FilesEvent::Open(path),
                Wish::Complain(problem) => FilesEvent::Complain(problem),
                Wish::KeepOpen => FilesEvent::Opened(self.tree.open().clone()),
                Wish::Prefer(preferences) => FilesEvent::Preferred(preferences),
                Wish::SearchAgain => match self.search.again() {
                    Some(text) => FilesEvent::Search(text),
                    None => continue,
                },
                Wish::EndSearch => {
                    self.field.update(cx, |field, cx| field.empty(window, cx));
                    // The tree may be needed before the field tells it.
                    self.set_text("", cx);
                    continue;
                }
            });
        }
        self.rows = self.tree.rows();
        match (self.tree.edit(), &self.naming) {
            (None, _) => self.naming = None,
            (Some(edit), None) => {
                self.naming = Some(Naming::new(edit, window, cx, Self::hear_name));
                self.show_naming(window, cx);
            }
            (Some(_), Some(_)) => {}
        }
        cx.notify();
    }

    /// Begins to write a name, also if another one was not finished.
    fn write_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = None;
        self.follow(window, cx);
    }

    /// A field that gets the focus is scrolled to where it can be seen.
    fn show_naming(&self, window: &Window, cx: &App) {
        let heights = self.tree_heights(window, cx);
        if let Some((at, _)) = heights.higher {
            let view = self.tree_scroll.bounds().size.height;
            let now = -self.tree_scroll.offset().y;
            scroll_to(&self.tree_scroll, heights.near(at, now, view));
        }
    }

    fn hear_name(&mut self, said: Said, cx: &mut Context<Self>) {
        match said {
            Said::Written(name) => self.tree.finish_edit(&name),
            Said::Cancelled => self.tree.cancel_edit(),
        }
        self.naming = None;
        // Nothing here needs the window.
        for wish in self.tree.take_wishes() {
            if let Wish::Change(change) = wish {
                cx.emit(FilesEvent::Change(change));
            }
        }
        self.rows = self.tree.rows();
        cx.notify();
    }

    fn hear_text(&mut self, field: Entity<SearchField>, _: &Changed, cx: &mut Context<Self>) {
        let text = field.read(cx).text(cx).to_owned();
        self.set_text(&text, cx);
    }

    fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let was_on = self.search.is_on();
        let Some(is_first) = self.search.set_text(text) else {
            return;
        };
        if was_on != self.search.is_on() {
            scroll_to(&self.tree_scroll, px(0.));
            scroll_to(&self.found_scroll, px(0.));
        }
        if is_first {
            self.asks = None;
            self.ask(cx);
        } else {
            self.asks = Some(cx.spawn(async move |files, cx| {
                cx.background_executor().timer(PAUSE).await;
                files.update(cx, |files, cx| files.ask(cx)).ok();
            }));
        }
        cx.notify();
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.search.ask() {
            cx.emit(FilesEvent::Search(text));
        }
        cx.notify();
    }

    fn press(&mut self, path: &str, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.select(path);
        match kind {
            Kind::File => cx.emit(FilesEvent::Open(path.to_owned())),
            // A folder has nothing of its own to show, so it opens in the tree.
            Kind::Folder if self.search.is_on() => self.tree.reveal(Target::Folder {
                path: path.to_owned(),
                is_selected: true,
            }),
            Kind::Folder => self.tree.toggle(path),
        }
        self.follow(window, cx);
    }

    fn act(
        &mut self,
        _: &Entity<Menu<FileAction>>,
        event: &MenuEvent<FileAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let MenuEvent::Chosen(action) = event else {
            return;
        };
        let (path, kind) = self.menu_on.clone();
        match action {
            FileAction::NewFile => return self.create(&path, Kind::File, window, cx),
            FileAction::NewFolder => return self.create(&path, Kind::Folder, window, cx),
            FileAction::Rename => {
                self.tree.rename(&path, kind);
                return self.write_name(window, cx);
            }
            FileAction::Collapse => self.tree.collapse(&path),
            FileAction::Duplicate => self.tree.duplicate(&path),
            FileAction::ShowInTree => self.tree.reveal(Target::Entry(path)),
            FileAction::Delete => return Self::delete(path, kind, window, cx),
            FileAction::Open
            | FileAction::OpenInEditor
            | FileAction::OpenToSide
            | FileAction::CopyPath
            | FileAction::CopyRelativePath
            | FileAction::Reveal
            | FileAction::Download
            | FileAction::AddToChat
            | FileAction::Discard => cx.emit(FilesEvent::Wanted {
                action: *action,
                path,
                kind,
            }),
        }
        self.follow(window, cx);
    }

    fn create(&mut self, folder: &str, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.create_in(folder, kind);
        self.write_name(window, cx);
    }

    fn delete(path: String, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let title = match kind {
            Kind::File => "Delete file?",
            Kind::Folder => "Delete folder?",
        };
        let name = path.rsplit('/').next().unwrap_or(&path);
        let message = format!("\"{name}\" will be permanently deleted.");
        let owner = cx.weak_entity();
        // While the menu tells what was chosen, the window can't ask.
        window.defer(cx, move |window, cx| {
            let answer = question::ask(Question::new(title, message, "Delete"), window, cx);
            let deletes = async move |cx: &mut gpui::AsyncWindowContext| {
                if answer.await {
                    let delete = |files: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        files.tree.delete(&path);
                        files.follow(window, cx);
                    };
                    owner.update_in(cx, delete).ok();
                }
            };
            window.spawn(cx, deletes).detach();
        });
    }

    fn open_menu(
        &mut self,
        row: &Name,
        (path, kind): (&str, Kind),
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut offers = self.offers.clone();
        // A click does it.
        offers.actions.retain(|action| *action != FileAction::Open);
        if path == ROOT {
            offers.actions.retain(|action| creates(*action));
        } else {
            self.tree.select(path);
            if self.search.is_on() {
                // The name of something new could not be seen there.
                offers.actions.retain(|action| !creates(*action));
                offers.actions.push(FileAction::ShowInTree);
            } else if kind == Kind::Folder && self.tree.is_open(path) {
                offers.actions.push(FileAction::Collapse);
            }
        }
        self.menu_on = (path.to_owned(), kind);
        let kind = match kind {
            Kind::File => file_menu::Kind::File,
            Kind::Folder => file_menu::Kind::Folder,
        };
        offers.open(&self.menu, (row, kind), at, window, cx);
        cx.notify();
    }

    fn creates_here(&self) -> bool {
        self.offers.actions.iter().any(|action| creates(*action))
    }

    /// A row for a file or folder, without what is behind its name.
    fn row(
        &self,
        row: &Name,
        (path, kind): (&str, Kind),
        depth: usize,
        fill: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let is_selected = self.tree.selected() == Some(path);
        let own = (row.clone(), path.to_owned());
        let menu = cx.processor(move |files, at, window, cx| {
            files.open_menu(&own.0, (&own.1, kind), at, window, cx);
        });
        let element = tree::row(row, depth, is_selected, theme);
        let element = fill(element).on_menu(menu);
        let path = path.to_owned();
        let press = cx.listener(move |files, _, window, cx| files.press(&path, kind, window, cx));
        Control::new(tree::pressed(row), element, Ring::Missing)
            .on_click(Box::new(press))
            .into_any_element()
    }

    fn tree_row(&self, at: usize, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (entry, depth) = match self.rows.get(at)? {
            Row::Entry { entry, depth } => (entry, *depth),
            Row::Edit { depth, .. } => {
                let row = self.naming.as_ref()?.draw(*depth, window, cx);
                return Some(row.into_any_element());
            }
        };
        let theme = cx.theme();
        let row = names::row(at);
        let icon = match entry.kind {
            Kind::File => FileIcon::new(&entry.name, tree::ICON).into_any_element(),
            Kind::Folder if self.tree.is_loading(&entry.path) => {
                let color = theme.colors.foreground_muted;
                let ring = spinner_of(names::loading(&row), px(14.), color);
                let slot = div().size(tree::ICON).flex_none().flex();
                let slot = slot.items_center().justify_center();
                slot.child(ring).into_any_element()
            }
            Kind::Folder => {
                let is_open = self.tree.is_open(&entry.path);
                tree::chevron(is_open, sizing(window, cx), theme).into_any_element()
            }
        };
        let title = tree::title(&row, entry.name.clone(), icon, window, theme);
        let title = self.draggable(&row, title, (&entry.path, entry.kind), |_, _| None);
        let is_open = entry.kind == Kind::Folder && self.tree.is_open(&entry.path);
        let fill = |element: Stateful<Div>| {
            let element = match entry.kind {
                Kind::File => element,
                Kind::Folder => element.aria_expanded(is_open),
            };
            element.aria_label(entry.name.clone()).child(title)
        };
        Some(self.row(&row, (&entry.path, entry.kind), depth, fill, cx))
    }

    /// The icon and the name of a file can be dragged away.
    fn draggable(
        &self,
        row: &Name,
        title: Div,
        (path, kind): (&str, Kind),
        more: impl Fn(&Window, &Theme) -> Option<Div> + Clone + 'static,
    ) -> AnyElement {
        match &self.offers.drag {
            Some(source) if kind == Kind::File => {
                tree::drag(source, row, title, path, more).into_any_element()
            }
            _ => title.into_any_element(),
        }
    }

    fn found_row(
        &self,
        at: usize,
        found: &Found,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if let (Some(naming), Some(paseo_files::Edit::Rename { path, .. })) =
            (&self.naming, self.tree.edit())
            && *path == found.path
        {
            return naming.draw(0, window, cx).into_any_element();
        }
        let theme = cx.theme();
        let row = names::found(at);
        let icon = match found.kind {
            Kind::File => FileIcon::new(found.name(), tree::ICON).into_any_element(),
            Kind::Folder => Icon::Folder
                .draw(tree::ICON, sizing(window, cx))
                .text_color(theme.colors.foreground_muted)
                .into_any_element(),
        };
        let folder = found.folder().to_owned();
        let folder = move |window: &Window, theme: &Theme| {
            (!folder.is_empty()).then(|| folder_of(&folder, window, theme))
        };
        let title = tree::title(&row, found.name().to_owned(), icon, window, theme);
        let title = title.children(folder(window, theme));
        let title = self.draggable(&row, title, (&found.path, found.kind), folder);
        let label = format!("{} {}", found.name(), found.folder());
        let fill = |element: Stateful<Div>| {
            let element = element.aria_label(label.trim_end().to_owned());
            element.child(title)
        };
        self.row(&row, (&found.path, found.kind), 0, fill, cx)
    }

    fn bar(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let preferences = self.tree.preferences();
        let hover = theme.colors.surface_sidebar_hover;
        let (size, muted) = (theme.font_sizes.sm, theme.colors.foreground_muted);
        let label = preferences.sort.label();
        let sort = div()
            .named(names::SORT)
            .role(Role::Button)
            .aria_label(label)
            .h(px(24.))
            .px_1()
            .flex()
            .items_center()
            .gap_1()
            .rounded(radius::BASE)
            .hover(move |button| button.bg(hover))
            .active(move |button| button.bg(hover))
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(muted)
            .child(label)
            .child(Icon::ChevronDown.draw(icon::XS, sizing).text_color(muted));
        let sort = Control::new(names::SORT, sort, Ring::Around(radius::BASE)).on_click(Box::new(
            cx.listener(|files, _, window, cx| {
                files.tree.sort_next();
                files.follow(window, cx);
            }),
        ));
        let new = |name, label, icon, kind| {
            let press = cx.listener(move |files: &mut Self, _: &_, window: &mut Window, cx| {
                files.create(ROOT, kind, window, cx);
            });
            toolbar_button((name, label), icon, sizing, theme).on_click(Box::new(press))
        };
        let new = self.creates_here().then(|| {
            [
                new(names::NEW_FILE, "New file", Icon::FilePlus, Kind::File),
                new(
                    names::NEW_FOLDER,
                    "New folder",
                    Icon::FolderPlus,
                    Kind::Folder,
                ),
            ]
        });
        let (label, icon) = if preferences.shows_hidden {
            ("Hide hidden files", Icon::Eye)
        } else {
            ("Show hidden files", Icon::EyeOff)
        };
        let hidden = toolbar_button((names::HIDDEN, label), icon, sizing, theme)
            .highlighted(!preferences.shows_hidden, theme)
            .on_click(Box::new(cx.listener(|files, _, window, cx| {
                files.tree.toggle_hidden();
                files.follow(window, cx);
            })));
        let refresh = if self.tree.is_refreshing() {
            busy(names::REFRESH, Place::Narrow, sizing, theme).into_any_element()
        } else {
            let named = (names::REFRESH, "Refresh files");
            toolbar_button_in(Place::Narrow, named, Icon::RotateCw, sizing, theme)
                .on_click(Box::new(cx.listener(|files, _, window, cx| {
                    files.tree.refresh();
                    files.follow(window, cx);
                })))
                .into_any_element()
        };
        let buttons = controls()
            .children(new.into_iter().flatten())
            .child(hidden)
            .child(refresh);
        toolbar(names::HEADER, End::Icon, sizing, theme)
            .bg(theme.colors.surface_sidebar)
            .child(lead().child(sort))
            .child(buttons)
    }

    fn tree_heights(&self, window: &Window, cx: &App) -> Heights {
        let edit = self
            .rows
            .iter()
            .position(|row| matches!(row, Row::Edit { .. }));
        Heights {
            count: self.rows.len(),
            row: tree::height(window, cx.theme()),
            higher: edit.map(|at| (at, HIGHER)),
            end: px(16.),
        }
    }

    fn all(&mut self, is_compact: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let heights = self.tree_heights(window, cx);
        let view = self.tree_scroll.bounds().size.height;
        if view > px(0.)
            && let Some(at) = self.tree.take_goal(&self.rows)
        {
            scroll_to(&self.tree_scroll, heights.centered(at, view));
        }
        let content = if self.rows.is_empty() {
            let text = if self.tree.preferences().shows_hidden {
                "No files"
            } else {
                "No visible files"
            };
            let theme = cx.theme();
            page()
                .child(says(text, theme.font_sizes.base, window, theme))
                .into_any_element()
        } else {
            let scroll = self.tree_scroll.clone();
            let own = (window, &mut *cx);
            rows(
                names::TREE,
                &scroll,
                heights,
                !is_compact,
                own,
                |at, window, cx| self.tree_row(at, window, cx),
            )
        };
        let area = div().size_full();
        area.when(self.creates_here(), |area| {
            area.on_menu(cx.processor(|files, at, window, cx| {
                files.open_menu(&names::EMPTY_AREA, (ROOT, Kind::Folder), at, window, cx);
            }))
        })
        .child(content)
    }

    fn matches(&self, is_compact: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let small = theme.font_sizes.sm;
        let page = page().gap_3();
        match self.search.matches(self.tree.preferences()) {
            Matches::Found(found) => {
                let edit = match self.tree.edit() {
                    Some(paseo_files::Edit::Rename { path, .. }) => {
                        found.iter().position(|own| own.path == *path)
                    }
                    _ => None,
                };
                let heights = Heights {
                    count: found.len(),
                    row: tree::height(window, theme),
                    higher: edit.map(|at| (at, HIGHER)),
                    end: px(0.),
                };
                let (own, scroll) = ((window, cx), &self.found_scroll);
                rows(
                    names::FOUND,
                    scroll,
                    heights,
                    !is_compact,
                    own,
                    |at, window, cx| Some(self.found_row(at, found.get(at)?, window, cx)),
                )
            }
            Matches::Loading => {
                let ring = spinner(
                    names::LOADING,
                    SpinnerSize::Small,
                    theme.colors.foreground_muted,
                );
                page.child(ring)
                    .child(says("Searching files...", small, window, theme))
                    .into_any_element()
            }
            Matches::Empty => page
                .child(says("No matching files", small, window, theme))
                .into_any_element(),
            Matches::Failed(problem) => {
                let retry = retry(small, FontWeight::MEDIUM, window, theme)
                    .h(match sizing(window, cx) {
                        Sizing::Pointer => px(28.),
                        Sizing::Touch => px(32.),
                    })
                    .on_click(Box::new(cx.listener(|files, _, _, cx| {
                        if let Some(text) = files.search.again() {
                            cx.emit(FilesEvent::Search(text));
                        }
                        cx.notify();
                    })));
                let problem = says(problem.to_owned(), small, window, theme);
                page.child(problem.text_color(theme.colors.destructive))
                    .child(retry)
                    .into_any_element()
            }
        }
    }

    fn failed(&self, problem: &str, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let back = self.tree.can_go_back().then(|| {
            button(
                (names::BACK, "Back"),
                size,
                FontWeight::SEMIBOLD,
                window,
                theme,
            )
            .py_1()
            .on_click(Box::new(cx.listener(|files, _, window, cx| {
                files.tree.go_back();
                files.follow(window, cx);
            })))
        });
        let retry = retry(size, FontWeight::SEMIBOLD, window, theme)
            .py_1()
            .on_click(Box::new(cx.listener(|files, _, window, cx| {
                files.tree.retry();
                files.follow(window, cx);
            })));
        let problem = says(problem.to_owned(), size, window, theme);
        let buttons = div().flex().items_center().gap_2();
        page()
            .child(problem.text_color(theme.colors.destructive))
            .child(buttons.children(back).child(retry))
    }
}

fn creates(action: FileAction) -> bool {
    matches!(action, FileAction::NewFile | FileAction::NewFolder)
}

fn page() -> Div {
    div()
        .size_full()
        .p_4()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
}

fn says(
    text: impl Into<SharedString>,
    size: Pixels,
    window: &Window,
    theme: &Theme,
) -> Stateful<Div> {
    let text = text.into();
    div()
        .named(names::MESSAGE)
        .role(Role::Label)
        .aria_label(text.clone())
        .text_center()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(text)
}

fn retry(size: Pixels, weight: FontWeight, window: &Window, theme: &Theme) -> Control {
    button((names::RETRY, "Retry"), size, weight, window, theme)
}

fn button(
    (name, label): (Name, &'static str),
    size: Pixels,
    weight: FontWeight,
    window: &Window,
    theme: &Theme,
) -> Control {
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .px_3()
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .border_1()
        .border_color(theme.colors.border_accent)
        .text_size(size)
        .line_height(line_height(size, window))
        .font_weight(weight)
        .text_color(theme.colors.foreground_muted)
        .child(label);
    Control::new(name, button, Ring::Around(radius::FULL))
}

impl Render for Files {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        let pane = div().size_full().flex().flex_col();
        if let Some(problem) = self.tree.problem() {
            return pane.child(self.failed(problem, window, cx));
        }
        if self.tree.is_starting() {
            let theme = cx.theme();
            let ring = spinner(
                names::LOADING,
                SpinnerSize::Small,
                theme.colors.foreground_muted,
            );
            let size = theme.font_sizes.base;
            let text = says("Loading files...", size, window, theme);
            return pane.child(page().child(ring).child(text));
        }
        let content = if self.search.is_on() {
            self.matches(is_compact, window, cx)
        } else {
            self.all(is_compact, window, cx).into_any_element()
        };
        pane.child(self.bar(sizing(window, cx), window, cx))
            .child(
                div()
                    .flex_none()
                    .px(px(6.))
                    .pt_2()
                    .child(self.field.clone()),
            )
            .child(div().flex_1().min_h_0().w_full().child(content))
            .child(self.menu.clone())
    }
}

/// In which folder a file is that was found.
fn folder_of(folder: &str, window: &Window, theme: &Theme) -> Div {
    let size = theme.font_sizes.sm;
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_start()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(folder.to_owned())
}
