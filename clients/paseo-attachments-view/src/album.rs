//! The pictures of all messages, read and ready to be drawn.

use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use gpui::Context;
use paseo_attachments::{Source, There};
use paseo_ui::content::Picture;

/// What a file has in it. `None` if the daemon could not send it.
pub type Fetched = Pin<Box<dyn Future<Output = Option<Arc<[u8]>>>>>;

/// Gets a file from the daemon.
pub type Fetch = Rc<dyn Fn(There) -> Fetched>;

/// They are large. What is to see keeps its own, and the others are read again when needed.
const MOST: usize = 24;

pub struct Album {
    fetch: Fetch,
    /// The one that was asked for last is at the end.
    pictures: Vec<(Key, Picture)>,
}

/// Tells a picture from all others.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Here(String),
    Daemon(There),
}

impl Key {
    pub(crate) fn of(source: &Source) -> Self {
        match source {
            Source::Here(picture) => Self::Here(picture.id.clone()),
            Source::Daemon(there) => Self::Daemon(there.clone()),
        }
    }
}

impl Album {
    pub fn new(fetch: Fetch) -> Self {
        Self {
            fetch,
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
        let fetched = match &source {
            Source::Here(_) => None,
            Source::Daemon(there) => Some((self.fetch)(there.clone())),
        };
        let renderer = cx.svg_renderer();
        cx.spawn(async move |album, cx| {
            let bytes = match (&source, fetched) {
                (Source::Here(picture), _) => Some(picture.bytes.clone()),
                (Source::Daemon(_), Some(fetched)) => fetched.await,
                (Source::Daemon(_), None) => None,
            };
            let picture = match bytes {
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
