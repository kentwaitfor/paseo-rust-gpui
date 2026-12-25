//! Draws the list of workspaces in the sidebar, and what is above the chats of an open one.
//!
//! `paseo-workspaces` decides what there is to see. This draws it, and says with events such as
//! [`ListEvent`] what the user wants. It does not know the connection to the daemons.

mod adding;
mod ago;
mod empty;
mod group;
mod header;
mod mark;
mod meta;
pub mod names;
mod row;
mod section;
mod setup_panel;
mod sizes;
mod switcher;
mod tabs;
mod view;

pub use adding::{AddProject, AddProjectEvent, Asks};
pub use header::HeaderView;
pub use setup_panel::{Observed, SetupEvent, SetupPanel};
pub use switcher::SwitcherView;
pub use tabs::{NewTab, TabsEvent, TabsView};
pub use view::{ListEvent, ListView};
