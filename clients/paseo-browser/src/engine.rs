//! The program with the pages, seen from here.

use std::any::Any;
use std::sync::Arc;

use paseo_browser_link::{Ask, Buffer, PageId, Tell};

/// Runs the pages. It ends when this is dropped.
pub trait Engine {
    /// If it is gone, this does nothing. [`Told`] ends then, too.
    fn ask(&mut self, ask: &Ask);
}

/// What comes from an [`Engine`].
pub enum Told {
    Said(Tell),
    /// The memory for the pictures of a page. It replaces the one from before.
    Pictures(PageId, Box<dyn Pictures>),
}

/// Memory that an engine draws a page in.
pub trait Pictures: Send {
    /// Width and height.
    fn pixels(&self) -> (u32, u32);

    /// `None` if it has no such buffer.
    fn read(&self, buffer: Buffer) -> Option<Picture>;
}

/// One picture of a page.
#[derive(Clone)]
pub enum Picture {
    /// A copy: blue, green, red and alpha for each pixel.
    Pixels(Vec<u8>),
    /// The buffer itself, which the graphics chip keeps. Each system has its own kind, which the one that draws it has
    /// to know. The engine gets it back once nothing shows it.
    OnChip(Arc<dyn Any + Send + Sync>),
}
