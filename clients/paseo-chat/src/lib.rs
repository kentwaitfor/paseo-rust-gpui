//! The chat with an agent, as people see it.
//!
//! [`show`] decides what there is to see, without drawing anything: which rows, what stands for
//! several of them, how far apart they are, and where a turn ends.

mod folding;
mod grouping;
mod item;
mod layout;
mod paseo_tools;
mod show;
mod timing;
mod work;

pub use folding::LiveTurn;
pub use item::{Folded, Group, Item, Message};
pub use layout::{Footer, Indent, Placed};
pub use show::{Around, Display, Shown, show};
pub use timing::Timing;
pub use work::Work;
