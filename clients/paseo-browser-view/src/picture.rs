//! The picture of a page, on its way from the program to the window.

use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use paseo_browser::{Picture, Pictures};
use paseo_browser_link::{Area, Buffer, Cursor};

/// What the window has of a picture.
#[derive(Clone)]
pub enum Shown {
    Image(Arc<RenderImage>),
    #[cfg(target_os = "macos")]
    Surface(Arc<paseo_browser_surfaces::Surface>),
}

impl Shown {
    pub fn image(self) -> Option<Arc<RenderImage>> {
        match self {
            Self::Image(image) => Some(image),
            #[cfg(target_os = "macos")]
            Self::Surface(_) => None,
        }
    }
}

/// What is known of the place where a page is drawn. It stays while the tab is not on the screen.
#[derive(Default)]
pub struct Surface {
    memory: Option<Box<dyn Pictures>>,
    /// Those that were not read yet. While nobody reads them, Chromium runs out of buffers and rests.
    waiting: Vec<Buffer>,
    pub shown: Option<Shown>,
    /// The window shows this one itself and not a copy, so it is not free before the next one is there.
    held: Option<Buffer>,
    pub cursor: Cursor,
    /// Where the letters are that an input method changes.
    pub letters: Vec<Area>,
}

impl Surface {
    pub fn gets_memory(&mut self, memory: Box<dyn Pictures>) {
        self.memory = Some(memory);
        self.waiting.clear();
    }

    pub fn gets(&mut self, buffer: Buffer) {
        self.waiting.push(buffer);
    }

    /// Reads the newest picture. Gives the one from before, which nobody needs any more, and the buffers that are free
    /// again.
    pub fn read(&mut self) -> (Option<Arc<RenderImage>>, Vec<Buffer>) {
        let mut free = std::mem::take(&mut self.waiting);
        let newest = self.memory.as_ref().zip(free.last().copied());
        let picture = newest.and_then(|(memory, buffer)| {
            match memory.read(buffer)? {
                Picture::Pixels(pixels) => {
                    let (width, height) = memory.pixels();
                    // GPUI wants the order of colors that Chromium gives, whatever the type is called.
                    let picture = RgbaImage::from_raw(width, height, straight(pixels))?;
                    let image = RenderImage::new(vec![Frame::new(picture)]);
                    Some((Shown::Image(Arc::new(image)), None))
                }
                #[cfg(target_os = "macos")]
                Picture::OnChip(surface) => {
                    Some((Shown::Surface(surface.downcast().ok()?), Some(buffer)))
                }
                #[cfg(not(target_os = "macos"))]
                Picture::OnChip(_) => None,
            }
        });
        let Some((picture, held)) = picture else {
            return (None, free);
        };
        free.retain(|buffer| Some(*buffer) != held);
        free.extend(std::mem::replace(&mut self.held, held));
        let before = self.shown.replace(picture).and_then(Shown::image);
        (before, free)
    }
}

/// Chromium has multiplied the colors with how opaque they are, and GPUI does that itself.
fn straight(mut pixels: Vec<u8>) -> Vec<u8> {
    let (all, _) = pixels.as_chunks_mut::<4>();
    // Most pages are opaque.
    if all.iter().fold(255, |least, [.., alpha]| least & alpha) != 255 {
        for [blue, green, red, alpha] in all {
            let alpha = u16::from(*alpha);
            if alpha != 0 && alpha != 255 {
                for channel in [blue, green, red] {
                    *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    struct One;

    impl Pictures for One {
        fn pixels(&self) -> (u32, u32) {
            (1, 1)
        }

        fn read(&self, buffer: Buffer) -> Option<Picture> {
            Some(Picture::Pixels(vec![buffer.index, 0, 0, 255]))
        }
    }

    #[test]
    fn colors_are_as_bright_as_before() {
        let pixels = vec![9, 8, 7, 255, 0, 64, 128, 128, 0, 0, 0, 0];
        let straight = straight(pixels);
        assert_eq!(straight, [9, 8, 7, 255, 0, 128, 255, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn only_the_newest_is_read_and_all_are_free_again() {
        let (mut surface, buffer) = (Surface::default(), |index| Buffer { set: 0, index });
        surface.gets_memory(Box::new(One));
        surface.gets(buffer(0));
        surface.gets(buffer(1));
        let (before, free) = surface.read();
        assert!(before.is_none());
        assert_eq!(free, [buffer(0), buffer(1)]);
        let shown = surface.shown.clone().and_then(Shown::image);
        let shown = shown.expect("a picture");
        assert_eq!(shown.as_bytes(0), Some(&[1, 0, 0, 255][..]));
        // Without a new one it stays.
        assert!(surface.read().0.is_none());
        assert!(surface.shown.is_some());
        surface.gets(buffer(0));
        assert!(Arc::ptr_eq(
            &surface.read().0.expect("the one before"),
            &shown
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_surface_is_free_once_the_next_one_shows() {
        use paseo_browser_surfaces::Surface as OnChip;

        struct Few(Vec<Arc<OnChip>>);

        impl Pictures for Few {
            fn pixels(&self) -> (u32, u32) {
                (1, 1)
            }

            fn read(&self, buffer: Buffer) -> Option<Picture> {
                let surface = self.0.get(usize::from(buffer.index))?.clone();
                Some(Picture::OnChip(surface))
            }
        }

        let few = || {
            Few((0..3)
                .map(|_| Arc::new(OnChip::new(1, 1).unwrap()))
                .collect())
        };
        let (mut surface, buffer) = (Surface::default(), |set, index| Buffer { set, index });
        surface.gets_memory(Box::new(few()));
        surface.gets(buffer(0, 0));
        surface.gets(buffer(0, 1));
        assert_eq!(surface.read().1, [buffer(0, 0)]);
        assert_eq!(surface.read().1, []);
        assert!(matches!(surface.shown, Some(Shown::Surface(_))));
        surface.gets(buffer(0, 2));
        assert_eq!(surface.read().1, [buffer(0, 1)]);
        // The page has another size now.
        surface.gets_memory(Box::new(few()));
        assert!(matches!(surface.shown, Some(Shown::Surface(_))));
        surface.gets(buffer(1, 0));
        assert_eq!(surface.read().1, [buffer(0, 2)]);
    }
}
