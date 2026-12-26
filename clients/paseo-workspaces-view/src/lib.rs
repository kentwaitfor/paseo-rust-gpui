//! Draws the list of workspaces in the sidebar, and what is above the chats of an open one.
//!
//! `paseo-workspaces` decides what there is to see. This draws it, and says with events such as
//! [`ListEvent`] what the user wants. It does not know the connection to the daemons.

mod adding;
mod ago;
mod archived;
mod callout;
mod card;
mod display;
mod drop_preview;
mod empty;
mod group;
mod header;
mod host_chooser;
mod hosts;
mod importing;
mod labels;
mod lifted;
mod mark;
mod menu;
mod meta;
mod moving;
pub mod names;
mod new_tab_menu;
pub mod new_workspace;
mod page_icon;
mod pane_buttons;
mod pane_keys;
mod panes;
mod phone_menu;
mod picture;
mod recent;
mod renaming;
mod row;
mod scripts;
mod section;
mod setup_panel;
mod shade;
mod sizes;
mod switcher;
mod tab_dragging;
mod tab_menu;
mod tabs;
mod track;
mod view;

pub use adding::{AddProject, AddProjectEvent, Asks, Home};
pub use ago::{ago, until};
pub use archived::{Archived, ArchivedAgent, ArchivedEvent, MOST_ARCHIVED};
pub use callout::{Callout, callout, subtitle};
pub use display::Display;
pub use drop_preview::drop_preview;
pub use header::{HeaderEvent, HeaderOffers, HeaderView};
pub use host_chooser::{HostChooser, HostChosen};
pub use hosts::{HostLook, Hosts};
pub use importing::{ImportSession, ImportSessionEvent};
pub use labels::{ManageLabels, ManageLabelsEvent, ink as label_ink};
pub use new_tab_menu::{NewTab, NewTabs, TerminalProfile, look_of};
pub use page_icon::PageIcons;
pub use pane_keys::PaneKey;
pub use panes::{Extent, PaneOffers, PanesEvent, PanesView};
pub use phone_menu::PhoneOffers;
pub use picture::Picture;
pub use recent::{Held, RecentEvent, RecentView};
pub use scripts::{Scripts, ScriptsEvent, ScriptsView};
pub use setup_panel::{Observed, SetupEvent, SetupPanel};
pub use switcher::SwitcherView;
pub use tabs::{NearFiles, TabsEvent, TabsView};
pub use track::OtherHost;
pub use track::{
    Background, OpenChanges, PageClosed, Starter, Track, TrackEvent, TrackRow, TrackView,
};
pub use view::{ListEvent, ListView};
