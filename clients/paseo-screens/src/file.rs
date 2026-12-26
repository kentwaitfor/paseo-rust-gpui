//! One file of the open workspace, as the daemon tells of it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, MouseButton, Subscription, Task, Window};
use paseo_client::files::open::{News, Shown};
use paseo_client::files::{AboutFile, FileKind, FileRead, Read, ReadFile};
use paseo_content::links::{self, Address, Link as Mention, Mentioned, PicturePlace, mentioned};
use paseo_files::{Content, Link, Reader};
use paseo_files_view::{Bytes, FileEvent, FileState, FileView, Location};
use paseo_ui::content::{Choices, Followed, Picture, Press};
use paseo_workspaces::FileSpot;

use crate::daemon::{Daemon, OpenFile};
use crate::download::download;

pub(crate) struct FilePane {
    daemon: Rc<dyn Daemon>,
    view: Entity<FileView>,
    /// `None` if nobody can tell where it is.
    file: Option<Rc<dyn OpenFile>>,
    about: Option<AboutFile>,
    /// What is in it, once somebody read it.
    bytes: Bytes,
    reading: Option<Task<()>>,
    /// Of the pictures in its text.
    pictures: Vec<Task<()>>,
    is_seen: bool,
    _events: Subscription,
}

/// The user wants to see another file, which a link leads to.
pub(crate) struct Open(pub(crate) FileSpot);

impl EventEmitter<Open> for FilePane {}

impl FilePane {
    /// `folder` is where the workspace is.
    pub(crate) fn new(
        path: &str,
        folder: &str,
        daemon: Rc<dyn Daemon>,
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
        let view = cx.new(|_| FileView::new(location, choices, reader));
        let file = ReadFile::named(path, Some(folder)).map(|file| {
            let pane = cx.weak_entity();
            let hear = move |news, cx: &mut App| {
                // Its tab may be closed by now.
                let _ = pane.update(cx, |pane, cx| pane.hear(news, cx));
            };
            daemon.open_file(file, Box::new(hear), cx)
        });
        Self {
            _events: cx.subscribe(&view, Self::hear_view),
            daemon,
            view,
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

    pub(crate) fn show_line(&self, line: u64, cx: &mut Context<Self>) {
        let line = usize::try_from(line).unwrap_or(usize::MAX);
        self.view.update(cx, |view, cx| view.show_line(line, cx));
    }

    fn hear(&mut self, news: News, cx: &mut Context<Self>) {
        let state = match news {
            News::Shown(Shown::Ready(about)) => {
                self.about = Some(about);
                if !matches!(self.bytes, Bytes::Read(_)) {
                    self.read(cx);
                }
                self.show(cx);
                return;
            }
            News::Changed => {
                self.read(cx);
                return;
            }
            // What there was to see of it stays.
            News::Deleted => return,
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
            // It is still to come.
            FileEvent::Enlarged(_) => {}
        }
    }

    /// The menu of a link is still to come, and so is the search for a file by its bare name.
    fn go(&self, link: &Followed, press: Press, cx: &mut Context<Self>) {
        let is_plain = |button| matches!(button, MouseButton::Left | MouseButton::Middle);
        if !matches!(press, Press::Click { button, .. } if is_plain(button)) {
            return;
        }
        let location = self.view.read(cx).location().clone();
        let folder = location.path.rfind('/').map(|end| &location.path[..end]);
        let context = links::Context {
            workspace: location.workspace.as_deref(),
            folder,
            is_written_link: !link.is_found && !link.is_code,
            is_address: !link.is_code,
        };
        let target = match links::classify(&link.url, context) {
            Some(Mention::File(target) | Mention::MaybeFile(target)) => target,
            Some(Mention::External) => {
                if let Address::Web(url) | Address::Program { url, .. } = Address::of(&link.url) {
                    cx.open_url(&url);
                }
                return;
            }
            None => return,
        };
        let lines = target.lines;
        if let Some(Mentioned::File(path)) = mentioned(&target.path, location.workspace.as_deref())
            && let Some(file) = FileSpot::new(&path, lines.start, lines.end)
        {
            cx.emit(Open(file));
        }
    }

    /// Those from the web are still to come. Until then, the text shows what they are of.
    fn get_picture(&mut self, source: &str, cx: &mut Context<Self>) {
        let location = self.view.read(cx).location();
        let folder = location.workspace.as_deref();
        let place = links::picture_place(source, Some(&location.path), folder);
        let Some(PicturePlace::File { folder, path }) = place else {
            self.view.update(cx, |view, cx| {
                view.set_picture(source, Picture::Unavailable, cx);
            });
            return;
        };
        let bytes = self.daemon.read_file(ReadFile::new(folder, path));
        let (renderer, source) = (cx.svg_renderer(), source.to_owned());
        self.pictures.push(cx.spawn(async move |pane, cx| {
            let picture = match bytes.await {
                Ok(Read::File(file)) => {
                    let reading = async move { Picture::read(file.bytes.to_vec(), &renderer) };
                    cx.background_executor().spawn(reading).await
                }
                Ok(Read::Same(_)) | Err(_) => Picture::Unavailable,
            };
            let _ = pane.update(cx, |pane, cx| {
                pane.view
                    .update(cx, |view, cx| view.set_picture(&source, picture, cx));
            });
        }));
    }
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
