//! Draws where people write to an agent: the box, the messages that wait, and what went wrong.
//!
//! [`MessageBox`] is all of it. It tells its owner what the user wants, and the owner tells it what
//! came of that. What happens with a message is decided in `paseo-composer`.

mod attach;
mod completion;
mod controls;
mod disc;
mod message_box;
mod meter;
pub mod names;
mod quiet;
mod references;
mod sizes;
mod waiting;

pub use attach::Wanted;
pub use completion::{Commands, Offers};
pub use controls::ProfileAct;
pub use controls::look::{color_of, draw_look};
pub use controls::{ModelPicked, ModelPicker, mode_icon, option_icon};
pub use message_box::{BoxEvent, Enlarge, Feed, Launching, MessageBox, Purpose};
pub use references::{ReferenceEvent, References, Repository};
pub use sizes::BESIDE_BOX;
