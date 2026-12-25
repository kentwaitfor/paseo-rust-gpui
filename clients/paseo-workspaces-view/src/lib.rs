//! Draws the list of workspaces in the sidebar, and what is above the chats of an open one.
//!
//! `paseo-workspaces` decides what there is to see. This draws it, and says with events such as
//! [`ListEvent`] what the user wants. It does not know the connection to the daemons.

mod ago;
mod empty;
mod group;
mod header;
mod mark;
mod meta;
pub mod names;
mod row;
mod section;
mod setup_card;
mod sizes;
mod tabs;
mod view;

pub use header::HeaderView;
pub use setup_card::{SetupCard, SetupCardEvent};
pub use tabs::{TabsEvent, TabsView};
pub use view::{ListEvent, ListView};
