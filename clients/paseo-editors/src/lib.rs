//! Opens a workspace, a folder or a file in another program on this device.
//!
//! [`offered`] looks which programs are there, [`Preference`] tells which one the person wants, and
//! [`launch`] says how to open something in it. Nothing starts here: the app does what the [`Launch`]
//! says. It's only for a daemon on the same device, because the paths are the daemon's.

mod launch;
mod machine;
mod path;
mod preference;
mod programs;
mod xcode;

pub use launch::{Launch, Refusal, Request, launch, open_by_default};
pub use machine::{Disk, Entry, EntryKind, Machine, System};
pub use preference::{Preference, chosen, editor, file_manager};
pub use programs::{Icon, Kind, Offer, offered};

pub use paseo_shell_environment::System;
