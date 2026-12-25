//! Colors code as Paseo does, for the daemon and the clients.
//!
//! [`Language::of_file`] finds the language, [`highlight`] says which part of the code is what, and
//! [`Theme::colors`] gives each style its color.
//!
//! An editor asks [`Syntax`] about the brackets, how far lines are indented, and how comments are written.
//!
//! Nothing here opens a file or reads the clock.

mod highlighting;
mod language;
mod languages;
mod lezer;
mod parsed;
mod stream;
mod style;
mod syntax;
mod theme;

pub use highlighting::{
    Highlighting, Line, MAX_SOURCE_BYTES, Step, Token, highlight, highlight_unless,
};
pub use language::Language;
pub use style::{Style, Styles};
pub use syntax::{Brackets, Break, Comments, Element, Indent, Part, Syntax};
pub use theme::{Appearance, Colors, Rgb, Theme};
