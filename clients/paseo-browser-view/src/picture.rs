//! The picture of a page, on its way from the program to the window.

use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use paseo_browser::Pictures;
use paseo_browser_link::{Area, Buffer, Cursor};

/// What is known of the place where a page is drawn. It stays while the tab is not on the screen.
#[derive(Default)]
pub struct Surface {
    memory: Option<Box<dyn Pictures>>,
    /// Those that were not read yet. While nobody reads them, Chromium runs out of buffers and rests.
    waiting: Vec<Buffer>,
    pub shown: Option<Arc<RenderImage>>,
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
        let read = std::mem::take(&mut self.waiting);
        let newest = self.memory.as_ref().zip(read.last());
        let picture = newest.and_then(|(memory, buffer)| {
            let (width, height) = memory.pixels();
            // GPUI wants the order of colors that Chromium gives, whatever the type is called.
            let picture = RgbaImage::from_raw(width, height, straight(memory.read(*buffer)?))?;
            Some(Arc::new(RenderImage::new(vec![Frame::new(picture)])))
        });
        let before = picture.and_then(|picture| self.shown.replace(picture));
        (before, read)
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

        fn read(&self, buffer: Buffer) -> Option<Vec<u8>> {
            Some(vec![buffer.index, 0, 0, 255])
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
        let shown = surface.shown.clone().expect("a picture");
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
}
