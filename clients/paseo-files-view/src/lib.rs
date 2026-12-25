//! Draws the files of a workspace: all of them in [`Files`], and what is in one of them in
//! [`FileView`].
//!
//! They are given what the daemon tells, and say with a [`FilesEvent`] or a [`FileEvent`] what has to
//! happen. They ask for nothing by themselves, except that an editor reads and saves its file on a [`Disk`].

mod file;
mod files;
pub mod names;
mod naming;
mod scroll;

pub use file::{Bytes, Disk, FileEvent, FileState, FileView, Location};
pub use files::{Files, FilesEvent};
