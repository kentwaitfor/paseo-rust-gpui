//! Files and addresses that an agent mentions, and what a link to them opens.

mod address;
mod file;
mod find;
mod look_up;
mod picture;
mod place;
mod program;
mod tooltip;

pub use address::{Address, Place, SCHEME, SettingsPage};
pub use file::{
    Context, FileTarget, Lines, Link, classify, is_absolute, is_external, looks_like_file, parse,
};
pub use find::{Finder, https_only};
pub use look_up::{Lead, Origin, Search};
pub use picture::{PicturePlace, picture_place};
pub use place::{Mentioned, full_path, is_same_folder, mentioned, relative_path, shown_path};
pub use program::{Allowed, Answer, Questions, Request, Scheme, Step, Unreadable};
pub use tooltip::{Tooltip, Written};
