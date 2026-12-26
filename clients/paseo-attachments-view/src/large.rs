//! A picture that somebody wants to see larger.

use std::sync::Arc;

use gpui::{App, Entity};
use paseo_attachments::Source;
use paseo_ui::content::{Bitmap, Picture};

use crate::album::Album;

/// It may not be there yet, and maybe it never comes.
#[derive(Debug, Clone)]
pub struct Large {
    pub picture: Picture,
    /// Where it comes from, if it was not there when somebody asked for it.
    from: Option<(Entity<Album>, Source)>,
}

impl Large {
    /// Reads it again if that failed before.
    pub(crate) fn of(source: &Source, album: &Entity<Album>, cx: &mut App) -> Self {
        Self {
            picture: album.update(cx, |album, cx| album.ask(source, None, cx)),
            from: Some((album.clone(), source.clone())),
        }
    }

    /// What tells when there is something new, while the picture is not there.
    pub fn album(&self) -> Option<&Entity<Album>> {
        let (album, _) = self.from.as_ref()?;
        matches!(self.picture, Picture::Pending).then_some(album)
    }

    /// Whether something became of it.
    pub fn look(&mut self, cx: &App) -> bool {
        let Some((album, source)) = &self.from else {
            return false;
        };
        match album.read(cx).get(source, None) {
            None | Some(Picture::Pending) => false,
            Some(there) => {
                self.picture = there.clone();
                true
            }
        }
    }
}

impl From<Arc<Bitmap>> for Large {
    fn from(bitmap: Arc<Bitmap>) -> Self {
        Self {
            picture: Picture::Ready(bitmap),
            from: None,
        }
    }
}
