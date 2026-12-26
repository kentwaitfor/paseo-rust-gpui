//! Memory that the program draws in.

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use memmap2::Mmap;
use paseo_browser::{Picture, Pictures};
use paseo_browser_link::Buffer;

pub struct Memory {
    buffers: Vec<Mmap>,
    pixels: (u32, u32),
}

impl Memory {
    pub fn open(files: &[PathBuf], pixels: (u32, u32)) -> io::Result<Self> {
        let map = |file: &PathBuf| {
            let opened = File::open(file)?;
            // Nobody else needs the name. Without it, nothing is left even after a crash.
            fs::remove_file(file)?;
            // SAFETY: the program never makes it shorter, and draws in it only while nobody here reads it.
            unsafe { Mmap::map(&opened) }
        };
        let buffers = files.iter().map(map).collect::<io::Result<_>>()?;
        Ok(Self { buffers, pixels })
    }
}

impl Pictures for Memory {
    fn pixels(&self) -> (u32, u32) {
        self.pixels
    }

    fn read(&self, buffer: Buffer) -> Option<Picture> {
        let memory = self.buffers.get(usize::from(buffer.index))?;
        let (width, height) = self.pixels;
        memory
            .get(..width as usize * height as usize * 4)
            .map(|picture| Picture::Pixels(picture.to_vec()))
    }
}
