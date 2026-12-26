//! One file of the open workspace, as the daemon tells of it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, MouseButton, Subscription, Task, Window};
use paseo_attachments::written_out;
use paseo_client::files::open::{News, Shown, Trouble};
use paseo_client::files::{AboutFile, FileKind, FileRead, Read, ReadFile};
use paseo_content::links::Place;
use paseo_content::links::{
    Address, FileTarget, Lead, PicturePlace, Search, picture_place, shown_path,
};
use paseo_files::draft::{self, Contents, NotRead, NotWritten, Over, Write};
use paseo_files::{Content, Link, Reader};
use paseo_files_view::{Bytes, Disk, FileEvent, FileState, FileView, Location};
use paseo_ui::content::{Bitmap, Choices, Enlarged, Followed, Picture, Press};
use paseo_ui::leaving;

use crate::Fetched;
use crate::daemon::{Daemon, OpenFile};
use crate::download::download;
use crate::link_menu::PressedLink;
use crate::web::Web;

pub(crate) struct FilePane {
    daemon: Rc<dyn Daemon>,
    web: Rc<dyn Web>,
    view: Entity<FileView>,
    found: Found,
    /// `None` if nobody can tell where it is.
    file: Option<Rc<dyn OpenFile>>,
    about: Option<AboutFile>,
    /// What is in it, once somebody read it.
    bytes: Bytes,
    reading: Option<Task<()>>,
    /// Of the pictures in its text.
    pictures: Vec<Task<()>>,
    is_seen: bool,
    is_modified: bool,
    /// The daemon said last that there is no such file any more.
    is_gone: Rc<Cell<bool>>,
    _events: [Subscription; 2],
}

/// Where the editor reads and writes the text of the file.
struct FarFile {
    file: Rc<dyn OpenFile>,
    is_gone: Rc<Cell<bool>>,
}

fn version(modified_at: String, revision: Option<String>) -> draft::Version {
    draft::Version {
        modified_at,
        revision,
    }
}

impl Disk for FarFile {
    fn read(&self, cx: &mut App) -> Task<Result<Contents, NotRead>> {
        let (read, is_gone) = (self.file.read(cx), self.is_gone.clone());
        cx.spawn(async move |_| match read.await {
            Ok(FileRead { about, bytes }) => Ok(Contents {
                bytes,
                version: version(about.modified_at, about.revision),
            }),
            Err(_) if is_gone.get() => Err(NotRead::Missing),
            Err(why) => Err(NotRead::Failed(why)),
        })
    }

    /// The open file keeps track of its version by itself, as in Paseo.
    fn write(
        &self,
        Write { text, over }: Write,
        cx: &mut App,
    ) -> Task<Result<draft::Version, NotWritten>> {
        let written = self.file.write(&text, over == Over::Anything, cx);
        cx.spawn(async move |_| match written.await {
            Ok(new) => Ok(version(new.modified_at, new.revision)),
            Err(Trouble::Changed) => Err(NotWritten::Changed),
            Err(Trouble::Deleted) => Err(NotWritten::Deleted),
            Err(why @ (Trouble::Closed | Trouble::Failed(_))) => {
                Err(NotWritten::Failed(why.to_string()))
            }
        })
    }
}

/// What somebody wants with the links and pictures of its text.
pub(crate) enum FromFile {
    Open(FileTarget),
    /// The daemon has to look for it first.
    Find(Search),
    /// The same, but only to tell where the link leads.
    LookUp(Search),
    Enlarge(Arc<Bitmap>),
    /// A link led to something in the app itself.
    Show(Place),
    /// The user wants to choose what to do with a link.
    LinkMenu(PressedLink),
    /// It has changes that are not saved yet, or none any more.
    Modified,
}

impl EventEmitter<FromFile> for FilePane {}

/// Where the daemon found files, by the ends of their paths.
type Found = Rc<RefCell<HashMap<String, String>>>;

