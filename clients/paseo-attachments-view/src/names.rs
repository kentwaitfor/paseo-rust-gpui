//! The names of what is drawn here. They are Paseo's test IDs, where it has one, with the message
//! that the attachments belong to.

use paseo_ui::names::Name;

/// The box with the list in a wide window, and what is in the sheet of a narrow one.
pub const BOX: Name = Name::new("attachment-sheet");

// Not in Paseo.
pub const SPINNER: Name = Name::new("attachment-spinner");

/// All of the line, whatever it shows.
pub fn line(message: &str) -> Name {
    Name::of("attachment-line", message)
}

pub fn summary(message: &str) -> Name {
    Name::of("attachment-summary", message)
}

pub fn list(message: &str) -> Name {
    Name::of("attachment-list", message)
}

// Not in Paseo, where they have no names.
fn part(message: &str, what: &str, key: &str) -> Name {
    Name::of(what, format!("{message}-{key}"))
}

pub fn chip(message: &str, key: &str) -> Name {
    part(message, "attachment-chip", key)
}

pub fn open(message: &str, key: &str) -> Name {
    part(message, "attachment-open", key)
}

pub fn remove(message: &str, key: &str) -> Name {
    part(message, "attachment-remove", key)
}

pub fn row(message: &str, key: &str) -> Name {
    part(message, "attachment-row", key)
}

pub fn open_row(message: &str, key: &str) -> Name {
    part(message, "attachment-row-open", key)
}

pub fn remove_row(message: &str, key: &str) -> Name {
    part(message, "attachment-row-remove", key)
}
