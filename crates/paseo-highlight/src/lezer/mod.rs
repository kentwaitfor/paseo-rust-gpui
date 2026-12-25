//! Reads code with the tables that Lezer, the parser of CodeMirror, makes from a grammar.
//!
//! It takes the same steps as Lezer, also where the code has mistakes in it, because each step can change a
//! color. Text is UTF-16, as in JavaScript, since some of Lezer's limits count its units.

mod grammar;
mod input;
mod mixed;
mod nodes;
mod paint;
mod parse;
mod stack;
mod tree;

pub use grammar::{Grammar, Tracker};
pub use input::Input;
pub use mixed::{At, Mixed, Nested, ReadTree, Start};
pub use nodes::{Index, Nodes, Side};
pub use paint::paint;
pub use parse::Parse;
pub use stack::{Record, View};
pub use tree::{Outline, Tree};

/// What the files with the tables of a grammar are written with.
pub mod spec {
    pub use super::grammar::Mode::*;
    pub use super::grammar::Specializer::Words;
    pub use super::grammar::Tokenizer::{Group, Local};
    pub use super::grammar::{External, Node, Spec, Specializer, Tokenizer, node, rule};
}
