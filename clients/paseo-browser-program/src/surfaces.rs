//! Pictures that stay with the graphics chip of a Mac.

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use paseo_browser::{Picture, Pictures, Told};
use paseo_browser_link::{Buffer, Memory, PageId, PageTell, Tell};
use paseo_browser_surfaces::{Inbox, Label, Surface};

/// The program sends them before it tells of them, so they are there already.
const PATIENCE: Duration = Duration::from_secs(2);

/// Takes the surfaces that the program sends.
pub struct Arriving {
    inbox: Inbox,
    /// The number of the program. What others send is not for the app.
    from: u32,
    /// How many sets each page had.
    sets: BTreeMap<PageId, u32>,
}

impl Arriving {
    pub fn new(inbox: Inbox, from: u32) -> Self {
        Self {
            inbox,
            from,
            sets: BTreeMap::new(),
        }
    }

    /// Gives back what is not about surfaces.
    pub fn told(&mut self, tell: Tell) -> Result<io::Result<Told>, Tell> {
        match tell {
            Tell::Page {
                page,
                tell:
                    PageTell::Buffers {
                        memory: Memory::Surfaces { count },
                        width_pixels,
                        height_pixels,
                    },
            } => {
                let pixels = (width_pixels, height_pixels);
                Ok(self
                    .take(page, count, pixels)
                    .map(|surfaces| Told::Pictures(page, Box::new(surfaces))))
            }
            tell => Err(tell),
        }
    }

    fn take(&mut self, page: PageId, count: u8, pixels: (u32, u32)) -> io::Result<Surfaces> {
        let sets = self.sets.entry(page).or_default();
        let set = *sets;
        *sets += 1;
        let surfaces = (0..count).map(|index| {
            let buffer = Buffer { set, index };
            let label = Label { page, buffer };
            self.inbox.take(label, self.from, PATIENCE).map(Arc::new)
        });
        let surfaces = surfaces.collect::<io::Result<_>>();
        if surfaces.is_err() {
            // The rest of the set is of no use.
            self.inbox.forget(page);
        }
        Ok(Surfaces {
            surfaces: surfaces?,
            set,
            pixels,
        })
    }
}

struct Surfaces {
    surfaces: Vec<Arc<Surface>>,
    set: u32,
    pixels: (u32, u32),
}

impl Pictures for Surfaces {
    fn pixels(&self) -> (u32, u32) {
        self.pixels
    }

    fn read(&self, buffer: Buffer) -> Option<Picture> {
        if buffer.set != self.set {
            return None;
        }
        let surface = self.surfaces.get(usize::from(buffer.index))?;
        Some(Picture::OnChip(surface.clone()))
    }
}
