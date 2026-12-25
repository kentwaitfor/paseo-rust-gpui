//! Draws the files of a workspace.
//!
//! [`Files`] is given what the daemon tells, and says with a [`FilesEvent`] what has to happen. It
//! asks for nothing by itself.

mod files;
pub mod names;
mod naming;
mod scroll;

pub use files::{Files, FilesEvent};
