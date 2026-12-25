//! The chat with an agent, as people see it.
//!
//! [`show`] decides what there is to see, without drawing anything: which rows, what stands for
//! several of them, how far apart they are, and where a turn ends. [`Window`] and [`Older`] decide
//! how many of them are in the list, and when older ones come in.
//! [`find::Find`] looks for a text in all of a chat, and [`outline`] has all of its prompts.
//! [`tell`] says what a tool call shows, and [`approval`] what an agent asks the user.

mod approval;
mod call;
mod capped;
pub mod find;
mod folding;
mod grouping;
mod item;
mod json;
mod layout;
mod older;
pub mod outline;
mod paseo_tools;
mod questions;
mod show;
mod timing;
mod window;
mod work;

pub use approval::{Action, Approval, Asks, Leave, approval};
pub use call::{Outcome, Place, Section, Sign, Told, outcome, spoken, target, tell, thinking};
pub use capped::capped;
pub use folding::LiveTurn;
pub use item::{Folded, Group, Item, Message};
pub use layout::{Footer, Indent, Placed};
pub use older::{Older, Reach, Seen, Status};
pub use questions::{Answers, Choice, Question, Questions};
pub use show::{Around, Display, Shown, show};
pub use timing::Timing;
pub use window::Window;
pub use work::Work;
