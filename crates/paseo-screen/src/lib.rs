//! What a terminal shows: its screen, its history, and the answers it gives to programs. The
//! daemon and the clients share it, so it uses no threads, files, clock or network, and builds
//! for browsers too.
//!
//! [`Screen`] is a terminal as Paseo 0.22.4 has it. The part that understands the output of
//! programs is behind the port [`Engine`], and [`Rio`] is its adapter. The original uses xterm.js,
//! so an engine has to do what xterm.js does, mistakes included.

mod cell;
mod changes;
mod engine;
mod input_modes;
pub mod keys;
mod kitty_flags;
mod palette;
mod rio;
mod save;
mod screen;
mod size;
mod text;

pub use cell::{Attributes, Cell, Color, Content, Rgb, Style, Underline};
pub use changes::Changes;
pub use engine::{
    Cursor, CursorShape, CursorStyle, Engine, Lines, Modes, MouseEncoding, MouseTracking, Question,
    Signal,
};
pub use input_modes::InputModes;
pub use kitty_flags::KittyFlags;
pub use palette::{ColorScheme, Palette};
pub use rio::Rio;
pub use save::Saved;
pub use screen::{Event, Screen};
pub use size::Size;
pub use text::{line_text, output_lines};