impl FilePane {
    /// `folder` is where the workspace is.
    pub(crate) fn new(
        path: &str,
        folder: &str,
        (daemon, web): (Rc<dyn Daemon>, Rc<dyn Web>),
        cx: &mut Context<Self>,
    ) -> Self {
        let location = Location {
            path: path.into(),
            workspace: Some(folder.into()),
        };
        let reader = match cfg!(target_os = "ios") {
            true => Reader::Phone,
            false => Reader::Computer,
        };
        let choices = Choices::of(cx);
        let found = Found::default();
        let known = {
            let (location, found) = (location.clone(), found.clone());
            move |link: &Followed, _: &App| known_place(&location, link, &found.borrow())
        };
        let file = ReadFile::named(path, Some(folder)).map(|file| {
            let pane = cx.weak_entity();
            let hear = move |news, cx: &mut App| {
                // Its tab may be closed by now.
                let _ = pane.update(cx, |pane, cx| pane.hear(news, cx));
            };
            daemon.open_file(file, Box::new(hear), cx)
        });
        let is_gone = Rc::new(Cell::new(false));
        let view = cx.new(|cx| {
            let view = FileView::new(location, choices, reader).known_places(Rc::new(known));
            let Some(file) = file.clone() else {
                return view;
            };
            let is_gone = is_gone.clone();
            view.editable(Rc::new(FarFile { file, is_gone }), cx)
        });
        Self {
            _events: [
                cx.subscribe(&view, Self::hear_view),
                cx.observe(&view, |pane, view, cx| {
                    let is_modified = view.read(cx).is_modified();
                    if pane.is_modified != is_modified {
                        pane.is_modified = is_modified;
                        cx.emit(FromFile::Modified);
                    }
                }),
            ],
            is_modified: false,
            is_gone,
            daemon,
            web,
            view,
            found,
            file,
            about: None,
            bytes: Bytes::Loading,
            reading: None,
            pictures: Vec::new(),
            is_seen: false,
        }
    }

    /// Whoever comes back to a file learns what changed meanwhile.
    pub(crate) fn follow(&mut self, is_connected: bool, is_seen: bool, cx: &mut Context<Self>) {
        let link = match is_connected {
            true => Link::Online,
            false => Link::Offline,
        };
        self.view.update(cx, |view, cx| view.tell_link(link, cx));
        if self.is_seen != is_seen {
            self.is_seen = is_seen;
            if let Some(file) = &self.file {
                file.look(is_seen);
            }
        }
    }

    pub(crate) fn view(&self) -> Entity<FileView> {
        self.view.clone()
    }

    pub(crate) fn set_vim_keys(&self, is_on: bool, cx: &mut Context<Self>) {
        self.view
            .update(cx, |view, cx| view.set_vim_keys(is_on, cx));
    }

    pub(crate) fn is_modified(&self, cx: &App) -> bool {
        self.view.read(cx).is_modified()
    }

