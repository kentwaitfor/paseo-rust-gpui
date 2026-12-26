//! Stands in for a daemon and for the app that asks it. Also used for the pictures.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{Context, Entity, Subscription, Window};
use paseo_files::{Answer, Change, Entry, Folders, Found, Link, Preferences, Request, parent};
use paseo_files_view::{Files, FilesEvent};
use paseo_ui::file_menu::Offers;
use paseo_ui::shell::FocusNext;

pub struct Daemon {
    pub files: Entity<Files>,
    /// What is in the folders, by their paths.
    pub disk: HashMap<String, Vec<Entry>>,
    folders: Folders,
    pub found: Vec<Found>,
    /// It answers nothing while this is set.
    pub is_slow: bool,
    waiting: Vec<(Request, String)>,
    pub fails: Option<String>,
    /// Why it changes nothing.
    #[allow(dead_code, reason = "the pictures use the rest")]
    pub refuses: Option<String>,
    /// What it did not answer by itself.
    pub heard: Vec<FilesEvent>,
    _subscription: Subscription,
}

impl Daemon {
    pub fn new(
        disk: HashMap<String, Vec<Entry>>,
        offers: Offers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let files = cx.new(|cx| Files::new([], Preferences::default(), offers, window, cx));
        Self {
            _subscription: cx.subscribe_in(&files, window, Self::hear),
            files,
            disk,
            folders: Folders::default(),
            found: vec![],
            is_slow: false,
            waiting: vec![],
            fails: None,
            refuses: None,
            heard: vec![],
        }
    }

    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let connect = |files: &mut Files, cx: &mut Context<Files>| {
            files.tell_link(Link::Online, window, cx);
        };
        self.files.update(cx, connect);
    }

    fn tell(&self, window: &mut Window, cx: &mut Context<Self>) {
        let folders = self.folders.clone();
        self.files
            .update(cx, |files, cx| files.tell(folders, window, cx));
    }

    fn hear(
        &mut self,
        files: &Entity<Files>,
        event: &FilesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FilesEvent::List { request, folder } => {
                self.folders.loading = Some(folder.clone());
                self.folders.problem = None;
                self.tell(window, cx);
                self.waiting.push((*request, folder.clone()));
                if !self.is_slow {
                    self.answer(window, cx);
                }
            }
            FilesEvent::ForgetAllBut(kept) => {
                self.folders.known.retain(|path, _| kept.contains(path));
                self.folders.loading = None;
                self.tell(window, cx);
                for (request, _) in std::mem::take(&mut self.waiting) {
                    files.update(cx, |files, cx| {
                        files.listed(request, &Answer::Outdated, window, cx);
                    });
                }
            }
            FilesEvent::Change(change) if self.refuses.is_some() => {
                let problem = self.refuses.clone();
                files.update(cx, |files, cx| {
                    files.changed(change, Err(problem), window, cx);
                });
                self.heard.push(event.clone());
            }
            FilesEvent::Change(change) => {
                let place = self.make(change);
                let folder = parent(&place).to_owned();
                let listing = self.disk[&folder].clone().into();
                self.folders.known.insert(folder, listing);
                self.tell(window, cx);
                files.update(cx, |files, cx| {
                    files.changed(change, Ok(&place), window, cx);
                });
                self.heard.push(event.clone());
            }
            FilesEvent::Search(text) => {
                let found = self.found.clone();
                if !self.is_slow {
                    files.update(cx, |files, cx| files.found(text, Ok(found), cx));
                }
                self.heard.push(event.clone());
            }
            _ => self.heard.push(event.clone()),
        }
    }

    /// Answers all that it was asked.
    pub fn answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (request, folder) in std::mem::take(&mut self.waiting) {
            self.folders.loading = None;
            let answer = match self.fails.clone() {
                Some(problem) => {
                    self.folders.problem = Some(problem);
                    Answer::Failed
                }
                None => {
                    let listing: paseo_files::Listing =
                        self.disk.get(&folder).cloned().unwrap_or_default().into();
                    self.folders.known.insert(folder, listing.clone());
                    Answer::Listed(listing)
                }
            };
            self.tell(window, cx);
            self.files.update(cx, |files, cx| {
                files.listed(request, &answer, window, cx);
            });
        }
    }

    /// Where the thing is afterwards.
    fn make(&mut self, change: &Change) -> String {
        let entry = |path: &str, kind| Entry {
            name: path.rsplit('/').next().unwrap_or(path).into(),
            path: path.into(),
            kind,
            size: 0,
            modified: 0,
        };
        let within = |folder: &str, name: &str| match folder {
            "." => name.to_owned(),
            folder => format!("{folder}/{name}"),
        };
        match change {
            Change::Create { folder, name, kind } => {
                let place = within(folder, name);
                let own = self.disk.entry(folder.clone()).or_default();
                own.push(entry(&place, *kind));
                place
            }
            Change::Rename { path, name, .. } => {
                let folder = parent(path);
                let place = within(folder, name);
                for own in self.disk.get_mut(folder).expect("its folder") {
                    if own.path == *path {
                        *own = entry(&place, own.kind);
                    }
                }
                place
            }
            Change::Duplicate(path) => {
                let place = format!("{path} copy");
                let own = self.disk.get_mut(parent(path)).expect("its folder");
                let kind = own.iter().find(|own| own.path == *path).expect("it").kind;
                own.push(entry(&place, kind));
                place
            }
            Change::Delete(path) => {
                let own = self.disk.get_mut(parent(path)).expect("its folder");
                own.retain(|own| own.path != *path);
                path.clone()
            }
        }
    }
}

impl Render for Daemon {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // As the window of the app does.
        gpui::div()
            .size_full()
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .child(self.files.clone())
    }
}
