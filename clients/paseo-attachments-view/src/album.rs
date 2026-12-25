//! The pictures of all messages, read and ready to be drawn.

use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use gpui::Context;
use paseo_attachments::{Source, There};
use paseo_ui::content::Picture;

/// What a file has in it. `None` if it could not be loaded.
pub type Fetched = Pin<Box<dyn Future<Output = Option<Arc<[u8]>>>>>;

/// Gets a file from where it is.
pub type Fetch<Place> = Rc<dyn Fn(Place) -> Fetched>;

/// They are large. What is to see keeps its own, and the others are read again when needed.
const MOST: usize = 24;

pub struct Album {
    daemon: Fetch<There>,
    web: Fetch<String>,
    /// The one that was asked for last is at the end.
    pictures: Vec<(Key, Picture)>,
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
    pub fn new(daemon: Fetch<There>, web: Fetch<String>) -> Self {
        Self {
            daemon,
            web,
            pictures: Vec::new(),
        }
    }

    /// The picture as far as it is there. It comes later if it has to be read first, which this also
    /// tries again for one that failed.
    pub fn ask(&mut self, source: &Source, cx: &mut Context<Self>) -> Picture {
        let key = Key::of(source);
        let at = self.pictures.iter().position(|(own, _)| *own == key);
        let known = at.map(|at| self.pictures.remove(at).1);
        let known = known.filter(|picture| !matches!(picture, Picture::Unavailable));
        let picture = known.unwrap_or_else(|| {
            self.read(source.clone(), cx);
            Picture::Pending
        });
        if self.pictures.len() == MOST {
            self.pictures.remove(0);
        }
        self.pictures.push((key, picture.clone()));
        picture
    }

    /// What became of one that was asked for.
    pub fn get(&self, source: &Source) -> Option<&Picture> {
        let key = Key::of(source);
        let mut pictures = self.pictures.iter();
        let (_, picture) = pictures.find(|(own, _)| *own == key)?;
        Some(picture)
    }

    fn read(&self, source: Source, cx: &Context<Self>) {
        let fetched: Fetched = match &source {
            Source::Here(picture) => {
                let bytes = picture.bytes.clone();
                Box::pin(async move { Some(bytes) })
            }
            Source::Daemon(there) => (self.daemon)(there.clone()),
            Source::Web(address) => (self.web)(address.clone()),
        };
        let renderer = cx.svg_renderer();
        cx.spawn(async move |album, cx| {
            let picture = match fetched.await {
                Some(bytes) => {
                    let read = async move { Picture::read(bytes.to_vec(), &renderer) };
                    cx.background_executor().spawn(read).await
                }
                None => Picture::Unavailable,
            };
            // The app may be closing.
            let _ = album.update(cx, |album, cx| {
                let key = Key::of(&source);
                let mut pictures = album.pictures.iter_mut();
                if let Some((_, own)) = pictures.find(|(own, _)| *own == key) {
                    *own = picture;
                } else {
                    // Many others were asked for in the meantime, but somebody still waits.
                    album.pictures.push((key, picture));
                }
                cx.notify();
            });
        })
        .detach();
    }
}
