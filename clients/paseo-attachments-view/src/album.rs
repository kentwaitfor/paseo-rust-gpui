//! The pictures of all messages, read and ready to be drawn.

use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use gpui::Context;
use paseo_attachments::{Source, There};
use paseo_client::chat::Time;
use paseo_client::files::Read;
use paseo_ui::content::Picture;

/// What an address of the web has in it. `None` if it could not be loaded.
pub type Fetched = Pin<Box<dyn Future<Output = Option<Arc<[u8]>>>>>;

/// Gets a picture from the web.
pub type Fetch = Rc<dyn Fn(String) -> Fetched>;

/// What the daemon says about a file. `None` if it could not be read.
pub type Answered = Pin<Box<dyn Future<Output = Option<Read>>>>;

/// Reads a file of the daemon, unless it still is the revision that is known.
pub type Ask = Rc<dyn Fn(There, Option<String>) -> Answered>;

/// They are large. What is to see keeps its own, and the others are read again when needed.
const MOST: usize = 24;

pub struct Album {
    daemon: Ask,
    web: Fetch,
    /// The one that was asked for last is at the end.
    entries: Vec<Entry>,
}

struct Entry {
    key: Key,
    /// See [`Album::ask`].
    since: Option<Time>,
    picture: Picture,
    /// The daemon's name for what was in the file.
    revision: Option<String>,
}

/// Tells a picture from all others.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Here(String),
    Daemon(There),
    Web(String),
}

impl Key {
    pub(crate) fn of(source: &Source) -> Self {
        match source {
            Source::Here(picture) => Self::Here(picture.id.clone()),
            Source::Daemon(there) => Self::Daemon(there.clone()),
            Source::Web(address) => Self::Web(address.clone()),
        }
    }
}

impl Album {
    pub fn new(daemon: Ask, web: Fetch) -> Self {
        Self {
            daemon,
            web,
            entries: Vec::new(),
        }
    }

    /// The picture as far as it is there. It comes later if it has to be read first, which this also
    /// tries again for one that failed.
    ///
    /// Agents write new pictures over old ones. `since` is when the message was written that shows a file of the
    /// daemon. A later message than those that asked for the file before gets what is in it now.
    pub fn ask(&mut self, source: &Source, since: Option<Time>, cx: &mut Context<Self>) -> Picture {
        let key = Key::of(source);
        let since = since.filter(|_| matches!(source, Source::Daemon(_)));
        let known = self.find(&key, since).map(|at| self.entries.remove(at));
        let known = known.filter(|own| !matches!(own.picture, Picture::Unavailable));
        let entry = known.unwrap_or_else(|| {
            self.read(source.clone(), since, cx);
            Entry {
                key,
                since,
                picture: Picture::Pending,
                revision: None,
            }
        });
        let picture = entry.picture.clone();
        self.keep(entry);
        picture
    }

    /// Another daemon may have other files at the same paths.
    pub fn forget_files(&mut self) {
        self.entries
            .retain(|entry| !matches!(entry.key, Key::Daemon(_)));
    }

    /// What became of one that was asked for.
    pub fn get(&self, source: &Source, since: Option<Time>) -> Option<&Picture> {
        let since = since.filter(|_| matches!(source, Source::Daemon(_)));
        let at = self.find(&Key::of(source), since)?;
        Some(&self.entries[at].picture)
    }

    /// The one for a message of this time, or else the newest if that is not older than the message.
    fn find(&self, key: &Key, since: Option<Time>) -> Option<usize> {
        let own = self.entries.iter().enumerate();
        let own = own.filter(|(_, entry)| entry.key == *key);
        let mut same = own.clone().filter(|(_, entry)| entry.since == since);
        let newest = || {
            own.max_by_key(|(_, entry)| entry.since)
                .filter(|(_, entry)| entry.since >= since)
        };
        same.next().or_else(newest).map(|(at, _)| at)
    }

    fn keep(&mut self, entry: Entry) {
        if self.entries.len() == MOST {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }

    fn read(&self, source: Source, since: Option<Time>, cx: &Context<Self>) {
        let key = Key::of(&source);
        let of_daemon = |there: &There| {
            // One that was not changed is not sent again.
            let own = self.entries.iter().filter(|entry| entry.key == key);
            let own = own.filter(|entry| matches!(entry.picture, Picture::Ready(_)));
            let old = own.max_by_key(|entry| entry.since);
            let old = old.and_then(|old| Some((old.picture.clone(), old.revision.clone()?)));
            let told = (self.daemon)(there.clone(), old.as_ref().map(|(_, name)| name.clone()));
            (told, old)
        };
        let fetched: Pin<Box<dyn Future<Output = Option<New>>>> = match &source {
            Source::Here(picture) => {
                let bytes = picture.bytes.clone();
                Box::pin(async move { Some(New::Bytes(bytes, None)) })
            }
            Source::Daemon(there) => {
                let (told, old) = of_daemon(there);
                Box::pin(async move {
                    match told.await? {
                        Read::File(file) => Some(New::Bytes(file.bytes, file.about.revision)),
                        Read::Same(_) => {
                            old.map(|(picture, revision)| New::Same(picture, revision))
                        }
                    }
                })
            }
            Source::Web(address) => {
                let fetched = (self.web)(address.clone());
                Box::pin(async move { Some(New::Bytes(fetched.await?, None)) })
            }
        };
        let renderer = cx.svg_renderer();
        cx.spawn(async move |album, cx| {
            let (picture, revision) = match fetched.await {
                Some(New::Bytes(bytes, revision)) => {
                    let read = async move { Picture::read(bytes.to_vec(), &renderer) };
                    (cx.background_executor().spawn(read).await, revision)
                }
                Some(New::Same(picture, revision)) => (picture, Some(revision)),
                None => (Picture::Unavailable, None),
            };
            // The app may be closing.
            let _ = album.update(cx, |album, cx| {
                let entry = Entry {
                    key,
                    since,
                    picture,
                    revision,
                };
                let mut entries = album.entries.iter_mut();
                let own = entries.find(|own| own.key == entry.key && own.since == since);
                if let Some(own) = own {
                    *own = entry;
                } else {
                    // Many others were asked for in the meantime, but somebody still waits.
                    album.entries.push(entry);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// What came for a picture.
enum New {
    Bytes(Arc<[u8]>, Option<String>),
    /// It is the one that was there before.
    Same(Picture, String),
}
