//! Pictures of web pages on a Mac. Its graphics chip keeps them, so nobody has to copy them through the processor.
//!
//! The program with Chromium makes a few [`Surface`]s for each page and sends them to the app once. A message through
//! a pipe cannot carry them, so this has a port for them. The app opens an [`Inbox`], and tells its name to the
//! program that it starts.
#![cfg(target_os = "macos")]

mod port;
mod surface;

use paseo_browser_link::{Buffer, PageId};

pub use port::{Inbox, Outbox};
pub use surface::Surface;

/// Which buffer of which page a surface is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label {
    pub page: PageId,
    pub buffer: Buffer,
}