    /// Nothing is saved while the user is asked whether to give up the changes.
    pub(crate) fn hold(&self, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| view.hold(cx));
    }

    pub(crate) fn let_go(&self, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| view.let_go(cx));
    }

    /// Its tab has to close after this.
    pub(crate) fn discard(&self, cx: &mut Context<Self>) {
        self.view.update(cx, |view, _| view.discard());
    }

    pub(crate) fn show_line(&self, line: u64, cx: &mut Context<Self>) {
        let line = usize::try_from(line).unwrap_or(usize::MAX);
        self.view.update(cx, |view, cx| view.show_line(line, cx));
    }

    fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        let state = match news {
            News::Shown(Shown::Ready(about)) => {
                self.is_gone.set(false);
                self.about = Some(about);
                if !matches!(self.bytes, Bytes::Read(_)) {
                    self.read(cx);
                }
                self.show(cx);
                return;
            }
            News::Changed => {
                self.is_gone.set(false);
                self.view
                    .update(cx, |view, cx| view.tell_news(draft::News::Rewritten, cx));
                self.read(cx);
                return;
            }
            // What there was to see of it stays.
            News::Deleted => {
                self.is_gone.set(true);
                self.view
                    .update(cx, |view, cx| view.tell_news(draft::News::Deleted, cx));
                return;
            }
            News::Shown(Shown::Loading) => FileState::Loading,
            News::Shown(Shown::Missing) => FileState::Missing,
            News::Shown(Shown::Failed(why)) => FileState::Failed(why),
        };
        self.about = None;
        self.bytes = Bytes::Loading;
        self.reading = None;
        self.view.update(cx, |view, cx| view.tell(state, cx));
    }

    /// Gets what is in the file, unless there is no way to show it.
    fn read(&mut self, cx: &mut Context<Self>) {
        let Some((file, about)) = self.file.as_ref().zip(self.about.as_ref()) else {
            return;
        };
        let view = self.view.read(cx);
        if !view.needs_bytes(content(about.kind), about.size) {
            return;
        }
        let read = file.read(cx);
        self.reading = Some(cx.spawn(async move |pane, cx| {
            let read = read.await;
            let _ = pane.update(cx, |pane, cx| pane.has_read(read, cx));
        }));
    }

    fn has_read(&mut self, read: Result<FileRead, String>, cx: &mut Context<Self>) {
        match read {
            Ok(FileRead { about, bytes }) => {
                self.about = Some(about);
                self.bytes = Bytes::Read(bytes);
            }
            Err(_) if matches!(self.bytes, Bytes::Read(_)) => {}
            Err(why) => self.bytes = Bytes::Failed(why),
        }
        self.show(cx);
    }

    fn show(&self, cx: &mut Context<Self>) {
        if let Some(about) = &self.about {
            let state = FileState::Found {
                content: content(about.kind),
                size: about.size,
                bytes: self.bytes.clone(),
            };
            self.view.update(cx, |view, cx| view.tell(state, cx));
        }
    }

    fn hear_view(&mut self, _: Entity<FileView>, event: &FileEvent, cx: &mut Context<Self>) {
        match event {
            FileEvent::Retry => {
                if self.about.is_some() {
                    self.bytes = Bytes::Loading;
                    self.read(cx);
                    self.show(cx);
                } else if let Some(file) = &self.file {
                    file.retry();
                }
            }
            FileEvent::Followed(link, press) => self.go(link, *press, cx),
            FileEvent::Wanted(source) => self.get_picture(source, cx),
            FileEvent::Download => {
                let location = self.view.read(cx).location();
                let folder = location.workspace.as_deref();
                if let Some(file) = ReadFile::named(&location.path, folder) {
                    download(file, &*self.daemon, cx);
                }
            }
            FileEvent::Hovered(link) => {
                if let Lead::LookFor(search) = lead(self.view.read(cx).location(), link)
                    && !self.found.borrow().contains_key(&search.ending)
                {
                    cx.emit(FromFile::LookUp(search));
                }
            }
            FileEvent::Enlarged(Enlarged(picture)) => {
                cx.emit(FromFile::Enlarge(picture.clone()));
            }
        }
    }

    fn go(&self, link: &Followed, press: Press, cx: &mut Context<Self>) {
        let is_plain = |button| matches!(button, MouseButton::Left | MouseButton::Middle);
        let lead = lead(self.view.read(cx).location(), link);
        match press {
            Press::Click { button, .. } if is_plain(button) => {}
            Press::Click { .. } => return,
            Press::Menu(at) => {
                let url = link.url.clone();
                let link = PressedLink { lead, url, at };
                return cx.emit(FromFile::LinkMenu(link));
            }
        }
        match lead {
            Lead::File(file) => cx.emit(FromFile::Open(file)),
            Lead::LookFor(search) => cx.emit(FromFile::Find(search)),
            Lead::Outside => {
                if let Some(place) = leaving::open(&link.url, cx) {
                    cx.emit(FromFile::Show(place));
                }
            }
            Lead::Nowhere => {}
        }
    }

    /// The daemon has found what a [`FromFile::LookUp`] asked for, at this path of the workspace.
    pub(crate) fn found_file(&self, search: &Search, path: String, cx: &mut Context<Self>) {
        let mut found = self.found.borrow_mut();
        found.insert(search.ending.clone(), path);
        cx.notify();
    }

    fn get_picture(&mut self, source: &str, cx: &mut Context<Self>) {
        let location = self.view.read(cx).location();
        let folder = location.workspace.as_deref();
        let bytes: Fetched = match picture_place(source, Some(&location.path), folder) {
            Some(PicturePlace::File { folder, path }) => {
                let read = self.daemon.read_file(ReadFile::new(folder, path));
                Box::pin(async move {
                    match read.await {
                        Ok(Read::File(file)) => Some(file.bytes.to_vec().into()),
                        Ok(Read::Same(_)) | Err(_) => None,
                    }
                })
            }
            Some(PicturePlace::Address(address)) => match written_out(&address) {
                Some(bytes) => Box::pin(async move { Some(bytes.into()) }),
                None if matches!(Address::of(&address), Address::Web(_)) => self.web.load(&address),
                None => Box::pin(async { None }),
            },
            None => Box::pin(async { None }),
        };
        let (renderer, source) = (cx.svg_renderer(), source.to_owned());
        self.pictures.push(cx.spawn(async move |pane, cx| {
            let picture = match bytes.await {
                Some(bytes) => {
                    let reading = async move { Picture::read(bytes.to_vec(), &renderer) };
                    cx.background_executor().spawn(reading).await
                }
                None => Picture::Unavailable,
            };
            let _ = pane.update(cx, |pane, cx| {
                pane.view
                    .update(cx, |view, cx| view.set_picture(&source, picture, cx));
            });
        }));
    }
}

fn lead(location: &Location, link: &Followed) -> Lead {
    let folder = location.path.rfind('/').map(|end| &location.path[..end]);
    let workspace = location.workspace.as_deref();
    Lead::of(&link.url, link.origin(), workspace, folder)
}

/// Where a link leads, as far as anybody knows.
fn known_place(
    location: &Location,
    link: &Followed,
    found: &HashMap<String, String>,
) -> Option<String> {
    let workspace = location.workspace.as_deref();
    let file = match lead(location, link) {
        Lead::File(file) => file,
        Lead::LookFor(search) => search.found(workspace?, found.get(&search.ending)?),
        Lead::Nowhere | Lead::Outside => return None,
    };
    Some(shown_path(&file, workspace))
}

fn content(kind: FileKind) -> Content {
    match kind {
        FileKind::Text => Content::Text,
        FileKind::Image => Content::Image,
        FileKind::Binary => Content::Binary,
    }
}

impl Render for FilePane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.view.clone()
    }
}
