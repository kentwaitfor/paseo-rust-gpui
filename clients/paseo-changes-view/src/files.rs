//! The tree of changed files.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, Pixels, Point, ScrollHandle, Subscription,
    UniformListScrollHandle, Window, uniform_list,
};
use paseo_changes::{Row, Tree};
use paseo_content::diff::{Change, File};
use paseo_ui::control::{Control, Ring};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::file_menu::{FileAction, Kind, Offers, file_menu};
use paseo_ui::menu::{AsksForMenu, Menu, MenuEvent};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::tree;

use crate::counts::{change_icon, counts};
use crate::names;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesEvent {
    Chosen(String),
    /// Folders were opened or closed.
    Folded,
    Wanted(FileAction, String),
}

pub struct Files {
    files: Vec<Arc<File>>,
    tree: Tree,
    closed: HashSet<String>,
    rows: Vec<Row>,
    /// The path of a file or a folder.
    selected: Option<String>,
    offers: Offers,
    menu: Entity<Menu<FileAction>>,
    scroll: UniformListScrollHandle,
    _menu: Subscription,
}

impl EventEmitter<FilesEvent> for Files {}

impl Files {
    pub fn new(offers: Offers, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| file_menu(names::TREE, cx));
        Self {
            files: vec![],
            tree: Tree::default(),
            closed: HashSet::new(),
            rows: vec![],
            selected: None,
            offers,
            _menu: cx.subscribe(&menu, Self::act),
            menu,
            scroll: UniformListScrollHandle::new(),
        }
    }

    pub fn set_files(&mut self, files: Vec<Arc<File>>, cx: &mut Context<Self>) {
        if self.files != files {
            self.tree = Tree::new(files.iter().map(|file| &**file));
            self.files = files;
            self.arrange(cx);
        }
    }

    pub fn set_offers(&mut self, offers: Offers) {
        self.offers = offers;
    }

    pub fn set_closed(&mut self, closed: HashSet<String>, cx: &mut Context<Self>) {
        if self.closed != closed {
            self.closed = closed;
            self.arrange(cx);
        }
    }

    pub fn scroll(&self) -> ScrollHandle {
        self.scroll.0.borrow().base_handle.clone()
    }

    pub fn closed(&self) -> &HashSet<String> {
        &self.closed
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        self.rows = self.tree.rows(&self.closed);
        cx.notify();
    }

    fn select(&mut self, path: &str, cx: &mut Context<Self>) {
        self.selected = Some(path.to_owned());
        cx.notify();
    }

    fn toggle(&mut self, folder: &str, cx: &mut Context<Self>) {
        if !self.closed.remove(folder) {
            self.closed.insert(folder.to_owned());
        }
        self.arrange(cx);
        cx.emit(FilesEvent::Folded);
    }

    /// Closes a folder and all in it.
    fn collapse(&mut self, folder: &str, cx: &mut Context<Self>) {
        let below = format!("{folder}/");
        let folders = self.tree.folders().into_iter();
        self.closed
            .extend(folders.filter(|path| path == folder || path.starts_with(&below)));
        self.arrange(cx);
        cx.emit(FilesEvent::Folded);
    }

    fn act(
        &mut self,
        _: Entity<Menu<FileAction>>,
        event: &MenuEvent<FileAction>,
        cx: &mut Context<Self>,
    ) {
        // The right click also selected what it is about.
        if let MenuEvent::Chosen(action) = event
            && let Some(path) = self.selected.clone()
        {
            match action {
                FileAction::Collapse => self.collapse(&path, cx),
                action => cx.emit(FilesEvent::Wanted(*action, path)),
            }
        }
    }

    fn open_menu(
        &mut self,
        (row, path, kind): (&Name, &str, Kind),
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select(path, cx);
        let mut offers = self.offers.clone();
        if kind == Kind::Folder && !self.closed.contains(path) {
            offers.actions.push(FileAction::Collapse);
        }
        offers.open(&self.menu, (row, kind), at, window, cx);
    }

    fn row(&self, at: usize, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let (row, path, kind, depth) = match self.rows.get(at)? {
            Row::Folder { path, depth, .. } => (names::folder(path), path, Kind::Folder, *depth),
            Row::File { index, depth } => {
                let file = self.files.get(*index)?;
                (names::file(*index), &file.path, kind(file), *depth)
            }
        };
        let is_selected = self.selected.as_ref() == Some(path);
        let element = tree::row(&row, depth, is_selected, theme);
        let part = |name| Name::of(row.as_str(), name);
        let element = match self.rows.get(at)? {
            Row::Folder {
                name,
                additions,
                deletions,
                ..
            } => {
                let is_open = !self.closed.contains(path);
                let arrow = tree::chevron(is_open, sizing, theme);
                element
                    .aria_expanded(is_open)
                    .child(tree::title(&row, name.clone(), arrow, window, theme))
                    .child(counts(
                        part("stat"),
                        (*additions, *deletions),
                        window,
                        theme,
                    ))
            }
            Row::File { index, .. } => {
                let file = self.files.get(*index)?;
                let name = path.rsplit('/').next().unwrap_or(path).to_owned();
                let icon = FileIcon::new(&name, tree::ICON);
                // Between the name and the numbers.
                let title = tree::title(&row, name, icon, window, theme).pr_2();
                let source = self.offers.drag.as_ref();
                let title = match source.filter(|_| kind == Kind::File) {
                    Some(source) => {
                        tree::drag(source, &row, title, path, |_, _| None).into_any_element()
                    }
                    None => title.into_any_element(),
                };
                element
                    .child(title)
                    .child(counts(
                        part("stat"),
                        (file.additions, file.deletions),
                        window,
                        theme,
                    ))
                    .child(gpui::div().flex_none().pl_2().child(change_icon(
                        file.change,
                        sizing,
                        theme,
                    )))
            }
        };
        let menu = {
            let (row, path) = (row.clone(), path.clone());
            cx.processor(move |files, at, window, cx| {
                files.open_menu((&row, &path, kind), at, window, cx);
            })
        };
        let element = element.on_menu(menu);
        // Paseo has a tooltip with the path there, but it never comes.
        let control = Control::new(tree::pressed(&row), element, Ring::Missing);
        let path = path.clone();
        let press = cx.listener(move |files, _, _, cx| {
            files.select(&path, cx);
            if kind == Kind::Folder {
                files.toggle(&path, cx);
            } else {
                cx.emit(FilesEvent::Chosen(path.clone()));
            }
        });
        Some(control.on_click(Box::new(press)).into_any_element())
    }
}

pub fn kind(file: &File) -> Kind {
    if file.change == Change::Deleted {
        Kind::DeletedFile
    } else {
        Kind::File
    }
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = cx.processor(|files, range: std::ops::Range<usize>, window, cx| {
            range
                .filter_map(|at| files.row(at, window, cx))
                .collect::<Vec<_>>()
        });
        let list = uniform_list("rows", self.rows.len(), rows)
            .track_scroll(&self.scroll)
            .size_full()
            .pb(tree::END);
        gpui::div()
            .named(names::TREE)
            .size_full()
            .child(list)
            .child(self.menu.clone())
    }
}
