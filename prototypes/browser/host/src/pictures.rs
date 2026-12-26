//! The buffers that carry pictures to the window.

use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use browser_link::{Buffer, PixelArea};
use memmap2::MmapMut;

/// One is shown, one is on its way, and one is free to draw in.
const COUNT: u8 = 3;

/// A few buffers of one size. A buffer is written only while the window does not read it.
pub struct Pictures {
    set: u32,
    width: u32,
    height: u32,
    files: Vec<PathBuf>,
    buffers: Vec<Slot>,
    /// What changed since the last picture was sent.
    waiting: PixelArea,
    /// How many pictures were passed over because the window was still reading.
    pub passed_over: u64,
}

struct Slot {
    memory: MmapMut,
    /// Where it differs from the page.
    stale: PixelArea,
    with_window: bool,
}

impl Pictures {
    pub fn new(set: u32, width: u32, height: u32) -> io::Result<Self> {
        let all = PixelArea {
            x: 0,
            y: 0,
            width,
            height,
        };
        let mut files = Vec::new();
        let mut buffers = Vec::new();
        for index in 0..COUNT {
            let file = folder().join(format!(
                "paseo-browser-{}-{set}-{index}",
                std::process::id()
            ));
            // Only this user may read the pages.
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&file)?;
            opened.set_len(u64::from(width) * u64::from(height) * 4)?;
            // SAFETY: the file is new and this user's alone. The window only reads it, and only while it has it.
            let memory = unsafe { MmapMut::map_mut(&opened)? };
            files.push(file);
            buffers.push(Slot {
                memory,
                stale: all,
                with_window: false,
            });
        }
        Ok(Self {
            set,
            width,
            height,
            files,
            buffers,
            waiting: all,
            passed_over: 0,
        })
    }

    pub fn set(&self) -> u32 {
        self.set
    }

    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub fn fits(&self, width: u32, height: u32) -> bool {
        (self.width, self.height) == (width, height)
    }

    /// Take over what changed on the page. Gives the buffer that now holds the whole page, or nothing while the
    /// window reads all of them.
    pub fn draw(
        &mut self,
        page: &[u8],
        changed: PixelArea,
        over: &[Layer],
    ) -> Option<(Buffer, PixelArea)> {
        let changed = changed.within(self.width, self.height);
        self.waiting = self.waiting.union(changed);
        for slot in &mut self.buffers {
            slot.stale = slot.stale.union(changed);
        }
        let Some(index) = self.buffers.iter().position(|slot| !slot.with_window) else {
            self.passed_over += 1;
            return None;
        };
        let slot = &mut self.buffers[index];
        copy(
            page,
            self.width,
            slot.stale,
            &mut slot.memory,
            self.width,
            (slot.stale.x, slot.stale.y),
        );
        slot.stale = PixelArea::default();
        for layer in over {
            // A layer covers the page only in this buffer, so the page has to be drawn here again.
            slot.stale = slot
                .stale
                .union(layer.draw(&mut slot.memory, self.width, self.height));
        }
        slot.with_window = true;
        let changed = std::mem::take(&mut self.waiting);
        Some((
            Buffer {
                set: self.set,
                index: index as u8,
            },
            changed,
        ))
    }

    /// The window has read it. Tells whether something newer waits.
    pub fn read(&mut self, buffer: Buffer) -> bool {
        if buffer.set == self.set
            && let Some(slot) = self.buffers.get_mut(usize::from(buffer.index))
        {
            slot.with_window = false;
        }
        !self.waiting.is_empty()
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        // The window removes them as soon as it has them open. These are left only if it never did.
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
    }
}

/// Something that Chromium draws apart from the page, such as the list of a choice.
pub struct Layer {
    pub area: PixelArea,
    pub picture: Vec<u8>,
}

