//! Reads markdown as Paseo does. Paseo uses md4c with changes of its own, so this follows it step by step, also
//! where it differs from CommonMark.

mod parser;

pub use parser::tree::{Admonition, Align, Kind, Node, Target, Task};
pub use parser::{Breaks, parse};
