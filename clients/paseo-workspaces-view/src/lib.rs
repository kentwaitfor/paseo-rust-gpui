//! Draws the list of workspaces in the sidebar, and what is above the chats of an open one.
//!
//! `paseo-workspaces` decides what there is to see. This draws it, and says with events such as
//! [`ListEvent`] what the user wants. It does not know the connection to the daemons.

mod adding;
mod ago;
mod card;
mod display;
mod empty;
mod group;
mod header;
mod importing;
mod labels;
mod lifted;
mod mark;
mod menu;
mod meta;
mod moving;
pub mod names;
mod renaming;
mod row;
mod section;
mod sizes;
mod tabs;
mod view;

pub use adding::{AddProject, AddProjectEvent, Asks};
pub use display::Display;
pub use header::HeaderView;
pub use importing::{ImportSession, ImportSessionEvent};
pub use labels::{ManageLabels, ManageLabelsEvent};
pub use tabs::{TabsEvent, TabsView};
pub use view::{ListEvent, ListView};
