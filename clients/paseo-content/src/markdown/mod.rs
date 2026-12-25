//! Reads markdown as Paseo does. Paseo uses md4c with changes of its own, so this follows it step by step, also
//! where it differs from CommonMark.

pub mod copy;
pub mod find;
mod parser;
pub mod prepare;
mod recognize;
pub mod reveal;
pub mod syntax;

pub use parser::tree::{Admonition, Align, Kind, Node, Target, Task};
pub use parser::{Breaks, parse};
pub use recognize::Recognition;
