//! Draws the list of workspaces in the sidebar, and what is above the chats of an open one.
//!
//! `paseo-workspaces` decides what there is to see. This draws it, and says with events such as
//! [`ListEvent`] what the user wants. It does not know the connection to the daemons.

mod ago;
mod drop_preview;
mod empty;
mod group;
mod header;
mod mark;
mod meta;
pub mod names;
mod panes;
mod row;
mod section;
mod sizes;
mod tabs;
mod view;

pub use drop_preview::drop_preview;
pub use header::HeaderView;
pub use panes::{PanesEvent, PanesView};
pub use tabs::{NewTab, TabsEvent, TabsView};
pub use view::{ListEvent, ListView};
