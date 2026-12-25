//! Files and addresses that an agent mentions, and what a link to them opens.

mod address;
mod file;
mod find;
mod tooltip;

pub use address::{Address, Place, SettingsPage};
pub use file::{
    Context, FileTarget, Lines, Link, classify, is_absolute, is_external, looks_like_file, parse,
};
pub use find::{Finder, https_only};
pub use tooltip::{Tooltip, Written};