impl Layer {
    fn draw(&self, onto: &mut [u8], width: u32, height: u32) -> PixelArea {
        let shown = self.area.within(width, height);
        if self.picture.len() == self.area.width as usize * self.area.height as usize * 4 {
            let from = PixelArea {
                x: 0,
                y: 0,
                ..shown
            };
            copy(
                &self.picture,
                self.area.width,
                from,
                onto,
                width,
                (shown.x, shown.y),
            );
        }
        shown
    }
}

fn copy(
    from: &[u8],
    from_width: u32,
    area: PixelArea,
    to: &mut [u8],
    to_width: u32,
    at: (u32, u32),
) {
    let length = area.width as usize * 4;
    for line in 0..area.height {
        let start = ((area.y + line) as usize * from_width as usize + area.x as usize) * 4;
        let end = ((at.1 + line) as usize * to_width as usize + at.0 as usize) * 4;
        to[end..end + length].copy_from_slice(&from[start..start + length]);
    }
}

fn folder() -> PathBuf {
    let memory = PathBuf::from("/dev/shm");
    if memory.is_dir() {
        memory
    } else {
        std::env::temp_dir()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: PixelArea = PixelArea {
        x: 0,
        y: 0,
        width: 4,
        height: 3,
    };
    const CORNER: PixelArea = PixelArea {
        x: 3,
        y: 2,
        width: 1,
        height: 1,
    };

    fn page(value: u8) -> Vec<u8> {
        vec![value; 4 * 3 * 4]
    }

    #[test]
    fn a_buffer_catches_up_with_what_it_missed() {
        let mut pictures = Pictures::new(1, 4, 3).unwrap();
        let (first, _) = pictures.draw(&page(1), ALL, &[]).unwrap();
        let mut second_page = page(1);
        second_page[0..4].fill(2);
        pictures
            .draw(
                &second_page,
                PixelArea {
                    x: 0,
                    y: 0,
                    width: 1,
                    height: 1,
                },
                &[],
            )
            .unwrap();
        pictures.read(first);
        let mut third_page = second_page.clone();
        third_page[44..48].fill(3);
        let (again, changed) = pictures.draw(&third_page, CORNER, &[]).unwrap();
        assert_eq!((again, changed), (first, CORNER));
        assert_eq!(&pictures.buffers[0].memory[..], &third_page[..]);
    }

    #[test]
    fn a_picture_that_was_passed_over_comes_later() {
        let mut pictures = Pictures::new(2, 4, 3).unwrap();
        let (first, _) = pictures.draw(&page(1), ALL, &[]).unwrap();
        pictures.draw(&page(1), CORNER, &[]).unwrap();
        pictures.draw(&page(1), CORNER, &[]).unwrap();
        assert!(pictures.draw(&page(9), CORNER, &[]).is_none());
        assert!(pictures.read(first));
        let (_, changed) = pictures.draw(&page(9), PixelArea::default(), &[]).unwrap();
        assert_eq!(changed, CORNER);
    }

    #[test]
    fn an_answer_for_buffers_that_are_gone_frees_nothing() {
        let mut pictures = Pictures::new(3, 4, 3).unwrap();
        let (now, _) = pictures.draw(&page(1), ALL, &[]).unwrap();
        pictures.read(Buffer { set: 2, ..now });
        assert!(pictures.buffers[0].with_window);
    }

    #[test]
    fn a_layer_is_gone_from_the_next_picture() {
        let mut pictures = Pictures::new(4, 4, 3).unwrap();
        let layer = Layer {
            area: PixelArea {
                x: 3,
                y: 2,
                width: 2,
                height: 2,
            },
            picture: vec![7; 16],
        };
        let (first, _) = pictures.draw(&page(1), ALL, &[layer]).unwrap();
        assert_eq!(pictures.buffers[0].memory[44..48], [7; 4]);
        assert_eq!(pictures.buffers[0].memory[40..44], [1; 4]);
        pictures.read(first);
        pictures.draw(&page(1), PixelArea::default(), &[]).unwrap();
        assert_eq!(&pictures.buffers[0].memory[..], &page(1)[..]);
    }
}
