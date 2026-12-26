//! Pictures on a Mac: the graphics chip copies each one from Chromium into a surface that the app shows.
//!
//! One copy is needed, because Chromium lends its own surface only during the call.

use std::cell::OnceCell;
use std::io;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLOrigin, MTLPixelFormat, MTLSize, MTLTexture,
    MTLTextureDescriptor, MTLTextureUsage,
};
use paseo_browser_link::{Buffer, PageId, PixelArea};
use paseo_browser_surfaces::{Label, Outbox, Surface};

/// One is shown, one is on its way, one may still be on the screen, and one is free to draw in.
pub const COUNT: u8 = 4;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// The graphics chip, and the way to the app.
pub struct Studio {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    outbox: Outbox,
}

thread_local! {
    static STUDIO: OnceCell<Studio> = const { OnceCell::new() };
}

impl Studio {
    /// Surfaces go to the port with this name from now on.
    pub fn open(name: &str) -> io::Result<()> {
        let missing = || io::Error::other("there is no graphics chip");
        let device = MTLCreateSystemDefaultDevice().ok_or_else(missing)?;
        let studio = Self {
            queue: device.newCommandQueue().ok_or_else(missing)?,
            device,
            outbox: Outbox::find(name)?,
        };
        STUDIO
            .with(|opened| opened.set(studio))
            .map_err(|_| io::ErrorKind::AlreadyExists.into())
    }

    pub fn is_open() -> bool {
        STUDIO.with(|studio| studio.get().is_some())
    }

    fn with<T>(act: impl FnOnce(&Self) -> io::Result<T>) -> io::Result<T> {
        STUDIO.with(|studio| act(studio.get().ok_or(io::ErrorKind::NotConnected)?))
    }

    fn texture(&self, surface: &Surface) -> io::Result<Texture> {
        // SAFETY: the sizes are those of the surface, and a new surface always has some.
        let kind = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                surface.width() as usize,
                surface.height() as usize,
                false,
            )
        };
        kind.setUsage(MTLTextureUsage::ShaderRead);
        self.device
            .newTextureWithDescriptor_iosurface_plane(&kind, surface.system(), 0)
            .ok_or_else(|| io::Error::other("the graphics chip does not take the surface"))
    }

    /// Copies each picture to its place, one after another, and waits until all are there.
    fn copy(&self, pictures: &[(&Texture, PixelArea)], to: &Texture) -> io::Result<()> {
        let busy = || io::Error::other("the graphics chip takes no work");
        let work = self.queue.commandBuffer().ok_or_else(busy)?;
        let copies = work.blitCommandEncoder().ok_or_else(busy)?;
        for (from, at) in pictures {
            let place = |x: u32, y: u32| MTLOrigin {
                x: x as usize,
                y: y as usize,
                z: 0,
            };
            let size = MTLSize {
                width: (at.width as usize).min(from.width()),
                height: (at.height as usize).min(from.height()),
                depth: 1,
            };
            if size.width == 0 || size.height == 0 {
                continue;
            }
            // SAFETY: the part is inside of both textures.
            unsafe {
                copies.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
                    from, 0, 0, place(0, 0), size, to, 0, 0, place(at.x, at.y),
                );
            }
        }
        copies.endEncoding();
        work.commit();
        work.waitUntilCompleted();
        Ok(())
    }
}

/// Something that Chromium draws apart from the page, such as the list of a choice.
pub struct Layer {
    texture: Texture,
}

impl Layer {
    pub fn copied(from: &Surface) -> io::Result<Self> {
        Studio::with(|studio| {
            let own = studio.texture(&Surface::new(from.width(), from.height())?)?;
            let all = all(from.width(), from.height());
            studio.copy(&[(&studio.texture(from)?, all)], &own)?;
            Ok(Self { texture: own })
        })
    }
}

/// A few surfaces of one size. One is drawn into only while the app does not show it.
pub struct Surfaces {
    set: u32,
    width: u32,
    height: u32,
    slots: Vec<Slot>,
    /// What changed since the last picture was sent.
    waiting: PixelArea,
}

struct Slot {
    surface: Surface,
    texture: Texture,
    with_app: bool,
}

/// What came of a picture.
pub enum Drawn {
    Sent(Buffer, PixelArea),
    /// The app has all of them, and says when it has read one.
    AppIsBusy,
    /// The app has let go of one, but it is still on the screen. Nobody says when that ends.
    ScreenIsBusy,
}

impl Surfaces {
    /// Makes them and sends them to the app.
    pub fn new(page: PageId, set: u32, width: u32, height: u32) -> io::Result<Self> {
        Studio::with(|studio| {
            let mut slots = Vec::new();
            for index in 0..COUNT {
                let surface = Surface::new(width, height)?;
                let buffer = Buffer { set, index };
                studio.outbox.send(Label { page, buffer }, &surface)?;
                slots.push(Slot {
                    texture: studio.texture(&surface)?,
                    surface,
                    with_app: false,
                });
            }
            Ok(Self {
                set,
                width,
                height,
                slots,
                waiting: all(width, height),
            })
        })
    }

    pub fn set(&self) -> u32 {
        self.set
    }

    pub fn fits(&self, width: u32, height: u32) -> bool {
        (self.width, self.height) == (width, height)
    }

    /// Take over the page, and what lies over it.
    pub fn draw(
        &mut self,
        page: &Surface,
        changed: PixelArea,
        over: Option<(&Layer, PixelArea)>,
    ) -> io::Result<Drawn> {
        let changed = changed.within(self.width, self.height);
        self.waiting = self.waiting.union(changed);
        let mut free = (0..)
            .zip(&mut self.slots)
            .filter(|(_, slot)| !slot.with_app)
            .peekable();
        if free.peek().is_none() {
            return Ok(Drawn::AppIsBusy);
        }
        let Some((index, slot)) = free.find(|(_, slot)| !slot.surface.is_shown()) else {
            return Ok(Drawn::ScreenIsBusy);
        };
        Studio::with(|studio| {
            let page = studio.texture(page)?;
            let mut pictures = vec![(&page, all(self.width, self.height))];
            if let Some((layer, area)) = over {
                pictures.push((&layer.texture, area.within(self.width, self.height)));
            }
            studio.copy(&pictures, &slot.texture)
        })?;
        slot.with_app = true;
        let buffer = Buffer {
            set: self.set,
            index,
        };
        Ok(Drawn::Sent(buffer, std::mem::take(&mut self.waiting)))
    }

    /// The app has read it. Tells whether something newer waits.
    pub fn read(&mut self, buffer: Buffer) -> bool {
        if buffer.set == self.set
            && let Some(slot) = self.slots.get_mut(usize::from(buffer.index))
        {
            slot.with_app = false;
        }
        !self.waiting.is_empty()
    }
}

fn all(width: u32, height: u32) -> PixelArea {
    PixelArea {
        x: 0,
        y: 0,
        width,
        height,
    }
}
