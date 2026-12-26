//! Files and addresses that an agent mentions, and what a link to them opens.

mod address;
mod file;
mod find;
mod look_up;
mod picture;
mod tooltip;

pub use crate::own::SCHEME;
pub use address::{Address, Place, SettingsPage};
pub use file::{
    Context, FileTarget, Lines, Link, classify, is_absolute, is_external, looks_like_file, parse,
};
pub use find::{Finder, https_only};
pub use look_up::{Known, in_workspace};
pub use picture::{PicturePlace, picture_place};
pub use tooltip::{Tooltip, Written};
